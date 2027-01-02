//! Conservative ordinary-folder snapshots. If Git is available it must
//! positively report that discovery found no repository. A genuinely absent
//! executable permits only the same strict filesystem proof; other Git
//! failures never fall back to a plain-folder scan.
use super::*;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::{
    fs::OpenOptions,
    sync::mpsc::{Receiver, sync_channel},
    thread,
    time::Instant,
};

const CAPTURE_TIME: Duration = Duration::from_secs(12);
const PROBE_TIME: Duration = Duration::from_secs(4);
const MAX_RULE: u64 = 256 * 1024;
const MAX_RULE_LINES: usize = 4096;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Git,
    Plain,
}

pub(super) fn git_command(root: &Path) -> std::process::Command {
    let mut cmd = crate::rpc::command("git");
    // Studio operates on the selected filesystem project, not a worktree
    // redirected by the environment of the shell which launched Studio.
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(root)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_DISCOVERY_ACROSS_FILESYSTEM", "1");
    cmd
}

fn capture_pipe(mut pipe: impl Read + Send + 'static) -> Receiver<std::io::Result<Vec<u8>>> {
    let (tx, rx) = sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = pipe
            .by_ref()
            .take(4097)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = tx.send(result);
    });
    rx
}
pub(super) fn kind(root: &Path) -> Result<Kind> {
    same_root(root)?;
    let mut child = match git_command(root)
        .args(["rev-parse", "--is-inside-work-tree", "--show-prefix"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // A system without Git can still safely use ordinary-folder
            // snapshots. Prove filesystem ancestry and root identity; never
            // classify an existing/corrupt/bare worktree as plain.
            check_ancestors(root)?;
            ensure!(
                root.parent().is_some(),
                "不能把文件系统根目录作为普通项目快照"
            );
            return Ok(Kind::Plain);
        }
        Err(error) => return Err(error).context("无法运行 Git 确认项目类型；未创建快照"),
    };
    let out = capture_pipe(child.stdout.take().context("Git stdout 不可用")?);
    let err = capture_pipe(child.stderr.take().context("Git stderr 不可用")?);
    let deadline = Instant::now() + PROBE_TIME;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Git 项目类型检查超时，未创建快照");
        }
        thread::sleep(Duration::from_millis(10));
    };
    let out = out
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .context("Git 输出不完整")??;
    let err = err
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .context("Git 错误输出不完整")??;
    ensure!(
        out.len() <= 4096 && err.len() <= 4096,
        "Git 项目类型输出超限"
    );
    if status.success() {
        let text = std::str::from_utf8(&out)?;
        let (inside, prefix) = text.split_once('\n').context("Git 项目类型输出不完整")?;
        ensure!(
            inside.trim_end_matches('\r') == "true"
                && prefix.bytes().all(|b| b.is_ascii_whitespace()),
            "请打开正常 Git 工作树的仓库根目录以记录快照"
        );
        return Ok(Kind::Git);
    }
    ensure!(
        status.code() == Some(128)
            && out.is_empty()
            && std::str::from_utf8(&err)?.trim_end_matches(['\r', '\n'])
                == "fatal: not a git repository (or any of the parent directories): .git",
        "Git 无法确认普通文件夹（可能是仓库损坏、权限或配置错误）；未创建快照"
    );
    check_ancestors(root)?;
    ensure!(
        root.parent().is_some(),
        "不能把文件系统根目录作为普通项目快照"
    );
    Ok(Kind::Plain)
}

