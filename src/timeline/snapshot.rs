// Snapshot and recovery engine inspired by OMP Studio's turn diff / time travel
// workflow (MIT, see ../../LICENSE). Implemented independently for a bounded,
// local Git worktree; no Git index or branch changes are made.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, Metadata},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{Mutex, MutexGuard},
    time::{Duration, SystemTime},
};
use uuid::Uuid;

const MAX_TEXT: u64 = 2_000_000;
const MAX_MANIFEST: usize = 32_000_000;
const MAX_ENTRIES: usize = 5000;
const MAX_PATH_OUTPUT: u64 = 8_000_000;
const MAX_ON_DISK: u64 = 128_000_000;
const SNAPSHOT_BUDGET: u64 = 256_000_000;
const BACKUP_BUDGET: u64 = 128_000_000;
const MAX_STORE_COUNT: usize = 40;
const PENDING_LIFETIME: Duration = Duration::from_secs(24 * 3600);
const PATCH_LINES: usize = 1200;
const PATCH_BYTES: usize = 200_000;
const MARKER_BYTES: u64 = 16_000;
// Multiple projects may capture/finalize independently. Serialize only disk
// publication/retention so one worker cannot prune another worker's pending
// record or exceed the shared retention budget.
static STORE_LOCK: Mutex<()> = Mutex::new(());
fn store_lock() -> Result<MutexGuard<'static, ()>> {
    STORE_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("快照存储写入锁已失效"))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    readonly: bool,
    #[serde(default)]
    unix: Option<u32>,
}
impl Mode {
    fn from_meta(meta: &Metadata) -> Self {
        #[cfg(unix)]
        let unix = {
            use std::os::unix::fs::PermissionsExt;
            // Never restore privilege bits from a snapshot.
            Some(meta.permissions().mode() & 0o777)
        };
        #[cfg(not(unix))]
        let unix = None;
        Self {
            readonly: meta.permissions().readonly(),
            unix,
        }
    }
    fn apply(&self, file: &File) -> Result<()> {
        let mut permissions = file.metadata()?.permissions();
        #[cfg(unix)]
        if let Some(mode) = self.unix {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(mode & 0o777);
        } else {
            permissions.set_readonly(self.readonly);
        }
        #[cfg(not(unix))]
        permissions.set_readonly(self.readonly);
        file.set_permissions(permissions)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum State {
    Text { contents: String, mode: Mode },
    Missing,
    Unknown { reason: String },
}
impl State {
    fn unknown(reason: impl Into<String>) -> Self {
        Self::Unknown {
            reason: reason.into(),
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text { contents, .. } => Some(contents),
            _ => None,
        }
    }
    pub fn restorable(&self) -> bool {
        !matches!(self, Self::Unknown { .. })
    }
    pub fn unknown_reason(&self) -> Option<&str> {
        match self {
            Self::Unknown { reason } => Some(reason),
            _ => None,
        }
    }
}

// Git paths must name plain children. Reject VCS metadata and Windows alternate
// streams even on Unix so persisted snapshots remain safe across platforms.
fn valid(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().all(|c| match c {
            Component::Normal(s) => s.to_str().is_some_and(|s| {
                let lower = s.to_ascii_lowercase();
                // Reject components that can alias a different filesystem path
                // through Windows trailing dots/spaces, device or short names.
                let unaliased = s.trim_end_matches(['.', ' ']) == s
                    && lower != ".git"
                    && !lower
                        .trim_start_matches('.')
                        .strip_prefix("git~")
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                let basename = lower.split('.').next().unwrap_or("");
                let reserved = cfg!(windows)
                    && (matches!(basename, "con" | "prn" | "aux" | "nul")
                        || basename.strip_prefix("com").is_some_and(|n| {
                            matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
                        })
                        || basename.strip_prefix("lpt").is_some_and(|n| {
                            matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
                        }));
                unaliased && !reserved && !s.contains(':') && !s.contains('\\')
            }),
            _ => false,
        })
}

// Names of commonly credential-bearing local configuration and private key
// files are excluded even when explicitly tracked. Samples and docs/code named
// auth are not blanket-excluded. This is defense in depth, not secret detection.
fn sensitive(path: &Path) -> bool {
    let components: Vec<_> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str().map(str::to_ascii_lowercase),
            _ => None,
        })
        .collect();
    let Some(name) = components.last().map(String::as_str) else {
        return false;
    };
    if components.iter().any(|p| {
        matches!(
            p.as_str(),
            ".ssh" | ".aws" | ".gnupg" | ".credentials" | ".secrets" | ".tokens"
        )
    }) {
        return true;
    }
    if name == ".env" || name.starts_with(".env.") {
        return ![".example", ".sample", ".template"]
            .iter()
            .any(|suffix| name.ends_with(*suffix));
    }
    if matches!(
        name,
        ".npmrc"
            | ".pypirc"
            | ".netrc"
            | ".git-credentials"
            | ".auth"
            | ".credentials"
            | ".token"
            | "auth"
            | "credentials"
            | "id_rsa"
            | "id_ed25519"
            | "id_dsa"
            | "id_ecdsa"
            | "application_default_credentials.json"
            | "service-account.json"
            | "serviceaccountkey.json"
            | "auth_tokens.json"
            | "access_tokens.json"
    ) {
        return true;
    }
    let extension = name.rsplit_once('.').map(|(stem, ext)| (stem, ext));
    if let Some((stem, ext)) = extension {
        if matches!(ext, "pem" | "key" | "pfx" | "p12") {
            return true;
        }
        if matches!(stem, "id_rsa" | "id_ed25519" | "id_dsa" | "id_ecdsa") && ext != "pub" {
            return true;
        }
        if matches!(
            stem,
            "auth"
                | "credentials"
                | "credential"
                | "tokens"
                | "token"
                | "secrets"
                | "secret"
                | "auth_token"
                | "access_token"
                | "refresh_token"
        ) && matches!(
            ext,
            "json" | "yaml" | "yml" | "toml" | "ini" | "txt" | "xml" | "cfg"
        ) {
            return true;
        }
    }
    name == "config.json" && components.iter().any(|p| p == ".docker")
}
const SENSITIVE_REASON: &str = "可能含凭据的路径，不记录文本";

