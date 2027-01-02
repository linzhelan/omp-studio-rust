//! Project-scoped file action identity and checked reads. No GUI or external
//! launch during validation; launch is explicitly requested by the user.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};
const EDIT_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
    #[cfg(windows)]
    volume: u32,
    #[cfg(windows)]
    index: u64,
}
fn reparse(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
fn stamp(file: &File, meta: &Metadata) -> Result<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(not(windows))]
    let _ = file;
    #[cfg(windows)]
    let (volume, index) = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
        ensure!(
            unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), info.as_mut_ptr()) }
                != 0,
            "无法确认 Windows 文件身份"
        );
        let info = unsafe { info.assume_init() };
        (
            info.dwVolumeSerialNumber,
            ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        )
    };
    Ok(Stamp {
        len: meta.len(),
        modified: meta.modified().ok(),
        created: meta.created().ok(),
        #[cfg(unix)]
        dev: meta.dev(),
        #[cfg(unix)]
        ino: meta.ino(),
        #[cfg(unix)]
        ctime: meta.ctime(),
        #[cfg(unix)]
        ctime_nsec: meta.ctime_nsec(),
        #[cfg(windows)]
        volume,
        #[cfg(windows)]
        index,
    })
}
fn relative_valid(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().all(|c| match c {
            Component::Normal(n) => {
                #[cfg(windows)]
                {
                    n.to_str().is_some_and(|s| !s.contains(':'))
                }
                #[cfg(not(windows))]
                {
                    let _ = n;
                    true
                }
            }
            _ => false,
        })
}
fn path_checked(root: &Path, relative: &Path, directory: bool) -> Result<PathBuf> {
    ensure!(relative_valid(relative), "只能操作当前项目内的相对路径");
    let mut path = root.to_owned();
    // Reject leaf AND ancestor links/reparse points, even ones pointing
    // inside the project. Do not silently follow aliases or stale rows.
    for part in relative.components() {
        path.push(part.as_os_str());
        let meta = fs::symlink_metadata(&path).context("文件或目录已不存在，请刷新文件树")?;
        ensure!(
            !reparse(&meta),
            "不操作符号链接或 Windows 重解析点，请刷新文件树"
        );
    }
    let canonical = path.canonicalize().context("无法确认项目路径")?;
    ensure!(
        canonical == path && canonical.starts_with(root),
        "路径已改变或不在项目内"
    );
    let meta = fs::symlink_metadata(&path)?;
    ensure!(
        if directory {
            meta.is_dir()
        } else {
            meta.is_file()
        },
        "文件类型已改变，请刷新"
    );
    Ok(path)
}
fn open_no_link(path: &Path, directory: bool) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(
            libc::O_NOFOLLOW | libc::O_NONBLOCK | if directory { libc::O_DIRECTORY } else { 0 },
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        opts.custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT
                | if directory {
                    FILE_FLAG_BACKUP_SEMANTICS
                } else {
                    0
                },
        );
    }
    let file = opts.open(path).context("无法打开当前项目路径")?;
    let meta = file.metadata()?;
    ensure!(
        !reparse(&meta)
            && if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            },
        "打开的对象已改变，不是项目内普通文件或目录"
    );
    Ok(file)
}
#[derive(Clone, Debug)]
pub(crate) struct Target {
    project: PathBuf,
    root: PathBuf,
    relative: PathBuf,
    path: PathBuf,
    directory: bool,
    id: Stamp,
}
impl Target {
    /// Capture when the row's menu opens, not for every painted lazy row.
    pub(crate) fn capture(project: &Path, relative: &Path, directory: bool) -> Result<Self> {
        ensure!(project.is_absolute(), "项目路径无效");
        let root = project.canonicalize().context("项目目录不存在")?;
        ensure!(root.is_dir(), "项目目录不存在");
        let path = path_checked(&root, relative, directory)?;
        let file = open_no_link(&path, directory)?;
        let id = stamp(&file, &file.metadata()?)?;
        ensure!(
            path_checked(&root, relative, directory)? == path,
            "文件路径已改变"
        );
        Ok(Self {
            project: project.into(),
            root,
            relative: relative.into(),
            path,
            directory,
            id,
        })
    }
    pub(crate) fn relative(&self) -> &Path {
        &self.relative
    }
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
    pub(crate) fn directory(&self) -> bool {
        self.directory
    }
    fn opened(&self) -> Result<File> {
        ensure!(
            self.project.canonicalize().context("项目已改变")? == self.root,
            "项目目录已改变，请重新选择"
        );
        let current = path_checked(&self.root, &self.relative, self.directory)?;
        ensure!(current == self.path, "路径已改变，请刷新");
        let file = open_no_link(&current, self.directory)?;
        // The opened handle must be the SAME file, not a replacement with a
        // similar path or a link swapped in between the path and open checks.
        ensure!(
            stamp(&file, &file.metadata()?)? == self.id,
            "文件或目录已改变，请刷新后重试"
        );
        ensure!(
            path_checked(&self.root, &self.relative, self.directory)? == current,
            "路径已改变，请刷新"
        );
        Ok(file)
    }
    pub(crate) fn validate(&self, current_project: &Path) -> Result<()> {
        ensure!(
            current_project == self.project,
            "当前项目已改变，请重新选择文件"
        );
        drop(self.opened()?);
        Ok(())
    }
    pub(crate) fn metadata(&self) -> Result<Metadata> {
        let file = self.opened()?;
        Ok(file.metadata()?)
    }
    /// Used by background project-tree attachment preparation and text
    /// eligibility. Read from the revalidated same handle, not from a path
    /// which could have become a different symlink after the menu click.
    pub(crate) fn read_bounded(&self, max: usize) -> Result<Vec<u8>> {
        ensure!(!self.directory, "请选择普通文件");
        let mut file = self.opened()?;
        ensure!(file.metadata()?.len() <= max as u64, "文件超过安全读取限制");
        let mut bytes = Vec::new();
        file.by_ref()
            .take(max as u64 + 1)
            .read_to_end(&mut bytes)
            .context("无法读取文件")?;
        ensure!(bytes.len() <= max, "文件读取时超过限制");
        ensure!(
            stamp(&file, &file.metadata()?)? == self.id,
            "文件读取期间已改变，请重新选择"
        );
        ensure!(
            path_checked(&self.root, &self.relative, false)? == self.path,
            "文件路径已改变"
        );
        Ok(bytes)
    }
    pub(crate) fn relative_text(&self) -> Result<String> {
        let text = self
            .relative
            .to_str()
            .context("路径不是 UTF-8，不能准确复制")?;
        if cfg!(windows) {
            Ok(text.replace('\\', "/"))
        } else {
            Ok(text.into())
        }
    }
    pub(crate) fn system_path(&self) -> PathBuf {
        // Windows canonical paths often have an extended-length prefix.
        // Prefer the ordinary spelling only if it resolves to the SAME file.
        #[cfg(windows)]
        if let Some(s) = self.path.to_str() {
            let normal = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
                Some(format!(r"\\{rest}"))
            } else {
                s.strip_prefix(r"\\?\")
                    .filter(|r| r.as_bytes().get(1) == Some(&b':'))
                    .map(str::to_owned)
            };
            if let Some(normal) = normal {
                let path = PathBuf::from(normal);
                if path.canonicalize().ok().as_ref() == Some(&self.path) {
                    return path;
                }
            }
        }
        self.path.clone()
    }
    pub(crate) fn absolute_text(&self) -> Result<String> {
        self.system_path()
            .to_str()
            .map(str::to_owned)
            .context("路径不是 UTF-8，不能准确复制")
    }
    pub(crate) fn eligible_editor(&self) -> Result<()> {
        ensure!(
            !self.directory && text_name(&self.relative),
            "外部编辑动作只允许识别的普通文本/源文件；其他文件请在文件管理器中定位"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                self.metadata()?.permissions().mode() & 0o111 == 0,
                "不通过外部编辑动作打开带执行权限的文件；请复制路径或定位"
            );
        }
        let b = self.read_bounded(EDIT_LIMIT)?;
        let text = std::str::from_utf8(&b).context("不是可识别的 UTF-8 文本文件")?;
        ensure!(
            !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
            "文件含二进制或控制字符，不通过外部编辑动作打开"
        );
        Ok(())
    }
}
fn text_name(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "readme"
            | "license"
            | "copying"
            | "makefile"
            | "dockerfile"
            | "justfile"
            | ".gitignore"
            | ".editorconfig"
    ) {
        return true;
    }
    let ext = path
        .extension()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // Deliberately exclude the OS executable/shortcut/installer/script-host
    // extensions (exe/dll/msi/lnk/url/bat/cmd/ps1/vbs/js/hta etc.). Native
    // edit verb / default text-editor mode is used, never generic "open".
    matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "markdown"
            | "rst"
            | "log"
            | "csv"
            | "tsv"
            | "json"
            | "jsonc"
            | "yaml"
            | "yml"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "less"
            | "rs"
            | "kt"
            | "kts"
            | "java"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "cs"
            | "go"
            | "ts"
            | "tsx"
            | "jsx"
            | "swift"
            | "dart"
            | "sql"
            | "gradle"
            | "cmake"
            | "properties"
            | "lock"
            | "diff"
            | "patch"
    )
}
/// Explicit user-selected native editor. Only the canonical executable path
/// and its verified digest are persisted; this is not a command template.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct ExternalEditor {
    pub path: PathBuf,
    digest: [u8; 32],
}