fn exists_lstat(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn no_git_at(dir: &Path) -> Result<()> {
    // A corrupt .git file/dir (including a dangling symlink), or a possibly
    // damaged bare repo, is not an ordinary folder and must never be scanned.
    ensure!(
        !exists_lstat(&dir.join(".git"))?,
        "发现 Git 元数据，未按普通目录读取：{}",
        dir.display()
    );
    // Also reject plausible damaged bare repositories with no HEAD: Git
    // cannot perform discovery when its executable is absent, and objects
    // plus refs/packed-refs/config are an ambiguous metadata signature.
    if exists_lstat(&dir.join("objects"))?
        && (exists_lstat(&dir.join("refs"))?
            || exists_lstat(&dir.join("packed-refs"))?
            || exists_lstat(&dir.join("config"))?)
    {
        bail!("发现可能的裸 Git 仓库，未按普通目录读取：{}", dir.display());
    }
    if exists_lstat(&dir.join("HEAD"))? {
        for name in ["objects", "refs", "packed-refs", "config"] {
            ensure!(
                !exists_lstat(&dir.join(name))?,
                "发现可能的裸 Git 仓库，未按普通目录读取：{}",
                dir.display()
            );
        }
    }
    Ok(())
}
fn check_ancestors(root: &Path) -> Result<()> {
    same_root(root)?;
    let deadline = Instant::now() + PROBE_TIME;
    for parent in root.ancestors() {
        ensure!(Instant::now() < deadline, "项目祖先检查超时");
        no_git_at(parent)?;
    }
    Ok(())
}

fn folded(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}
fn under_excluded(path: &Path, prefixes: &BTreeSet<String>) -> bool {
    path.ancestors().any(|a| prefixes.contains(&folded(a)))
}
fn excluded(path: &Path, directory: bool) -> bool {
    if sensitive(path) {
        return true;
    }
    // Outside a Git index, hidden/local/environment/dependency/build data
    // cannot be inferred to belong to the project. Rule files are read only
    // as scoped rules below, never retained in a snapshot or restored.
    path.components().any(|c| {
        let Component::Normal(part) = c else {
            return true;
        };
        let name = part.to_string_lossy().to_ascii_lowercase();
        name.starts_with('.')
            || matches!(
                name.as_str(),
                "node_modules" | "target" | "build" | "dist" | "venv" | "__pycache__"
            )
            || (directory && matches!(name.as_str(), "credentials" | "tokens" | "secrets" | "keys"))
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Identity {
    volume: u64,
    file: u64,
    links: u64,
}

#[cfg(unix)]
fn identity(file: &File) -> Result<Identity> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(Identity {
        volume: meta.dev(),
        file: meta.ino(),
        links: meta.nlink(),
    })
}
#[cfg(windows)]
fn identity(file: &File) -> Result<Identity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
    // SAFETY: file owns a valid handle for the duration of this call, and info
    // is a correctly sized writable output struct. Only read on success.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, info.as_mut_ptr()) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let info = unsafe { info.assume_init() };
    Ok(Identity {
        volume: info.dwVolumeSerialNumber as u64,
        file: ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        links: info.nNumberOfLinks as u64,
    })
}
#[cfg(not(any(unix, windows)))]
fn identity(_file: &File) -> Result<Identity> {
    bail!("此系统无法验证文件身份")
}

fn open_nofollow(path: &Path, directory: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(
            libc::O_NOFOLLOW | libc::O_NONBLOCK | if directory { libc::O_DIRECTORY } else { 0 },
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        options.custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT
                | if directory {
                    FILE_FLAG_BACKUP_SEMANTICS
                } else {
                    0
                },
        );
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    ensure!(
        !is_link(&metadata)
            && if directory {
                metadata.is_dir()
            } else {
                metadata.is_file()
            },
        "不是安全的普通文件或目录"
    );
    Ok(file)
}
fn same_file_meta(a: &Metadata, b: &Metadata) -> bool {
    if is_link(a)
        || is_link(b)
        || !a.is_file()
        || !b.is_file()
        || a.len() != b.len()
        || a.modified().is_err()
        || a.modified().ok() != b.modified().ok()
        || Mode::from_meta(a) != Mode::from_meta(b)
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev()
            && a.ino() == b.ino()
            && a.nlink() == 1
            && b.nlink() == 1
            && a.ctime() == b.ctime()
            && a.ctime_nsec() == b.ctime_nsec()
    }
    #[cfg(not(unix))]
    {
        true
    }
}
fn stable_directory(before: &Metadata, after: &Metadata) -> bool {
    if is_link(before)
        || is_link(after)
        || !before.is_dir()
        || !after.is_dir()
        || before.modified().is_err()
        || before.modified().ok() != after.modified().ok()
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        before.dev() == after.dev()
            && before.ino() == after.ino()
            && before.ctime() == after.ctime()
            && before.ctime_nsec() == after.ctime_nsec()
    }
    #[cfg(not(unix))]
    {
        before.created().ok() == after.created().ok()
    }
}

