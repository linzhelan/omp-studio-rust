//! Project-scoped file action identity and checked reads. No GUI or external
//! launch during validation; launch is explicitly requested by the user.
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::Read,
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