const EDITOR_BINARY_LIMIT: u64 = 512 * 1024 * 1024;

pub(crate) fn trusted_editor_available() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

fn editor_below(path: &Path, root: &Path) -> bool {
    if path.starts_with(root) {
        return true;
    }
    // Canonical Windows paths may still differ in spelling. Compare complete
    // components, not string prefixes (which would match sibling directories).
    #[cfg(windows)]
    {
        let mut components = path.components();
        root.components().all(|part| {
            components.next().is_some_and(|current| {
                part.as_os_str().to_string_lossy().to_lowercase()
                    == current.as_os_str().to_string_lossy().to_lowercase()
            })
        })
    }
    #[cfg(not(windows))]
    false
}

fn editor_path_checked(path: &Path, projects: &[PathBuf]) -> Result<PathBuf> {
    ensure!(
        trusted_editor_available(),
        "当前平台尚无经过身份校验的自选编辑器启动方式"
    );
    ensure!(
        path.is_absolute()
            && path
                .components()
                .all(|c| !matches!(c, Component::ParentDir)),
        "必须选择编辑器的完整可执行文件路径"
    );
    let canonical = path.canonicalize().context("编辑器不存在")?;
    #[cfg(windows)]
    {
        use std::path::Prefix;
        ensure!(
            matches!(canonical.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))),
            "请选择本机磁盘中的编辑器"
        );
    }
    // Reject aliases including original ancestors before trusting the
    // canonical path. A user chooses the actual installed executable.
    for current in path.ancestors().chain(canonical.ancestors()) {
        let meta = fs::symlink_metadata(current)?;
        ensure!(!reparse(&meta), "编辑器路径含链接或重解析点");
    }
    ensure!(
        path.canonicalize()? == canonical && canonical.is_file(),
        "编辑器路径已变化或不是普通文件"
    );
    for project in projects {
        if project.as_os_str().is_empty() {
            continue;
        }
        match project.canonicalize() {
            Ok(root) => ensure!(
                !editor_below(&canonical, &root),
                "编辑器必须位于所有已打开项目之外"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                ensure!(!editor_below(path, project), "不能选择项目中的编辑器");
            }
            Err(e) => return Err(e).context("无法确认项目与外部编辑器隔离"),
        }
    }
    let name = canonical
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ensure!(
        !matches!(
            name.as_str(),
            "cmd"
                | "powershell"
                | "pwsh"
                | "bash"
                | "sh"
                | "dash"
                | "zsh"
                | "fish"
                | "wscript"
                | "cscript"
                | "rundll32"
                | "mshta"
                | "regsvr32"
                | "python"
                | "python3"
                | "node"
                | "bun"
                | "perl"
                | "ruby"
                | "php"
                | "osascript"
                | "env"
                | "xargs"
                | "sudo"
                | "busybox"
                | "wsl"
        ),
        "请选择可信任的编辑器应用程序，而非命令解释器或通用执行器"
    );
    Ok(canonical)
}