fn verify_handle(root: &Path, path: &Path, original: &File, directory: bool) -> Result<()> {
    let full = if path.as_os_str().is_empty() {
        same_root(root)?;
        root.to_owned()
    } else {
        checked_target(root, path)?
    };
    let probe = open_nofollow(&full, directory)?;
    ensure!(
        identity(&probe)? == identity(original)?,
        "路径在读取期间改变"
    );
    Ok(())
}

// The handle is opened without following the final reparse/symlink, checked
// against the original path and no external-volume or hard-linked files are
// read. The caller's byte reservation is never exceeded.
fn read_plain(root: &Path, path: &Path, volume: u64, allowed: u64) -> Result<State> {
    read_plain_mode(root, path, volume, allowed, false)
}
pub(super) fn capture_volume(root: &Path) -> Result<u64> {
    same_root(root)?;
    Ok(identity(&open_nofollow(root, true)?)?.volume)
}
pub(super) fn read_current(root: &Path, path: &Path) -> Result<State> {
    ensure!(!sensitive(path), "{SENSITIVE_REASON}");
    read_plain(root, path, capture_volume(root)?, MAX_TEXT)
}
pub(super) fn capture_observation(
    root: &Path,
    path: &Path,
    volume: u64,
    allowed: u64,
) -> Result<State> {
    ensure!(!sensitive(path), "{SENSITIVE_REASON}");
    read_plain_mode(root, path, volume, allowed, true)
}
fn read_plain_mode(
    root: &Path,
    path: &Path,
    volume: u64,
    allowed: u64,
    observation: bool,
) -> Result<State> {
    let full = checked_target(root, path)?;
    let original = match fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(State::Missing),
        Err(e) => return Err(e.into()),
    };
    ensure!(!is_link(&original) && original.is_file(), "不是普通文件");
    ensure!(
        (observation && original.len() > MAX_TEXT)
            || (original.len() <= allowed && original.len() <= MAX_TEXT),
        "文件超过快照读取范围"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            original.permissions().mode() & 0o7000 == 0,
            "文件具有特殊权限"
        );
    }
    let file = open_nofollow(&full, false)?;
    let info = identity(&file)?;
    ensure!(
        info.volume == volume && info.links == 1,
        "跨卷或硬链接文件不读取"
    );
    ensure!(
        same_file_meta(&original, &file.metadata()?),
        "文件在打开时改变"
    );
    verify_handle(root, path, &file, false)?;
    if observation && original.len() > MAX_TEXT {
        // Never read oversized content; the same handle/path checks as text
        // are required before recording metadata, including hardlink checks.
        ensure!(
            same_file_meta(&original, &file.metadata()?)
                && same_file_meta(&original, &fs::symlink_metadata(&full)?),
            "文件在检查期间改变"
        );
        verify_handle(root, path, &file, false)?;
        return Ok(State::observed_only(
            "文件超过 2 MB（只记录元数据）",
            &original,
            (info.volume, info.file),
            None,
        ));
    }
    let mut bytes = Vec::new();
    (&file).take(allowed + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == original.len() && bytes.len() as u64 <= allowed,
        "读取时文件改变"
    );
    verify_handle(root, path, &file, false)?;
    ensure!(
        same_file_meta(&original, &file.metadata()?)
            && same_file_meta(&original, &fs::symlink_metadata(&full)?),
        "读取时文件改变"
    );
    if observation && (std::str::from_utf8(&bytes).is_err() || bytes.contains(&0)) {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(&bytes).into();
        return Ok(State::observed_only(
            "二进制或非 UTF-8 文件（只记录摘要）",
            &original,
            (info.volume, info.file),
            Some(digest),
        ));
    }
    let contents = String::from_utf8(bytes).context("不是 UTF-8 文本")?;
    ensure!(!contents.contains('\0'), "二进制文件");
    Ok(State::Text {
        contents,
        mode: Mode::from_meta(&original),
    })
}