fn is_link(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Directory junctions and other reparse points are not necessarily symlinks.
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    false
}
fn same_root(root: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(root)?;
    ensure!(
        meta.is_dir() && !is_link(&meta) && root.canonicalize()? == root,
        "项目根目录已改变或是链接"
    );
    Ok(())
}
// Validate each component, not just the final canonical path. Missing parents
// are allowed for an absent file but a link/non-directory parent is not.
fn checked_target(root: &Path, relative: &Path) -> Result<PathBuf> {
    same_root(root)?;
    ensure!(valid(relative), "路径不安全：{}", relative.display());
    let full = root.join(relative);
    let mut cursor = root.to_owned();
    for component in relative.components() {
        cursor.push(component.as_os_str());
        match fs::symlink_metadata(&cursor) {
            Ok(meta) => {
                ensure!(
                    !is_link(&meta),
                    "路径包含符号链接或重解析点：{}",
                    relative.display()
                );
                ensure!(
                    cursor == full || meta.is_dir(),
                    "父路径不是普通目录：{}",
                    relative.display()
                );
                let canonical = cursor.canonicalize()?;
                ensure!(canonical.starts_with(root), "路径已离开项目");
                #[cfg(windows)]
                ensure!(
                    canonical.to_string_lossy().to_lowercase()
                        == cursor.to_string_lossy().to_lowercase(),
                    "Windows 路径短名称或别名不安全"
                );
                ensure!(
                    !sensitive(canonical.strip_prefix(root)?),
                    "{SENSITIVE_REASON}"
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(full)
}

fn read_state(root: &Path, path: &Path) -> Result<State> {
    ensure!(!sensitive(path), "{SENSITIVE_REASON}");
    let full = checked_target(root, path)?;
    let meta = match fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(State::Missing),
        Err(e) => return Err(e.into()),
    };
    ensure!(!is_link(&meta) && meta.is_file(), "不是普通文件");
    ensure!(meta.len() <= MAX_TEXT, "文件超过 2 MB");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            meta.permissions().mode() & 0o7000 == 0,
            "文件具有特殊权限，不读取或恢复"
        );
    }
    let mut bytes = Vec::new();
    File::open(&full)?
        .take(MAX_TEXT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_TEXT, "读取时文件超出限制");
    checked_target(root, path)?;
    let after = fs::symlink_metadata(&full)?;
    ensure!(
        !is_link(&after)
            && after.is_file()
            && meta.len() == after.len()
            && meta.len() == bytes.len() as u64
            && meta.modified().ok() == after.modified().ok()
            && Mode::from_meta(&meta) == Mode::from_meta(&after),
        "文件在读取过程中发生变化"
    );
    let contents = String::from_utf8(bytes).context("不是 UTF-8 文本")?;
    ensure!(!contents.contains('\0'), "二进制文件");
    Ok(State::Text {
        contents,
        mode: Mode::from_meta(&meta),
    })
}
fn observed(root: &Path, path: &Path) -> State {
    read_state(root, path).unwrap_or_else(|e| State::unknown(format!("{e:#}")))
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Manifest {
    entries: BTreeMap<PathBuf, State>,
    ignored: Vec<PathBuf>,
    // If ignored paths could not all be enumerated, absence cannot be proven
    // for new entries. Existing known text files remain reviewable.
    new_paths_known: bool,
}
impl Manifest {
    fn state(&self, path: &Path) -> State {
        if sensitive(path) {
            return State::unknown(SENSITIVE_REASON);
        }
        if let Some(state) = self.entries.get(path) {
            return state.clone();
        }
        let aliases_existing = self.entries.keys().any(|p| {
            p != path && p.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase()
        });
        let unknown_ancestor = path
            .ancestors()
            .skip(1)
            .any(|p| matches!(self.entries.get(p), Some(State::Unknown { .. })));
        if !self.new_paths_known
            || aliases_existing
            || unknown_ancestor
            || self.ignored.iter().any(|p| {
                path.ancestors().any(|a| {
                    a.to_string_lossy().to_lowercase() == p.to_string_lossy().to_lowercase()
                })
            })
        {
            State::unknown("此前未纳入快照范围，无法确认原本不存在")
        } else {
            State::Missing
        }
    }
}

fn bounded_git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut child = crate::rpc::command("git")
        .current_dir(root)
        .args(["--no-pager", "--literal-pathspecs", "-c", "color.ui=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut out = Vec::new();
    let read = child
        .stdout
        .take()
        .context("Git 没有输出流")?
        .take(MAX_PATH_OUTPUT + 1)
        .read_to_end(&mut out);
    if read.is_err() || out.len() as u64 > MAX_PATH_OUTPUT {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    ensure!(out.len() as u64 <= MAX_PATH_OUTPUT, "Git 文件清单超过 8 MB");
    ensure!(status.success(), "Git 文件清单读取失败");
    Ok(out)
}
fn parse_paths(raw: Vec<u8>) -> Result<BTreeSet<PathBuf>> {
    let raw = String::from_utf8(raw).context("项目含非 UTF-8 路径，快照无法安全定位文件")?;
    ensure!(raw.is_empty() || raw.ends_with('\0'), "Git 文件清单不完整");
    raw.split_terminator('\0')
        .map(|path| {
            let p = PathBuf::from(path.trim_end_matches('/'));
            ensure!(valid(&p), "Git 文件名不安全：{}", p.display());
            Ok(p)
        })
        .collect()
}
fn capture_manifest(root: &Path, extra: impl IntoIterator<Item = PathBuf>) -> Result<Manifest> {
    same_root(root)?;
    let prefix = bounded_git(root, &["rev-parse", "--show-prefix"])?;
    ensure!(
        prefix.iter().all(u8::is_ascii_whitespace),
        "请打开 Git 仓库根目录以记录快照"
    );
    let mut paths = parse_paths(bounded_git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            ".",
        ],
    )?)?;
    paths.extend(extra);
    ensure!(paths.len() <= MAX_ENTRIES, "快照超出 5000 个文件限制");
    // --directory keeps whole ignored directories such as target/ and
    // node_modules/ as a prefix; do not read private/ignored contents.
    let ignored = bounded_git(
        root,
        &[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "--",
            ".",
        ],
    )
    .and_then(parse_paths);
    let new_paths_known = ignored.is_ok();
    let ignored = ignored.unwrap_or_default().into_iter().collect();
    let mut entries = BTreeMap::new();
    let mut bytes = 0usize;
    for path in paths {
        let state = observed(root, &path);
        bytes += state.text().map(str::len).unwrap_or(0);
        ensure!(bytes <= MAX_MANIFEST, "快照超出 32 MB 文本限制");
        entries.insert(path, state);
    }
    Ok(Manifest {
        entries,
        ignored,
        new_paths_known,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub project: PathBuf,
    version: u32,
    before: Manifest,
    after: Option<Manifest>,
    invalid_reason: Option<String>,
    // v0 snapshots from older OMP Studio Rust releases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    entries: Vec<(PathBuf, String)>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            project: PathBuf::new(),
            version: 0,
            before: Manifest::default(),
            after: None,
            invalid_reason: None,
            entries: vec![],
        }
    }
}
fn store_dir(dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let meta = fs::symlink_metadata(dir)?;
    ensure!(meta.is_dir() && !is_link(&meta), "快照存储目录不是普通目录");
    Ok(dir.canonicalize()?)
}
fn snapshot_paths(dir: &Path, id: &str) -> Result<(PathBuf, PathBuf)> {
    let id = Uuid::parse_str(id)?.to_string();
    Ok((dir.join(&id), dir.join(format!("{id}.pending"))))
}
fn regular(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(meta.is_file() && !is_link(&meta), "快照存储路径不安全");
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

// Invalidation is an authoritative, write-once sidecar. A late cancellation
// must override even a final record published by a concurrently running
// post-turn worker. No large snapshot read/rewrite is needed to invalidate.
#[derive(Serialize, Deserialize)]
struct Invalidation {
    project: PathBuf,
    reason: String,
}
fn marker_path(dir: &Path, id: &str) -> Result<PathBuf> {
    Ok(dir.join(format!("{}.invalid", Uuid::parse_str(id)?)))
}
fn read_invalidation(dir: &Path, id: &str) -> Result<Option<Invalidation>> {
    let path = marker_path(dir, id)?;
    if !regular(&path)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    File::open(&path)?
        .take(MARKER_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MARKER_BYTES, "快照失效标记过大");
    Ok(Some(serde_json::from_slice(&bytes)?))
}
fn remove_orphan_marker(dir: &Path, id: &str) -> Result<()> {
    let (final_path, pending) = snapshot_paths(dir, id)?;
    let marker = marker_path(dir, id)?;
    if !regular(&final_path)? && !regular(&pending)? && regular(&marker)? {
        fs::remove_file(marker)?;
    }
    Ok(())
}

fn read_snapshot(path: &Path) -> Result<Snapshot> {
    ensure!(regular(path)?, "快照已清理或不存在");
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_ON_DISK + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_ON_DISK, "快照文件超出读取限制");
    Ok(serde_json::from_slice(&bytes)?)
}
// Only delete recognized snapshot / recovery filenames. Never prune an active
// pending capture less than 24 hours old (crash leftovers can expire).
fn prune(dir: &Path, incoming: u64, budget: u64, protected: &[&Path]) -> Result<()> {
    ensure!(
        incoming <= budget && incoming <= MAX_ON_DISK,
        "快照/备份超过存储限制"
    );
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut count = 0usize;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if let Some(stem) = name.strip_suffix(".invalid") {
            if Uuid::parse_str(stem).is_ok() {
                remove_orphan_marker(dir, stem)?;
            }
            continue;
        }
        let pending = name.ends_with(".pending");
        let stem = name.strip_suffix(".pending").unwrap_or(name);
        if Uuid::parse_str(stem).is_err() {
            continue;
        }
        let meta = fs::symlink_metadata(entry.path())?;
        if !meta.is_file() || is_link(&meta) {
            continue;
        }
        let path = entry.path();
        let time = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total = total.saturating_add(meta.len());
        count += 1;
        let invalidated = pending && regular(&marker_path(dir, stem)?)?;
        if protected.contains(&path.as_path())
            || (pending && !invalidated && time.elapsed().unwrap_or_default() < PENDING_LIFETIME)
        {
            continue;
        }
        files.push((time, path, meta.len(), stem.to_owned()));
    }
    files.sort_by_key(|e| e.0);
    for (_, path, len, id) in files {
        if total.saturating_add(incoming) <= budget && count < MAX_STORE_COUNT {
            break;
        }
        ensure!(regular(&path)?, "清理快照时文件已改变");
        fs::remove_file(&path)?;
        remove_orphan_marker(dir, &id)?;
        total = total.saturating_sub(len);
        count -= 1;
    }
    ensure!(
        total.saturating_add(incoming) <= budget && count < MAX_STORE_COUNT,
        "快照存储已满（正在运行的任务不会被清理）"
    );
    Ok(())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("存储路径缺少父目录")?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    Ok(())
}
impl Snapshot {
    pub fn capture(root: &Path, dir: &Path) -> Result<String> {
        let root = root.canonicalize()?;
        let dir = store_dir(dir)?;
        ensure!(!dir.starts_with(&root), "快照目录必须位于项目之外");
        let before = capture_manifest(&root, [])?;
        let snap = Self {
            project: root,
            version: 1,
            before,
            ..Self::default()
        };
        let bytes = serde_json::to_vec(&snap)?;
        let _guard = store_lock()?;
        prune(&dir, bytes.len() as u64, SNAPSHOT_BUDGET, &[])?;
        let id = Uuid::new_v4().to_string();
        let (_, pending) = snapshot_paths(&dir, &id)?;
        write_new(&pending, &bytes)?;
        Ok(id)
    }
    pub fn load(root: &Path, dir: &Path, id: &str) -> Result<Self> {
        let dir = store_dir(dir)?;
        let (final_path, pending) = snapshot_paths(&dir, id)?;
        let mut snap = read_snapshot(if regular(&final_path)? {
            &final_path
        } else {
            &pending
        })?;
        ensure!(snap.project == root.canonicalize()?, "快照不属于当前项目");
        let invalidated = read_invalidation(&dir, id)?;
        if snap.version == 0 {
            let entries = std::mem::take(&mut snap.entries);
            for (p, contents) in entries {
                if valid(&p) && contents.len() as u64 <= MAX_TEXT {
                    snap.before.entries.insert(
                        p,
                        State::Text {
                            contents,
                            mode: Mode {
                                readonly: false,
                                unix: None,
                            },
                        },
                    );
                }
            }
            snap.invalid_reason = Some("旧快照没有任务结束时的记录，只能比较/复制".into());
        } else {
            ensure!(snap.version == 1, "不支持的快照版本");
        }
        if let Some(invalidated) = invalidated {
            ensure!(
                invalidated.project == snap.project,
                "快照失效标记不属于当前项目"
            );
            snap.invalid_reason = Some(invalidated.reason);
        }
        // Older snapshots may already contain sensitive text. Never expose it
        // in review/copy/recovery through the new UI (old on-disk files still
        // require explicit cleanup or will age out under the retention cap).
        for manifest in std::iter::once(&mut snap.before).chain(snap.after.iter_mut()) {
            for (path, state) in &mut manifest.entries {
                if sensitive(path) {
                    *state = State::unknown(SENSITIVE_REASON);
                }
                if !valid(path) {
                    *state = State::unknown("不安全的历史路径");
                }
            }
        }
        ensure!(
            snap.before.entries.len() <= MAX_ENTRIES
                && snap
                    .after
                    .as_ref()
                    .is_none_or(|a| a.entries.len() <= MAX_ENTRIES),
            "快照文件清单超出限制"
        );
        Ok(snap)
    }
    fn publish_pending(dir: &Path, id: &str, snap: &Self) -> Result<()> {
        let bytes = serde_json::to_vec(snap)?;
        let _guard = store_lock()?;
        let (final_path, pending) = snapshot_paths(dir, id)?;
        if regular(&final_path)? || read_invalidation(dir, id)?.is_some() {
            return Ok(());
        }
        ensure!(regular(&pending)?, "快照已过期或不存在");
        prune(dir, bytes.len() as u64, SNAPSHOT_BUDGET, &[&pending])?;
        write_new(&final_path, &bytes)?;
        // A failed removal does not invalidate the immutable final record.
        let _ = fs::remove_file(&pending);
        Ok(())
    }
    pub fn finish(root: &Path, dir: &Path, id: &str) -> Result<()> {
        let dir = store_dir(dir)?;
        let mut snap = Self::load(root, &dir, id)?;
        if snap.after.is_some() || snap.invalid_reason.is_some() {
            return Ok(());
        }
        match capture_manifest(&snap.project, snap.before.entries.keys().cloned()) {
            Ok(after) => snap.after = Some(after),
            Err(e) => {
                snap.invalid_reason = Some(format!("任务结束快照未完成：{e:#}"));
                Self::publish_pending(&dir, id, &snap)?;
                return Err(e);
            }
        }
        Self::publish_pending(&dir, id, &snap)
    }
    pub fn invalidate(root: &Path, dir: &Path, id: &str, reason: &str) -> Result<()> {
        let dir = store_dir(dir)?;
        let project = root.canonicalize()?;
        let (final_path, pending) = snapshot_paths(&dir, id)?;
        if let Some(old) = read_invalidation(&dir, id)? {
            ensure!(old.project == project, "快照失效标记不属于当前项目");
            return Ok(());
        }
        ensure!(
            regular(&final_path)? || regular(&pending)?,
            "快照已清理或不存在"
        );
        let marker = marker_path(&dir, id)?;
        let reason = &reason[..reason.floor_char_boundary(reason.len().min(2048))];
        let bytes = serde_json::to_vec(&Invalidation {
            project: project.clone(),
            reason: reason.into(),
        })?;
        ensure!(bytes.len() as u64 <= MARKER_BYTES, "快照失效标记过大");
        // No lock shared with a large publication is needed: the marker wins
        // even if a final file is published concurrently.
        if let Err(error) = write_new(&marker, &bytes) {
            let old = read_invalidation(&dir, id)?.ok_or(error)?;
            ensure!(old.project == project, "快照失效标记不属于当前项目");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Current {
    Ready,
    Restored,
    Conflict,
    ReadOnly,
}
#[derive(Clone)]
pub struct Change {
    pub path: PathBuf,
    pub before: State,
    pub after: State,
    pub counts: Option<(usize, usize)>,
    pub current: Current,
}
impl Change {
    pub fn kind(&self) -> &'static str {
        match (&self.before, &self.after) {
            (State::Missing, State::Text { .. }) => "新增",
            (State::Text { .. }, State::Missing) => "删除",
            (State::Text { .. }, State::Text { .. }) => "修改",
            _ => "范围变化/未记录",
        }
    }
    pub fn refresh(&mut self, project: &Path, completed: bool) {
        self.current = if !completed || !self.before.restorable() || !self.after.restorable() {
            Current::ReadOnly
        } else {
            let current = observed(project, &self.path);
            if current == self.before {
                Current::Restored
            } else if current == self.after {
                Current::Ready
            } else {
                Current::Conflict
            }
        };
    }
}

fn run_diff(root: &Path, arguments: &[&str]) -> Result<Vec<u8>> {
    let output = crate::rpc::command("git")
        .current_dir(root)
        .args([
            "--no-pager",
            "-c",
            "color.ui=false",
            "-c",
            "core.quotePath=false",
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.safecrlf=false",
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--text",
        ])
        .args(arguments)
        .output()?;
    ensure!(
        matches!(output.status.code(), Some(0 | 1)),
        "Git 生成快照差异失败"
    );
    Ok(output.stdout)
}
fn write_diff_file(dir: &Path, name: &str, state: &State) -> Result<()> {
    if let Some(text) = state.text() {
        fs::write(dir.join(name), text)?;
    }
    Ok(())
}
// A single Git invocation computes accurate line counts for all materialized
// changes. Numbered filenames avoid quoting/platform/path ambiguity.
fn count_changes(changes: &mut [Change]) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let before = dir.path().join("before");
    let after = dir.path().join("after");
    fs::create_dir(&before)?;
    fs::create_dir(&after)?;
    for (index, change) in changes.iter_mut().enumerate() {
        if !change.before.restorable() || !change.after.restorable() {
            continue;
        }
        change.counts = Some((0, 0));
        if change.before.text() == change.after.text() {
            continue;
        }
        write_diff_file(&before, &index.to_string(), &change.before)?;
        write_diff_file(&after, &index.to_string(), &change.after)?;
    }
    let raw = run_diff(dir.path(), &["--numstat", "-z", "--", "before", "after"])?;
    let mut parts = std::str::from_utf8(&raw)?.split_terminator('\0');
    while let Some(row) = parts.next() {
        let mut fields = row.splitn(3, '\t');
        let add = fields
            .next()
            .context("差异统计缺少新增行数")?
            .parse::<usize>()?;
        let del = fields
            .next()
            .context("差异统计缺少删除行数")?
            .parse::<usize>()?;
        let p = fields.next().context("差异统计缺少路径")?;
        let p = if p.is_empty() {
            let old = parts.next().context("差异统计缺少旧路径")?;
            let new = parts.next().context("差异统计缺少新路径")?;
            if new == "/dev/null" { old } else { new }
        } else {
            p
        };
        let index = Path::new(p)
            .file_name()
            .and_then(|p| p.to_str())
            .context("差异统计路径错误")?
            .parse::<usize>()?;
        changes.get_mut(index).context("差异统计索引错误")?.counts = Some((add, del));
    }
    Ok(())
}
pub fn patch(change: &Change) -> Result<String> {
    if !change.before.restorable() || !change.after.restorable() {
        return Ok(format!(
            "无法生成完整差异。任务前：{}；任务后：{}",
            change.before.unknown_reason().unwrap_or("已记录"),
            change.after.unknown_reason().unwrap_or("已记录")
        ));
    }
    let dir = tempfile::tempdir()?;
    let before = dir.path().join("before");
    let after = dir.path().join("after");
    fs::create_dir(&before)?;
    fs::create_dir(&after)?;
    write_diff_file(&before, "file", &change.before)?;
    write_diff_file(&after, "file", &change.after)?;
    let raw = run_diff(dir.path(), &["--unified=3", "--", "before", "after"])?;
    let raw = String::from_utf8(raw)?;
    // Display paths cannot inject hunk markers, even if a Unix filename contains
    // tabs or newlines. Git compared synthetic safe filenames above.
    let path: String = change
        .path
        .to_string_lossy()
        .chars()
        .flat_map(char::escape_debug)
        .collect();
    let mut result = format!(
        "--- {}\n+++ {}\n",
        if matches!(change.before, State::Missing) {
            "/dev/null".into()
        } else {
            format!("a/{path}")
        },
        if matches!(change.after, State::Missing) {
            "/dev/null".into()
        } else {
            format!("b/{path}")
        }
    );
    // Retain CR characters in CRLF source lines and show a bounded prefix of
    // an unusually long line. Recovery always uses the full immutable snapshot.
    let mut lines = raw
        .split_terminator('\n')
        .skip_while(|line| !line.starts_with("@@"))
        .peekable();
    let has_hunks = lines.peek().is_some();
    for line in lines.by_ref().take(PATCH_LINES) {
        let remaining = PATCH_BYTES.saturating_sub(result.len() + 1);
        if line.len() > remaining {
            let end = line.floor_char_boundary(remaining);
            if end > 0 {
                result.push_str(&line[..end]);
                result.push('\n');
            }
            result.push_str("… 差异显示已截短，恢复仍使用完整快照。\n");
            return Ok(result);
        }
        result.push_str(line);
        result.push('\n');
    }
    if lines.next().is_some() {
        result.push_str("… 差异显示已截短，恢复仍使用完整快照。\n");
    }
    if change.before.text() == change.after.text() {
        result.push_str("文本内容相同，文件状态或权限发生变化。\n");
    } else if !has_hunks {
        result.push_str("文件为空，没有文本行可对照。\n");
    }
    Ok(result)
}

pub struct ReviewData {
    pub id: String,
    snapshot_dir: PathBuf,
    pub project: PathBuf,
    pub changes: Vec<Change>,
    pub recorded: usize,
    pub completed: bool,
    pub notice: String,
}
impl ReviewData {
    pub fn loading(root: PathBuf, id: String, dir: PathBuf, notice: String) -> Self {
        Self {
            id,
            snapshot_dir: dir,
            project: root,
            changes: vec![],
            recorded: 0,
            completed: false,
            notice,
        }
    }
    pub fn load(root: &Path, dir: &Path, id: &str) -> Result<Self> {
        let snapshot_dir = store_dir(dir)?;
        let snap = Snapshot::load(root, &snapshot_dir, id)?;
        let completed = snap.after.is_some() && snap.invalid_reason.is_none();
        // Pending and legacy records are read-only comparisons with the live
        // worktree, never auto-recovery sources.
        let live;
        let after = match &snap.after {
            Some(after) => after,
            None => {
                live = capture_manifest(&snap.project, snap.before.entries.keys().cloned())?;
                &live
            }
        };
        let paths: BTreeSet<_> = snap
            .before
            .entries
            .keys()
            .chain(after.entries.keys())
            .cloned()
            .collect();
        let mut changes = vec![];
        for path in paths {
            let before_state = snap.before.state(&path);
            let after_state = after.state(&path);
            if before_state == after_state
                || (snap.version == 0
                    && before_state.text().is_some()
                    && before_state.text() == after_state.text())
            {
                continue;
            }
            let mut change = Change {
                path,
                before: before_state,
                after: after_state,
                counts: None,
                current: Current::ReadOnly,
            };
            change.refresh(&snap.project, completed);
            changes.push(change);
        }
        count_changes(&mut changes)?;
        let notice = if completed {
            "记录的是任务前后磁盘差异，不保证每项均由 AI 产生。任务结束后的修改会阻止恢复。".into()
        } else {
            format!(
                "{}；{}，不能自动恢复。",
                snap.invalid_reason
                    .as_deref()
                    .unwrap_or("尚未记录任务结束状态"),
                if snap.after.is_some() {
                    "任务前后差异仅供查看"
                } else {
                    "仅比较当前磁盘"
                }
            )
        };
        Ok(Self {
            id: id.to_owned(),
            snapshot_dir,
            project: snap.project,
            changes,
            recorded: snap.before.entries.len(),
            completed,
            notice,
        })
    }
    pub fn counts(&self) -> (usize, usize, usize) {
        self.changes
            .iter()
            .fold((self.changes.len(), 0, 0), |(n, a, d), c| {
                let (add, del) = c.counts.unwrap_or_default();
                (n, a + add, d + del)
            })
    }
}

#[derive(Serialize)]
struct Backup<'a> {
    project: &'a Path,
    snapshot: &'a str,
    // Both the current state and the target state are retained, including
    // absent files, so the user can reconstruct the state before recovery.
    files: Vec<(&'a Path, &'a State, &'a State)>,
}
fn create_parents(root: &Path, relative: &Path) -> Result<()> {
    let parent = relative.parent().context("恢复路径没有父目录")?;
    let mut cursor = PathBuf::new();
    for component in parent.components() {
        cursor.push(component.as_os_str());
        let full = checked_target(root, &cursor)?;
        match fs::symlink_metadata(&full) {
            Ok(meta) => ensure!(meta.is_dir() && !is_link(&meta), "恢复路径父目录不安全"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&full)?,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
fn apply_one(project: &Path, change: &Change) -> Result<()> {
    let full = checked_target(project, &change.path)?;
    ensure!(
        read_state(project, &change.path)? == change.after,
        "文件在恢复前已改变：{}",
        change.path.display()
    );
    match &change.before {
        State::Missing => {
            // Only a proven newly created, unchanged regular file can be removed.
            checked_target(project, &change.path)?;
            ensure!(
                read_state(project, &change.path)? == change.after,
                "文件已改变"
            );
            fs::remove_file(&full)?;
        }
        State::Text { contents, mode } => {
            create_parents(project, &change.path)?;
            checked_target(project, &change.path)?;
            let mut temp = tempfile::NamedTempFile::new_in(full.parent().context("无父目录")?)?;
            temp.write_all(contents.as_bytes())?;
            mode.apply(temp.as_file())?;
            temp.as_file().sync_all()?;
            ensure!(
                checked_target(project, &change.path)? == full
                    && read_state(project, &change.path)? == change.after,
                "文件在恢复前已改变"
            );
            if matches!(change.after, State::Missing) {
                temp.persist_noclobber(&full)?;
            } else {
                temp.persist(&full)?;
            }
        }
        State::Unknown { .. } => bail!("任务前内容未记录"),
    }
    ensure!(
        read_state(project, &change.path)? == change.before,
        "恢复写入后校验失败：{}",
        change.path.display()
    );
    Ok(())
}
pub fn recover(data: &ReviewData, paths: &[PathBuf], backup_dir: &Path) -> Result<PathBuf> {
    ensure!(data.completed, "只有完整任务快照可以恢复");
    ensure!(
        !paths.is_empty() && paths.len() <= MAX_ENTRIES,
        "请选择需要恢复的文件"
    );
    same_root(&data.project)?;
    // Keep the authority record and its sidecar from being pruned while this
    // operation proceeds. This lock only runs inside recovery workers.
    let _guard = store_lock()?;
    // Review data may have been opened before an async finalization was
    // invalidated. Check the authoritative persistent record, not UI state.
    let authority = Snapshot::load(&data.project, &data.snapshot_dir, &data.id)?;
    ensure!(
        authority.invalid_reason.is_none(),
        "此任务快照已失效，不能恢复"
    );
    let post = authority.after.as_ref().context("缺少任务结束快照")?;
    let mut seen = BTreeSet::new();
    let mut changes = vec![];
    for path in paths {
        ensure!(
            valid(path) && !sensitive(path) && seen.insert(path.to_string_lossy().to_lowercase()),
            "恢复列表含重复或不安全路径"
        );
        let change = data
            .changes
            .iter()
            .find(|c| &c.path == path)
            .context("未记录的文件")?;
        ensure!(
            change.before.restorable() && change.after.restorable(),
            "文件没有完整快照：{}",
            path.display()
        );
        ensure!(
            authority.before.state(path) == change.before && post.state(path) == change.after,
            "快照内容已变更，请重新打开差异：{}",
            path.display()
        );
        ensure!(
            read_state(&data.project, path)? == change.after,
            "文件已被其他任务或程序修改，未恢复任何文件：{}",
            path.display()
        );
        changes.push(change);
    }
    // Disallow path/ancestor conflicts in a batch, regardless of case.
    for path in paths {
        ensure!(
            !path
                .ancestors()
                .skip(1)
                .any(|p| seen.contains(&p.to_string_lossy().to_lowercase())),
            "恢复列表含文件与父路径冲突"
        );
    }
    let dir = store_dir(backup_dir)?;
    ensure!(
        !dir.starts_with(&data.project),
        "恢复备份目录必须位于项目之外"
    );
    let backup = Backup {
        project: &data.project,
        snapshot: &data.id,
        files: changes
            .iter()
            .map(|c| (c.path.as_path(), &c.after, &c.before))
            .collect(),
    };
    let bytes = serde_json::to_vec(&backup)?;
    prune(&dir, bytes.len() as u64, BACKUP_BUDGET, &[])?;
    let backup_path = dir.join(Uuid::new_v4().to_string());
    write_new(&backup_path, &bytes)?;
    for (n, change) in changes.into_iter().enumerate() {
        let result = (|| {
            ensure!(
                read_invalidation(&data.snapshot_dir, &data.id)?.is_none(),
                "此任务快照已失效"
            );
            apply_one(&data.project, change)
        })();
        if let Err(e) = result {
            bail!(
                "恢复在第 {} 项停止（前 {} 项已处理）。为避免覆盖外部修改，不继续写入。\n备份：{}\n{e:#}",
                n + 1,
                n,
                backup_path.display()
            );
        }
    }
    Ok(backup_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn repo() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("work");
        let store = temp.path().join("snapshots");
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        crate::workspace::git(&root, &["init"]).unwrap();
        (temp, root, store)
    }
    #[test]
    fn turn_changes_restore_dirty_baseline_and_new_deleted_files() {
        let (temp, root, store) = repo();
        fs::write(root.join("modified"), "committed\n").unwrap();
        fs::write(root.join("deleted"), "restore me\n").unwrap();
        crate::workspace::git(&root, &["add", "."]).unwrap();
        // Existing user edit is not overwritten by Git HEAD.
        fs::write(root.join("modified"), "my unsaved-to-git edit\n").unwrap();
        fs::write(root.join("untracked"), "mine\n").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(root.join("modified"), "ai changed\nmore\n").unwrap();
        fs::remove_file(root.join("deleted")).unwrap();
        fs::write(root.join("new"), "added\n").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        assert!(review.completed);
        assert_eq!(review.counts(), (3, 3, 2));
        assert!(review.changes.iter().all(|c| c.current == Current::Ready));
        let modified = review
            .changes
            .iter()
            .find(|c| c.path == Path::new("modified"))
            .unwrap();
        assert!(patch(modified).unwrap().contains("-my unsaved-to-git edit"));
        let paths: Vec<_> = review.changes.iter().map(|c| c.path.clone()).collect();
        let backup = recover(&review, &paths, &temp.path().join("backup")).unwrap();
        assert!(backup.is_file());
        assert_eq!(
            fs::read_to_string(root.join("modified")).unwrap(),
            "my unsaved-to-git edit\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("deleted")).unwrap(),
            "restore me\n"
        );
        assert!(!root.join("new").exists());
        assert_eq!(
            fs::read_to_string(root.join("untracked")).unwrap(),
            "mine\n"
        );
        assert!(recover(&review, &paths, &temp.path().join("backup")).is_err());
    }
    #[test]
    fn conflicts_preflight_and_pending_invalidation() {
        let (temp, root, store) = repo();
        fs::write(root.join("a"), "old").unwrap();
        fs::write(root.join("b"), "old").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(root.join("a"), "new").unwrap();
        fs::write(root.join("b"), "new").unwrap();
        assert!(!ReviewData::load(&root, &store, &id).unwrap().completed);
        Snapshot::finish(&root, &store, &id).unwrap();
        fs::write(root.join("b"), "manual later").unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        assert!(
            review
                .changes
                .iter()
                .any(|c| c.current == Current::Conflict)
        );
        let backup = temp.path().join("backup");
        assert!(recover(&review, &[PathBuf::from("a"), PathBuf::from("b")], &backup).is_err());
        assert!(!backup.exists());
        assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "new");
        recover(&review, &[PathBuf::from("a")], &backup).unwrap();
        assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "old");
        assert_eq!(fs::read_to_string(root.join("b")).unwrap(), "manual later");
        let pending = Snapshot::capture(&root, &store).unwrap();
        Snapshot::invalidate(&root, &store, &pending, "并发").unwrap();
        Snapshot::finish(&root, &store, &pending).unwrap();
        assert!(!ReviewData::load(&root, &store, &pending).unwrap().completed);
        assert!(Snapshot::load(&root, &store, "../bad").is_err());
    }
    #[test]
    fn previously_ignored_file_cannot_be_deleted_as_new() {
        let (temp, root, store) = repo();
        fs::create_dir(root.join("private")).unwrap();
        fs::write(root.join(".gitignore"), "private/\n").unwrap();
        fs::write(root.join("private/user"), "secret").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(root.join(".gitignore"), "").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        let c = review
            .changes
            .iter()
            .find(|c| c.path == Path::new("private/user"))
            .unwrap();
        assert_eq!(c.current, Current::ReadOnly);
        assert!(recover(&review, &[c.path.clone()], &temp.path().join("backup")).is_err());
        assert_eq!(
            fs::read_to_string(root.join("private/user")).unwrap(),
            "secret"
        );
    }
    #[test]
    fn credential_paths_are_not_stored_or_reviewed() {
        let (_temp, root, store) = repo();
        let private = [
            ".env",
            ".env.local",
            ".npmrc",
            ".pypirc",
            ".ssh/id_ed25519",
            "keys/private.pem",
            "auth.json",
            "credentials.toml",
            ".docker/config.json",
        ];
        for path in private {
            let target = root.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, "SECRET_SNAPSHOT_DO_NOT_STORE").unwrap();
        }
        for path in [
            ".env.example",
            ".env.production.sample",
            "src/auth.rs",
            "docs/auth.md",
        ] {
            let target = root.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, "public text").unwrap();
        }
        crate::workspace::git(&root, &["add", "."]).unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        let (_, pending) = snapshot_paths(&store, &id).unwrap();
        assert!(
            !fs::read_to_string(&pending)
                .unwrap()
                .contains("SECRET_SNAPSHOT_DO_NOT_STORE")
        );
        let snap = Snapshot::load(&root, &store, &id).unwrap();
        for path in private {
            assert!(matches!(
                snap.before.state(Path::new(path)),
                State::Unknown { .. }
            ));
        }
        for path in [
            ".env.example",
            ".env.production.sample",
            "src/auth.rs",
            "docs/auth.md",
        ] {
            assert_eq!(
                snap.before.state(Path::new(path)).text(),
                Some("public text")
            );
        }
        fs::write(root.join(".env"), "SECRET_SNAPSHOT_DO_NOT_STORE_CHANGED").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let (final_path, _) = snapshot_paths(&store, &id).unwrap();
        assert!(
            !fs::read_to_string(final_path)
                .unwrap()
                .contains("SECRET_SNAPSHOT_DO_NOT_STORE")
        );
        assert!(
            ReviewData::load(&root, &store, &id)
                .unwrap()
                .changes
                .iter()
                .all(|c| c.path != Path::new(".env"))
        );

        // Existing v0 disk records are redacted when read by the new review UI.
        let legacy_id = Uuid::new_v4().to_string();
        fs::write(
            store.join(&legacy_id),
            serde_json::to_vec(&serde_json::json!({
                "project": root, "entries": [[".env", "old secret"]]
            }))
            .unwrap(),
        )
        .unwrap();
        let legacy = Snapshot::load(&root, &store, &legacy_id).unwrap();
        assert!(matches!(
            legacy.before.state(Path::new(".env")),
            State::Unknown { .. }
        ));
        assert!(!valid(Path::new(".git/objects/file")));
        assert!(!valid(Path::new(".git./objects/file")));
        assert!(!valid(Path::new("../file")));
        assert!(!valid(Path::new("GIT~2/objects")));
        let mut manifest = Manifest {
            new_paths_known: true,
            ..Manifest::default()
        };
        manifest
            .entries
            .insert(PathBuf::from("File"), State::Missing);
        assert!(matches!(
            manifest.state(Path::new("file")),
            State::Unknown { .. }
        ));
    }
    #[test]
    fn late_invalidation_overrides_finalized_and_stale_review() {
        let (temp, root, store) = repo();
        fs::write(root.join("a"), "old").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(root.join("a"), "new").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let stale = ReviewData::load(&root, &store, &id).unwrap();
        assert!(stale.completed);
        Snapshot::invalidate(&root, &store, &id, "异步结束扫描期间任务重新启动").unwrap();
        assert!(!ReviewData::load(&root, &store, &id).unwrap().completed);
        let backup = temp.path().join("backup");
        assert!(recover(&stale, &[PathBuf::from("a")], &backup).is_err());
        assert!(!backup.exists());
        assert_eq!(fs::read_to_string(root.join("a")).unwrap(), "new");

        // Simulate finish reading the pre-turn snapshot before a cancellation.
        let pending = Snapshot::capture(&root, &store).unwrap();
        let mut prepared = Snapshot::load(&root, &store, &pending).unwrap();
        prepared.after =
            Some(capture_manifest(&root, prepared.before.entries.keys().cloned()).unwrap());
        Snapshot::invalidate(&root, &store, &pending, "取消").unwrap();
        Snapshot::publish_pending(&store, &pending, &prepared).unwrap();
        assert!(!ReviewData::load(&root, &store, &pending).unwrap().completed);
    }
    #[cfg(unix)]
    #[test]
    fn refuses_symlink_parent_and_preserves_external_file() {
        use std::os::unix::fs::symlink;
        let (temp, root, store) = repo();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/a"), "old").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(root.join("sub/a"), "new").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        fs::rename(root.join("sub"), temp.path().join("outside")).unwrap();
        symlink(temp.path().join("outside"), root.join("sub")).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        assert!(
            recover(
                &review,
                &[PathBuf::from("sub/a")],
                &temp.path().join("backup")
            )
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(temp.path().join("outside/a")).unwrap(),
            "new"
        );
    }
}