fn open_editor_binary(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        // Keep this verified handle open through CreateProcess. Refuse
        // concurrent writes, deletion and replacement of the binary.
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ);
    }
    let file = opts.open(path).context("无法安全打开选定的编辑器")?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && !reparse(&meta) && (64..=EDITOR_BINARY_LIMIT).contains(&meta.len()),
        "编辑器不是普通原生可执行文件或超过检查限制"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let bits = meta.permissions().mode();
        ensure!(
            bits & 0o111 != 0 && bits & 0o6022 == 0 && meta.nlink() == 1,
            "编辑器必须可执行、单一硬链接且不可由其他用户写入，不允许提权程序"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
        ensure!(
            unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), info.as_mut_ptr()) }
                != 0
                && unsafe { info.assume_init() }.nNumberOfLinks == 1,
            "无法确认编辑器只有单一硬链接"
        );
    }
    Ok(file)
}

fn native_editor_format(file: &mut File, path: &Path) -> Result<()> {
    let mut head = [0_u8; 64];
    file.read_exact(&mut head)?;
    #[cfg(windows)]
    {
        ensure!(
            path.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
                && &head[..2] == b"MZ",
            "Windows 需要原生 EXE；不支持 BAT、CMD、快捷方式或脚本"
        );
        let pe = u32::from_le_bytes(head[60..64].try_into().unwrap()) as u64;
        ensure!(
            pe >= 64 && pe <= file.metadata()?.len().saturating_sub(24),
            "无效 PE 文件"
        );
        file.seek(SeekFrom::Start(pe))?;
        let mut coff = [0_u8; 24];
        file.read_exact(&mut coff)?;
        let machine = u16::from_le_bytes(coff[4..6].try_into().unwrap());
        let flags = u16::from_le_bytes(coff[22..24].try_into().unwrap());
        ensure!(
            &coff[..4] == b"PE\0\0"
                && matches!(machine, 0x14c | 0x8664 | 0xaa64)
                && flags & 2 != 0
                && flags & 0x2000 == 0,
            "不是 Windows 原生应用程序"
        );
    }
    #[cfg(target_os = "linux")]
    {
        let _ = path;
        let kind = if head[5] == 1 {
            u16::from_le_bytes([head[16], head[17]])
        } else {
            u16::from_be_bytes([head[16], head[17]])
        };
        ensure!(
            &head[..4] == b"\x7fELF"
                && matches!(head[4], 1 | 2)
                && matches!(head[5], 1 | 2)
                && head[6] == 1
                && matches!(kind, 2 | 3),
            "Linux 需要原生 ELF 应用程序；不支持脚本"
        );
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = path;
        anyhow::bail!("当前平台不支持可信外部编辑器");
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(())
}

fn verify_editor_binary(path: &Path, projects: &[PathBuf]) -> Result<(File, Stamp, [u8; 32])> {
    ensure!(
        editor_path_checked(path, projects)? == path,
        "编辑器安装路径已改变，请重新选择"
    );
    let mut file = open_editor_binary(path)?;
    let before = stamp(&file, &file.metadata()?)?;
    native_editor_format(&mut file, path)?;
    let mut hasher = Sha256::new();
    let mut read = 0;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        read += n as u64;
        ensure!(read <= EDITOR_BINARY_LIMIT, "编辑器检查超出大小限制");
        hasher.update(&buffer[..n]);
    }
    ensure!(
        read == before.len
            && stamp(&file, &file.metadata()?)? == before
            && editor_path_checked(path, projects)? == path,
        "编辑器检查期间发生改变，请重新选择"
    );
    // Reopen the current name to detect a replacement during hashing.
    let current = open_editor_binary(path)?;
    ensure!(
        stamp(&current, &current.metadata()?)? == before,
        "编辑器已被替换"
    );
    Ok((file, before, hasher.finalize().into()))
}