struct Budget {
    deadline: Instant,
    bytes: usize,
    paths: usize,
    path_bytes: usize,
}
impl Budget {
    fn new() -> Self {
        Self {
            deadline: Instant::now() + CAPTURE_TIME,
            bytes: 0,
            paths: 0,
            path_bytes: 0,
        }
    }
    fn check(&self) -> Result<()> {
        ensure!(
            Instant::now() < self.deadline,
            "普通项目快照读取超时，未创建快照"
        );
        Ok(())
    }
    fn path(&mut self, path: &Path) -> Result<()> {
        self.check()?;
        self.paths += 1;
        self.path_bytes = self.path_bytes.saturating_add(path.as_os_str().len());
        ensure!(
            self.paths <= MAX_ENTRIES && self.path_bytes <= MAX_PATH_OUTPUT as usize,
            "普通项目快照超出 5000 项或路径清单限制"
        );
        Ok(())
    }
    fn reserve(&mut self, size: u64) -> Result<()> {
        self.check()?;
        // Reserve one extra byte for detecting growth during a bounded read.
        self.bytes = self.bytes.saturating_add(size as usize + 1);
        ensure!(
            self.bytes <= MAX_MANIFEST,
            "普通项目快照超出 32 MB 读取限制"
        );
        Ok(())
    }
}

struct Rule {
    matcher: Gitignore,
    path: PathBuf,
    stamp: Metadata,
    id: Identity,
}
#[derive(Default)]
struct Rules {
    directory: PathBuf,
    git: Option<Rule>,
    local: Option<Rule>,
}
impl Rules {
    fn verify(&self, root: &Path) -> Result<()> {
        for (rule, name) in [(&self.git, ".gitignore"), (&self.local, ".ignore")] {
            let path = self.directory.join(name);
            if let Some(rule) = rule {
                let full = checked_target(root, &rule.path)?;
                let metadata = fs::symlink_metadata(full)?;
                ensure!(
                    same_file_meta(&rule.stamp, &metadata)
                        && identity(&open_nofollow(&root.join(&rule.path), false)?)? == rule.id,
                    "忽略规则在扫描过程中改变"
                );
            } else {
                ensure!(!exists_lstat(&root.join(path))?, "忽略规则在扫描过程中新增");
            }
        }
        Ok(())
    }
}
fn rule_file(
    root: &Path,
    dir: &Path,
    name: &str,
    volume: u64,
    budget: &mut Budget,
) -> Result<Option<Rule>> {
    let path = dir.join(name);
    let full = root.join(&path);
    let metadata = match fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        !is_link(&metadata) && metadata.is_file() && metadata.len() <= MAX_RULE,
        "忽略规则不是安全的普通文件或超过限制：{}",
        path.display()
    );
    let original_id = identity(&open_nofollow(&checked_target(root, &path)?, false)?)?;
    ensure!(
        original_id.volume == volume && original_id.links == 1,
        "忽略规则是跨卷或硬链接"
    );
    budget.reserve(metadata.len())?;
    let state = read_plain(root, &path, volume, metadata.len()).context("无法安全读取忽略规则")?;
    let text = state.text().context("忽略规则在读取中改变")?;
    let mut builder = GitignoreBuilder::new(root.join(dir));
    builder.case_insensitive(cfg!(windows))?;
    for (index, line) in text.lines().enumerate() {
        budget.check()?;
        ensure!(index < MAX_RULE_LINES, "忽略规则行数超限");
        let line = if index == 0 {
            line.trim_start_matches('\u{feff}')
        } else {
            line
        };
        builder
            .add_line(Some(full.clone()), line)
            .context("忽略规则无法安全解析")?;
    }
    let matcher = builder.build().context("忽略规则无法安全解析")?;
    budget.check()?;
    let stamp = fs::symlink_metadata(checked_target(root, &path)?)?;
    ensure!(
        same_file_meta(&metadata, &stamp)
            && identity(&open_nofollow(&checked_target(root, &path)?, false)?)? == original_id,
        "忽略规则在扫描过程中改变"
    );
    Ok(Some(Rule {
        matcher,
        path,
        stamp,
        id: original_id,
    }))
}
fn rules(root: &Path, dir: &Path, volume: u64, budget: &mut Budget) -> Result<Rules> {
    Ok(Rules {
        directory: dir.to_owned(),
        git: rule_file(root, dir, ".gitignore", volume, budget)?,
        local: rule_file(root, dir, ".ignore", volume, budget)?,
    })
}
fn matches_rule(stack: &[Rules], full: &Path, directory: bool) -> bool {
    // Deeper rule files override ancestor rules of the same type. The two
    // families are evaluated independently: an exclusion from either wins.
    let ignored = |local| {
        stack
            .iter()
            .rev()
            .filter_map(|r| {
                if local {
                    r.local.as_ref()
                } else {
                    r.git.as_ref()
                }
            })
            .map(|r| r.matcher.matched(full, directory))
            .find(|m| !m.is_none())
            .is_some_and(|m| m.is_ignore())
    };
    ignored(false) || ignored(true)
}

