// Snapshot and recovery engine inspired by OMP Studio's turn diff / time travel
// workflow (MIT, see ../../LICENSE). Implemented independently for a bounded,
// local Git worktree or conservatively verified ordinary folder; no Git index or branch changes are made.
mod plain;
pub(crate) mod storage;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, Metadata},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime},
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
    Text {
        contents: String,
        mode: Mode,
    },
    Missing,
    Unknown {
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observation: Option<Observation>,
    },
}
/// Read-only observation of an eligible ordinary file. No byte content is
/// retained; a digest is available only for binary files already read within
/// the original text-read allowance. Large files are metadata-only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    bytes: u64,
    modified: Option<(u64, u32)>,
    mode: Mode,
    identity: (u64, u64),
    digest: Option<[u8; 32]>,
}
impl State {
    fn unknown(reason: impl Into<String>) -> Self {
        Self::Unknown {
            reason: reason.into(),
            observation: None,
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
    fn observed_only(
        reason: &str,
        meta: &Metadata,
        identity: (u64, u64),
        digest: Option<[u8; 32]>,
    ) -> Self {
        Self::Unknown {
            reason: reason.into(),
            observation: Some(Observation {
                bytes: meta.len(),
                modified: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|t| (t.as_secs(), t.subsec_nanos())),
                mode: Mode::from_meta(meta),
                identity,
                digest,
            }),
        }
    }
    fn observation(&self) -> Option<&Observation> {
        match self {
            Self::Unknown { observation, .. } => observation.as_ref(),
            _ => None,
        }
    }
    fn review_description(&self) -> String {
        if let Some(info) = self.observation() {
            format!(
                "{} · {} 字节 · {} · 不可恢复",
                self.unknown_reason().unwrap_or("未记录内容"),
                info.bytes,
                if info.digest.is_some() {
                    "已记录有界二进制摘要"
                } else {
                    "仅元数据，不代表内容相同"
                }
            )
        } else {
            self.unknown_reason()
                .unwrap_or(if matches!(self, Self::Missing) {
                    "不存在"
                } else {
                    "已记录文本"
                })
                .to_owned()
        }
    }
    pub fn unknown_reason(&self) -> Option<&str> {
        match self {
            Self::Unknown { reason, .. } => Some(reason),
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
    // Git snapshots use the same non-link, same-volume, single-link handle
    // validation as ordinary-folder snapshots. Recovery never records metadata.
    plain::read_current(root, path)
}

fn observed(root: &Path, path: &Path) -> State {
    read_state(root, path).unwrap_or_else(|e| State::unknown(format!("{e:#}")))
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Manifest {
    entries: BTreeMap<PathBuf, State>,
    ignored: Vec<PathBuf>,
    // Only v2 ordinary-folder snapshots enumerate directories and bind the
    // manifest to the identity of the project's real root, not just its name.
    directories: Vec<PathBuf>,
    root_identity: Option<(u64, u64)>,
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
        let folded = path.to_string_lossy().to_lowercase();
        let aliases_existing = self
            .entries
            .keys()
            .chain(self.directories.iter())
            .any(|p| p != path && p.to_string_lossy().to_lowercase() == folded);
        let was_directory = self.directories.iter().any(|p| p == path);
        let unknown_ancestor = path.ancestors().skip(1).any(|p| {
            matches!(
                self.entries.get(p),
                Some(State::Unknown { .. } | State::Text { .. })
            ) || self.directories.iter().any(|dir| {
                dir != p
                    && dir.to_string_lossy().to_lowercase() == p.to_string_lossy().to_lowercase()
            })
        });
        if !self.new_paths_known
            || aliases_existing
            || was_directory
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
    let mut child = plain::git_command(root)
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
fn capture_git_manifest(
    root: &Path,
    extra: impl IntoIterator<Item = PathBuf>,
    prior_ignored: &[PathBuf],
) -> Result<Manifest> {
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
    let ignored: Vec<_> = ignored.unwrap_or_default().into_iter().collect();
    let excluded: BTreeSet<_> = ignored
        .iter()
        .chain(prior_ignored)
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    let mut entries = BTreeMap::new();
    let mut bytes = 0usize;
    let volume = plain::capture_volume(root)?;
    for path in paths {
        let state = if sensitive(&path) {
            State::unknown(SENSITIVE_REASON)
        } else if path
            .ancestors()
            .any(|p| excluded.contains(&p.to_string_lossy().to_lowercase()))
        {
            State::unknown("此前或当前被忽略，不记录内容")
        } else {
            plain::capture_observation(root, &path, volume, MAX_TEXT)
                .unwrap_or_else(|e| State::unknown(format!("{e:#}")))
        };
        bytes += state
            .text()
            .map(str::len)
            .or_else(|| {
                state
                    .observation()
                    .filter(|item| item.digest.is_some())
                    .map(|item| item.bytes as usize)
            })
            .unwrap_or(0);
        ensure!(bytes <= MAX_MANIFEST, "快照超出 32 MB 内容读取限制");
        entries.insert(path, state);
    }
    Ok(Manifest {
        entries,
        ignored,
        new_paths_known,
        ..Manifest::default()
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
        let (version, before) = match plain::kind(&root)? {
            plain::Kind::Git => (1, capture_git_manifest(&root, [], &[])?),
            plain::Kind::Plain => (2, plain::manifest(&root, &[])?),
        };
        let snap = Self {
            project: root,
            version,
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
            ensure!(matches!(snap.version, 1 | 2), "不支持的快照版本");
            if snap.version == 2 {
                let root_identity = snap
                    .before
                    .root_identity
                    .context("普通目录快照缺少根身份")?;
                ensure!(
                    snap.after
                        .as_ref()
                        .is_none_or(|a| a.root_identity == Some(root_identity)),
                    "普通目录快照根身份不一致"
                );
            }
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
            snap.before.entries.len() + snap.before.directories.len() + snap.before.ignored.len()
                <= if snap.version == 2 {
                    MAX_ENTRIES
                } else {
                    usize::MAX
                }
                && snap.before.entries.len() <= MAX_ENTRIES
                && snap
                    .after
                    .as_ref()
                    .is_none_or(|a| a.entries.len() <= MAX_ENTRIES
                        && (snap.version != 2
                            || a.entries.len() + a.directories.len() + a.ignored.len()
                                <= MAX_ENTRIES)),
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
    fn capture_after(&self) -> Result<Manifest> {
        let kind = plain::kind(&self.project)?;
        if self.version == 2 {
            ensure!(
                kind == plain::Kind::Plain,
                "普通目录在任务期间变为 Git 仓库，不能自动恢复"
            );
            plain::manifest(&self.project, &[&self.before])
        } else {
            ensure!(
                kind == plain::Kind::Git,
                "Git 工作树在任务期间改变，不能自动恢复"
            );
            capture_git_manifest(
                &self.project,
                self.before.entries.keys().cloned(),
                &self.before.ignored,
            )
        }
    }
    pub fn finish(root: &Path, dir: &Path, id: &str) -> Result<()> {
        let dir = store_dir(dir)?;
        let mut snap = Self::load(root, &dir, id)?;
        if snap.after.is_some() || snap.invalid_reason.is_some() {
            return Ok(());
        }
        match snap.capture_after() {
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
            (State::Missing, after) if after.observation().is_some() => "新增（仅查看）",
            (before, State::Missing) if before.observation().is_some() => "删除（仅查看）",
            (before, after) if before.observation().is_some() || after.observation().is_some() => {
                "元数据/摘要变化"
            }
            _ => "范围变化/未记录",
        }
    }
    pub fn metadata_summary(&self) -> Option<String> {
        (self.before.observation().is_some() || self.after.observation().is_some()).then(|| {
            format!(
                "任务前：{}；任务后：{}",
                self.before.review_description(),
                self.after.review_description()
            )
        })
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

// Only immutable snapshot text participates in diffs. Native line comparison
// avoids requiring Git (or writing another plaintext copy to a temporary
// directory). LF token boundaries match the review viewer; CRLF is preserved.
const DIFF_LINE_LIMIT: usize = 150_000;
const DIFF_FILE_TIME: Duration = Duration::from_millis(750);
const DIFF_REVIEW_TIME: Duration = Duration::from_secs(8);

fn native_diff(
    before: &str,
    after: &str,
    deadline: Instant,
    include_patch: bool,
) -> Result<((usize, usize), Option<String>)> {
    use similar::{Algorithm, ChangeTag, TextDiff};
    let old: Vec<_> = before
        .split_inclusive('\n')
        .take(DIFF_LINE_LIMIT + 1)
        .collect();
    let new: Vec<_> = after
        .split_inclusive('\n')
        .take(DIFF_LINE_LIMIT + 1)
        .collect();
    ensure!(
        old.len().saturating_add(new.len()) <= DIFF_LINE_LIMIT,
        "单文件差异行数超限，请分段审查；恢复仍使用完整快照"
    );
    ensure!(Instant::now() < deadline, "已达到差异计算时限");
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .deadline(deadline)
        .newline_terminated(true)
        .diff_slices(&old, &new);
    // similar can return an approximate edit script after its deadline.
    // Reject that result rather than advertise approximate counts as accurate.
    ensure!(Instant::now() < deadline, "差异计算超时，未显示不完整统计");
    let mut counts = (0usize, 0usize);
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => counts.0 += 1,
            ChangeTag::Delete => counts.1 += 1,
            ChangeTag::Equal => {}
        }
    }
    let patch = include_patch.then(|| diff.unified_diff().context_radius(3).to_string());
    ensure!(Instant::now() < deadline, "差异生成超时，未显示不完整统计");
    Ok((counts, patch))
}

fn count_changes(changes: &mut [Change]) -> Result<()> {
    let deadline = Instant::now() + DIFF_REVIEW_TIME;
    for change in changes.iter_mut() {
        if !change.before.restorable() || !change.after.restorable() {
            continue;
        }
        if change.before.text() == change.after.text() {
            change.counts = Some((0, 0));
            continue;
        }
        let (counts, _) = native_diff(
            change.before.text().unwrap_or_default(),
            change.after.text().unwrap_or_default(),
            deadline.min(Instant::now() + DIFF_FILE_TIME),
            false,
        )?;
        change.counts = Some(counts);
    }
    Ok(())
}
pub fn patch(change: &Change) -> Result<String> {
    if !change.before.restorable() || !change.after.restorable() {
        return Ok(format!(
            "无法生成完整差异。任务前：{}；任务后：{}",
            change.before.review_description(),
            change.after.review_description()
        ));
    }
    let (_, raw) = native_diff(
        change.before.text().unwrap_or_default(),
        change.after.text().unwrap_or_default(),
        Instant::now() + DIFF_FILE_TIME,
        true,
    )?;
    let raw = raw.context("缺少差异显示")?;
    // Display paths cannot inject hunk markers, even if a Unix filename
    // contains tabs or newlines. Native comparison uses only text contents.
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
    plain_folder: bool,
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
            plain_folder: false,
        }
    }
    pub fn load(root: &Path, dir: &Path, id: &str) -> Result<Self> {
        let snapshot_dir = store_dir(dir)?;
        let snap = Snapshot::load(root, &snapshot_dir, id)?;
        let mut completed = snap.after.is_some() && snap.invalid_reason.is_none();
        // Pending and legacy records are read-only comparisons with the live
        // worktree, never auto-recovery sources.
        let live;
        let after = match &snap.after {
            Some(after) => after,
            None => {
                live = snap.capture_after()?;
                &live
            }
        };
        let mut scope_error = None;
        // For a completed ordinary-folder review, use one bounded scan with
        // the original and final exclusions. Never open now-ignored paths by
        // simply reading the recorded filename.
        let current_plain = if snap.version == 2 && completed {
            let result = (|| {
                ensure!(
                    plain::kind(&snap.project)? == plain::Kind::Plain,
                    "项目不再是普通目录"
                );
                plain::manifest(&snap.project, &[&snap.before, after])
            })();
            match result {
                Ok(manifest) => Some(manifest),
                Err(e) => {
                    completed = false;
                    scope_error = Some(format!("{e:#}"));
                    None
                }
            }
        } else {
            None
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
            if !valid(&path) || sensitive(&path) {
                continue;
            }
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
            if let Some(current) = &current_plain {
                let state = current.state(&change.path);
                change.current =
                    if !completed || !change.before.restorable() || !change.after.restorable() {
                        Current::ReadOnly
                    } else if state == change.before {
                        Current::Restored
                    } else if state == change.after {
                        Current::Ready
                    } else if state.restorable() {
                        Current::Conflict
                    } else {
                        Current::ReadOnly
                    };
            } else {
                change.refresh(&snap.project, completed);
            }
            changes.push(change);
        }
        let diff_error = count_changes(&mut changes).err();
        if diff_error.is_some() {
            for change in &mut changes {
                change.counts = None;
            }
        }
        let mut notice = if completed {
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
        if snap.version == 2 {
            notice.push_str(" 普通目录忽略规则、隐私/隐藏目录、链接和非普通文件不参与恢复。");
        }
        let unknown_count = snap
            .before
            .entries
            .iter()
            .chain(after.entries.iter())
            .filter(|(p, st)| valid(p) && !sensitive(p) && !st.restorable())
            .count();
        if unknown_count > 0 {
            notice.push_str(&format!(" 前后共有 {unknown_count} 项非完整文本记录（同一路径可能计两次）。二进制摘要或大文件元数据仅供查看；相同元数据不证明内容未改变。未记录范围不能判断变更，也不能恢复。"));
        }

        if let Some(error) = scope_error {
            notice.push_str(&format!(" 当前目录无法安全验证，仅供查看：{error}"));
        }
        if diff_error.is_some() {
            notice.push_str(" Git 差异统计不可用，行数未计算；两侧已记录文本仍保留。");
        }
        Ok(Self {
            id: id.to_owned(),
            snapshot_dir,
            project: snap.project,
            changes,
            recorded: snap.before.entries.len(),
            completed,
            notice,
            plain_folder: snap.version == 2,
        })
    }
    /// Line links are deliberately narrower than current-file browsing.
    /// A read-only/conflicted review cannot claim historical coordinates.
    pub fn can_locate(&self, path: &Path) -> bool {
        self.completed
            && self
                .changes
                .iter()
                .any(|c| c.path == path && c.current == Current::Ready && c.after.text().is_some())
    }
    pub fn navigation_text(&self, path: &Path) -> Result<&str> {
        ensure!(
            self.can_locate(path),
            "此差异只读或已冲突，不能定位历史行号"
        );
        let expected = self
            .changes
            .iter()
            .find(|c| c.path == path)
            .and_then(|c| c.after.text())
            .context("此差异没有新版本文本")?;
        if self.plain_folder {
            // Re-evaluate ordinary-folder exclusions and safe ancestor/handle
            // checks before reading any formerly recorded path. No recovery
            // or writes are invoked; only the existing scoped-read helper.
            let current = plain::read_recovery(&self.project, path)?;
            ensure!(
                current.text() == Some(expected),
                "当前磁盘内容与差异的新版本不一致"
            );
        }
        Ok(expected)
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionDirection {
    Restore,
    Reapply,
}
impl RevisionDirection {
    pub fn eligible(self, current: Current) -> bool {
        matches!(
            (self, current),
            (Self::Restore, Current::Ready) | (Self::Reapply, Current::Restored)
        )
    }
    fn states(self, change: &Change) -> (&State, &State) {
        match self {
            Self::Restore => (&change.after, &change.before),
            Self::Reapply => (&change.before, &change.after),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Restore => "恢复",
            Self::Reapply => "重新应用",
        }
    }
}
#[derive(Serialize)]
struct Backup<'a> {
    project: &'a Path,
    snapshot: &'a str,
    direction: RevisionDirection,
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
fn recovery_state(project: &Path, path: &Path, plain_folder: bool) -> Result<State> {
    if plain_folder {
        plain::read_recovery(project, path)
    } else {
        read_state(project, path)
    }
}
// A damaged local snapshot must not turn an otherwise safe text recovery
// into an oversized/binary write, or apply an invalid mode and fail only
// after overwriting the current file.
fn validate_revision_state(state: &State) -> Result<()> {
    match state {
        State::Missing => Ok(()),
        State::Text { contents, mode } => {
            ensure!(
                contents.len() as u64 <= MAX_TEXT && !contents.contains('\0'),
                "快照文本无效、含二进制内容或超出 2 MB"
            );
            #[cfg(unix)]
            ensure!(
                mode.unix
                    .is_some_and(|bits| bits <= 0o777 && (bits & 0o222 == 0) == mode.readonly),
                "快照文件权限记录无效"
            );
            #[cfg(not(unix))]
            ensure!(mode.unix.is_none(), "快照文件权限记录不适用于当前平台");
            Ok(())
        }
        State::Unknown { .. } => bail!("快照没有完整文本或不存在状态"),
    }
}
// Exact expected state includes both file bytes and recorded mode (or proven
// absence). Both directions use the same checked target, no-clobber creation,
// repeated on-disk comparison, and post-write verification.
fn apply_one(
    project: &Path,
    path: &Path,
    expected: &State,
    target: &State,
    plain_folder: bool,
) -> Result<()> {
    let full = checked_target(project, path)?;
    ensure!(
        &recovery_state(project, path, plain_folder)? == expected,
        "文件在应用快照版本前已改变：{}",
        path.display()
    );
    match target {
        State::Missing => {
            checked_target(project, path)?;
            ensure!(
                &recovery_state(project, path, plain_folder)? == expected,
                "文件已改变"
            );
            fs::remove_file(&full)?;
        }
        State::Text { contents, mode } => {
            create_parents(project, path)?;
            checked_target(project, path)?;
            let mut temp = tempfile::NamedTempFile::new_in(full.parent().context("无父目录")?)?;
            temp.write_all(contents.as_bytes())?;
            mode.apply(temp.as_file())?;
            temp.as_file().sync_all()?;
            ensure!(
                checked_target(project, path)? == full
                    && &recovery_state(project, path, plain_folder)? == expected,
                "文件在应用快照版本前已改变"
            );
            if matches!(expected, State::Missing) {
                temp.persist_noclobber(&full)?;
            } else {
                temp.persist(&full)?;
            }
        }
        State::Unknown { .. } => bail!("目标内容未记录"),
    }
    ensure!(
        &recovery_state(project, path, plain_folder)? == target,
        "快照版本写入后校验失败：{}",
        path.display()
    );
    Ok(())
}
pub fn recover(data: &ReviewData, paths: &[PathBuf], backup_dir: &Path) -> Result<PathBuf> {
    change_version(data, paths, backup_dir, RevisionDirection::Restore)
}
/// Explicitly reapply only the reviewed recorded end-of-turn state. It is not
/// a command rerun and never uses an arbitrary backup file as write authority.
pub fn reapply(data: &ReviewData, paths: &[PathBuf], backup_dir: &Path) -> Result<PathBuf> {
    ensure!(paths.len() == 1, "每次仅可重新应用一个已审查文件");
    change_version(data, paths, backup_dir, RevisionDirection::Reapply)
}
fn change_version(
    data: &ReviewData,
    paths: &[PathBuf],
    backup_dir: &Path,
    direction: RevisionDirection,
) -> Result<PathBuf> {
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
    let plain_folder = authority.version == 2;
    let current_plain = if plain_folder {
        ensure!(
            plain::kind(&data.project)? == plain::Kind::Plain,
            "项目不再是普通目录，不能恢复"
        );
        Some(plain::manifest(&data.project, &[&authority.before, post])?)
    } else {
        ensure!(
            plain::kind(&data.project)? == plain::Kind::Git,
            "项目不再是 Git 工作树，不能应用快照版本"
        );
        None
    };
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
            change.before.restorable()
                && change.after.restorable()
                && change.before != change.after,
            "文件没有完整快照：{}",
            path.display()
        );
        ensure!(
            authority.before.state(path) == change.before && post.state(path) == change.after,
            "快照内容已变更，请重新打开差异：{}",
            path.display()
        );
        let (expected, target) = direction.states(change);
        validate_revision_state(expected)?;
        validate_revision_state(target)?;
        ensure!(
            if let Some(current) = &current_plain {
                &current.state(path) == expected
            } else {
                &read_state(&data.project, path)? == expected
            },
            "文件已被其他任务或程序修改，未写入任何文件：{}",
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
        direction,
        files: changes
            .iter()
            .map(|c| {
                let (expected, target) = direction.states(c);
                (c.path.as_path(), expected, target)
            })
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
            let (expected, target) = direction.states(change);
            apply_one(&data.project, &change.path, expected, target, plain_folder)
        })();
        if let Err(e) = result {
            bail!(
                "{}在第 {} 项停止（前 {} 项已处理）。为避免覆盖外部修改，不继续写入。\n备份：{}\n{e:#}",
                direction.label(),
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

    fn ordinary() -> (tempfile::TempDir, PathBuf, PathBuf) {
        // Some development sandboxes expose synthetic .git markers in the
        // default temporary directory. Test in a proved ordinary filesystem
        // instead of relaxing the real production ancestor check.
        #[allow(unused_mut)]
        let mut candidates = vec![std::env::temp_dir()];
        #[cfg(target_os = "linux")]
        {
            let path = PathBuf::from("/dev/shm");
            if path.is_dir() {
                candidates.push(path);
            }
        }
        let mut diagnostics = Vec::new();
        for candidate in candidates {
            let Ok(temp) = tempfile::tempdir_in(candidate) else {
                continue;
            };
            let root = temp.path().join("work");
            let store = temp.path().join("snapshots");
            fs::create_dir(&root).unwrap();
            let root = root.canonicalize().unwrap();
            match plain::kind(&root) {
                Ok(plain::Kind::Plain) => return (temp, root, store),
                other => diagnostics.push(format!("{other:?}")),
            }
        }
        panic!("无法创建真实非 Git 测试目录: {diagnostics:?}");
    }
    #[test]
    fn native_line_diff_counts_and_patch_are_bounded() {
        let (counts, patch) = native_diff(
            "same\r\nold\r\nlast",
            "same\r\nnew\r\nmore\r\nlast\n",
            Instant::now() + Duration::from_secs(2),
            true,
        )
        .unwrap();
        assert_eq!(counts, (3, 2));
        let patch = patch.unwrap();
        assert!(patch.contains("-old\r\n") && patch.contains("+new\r\n"));
        assert!(patch.contains("\\ No newline at end of file"));
        assert!(native_diff("a", "b", Instant::now(), true).is_err());
        let too_many = "x\n".repeat(DIFF_LINE_LIMIT + 1);
        assert!(
            native_diff(
                &too_many,
                "",
                Instant::now() + Duration::from_secs(2),
                false
            )
            .is_err()
        );
    }

    // Test the actual production path in a separate fresh process whose PATH
    // has no Git. Never mutate process-global PATH in the concurrent suite.
    #[test]
    fn ordinary_snapshot_without_git_process() {
        let empty_path = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "timeline::snapshot::tests::ordinary_snapshot_no_git_child",
                "--nocapture",
            ])
            .env("PATH", empty_path.path())
            .env("OMP_STUDIO_TEST_NO_GIT_CHILD", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("NO_GIT_SNAPSHOT_PASS"),
            "isolated child was not actually executed"
        );
    }

    #[test]
    fn ordinary_snapshot_no_git_child() {
        if std::env::var_os("OMP_STUDIO_TEST_NO_GIT_CHILD").is_none() {
            return;
        }
        let (temp, root, store) = ordinary();
        let error = plain::git_command(&root)
            .arg("--version")
            .output()
            .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        fs::write(root.join("code.txt"), "one\nold\n").unwrap();
        fs::write(root.join("gone.txt"), "gone\n").unwrap();
        fs::write(root.join(".env"), "do not snapshot").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(root.join("code.txt"), "one\nnew\n").unwrap();
        fs::remove_file(root.join("gone.txt")).unwrap();
        fs::write(root.join("added.txt"), "added\n").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        assert!(review.completed);
        assert_eq!(review.counts(), (3, 2, 2));
        let changed = review
            .changes
            .iter()
            .find(|v| v.path == Path::new("code.txt"))
            .unwrap();
        let text = patch(changed).unwrap();
        assert!(text.contains("-old") && text.contains("+new"));
        let paths: Vec<_> = review.changes.iter().map(|v| v.path.clone()).collect();
        assert!(!paths.contains(&PathBuf::from(".env")));
        let backup = recover(&review, &paths, &temp.path().join("backup")).unwrap();
        assert!(backup.is_file());
        assert_eq!(
            fs::read_to_string(root.join("code.txt")).unwrap(),
            "one\nold\n"
        );
        assert_eq!(fs::read_to_string(root.join("gone.txt")).unwrap(), "gone\n");
        assert!(!root.join("added.txt").exists());
        assert_eq!(
            fs::read_to_string(root.join(".env")).unwrap(),
            "do not snapshot"
        );
        fs::write(root.join(".git"), "broken git reference").unwrap();
        assert!(plain::kind(&root).is_err());
        fs::remove_file(root.join(".git")).unwrap();
        fs::create_dir(root.join("objects")).unwrap();
        fs::create_dir(root.join("refs")).unwrap();
        assert!(plain::kind(&root).is_err());
        fs::remove_dir_all(root.join("objects")).unwrap();
        fs::remove_dir_all(root.join("refs")).unwrap();
        fs::create_dir(root.join("nested")).unwrap();
        fs::write(root.join("nested/.git"), "nested invalid metadata").unwrap();
        assert!(Snapshot::capture(&root, &store).is_err());
        println!("NO_GIT_SNAPSHOT_PASS");
    }

    #[test]
    fn ordinary_folder_real_capture_diff_conflict_and_recovery() {
        let (temp, root, store) = ordinary();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/change"), "before\n").unwrap();
        fs::write(root.join("delete"), "deleted\n").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        assert_eq!(Snapshot::load(&root, &store, &id).unwrap().version, 2);
        fs::write(root.join("src/change"), "after\nnext\n").unwrap();
        fs::remove_file(root.join("delete")).unwrap();
        fs::write(root.join("src/new"), "new\n").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        assert!(review.completed);
        assert_eq!(review.counts(), (3, 3, 2));
        assert!(review.changes.iter().all(|c| c.current == Current::Ready));
        let changed = review
            .changes
            .iter()
            .find(|c| c.path == Path::new("src/change"))
            .unwrap();
        assert!(patch(changed).unwrap().contains("-before"));
        // User changed one file after review: whole requested batch stops.
        fs::write(root.join("src/change"), "user later\n").unwrap();
        let paths: Vec<_> = review.changes.iter().map(|c| c.path.clone()).collect();
        let backup = temp.path().join("backup");
        assert!(recover(&review, &paths, &backup).is_err());
        assert!(!backup.exists());
        assert!(root.join("src/new").exists());
        assert!(!root.join("delete").exists());
        fs::write(root.join("src/change"), "after\nnext\n").unwrap();
        let backup_path = recover(&review, &paths, &backup).unwrap();
        assert!(backup_path.is_file());
        assert_eq!(
            fs::read_to_string(root.join("src/change")).unwrap(),
            "before\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("delete")).unwrap(),
            "deleted\n"
        );
        assert!(!root.join("src/new").exists());
    }
    #[test]
    fn ordinary_ignore_rules_and_prior_exclusions_are_never_read_or_restored() {
        let (temp, root, store) = ordinary();
        fs::create_dir_all(root.join("private")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join(".gitignore"), "private/\n*.tmp\n!keep.tmp\n").unwrap();
        fs::write(root.join("src/.gitignore"), "hidden.txt\n").unwrap();
        fs::write(root.join(".ignore"), "local.txt\n").unwrap();
        for path in [
            "private/data",
            "demo.tmp",
            "src/hidden.txt",
            "local.txt",
            ".env",
            "credentials.json",
        ] {
            fs::write(root.join(path), "SNAPSHOT_SECRET_DO_NOT_STORE").unwrap();
        }
        fs::write(root.join("keep.tmp"), "hello").unwrap();
        fs::write(root.join("src/visible"), "before").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        let pending = fs::read_to_string(store.join(format!("{id}.pending"))).unwrap();
        assert!(!pending.contains("SNAPSHOT_SECRET_DO_NOT_STORE"));
        let before = Snapshot::load(&root, &store, &id).unwrap();
        assert!(before.before.entries.contains_key(Path::new("keep.tmp")));
        assert!(matches!(
            before.before.state(Path::new("private/future")),
            State::Unknown { .. }
        ));
        // The turn removes original ignore rules; the previous excluded
        // paths stay excluded even when visible now.
        fs::write(root.join(".gitignore"), "src/visible\n").unwrap();
        fs::write(root.join("src/.gitignore"), "").unwrap();
        fs::write(root.join(".ignore"), "").unwrap();
        fs::write(root.join("private/new"), "SNAPSHOT_SECRET_DO_NOT_STORE").unwrap();
        fs::write(root.join("src/visible"), "SNAPSHOT_SECRET_DO_NOT_STORE").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let bytes = fs::read_to_string(store.join(&id)).unwrap();
        assert!(!bytes.contains("SNAPSHOT_SECRET_DO_NOT_STORE"));
        let review = ReviewData::load(&root, &store, &id).unwrap();
        let visible = review
            .changes
            .iter()
            .find(|c| c.path == Path::new("src/visible"))
            .unwrap();
        assert_eq!(visible.current, Current::ReadOnly);
        assert!(
            recover(
                &review,
                &[visible.path.clone()],
                &temp.path().join("backup")
            )
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(root.join("private/data")).unwrap(),
            "SNAPSHOT_SECRET_DO_NOT_STORE"
        );
    }
    #[test]
    fn ordinary_directory_identity_and_scope_changes_fail_closed() {
        let (temp, root, store) = ordinary();
        fs::create_dir(root.join("empty")).unwrap();
        fs::write(root.join("old"), "before").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::remove_dir(root.join("empty")).unwrap();
        fs::write(root.join("empty"), "file in place of directory").unwrap();
        fs::write(root.join("old"), "after").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        let change = review
            .changes
            .iter()
            .find(|c| c.path == Path::new("empty"))
            .unwrap();
        assert_eq!(change.current, Current::ReadOnly);
        // Newly ignored text must not be read by recovery preflight.
        fs::write(root.join(".gitignore"), "old\n").unwrap();
        assert!(
            recover(
                &review,
                &[PathBuf::from("old")],
                &temp.path().join("backup")
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(root.join("old")).unwrap(), "after");
        fs::rename(&root, temp.path().join("previous")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("old"), "after").unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        assert!(!review.completed);
        assert_eq!(fs::read_to_string(root.join("old")).unwrap(), "after");
    }
    #[test]
    fn ordinary_git_ancestor_corrupt_metadata_and_nested_repository_are_not_plain() {
        let (_temp, root, store) = ordinary();
        fs::create_dir(root.join("nested")).unwrap();
        fs::write(root.join("nested/.git"), "invalid worktree marker").unwrap();
        fs::write(root.join("nested/secret"), "never scan nested").unwrap();
        assert!(Snapshot::capture(&root, &store).is_err());
        assert_eq!(fs::read_dir(&store).unwrap().count(), 0);
        fs::remove_dir_all(root.join("nested")).unwrap();
        fs::write(root.join(".git"), "invalid").unwrap();
        assert!(Snapshot::capture(&root, &store).is_err());
        fs::remove_file(root.join(".git")).unwrap();
        crate::workspace::git(&root, &["init"]).unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        assert!(plain::kind(&root.join("sub")).is_err());
        assert_eq!(plain::kind(&root).unwrap(), plain::Kind::Git);
    }
    #[cfg(unix)]
    #[test]
    fn ordinary_link_and_hardlink_contents_are_excluded() {
        let (temp, root, store) = ordinary();
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("secret"), "OUTSIDE_SECRET_DO_NOT_STORE").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), root.join("file-link")).unwrap();
        fs::hard_link(outside.join("secret"), root.join("hard-link")).unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        let pending = fs::read_to_string(store.join(format!("{id}.pending"))).unwrap();
        assert!(!pending.contains("OUTSIDE_SECRET_DO_NOT_STORE"));
        let snap = Snapshot::load(&root, &store, &id).unwrap();
        assert!(matches!(
            snap.before.state(Path::new("link/secret")),
            State::Unknown { .. }
        ));
        assert!(matches!(
            snap.before.state(Path::new("hard-link")),
            State::Unknown { .. }
        ));
        fs::write(root.join(".gitignore"), "").unwrap();
        fs::remove_file(root.join(".gitignore")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), root.join(".gitignore")).unwrap();
        assert!(Snapshot::capture(&root, &store).is_err());
        assert_eq!(
            fs::read_to_string(outside.join("secret")).unwrap(),
            "OUTSIDE_SECRET_DO_NOT_STORE"
        );
    }
    #[test]
    fn ordinary_limits_refuse_instead_of_silent_partial_capture() {
        let (_temp, root, store) = ordinary();
        // A normal file < MAX_TEXT can still exceed the aggregate read cap.
        let text = vec![b'x'; (MAX_TEXT - 1) as usize];
        for n in 0..17 {
            fs::write(root.join(format!("large{n}")), &text).unwrap();
        }
        assert!(
            Snapshot::capture(&root, &store)
                .unwrap_err()
                .to_string()
                .contains("32 MB")
        );
        for n in 0..17 {
            fs::remove_file(root.join(format!("large{n}"))).unwrap();
        }
        for n in 0..=MAX_ENTRIES {
            fs::write(root.join(format!("f{n}")), b"").unwrap();
        }
        assert!(Snapshot::capture(&root, &store).is_err());
        assert_eq!(fs::read_dir(&store).unwrap().count(), 0);
    }
    fn repo() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("work");
        let store = temp.path().join("snapshots");
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        crate::workspace::git(&root, &["init"]).unwrap();
        (temp, root, store)
    }
    fn assert_nontext_observations(temp: &tempfile::TempDir, root: &Path, store: &Path) {
        fs::write(root.join("binary.dat"), b"A\0B").unwrap();
        fs::write(root.join("untouched.dat"), b"UNCHANGED\0DATA").unwrap();
        fs::write(root.join("removed.dat"), b"R\0M").unwrap();
        let large = File::create(root.join("large.dat")).unwrap();
        large.set_len(MAX_TEXT + 1).unwrap();
        fs::write(root.join(".env"), "SYNTHETIC_PRIVATE_TEST").unwrap();
        let id = Snapshot::capture(root, store).unwrap();
        fs::write(root.join("binary.dat"), b"C\0D").unwrap(); // same length; digest differs
        fs::write(root.join("new.dat"), b"N\0W").unwrap();
        fs::remove_file(root.join("removed.dat")).unwrap();
        File::options()
            .write(true)
            .open(root.join("large.dat"))
            .unwrap()
            .set_len(MAX_TEXT + 2)
            .unwrap();
        fs::write(root.join(".env"), "SYNTHETIC_PRIVATE_TEST_CHANGED").unwrap();
        Snapshot::finish(root, store, &id).unwrap();
        let review = ReviewData::load(root, store, &id).unwrap();
        assert!(review.completed);
        assert_eq!(review.changes.len(), 4);
        for name in ["binary.dat", "large.dat", "new.dat", "removed.dat"] {
            let c = review
                .changes
                .iter()
                .find(|c| c.path == Path::new(name))
                .unwrap();
            assert_eq!(c.current, Current::ReadOnly);
            assert!(c.counts.is_none());
            assert!(!c.before.restorable() || !c.after.restorable());
            let summary = patch(c).unwrap();
            assert!(summary.contains("不可恢复") && summary.contains("字节"));
            assert!(recover(&review, &[c.path.clone()], &temp.path().join("backup")).is_err());
            assert!(reapply(&review, &[c.path.clone()], &temp.path().join("backup")).is_err());
        }
        assert!(!temp.path().join("backup").exists());
        assert!(review.notice.contains("相同元数据不证明"));
        assert!(review.changes.iter().all(|c| c.path != Path::new(".env")));
        let persisted = fs::read_to_string(store.join(&id)).unwrap();
        assert!(!persisted.contains("SYNTHETIC_PRIVATE_TEST"));
        assert!(!persisted.contains("UNCHANGED"));
        assert_eq!(fs::read(root.join("binary.dat")).unwrap(), b"C\0D");
        let snap = Snapshot::load(root, store, &id).unwrap();
        let before = snap.before.state(Path::new("large.dat"));
        assert!(
            before
                .observation()
                .is_some_and(|info| info.digest.is_none() && info.bytes == MAX_TEXT + 1)
        );
        let before = snap.before.state(Path::new("binary.dat"));
        let after = snap.after.unwrap().state(Path::new("binary.dat"));
        assert_ne!(
            before.observation().unwrap().digest,
            after.observation().unwrap().digest
        );
    }
    #[test]
    fn ordinary_nontext_observations_are_read_only() {
        let (temp, root, store) = ordinary();
        assert_nontext_observations(&temp, &root, &store);
    }
    #[test]
    fn git_nontext_observations_are_read_only() {
        let (temp, root, store) = repo();
        assert_nontext_observations(&temp, &root, &store);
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
    fn reapply_exact_task_versions_in_git_and_ordinary_projects() {
        for ordinary_project in [false, true] {
            let (temp, root, store) = if ordinary_project { ordinary() } else { repo() };
            fs::write(root.join("modified"), "my preexisting edit\n").unwrap();
            fs::write(root.join("deleted"), "my original file\n").unwrap();
            fs::write(root.join("untouched"), "unrelated user content\n").unwrap();
            if !ordinary_project {
                crate::workspace::git(&root, &["add", "."]).unwrap();
            }
            let id = Snapshot::capture(&root, &store).unwrap();
            fs::write(root.join("modified"), "recorded task end\n").unwrap();
            fs::remove_file(root.join("deleted")).unwrap();
            fs::write(root.join("added"), "recorded added text\n").unwrap();
            Snapshot::finish(&root, &store, &id).unwrap();
            let review = ReviewData::load(&root, &store, &id).unwrap();
            let paths = review
                .changes
                .iter()
                .map(|c| c.path.clone())
                .collect::<Vec<_>>();
            assert_eq!(paths.len(), 3);
            let backup = temp.path().join("backup");
            let prior = recover(&review, &paths, &backup).unwrap();
            assert!(prior.is_file());
            let restored = ReviewData::load(&root, &store, &id).unwrap();
            assert!(
                restored
                    .changes
                    .iter()
                    .all(|c| c.current == Current::Restored)
            );
            assert!(
                restored
                    .changes
                    .iter()
                    .all(|c| RevisionDirection::Reapply.eligible(c.current))
            );

            // Reapply is one file at a time even if a caller bypasses the UI.
            assert!(reapply(&restored, &paths, &backup).is_err());
            // An external edit after the review was opened blocks the write.
            fs::write(root.join("modified"), "later user edit").unwrap();
            assert!(reapply(&restored, &[PathBuf::from("modified")], &backup).is_err());
            assert_eq!(fs::read_dir(&backup).unwrap().count(), 1);
            assert_eq!(
                fs::read_to_string(root.join("modified")).unwrap(),
                "later user edit"
            );
            assert!(!root.join("added").exists());
            assert_eq!(
                fs::read_to_string(root.join("deleted")).unwrap(),
                "my original file\n"
            );
            fs::write(root.join("modified"), "my preexisting edit\n").unwrap();
            // A newly created directory is not a proven missing file.
            fs::create_dir(root.join("added")).unwrap();
            assert!(reapply(&restored, &[PathBuf::from("added")], &backup).is_err());
            assert!(root.join("added").is_dir());
            fs::remove_dir(root.join("added")).unwrap();
            assert_eq!(fs::read_dir(&backup).unwrap().count(), 1);

            for path in &paths {
                let applied = reapply(&restored, std::slice::from_ref(path), &backup).unwrap();
                assert!(applied.is_file() && applied != prior);
                let recorded: serde_json::Value =
                    serde_json::from_slice(&fs::read(&applied).unwrap()).unwrap();
                assert_eq!(recorded["direction"], "reapply");
                let files = recorded["files"].as_array().unwrap();
                assert_eq!(files.len(), 1);
                if path == Path::new("modified") {
                    let entry = &files[0];
                    assert_eq!(entry[0], "modified");
                    assert_eq!(entry[1]["contents"], "my preexisting edit\n");
                    assert_eq!(entry[2]["contents"], "recorded task end\n");
                }
            }
            assert_eq!(
                fs::read_to_string(root.join("modified")).unwrap(),
                "recorded task end\n"
            );
            assert_eq!(
                fs::read_to_string(root.join("added")).unwrap(),
                "recorded added text\n"
            );
            assert!(!root.join("deleted").exists());
            assert_eq!(
                fs::read_to_string(root.join("untouched")).unwrap(),
                "unrelated user content\n"
            );
            let applied_review = ReviewData::load(&root, &store, &id).unwrap();
            assert!(
                applied_review
                    .changes
                    .iter()
                    .all(|c| c.current == Current::Ready)
            );
            assert!(reapply(&restored, &[PathBuf::from("modified")], &backup).is_err());
            assert_eq!(fs::read_dir(&backup).unwrap().count(), 4);

            // Recovery remains reversible, but an invalidated authority can
            // never be re-applied from a stale open review.
            recover(&applied_review, &paths, &backup).unwrap();
            let restored = ReviewData::load(&root, &store, &id).unwrap();
            Snapshot::invalidate(&root, &store, &id, "fixture overlap").unwrap();
            assert!(reapply(&restored, &[PathBuf::from("modified")], &backup).is_err());
            assert_eq!(fs::read_dir(&backup).unwrap().count(), 5);
            assert_eq!(
                fs::read_to_string(root.join("modified")).unwrap(),
                "my preexisting edit\n"
            );
            assert!(!root.join("added").exists());
        }
    }

    #[test]
    fn reapply_refuses_corrupt_snapshot_target_before_backup_or_write() {
        let (temp, root, store) = ordinary();
        let file = root.join("modified");
        fs::write(&file, "original").unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(&file, "recorded task result").unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        let paths = [PathBuf::from("modified")];
        let backup = temp.path().join("backup");
        recover(&review, &paths, &backup).unwrap();
        let authority = store.join(&id);
        let original = fs::read(&authority).unwrap();
        let mut corrupted: serde_json::Value = serde_json::from_slice(&original).unwrap();
        corrupted["after"]["entries"]["modified"]["contents"] =
            serde_json::Value::String("not valid\0text".into());
        fs::write(&authority, serde_json::to_vec(&corrupted).unwrap()).unwrap();
        let damaged = ReviewData::load(&root, &store, &id).unwrap();
        assert!(reapply(&damaged, &paths, &backup).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "original");
        assert_eq!(fs::read_dir(&backup).unwrap().count(), 1);
        let mut corrupt_mode: serde_json::Value = serde_json::from_slice(&original).unwrap();
        corrupt_mode["after"]["entries"]["modified"]["mode"]["unix"] = serde_json::json!(0o4755);
        fs::write(&authority, serde_json::to_vec(&corrupt_mode).unwrap()).unwrap();
        let damaged = ReviewData::load(&root, &store, &id).unwrap();
        assert!(reapply(&damaged, &paths, &backup).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "original");
        assert_eq!(fs::read_dir(&backup).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn reapply_refuses_later_mode_change_and_reapplies_recorded_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (temp, root, store) = ordinary();
        let file = root.join("script");
        fs::write(&file, "original").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        let id = Snapshot::capture(&root, &store).unwrap();
        fs::write(&file, "recorded").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        let paths = [PathBuf::from("script")];
        let backup = temp.path().join("backup");
        recover(&review, &paths, &backup).unwrap();
        let restored = ReviewData::load(&root, &store, &id).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(reapply(&restored, &paths, &backup).is_err());
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "original");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        reapply(&restored, &paths, &backup).unwrap();
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "recorded");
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
        assert!(
            !fs::read_to_string(store.join(&id))
                .unwrap()
                .contains("\"contents\":\"secret\"")
        );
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
        prepared.after = Some(
            capture_git_manifest(
                &root,
                prepared.before.entries.keys().cloned(),
                &prepared.before.ignored,
            )
            .unwrap(),
        );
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