impl ExternalEditor {
    pub(crate) fn select(path: &Path, projects: &[PathBuf]) -> Result<Self> {
        let path = editor_path_checked(path, projects)?;
        let (_, _, digest) = verify_editor_binary(&path, projects)?;
        Ok(Self { path, digest })
    }
    pub(crate) fn fingerprint(&self) -> String {
        self.digest.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Prepared on a worker, then launched only after rechecking the current
/// selected row, project, dirty editor state and saved preference on the UI thread.
pub(crate) struct PreparedEditor {
    editor: ExternalEditor,
    file: File,
    id: Stamp,
}

#[cfg(windows)]
fn lock_editor_parents(path: &Path) -> Result<Vec<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    // Do not allow a verified executable name to be redirected by renaming a
    // parent directory between the final identity check and CreateProcess.
    let mut parents = Vec::new();
    for parent in path.ancestors().skip(1) {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(parent)
            .context("无法锁定编辑器上级目录")?;
        let meta = file.metadata()?;
        ensure!(meta.is_dir() && !reparse(&meta), "编辑器上级目录已改变");
        parents.push(file);
    }
    Ok(parents)
}

impl PreparedEditor {
    pub(crate) fn prepare(
        editor: ExternalEditor,
        target: &Target,
        projects: &[PathBuf],
    ) -> Result<Self> {
        target.eligible_editor()?;
        ensure!(
            !editor_below(&editor.path, &target.root),
            "编辑器不能位于当前项目内部"
        );
        let (file, id, digest) = verify_editor_binary(&editor.path, projects)?;
        ensure!(
            digest == editor.digest,
            "外部编辑器版本或内容已改变，请在设置中重新选择并信任"
        );
        Ok(Self { editor, file, id })
    }
    fn command(&self, target: &Target, projects: &[PathBuf]) -> Result<std::process::Command> {
        ensure!(
            editor_path_checked(&self.editor.path, projects)? == self.editor.path
                && !editor_below(&self.editor.path, &target.root),
            "编辑器路径已改变"
        );
        ensure!(
            stamp(&self.file, &self.file.metadata()?)? == self.id,
            "编辑器已改变"
        );
        let current = open_editor_binary(&self.editor.path)?;
        ensure!(
            stamp(&current, &current.metadata()?)? == self.id,
            "编辑器已被替换"
        );
        drop(target.opened()?);
        #[cfg(target_os = "linux")]
        let mut command = {
            use std::os::{fd::AsRawFd, unix::process::CommandExt};
            // Execute the already-opened verified ELF, not a resolved name.
            let mut command =
                std::process::Command::new(format!("/proc/self/fd/{}", self.file.as_raw_fd()));
            command.arg0(&self.editor.path);
            command
        };
        #[cfg(not(target_os = "linux"))]
        let mut command = std::process::Command::new(&self.editor.path);
        // Never pass project-supplied command strings, argument templates,
        // current working directories or inherited model credentials.
        command
            .arg(target.system_path())
            .current_dir(self.editor.path.parent().context("编辑器目录不存在")?)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .env_clear();
        for key in [
            "HOME",
            "USER",
            "LOGNAME",
            "LANG",
            "LC_ALL",
            "LC_CTYPE",
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XAUTHORITY",
            "XDG_RUNTIME_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "DBUS_SESSION_BUS_ADDRESS",
            "SystemRoot",
            "WINDIR",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "HOMEDRIVE",
            "HOMEPATH",
            "TEMP",
            "TMP",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        Ok(command)
    }
    pub(crate) fn launch(self, target: &Target, projects: &[PathBuf]) -> Result<()> {
        #[cfg(windows)]
        let _parents = lock_editor_parents(&self.editor.path)?;
        let mut child = self
            .command(target, projects)?
            .spawn()
            .context("无法启动选定的外部编辑器")?;
        // Do not wait for the editor on GPUI; reap the launched child.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

pub(crate) fn editor_available() -> bool {
    cfg!(any(windows, target_os = "macos"))
}
pub(crate) fn launch_editor(target: &Target) -> Result<()> {
    ensure!(
        editor_available(),
        "此平台没有已验证的默认文本编辑动作；请复制路径或在文件管理器中定位"
    );
    target.eligible_editor()?;
    // The user's click is the authorization. Revalidate immediately prior
    // to the platform handoff. Windows association is an OS/user-configured
    // editor, not a Studio-guessed program or a shell command line.
    drop(target.opened()?);
    let path = target.system_path();
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let verb = "edit".encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let file = path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        ensure!(
            (rc as isize) > 32,
            "Windows 未找到适用的“编辑”关联，未改用打开/执行；请复制路径到 IDE"
        );
    }
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("/usr/bin/open")
            .arg("-t")
            .arg(&path)
            .status()
            .context("无法请求系统默认文本编辑器")?;
        ensure!(status.success(), "系统未能启动文本编辑器");
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = path;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_and_checked_text_and_binary() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        fs::write(root.join("你好 space.rs"), "fn main() {}").unwrap();
        let f = Target::capture(&root, Path::new("你好 space.rs"), false).unwrap();
        assert_eq!(f.relative_text().unwrap(), "你好 space.rs");
        assert!(Path::new(&f.absolute_text().unwrap()).is_absolute());
        assert_eq!(f.read_bounded(100).unwrap(), b"fn main() {}");
        assert!(f.eligible_editor().is_ok());
        fs::write(root.join("fake.exe"), b"looks like text").unwrap();
        assert!(
            Target::capture(&root, Path::new("fake.exe"), false)
                .unwrap()
                .eligible_editor()
                .is_err()
        );
        fs::write(root.join("binary.txt"), b"A\x00B").unwrap();
        assert!(
            Target::capture(&root, Path::new("binary.txt"), false)
                .unwrap()
                .eligible_editor()
                .is_err()
        );
        fs::create_dir(root.join("folder")).unwrap();
        let folder = Target::capture(&root, Path::new("folder"), true).unwrap();
        assert!(folder.eligible_editor().is_err());
        assert!(folder.read_bounded(10).is_err());
    }
    #[test]
    fn stale_file_and_project_escape_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        fs::write(root.join("file.txt"), "old").unwrap();
        let t = Target::capture(&root, Path::new("file.txt"), false).unwrap();
        fs::rename(root.join("file.txt"), root.join("old.txt")).unwrap();
        fs::write(root.join("file.txt"), "new").unwrap();
        assert!(t.validate(&root).is_err());
        assert!(t.read_bounded(100).is_err());
        assert!(Target::capture(&root, Path::new("../file"), false).is_err());
        assert!(Target::capture(&root, &root.join("file.txt"), false).is_err());
        let t = Target::capture(&root, Path::new("file.txt"), false).unwrap();
        assert!(t.validate(&root.join("outside")).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn explicit_native_editor_accepts_exact_file_arg_but_rejects_changed_trust() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let install = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        let projects = vec![root.clone()];
        let executable = install
            .path()
            .canonicalize()
            .unwrap()
            .join("synthetic editor");
        fs::copy("/usr/bin/true", &executable).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        let configured = ExternalEditor::select(&executable, &projects).unwrap();
        let roundtrip: ExternalEditor =
            serde_json::from_str(&serde_json::to_string(&configured).unwrap()).unwrap();
        assert_eq!(roundtrip, configured);
        assert_eq!(configured.fingerprint().len(), 64);
        let relative = Path::new("你好 - space ; file.rs");
        fs::write(root.join(relative), "fn main() {}").unwrap();
        let target = Target::capture(&root, relative, false).unwrap();
        let prepared = PreparedEditor::prepare(configured.clone(), &target, &projects).unwrap();
        let mut command = prepared.command(&target, &projects).unwrap();
        let target_path = target.system_path();
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![target_path.as_os_str()]
        );
        assert_eq!(
            command.get_current_dir(),
            Some(configured.path.parent().unwrap())
        );
        assert!(command.status().unwrap().success()); // Harmless isolated native ELF.
        let replacement = install.path().join("replacement");
        fs::copy("/usr/bin/false", &replacement).unwrap();
        fs::set_permissions(&replacement, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&replacement, &executable).unwrap();
        assert!(prepared.command(&target, &projects).is_err());
        assert!(PreparedEditor::prepare(configured, &target, &projects).is_err());
        let in_project = root.join("editor");
        fs::copy("/usr/bin/true", &in_project).unwrap();
        assert!(ExternalEditor::select(&in_project, &projects).is_err());
        let script = install.path().join("editor-script");
        fs::write(&script, "#!/bin/sh\nexit 0\n".repeat(10)).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ExternalEditor::select(&script, &projects).is_err());
        let link = install.path().join("editor-link");
        symlink(&executable, &link).unwrap();
        assert!(ExternalEditor::select(&link, &projects).is_err());
        let outside = tempfile::tempdir().unwrap();
        let ancestor = outside.path().join("linked-install");
        symlink(install.path(), &ancestor).unwrap();
        assert!(ExternalEditor::select(&ancestor.join("synthetic editor"), &projects).is_err());
        let hardlink = install.path().join("editor-hardlink");
        fs::hard_link(&executable, &hardlink).unwrap();
        assert!(ExternalEditor::select(&executable, &projects).is_err());
        fs::remove_file(hardlink).unwrap();