struct Scan<'a> {
    root: &'a Path,
    volume: u64,
    budget: Budget,
    manifest: Manifest,
    previous_excluded: BTreeSet<String>,
    rule_stack: Vec<Rules>,
}
impl Scan<'_> {
    fn omit(&mut self, path: PathBuf) {
        self.manifest.ignored.push(path);
    }
    fn dir(&mut self, relative: &Path, depth: usize) -> Result<()> {
        self.budget.check()?;
        ensure!(depth <= MAX_DEPTH, "普通项目目录层级超限");
        let full = if relative.as_os_str().is_empty() {
            self.root.to_owned()
        } else {
            checked_target(self.root, relative)?
        };
        let handle = open_nofollow(&full, true)?;
        let dir_stamp = handle.metadata()?;
        if identity(&handle)?.volume != self.volume {
            self.omit(relative.to_owned());
            return Ok(());
        }
        verify_handle(self.root, relative, &handle, true)?;
        no_git_at(&full)?;
        if !relative.as_os_str().is_empty() {
            self.manifest.directories.push(relative.to_owned());
        }
        self.rule_stack
            .push(rules(self.root, relative, self.volume, &mut self.budget)?);
        for item in fs::read_dir(&full)? {
            self.budget.check()?;
            let item = item?;
            let path = relative.join(item.file_name());
            // Never reinterpret a corrupt/nested Git marker as source data.
            ensure!(
                !item
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(".git"),
                "发现嵌套 Git 元数据，未创建普通目录快照"
            );
            ensure!(valid(&path), "存在不安全或非 UTF-8 的项目路径，未创建快照");
            self.budget.path(&path)?;
            let meta = fs::symlink_metadata(item.path())?;
            let directory = meta.is_dir() && !is_link(&meta);
            if is_link(&meta)
                || (!directory && !meta.is_file())
                || excluded(&path, directory)
                || under_excluded(&path, &self.previous_excluded)
                || matches_rule(&self.rule_stack, &item.path(), directory)
            {
                self.omit(path);
                continue;
            }
            if directory {
                self.dir(&path, depth + 1)?;
            } else {
                if meta.len() <= MAX_TEXT {
                    self.budget.reserve(meta.len())?;
                }
                let state = match capture_observation(
                    self.root,
                    &path,
                    self.volume,
                    if meta.len() <= MAX_TEXT {
                        meta.len()
                    } else {
                        0
                    },
                ) {
                    Ok(State::Missing) => State::unknown("文件在扫描过程中消失"),
                    Ok(state) => state,
                    Err(error) => State::unknown(format!("{error:#}")),
                };
                self.manifest.entries.insert(path, state);
            }
        }
        self.rule_stack
            .pop()
            .context("缺少目录忽略规则")?
            .verify(self.root)?;
        verify_handle(self.root, relative, &handle, true)?;
        ensure!(
            stable_directory(&dir_stamp, &handle.metadata()?)
                && stable_directory(&dir_stamp, &fs::symlink_metadata(&full)?),
            "目录内容在扫描期间改变，未创建快照"
        );
        no_git_at(&full)?;
        self.budget.check()?;
        Ok(())
    }
}