        let configured = ExternalEditor::select(&executable, &projects).unwrap();
        let prepared = PreparedEditor::prepare(configured, &target, &projects).unwrap();
        fs::write(root.join(relative), "changed").unwrap();
        assert!(prepared.command(&target, &projects).is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires separately built native fixture on disposable Windows hosted CI"]
    fn hosted_windows_explicit_editor_launch_and_changed_trust() {
        use std::time::{Duration, Instant};

        assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        assert_eq!(
            std::env::var("OMP_STUDIO_EDITOR_SYNTHETIC_SECRET").as_deref(),
            Ok("synthetic-fixture-only")
        );
        let source = PathBuf::from(std::env::var_os("OMP_STUDIO_EDITOR_FIXTURE").unwrap());
        let replacement_source =
            PathBuf::from(std::env::var_os("OMP_STUDIO_EDITOR_REPLACEMENT").unwrap());
        let scratch = tempfile::tempdir_in(std::env::var_os("RUNNER_TEMP").unwrap()).unwrap();
        let base = scratch.path().canonicalize().unwrap();
        let install = base.join("trusted install");
        let root = base.join("project");
        fs::create_dir(&install).unwrap();
        fs::create_dir(&root).unwrap();
        let projects = vec![root.clone()];
        let executable = install.join("synthetic editor.exe");
        fs::copy(&source, &executable).unwrap();
        let configured = ExternalEditor::select(&executable, &projects).unwrap();
        assert_eq!(
            configured.fingerprint(),
            format!("{:x}", Sha256::digest(fs::read(&source).unwrap()))
        );
        let relative = Path::new("你好 - space ; file.rs");
        fs::write(root.join(relative), "fn main() {}\n").unwrap();
        let target = Target::capture(&root, relative, false).unwrap();

        // The prepared trusted handle denies replacement until dropped.
        let prepared = PreparedEditor::prepare(configured.clone(), &target, &projects).unwrap();
        assert!(
            fs::rename(&executable, install.join("premature replacement.exe")).is_err(),
            "verified Windows handle must prevent executable rename"
        );
        prepared.launch(&target, &projects).unwrap();
        let marker = install.join("fixture.proof");
        let deadline = Instant::now() + Duration::from_secs(15);
        while !marker.is_file() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            fs::read(&marker).expect("native child must publish verified proof"),
            b"exact native argument, content, working directory and clean environment\n"
        );

        // Child may briefly retain an image mapping after writing its marker.
        // Retry only this fixture's rename, bounded; never terminate another process.
        let old = install.join("previous editor.exe");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match fs::rename(&executable, &old) {
                Ok(()) => break,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => panic!("cannot replace fixture after child exit: {error}"),
            }
        }
        fs::copy(&replacement_source, &executable).unwrap();
        let replaced = ExternalEditor::select(&executable, &projects).unwrap();
        assert_ne!(configured.fingerprint(), replaced.fingerprint());
        assert!(PreparedEditor::prepare(configured, &target, &projects).is_err());
        // Project-local binary remains ineligible even if its PE format is valid.
        let inside = root.join("fixture.exe");
        fs::copy(&source, &inside).unwrap();
        assert!(ExternalEditor::select(&inside, &projects).is_err());
        assert_eq!(fs::read(root.join(relative)).unwrap(), b"fn main() {}\n");
        fs::remove_file(marker).unwrap();
        println!(
            "NATIVE WINDOWS EDITOR VERIFIED: exact argument, safe environment, trusted handle, replacement rejected"
        );
    }

    #[cfg(windows)]
    #[test]
    fn explicit_editor_format_rejects_script_and_non_application_pe() {
        let install = tempfile::tempdir().unwrap();
        let base = install.path().canonicalize().unwrap();
        let path = base.join("fixture.exe");
        // Minimal synthetic PE signature and COFF fields. Never executed.
        let mut bytes = vec![0u8; 88];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
        bytes[64..68].copy_from_slice(b"PE\0\0");
        bytes[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        bytes[86..88].copy_from_slice(&2u16.to_le_bytes());
        fs::write(&path, &bytes).unwrap();
        let chosen = ExternalEditor::select(&path, &[]).unwrap();
        assert_eq!(chosen.fingerprint().len(), 64);
        bytes[86..88].copy_from_slice(&0x2002u16.to_le_bytes());
        fs::write(&path, &bytes).unwrap();
        assert!(ExternalEditor::select(&path, &[]).is_err());
        let script = base.join("fixture.cmd");
        fs::write(&script, &bytes).unwrap();
        assert!(ExternalEditor::select(&script, &[]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_leaf_ancestor_and_executable_text_are_refused() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), "not part of project").unwrap();
        symlink(outside.path(), root.join("link")).unwrap();
        assert!(Target::capture(&root, Path::new("link/secret.txt"), false).is_err());
        fs::write(root.join("file.txt"), "safe").unwrap();
        let t = Target::capture(&root, Path::new("file.txt"), false).unwrap();
        fs::remove_file(root.join("file.txt")).unwrap();
        symlink(outside.path().join("secret.txt"), root.join("file.txt")).unwrap();
        assert!(t.read_bounded(100).is_err());
        fs::write(root.join("source.rs"), "fn main(){}").unwrap();
        fs::set_permissions(root.join("source.rs"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            Target::capture(&root, Path::new("source.rs"), false)
                .unwrap()
                .eligible_editor()
                .is_err()
        );
    }
}