pub(super) fn manifest(root: &Path, earlier: &[&Manifest]) -> Result<Manifest> {
    check_ancestors(root)?;
    let root_handle = open_nofollow(root, true)?;
    let identity = identity(&root_handle)?;
    let root_identity = (identity.volume, identity.file);
    ensure!(
        earlier
            .iter()
            .all(|m| m.root_identity == Some(root_identity)),
        "普通项目根目录身份已改变，未读取新目录"
    );
    let volume = identity.volume;
    let mut scan = Scan {
        root,
        volume,
        budget: Budget::new(),
        manifest: Manifest {
            new_paths_known: true,
            root_identity: Some(root_identity),
            ..Manifest::default()
        },
        previous_excluded: earlier
            .iter()
            .flat_map(|m| m.ignored.iter())
            .map(|p| folded(p))
            .collect(),
        rule_stack: Vec::new(),
    };
    scan.dir(Path::new(""), 0)?;
    verify_handle(root, Path::new(""), &root_handle, true)?;
    check_ancestors(root)?;
    scan.budget.check()?;
    // Case aliases cannot be treated as independently missing/restorable.
    let mut folded_paths = BTreeSet::new();
    for path in scan
        .manifest
        .entries
        .keys()
        .chain(scan.manifest.ignored.iter())
        .chain(scan.manifest.directories.iter())
    {
        ensure!(
            folded_paths.insert(folded(path)),
            "普通项目含大小写别名冲突，未创建快照"
        );
    }
    Ok(scan.manifest)
}

/// Re-evaluate the current on-disk ignore rules and root/ancestor boundaries
/// immediately before each recovery read. Missing parents are permitted only
/// when the hypothetical path is still inside the allowed scope.
pub(super) fn read_recovery(root: &Path, path: &Path) -> Result<State> {
    check_ancestors(root)?;
    ensure!(
        valid(path) && !sensitive(path) && path.components().count() <= MAX_DEPTH,
        "不安全的恢复路径"
    );
    let volume = identity(&open_nofollow(root, true)?)?.volume;
    let mut budget = Budget::new();
    let mut stack = vec![rules(root, Path::new(""), volume, &mut budget)?];
    let mut relative = PathBuf::new();
    let mut components = path.components().peekable();
    while let Some(component) = components.next() {
        relative.push(component.as_os_str());
        let directory = components.peek().is_some();
        let full = checked_target(root, &relative)?;
        ensure!(
            !excluded(&relative, directory) && !matches_rule(&stack, &full, directory),
            "恢复路径现在被忽略或位于私密范围"
        );
        if directory {
            match fs::symlink_metadata(&full) {
                Ok(meta) => {
                    ensure!(meta.is_dir() && !is_link(&meta), "恢复父目录不安全");
                    ensure!(
                        identity(&open_nofollow(&full, true)?)?.volume == volume,
                        "恢复父目录跨卷"
                    );
                    no_git_at(&full)?;
                    stack.push(rules(root, &relative, volume, &mut budget)?);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    budget.check()?;
    let state = read_plain(root, path, volume, MAX_TEXT)?;
    for rule in &stack {
        rule.verify(root)?;
    }
    check_ancestors(root)?;
    budget.check()?;
    Ok(state)
}
