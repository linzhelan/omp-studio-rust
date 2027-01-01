use anyhow::{Context, Result, ensure};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

/// The saved layout uses logical pixels. Invalid on-disk values are clamped before use.
#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(default)]
pub struct LayoutPrefs {
    pub left_width: f32,
    pub right_width: f32,
    pub terminal_height: f32,
    pub left_collapsed: bool,
    pub right_visible: bool,
    pub terminal_visible: bool,
    pub right_changes: bool,
}
impl Default for LayoutPrefs {
    fn default() -> Self {
        Self {
            left_width: 228.,
            right_width: 280.,
            terminal_height: 215.,
            left_collapsed: false,
            right_visible: true,
            terminal_visible: false,
            right_changes: false,
        }
    }
}
impl LayoutPrefs {
    pub fn normalize(&mut self) {
        let defaults = Self::default();
        self.left_width = bounded(self.left_width, defaults.left_width, 190., 420.);
        self.right_width = bounded(self.right_width, defaults.right_width, 230., 470.);
        self.terminal_height = bounded(self.terminal_height, defaults.terminal_height, 150., 480.);
    }
}
fn bounded(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Store {
    pub checkpoints: bool,
    pub projects: Vec<PathBuf>,
    pub sessions: Vec<Session>,
    pub runtime: String,
    pub model: String,
    pub thinking: String,
    pub readonly: bool,
    /// When false, request OMP native always-ask mode (never auto-approve).
    pub follow_runtime_approval: bool,
    pub hosts: Vec<String>,
    pub bookmarks: Vec<String>,
    pub model_favorites: Vec<String>,
    pub pinned_projects: Vec<PathBuf>,
    pub folded_projects: Vec<PathBuf>,
    pub last_project: Option<PathBuf>,
    pub last_session: Option<String>,
    pub layout: LayoutPrefs,
}
impl Default for Store {
    fn default() -> Self {
        Self {
            checkpoints: true,
            projects: Vec::new(),
            sessions: Vec::new(),
            runtime: String::new(),
            model: String::new(),
            thinking: String::new(),
            readonly: true,
            follow_runtime_approval: false,
            hosts: Vec::new(),
            bookmarks: Vec::new(),
            model_favorites: Vec::new(),
            pinned_projects: Vec::new(),
            folded_projects: Vec::new(),
            last_project: None,
            last_session: None,
            layout: LayoutPrefs::default(),
        }
    }
}

#[derive(Default, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct Session {
    pub id: String,
    pub project: PathBuf,
    pub title: String,
    pub created: String,
    pub updated: String,
    pub favorite: bool,
    /// A tombstone keeps existing agent and detached-window indices stable.
    pub deleted: bool,
    pub messages: Vec<Message>,
    pub draft: String,
    pub popout_draft: String,
    pub archived: bool,
    pub readonly: bool,
    /// When false, request OMP native always-ask mode (never auto-approve).
    pub follow_runtime_approval: bool,
    pub model: String,
    pub thinking: String,
    pub tokens: u64,
    pub cost: f64,
    pub scheduled: Option<(i64, String)>,
}
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default)]
pub struct Message {
    pub snapshot: Option<String>,
    pub original_prompt: Option<String>,
    pub role: String,
    pub text: String,
    pub time: String,
    pub tokens: u64,
}

pub fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}
pub fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into()
}
impl Session {
    pub fn add(&mut self, role: &str, text: impl Into<String>) {
        let mut text = text.into();
        if text.len() > 200000 {
            text.truncate(text.floor_char_boundary(200000));
            text.push_str("\n… 已截短");
        }
        self.updated = now();
        self.messages.push(Message {
            snapshot: None,
            original_prompt: None,
            role: role.into(),
            text,
            time: self.updated.clone(),
            tokens: 0,
        });
    }
    pub fn last_activity(&self) -> &str {
        if self.updated.is_empty() {
            self.messages
                .last()
                .map(|m| m.time.as_str())
                .unwrap_or(&self.created)
        } else {
            &self.updated
        }
    }
    pub fn export(&self) -> String {
        self.messages
            .iter()
            .map(|m| format!("### {} · {}\n\n{}\n\n", m.role, m.time, m.text))
            .collect()
    }
}
pub fn home() -> PathBuf {
    std::env::var_os("OMP_STUDIO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("omp-studio-rust")
        })
}
pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("写入目标缺少父目录")?)?;
    file.write_all(data)?;
    if let Ok(meta) = path.metadata() {
        file.as_file().set_permissions(meta.permissions())?;
    }
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
/// Hold this lock for the lifetime of the Studio process. The OS releases it even after a crash.
pub fn acquire_store_lock(dir: &Path) -> Result<File> {
    fs::create_dir_all(dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("studio.lock"))?;
    lock.try_lock()
        .context("另一窗口进程正在使用本地数据，已暂停保存以保护会话")?;
    Ok(lock)
}
impl Store {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("studio.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let mut store: Self = serde_json::from_slice(&fs::read(path)?)?;
        store.layout.normalize();
        Ok(store)
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        atomic(&dir.join("studio.json"), &serde_json::to_vec(self)?)
    }
    pub fn visit(&mut self, p: PathBuf) {
        self.projects.retain(|old| *old != p);
        self.last_project = Some(p.clone());
        self.projects.insert(0, p);
    }
    pub fn grouped_projects(&self) -> Vec<&PathBuf> {
        let mut items: Vec<_> = self.projects.iter().collect();
        items.sort_by_key(|p| !self.pinned_projects.contains(p));
        items
    }
    pub fn toggle_pin(&mut self, project: &Path) {
        if let Some(i) = self.pinned_projects.iter().position(|p| p == project) {
            self.pinned_projects.remove(i);
        } else {
            self.pinned_projects.push(project.to_owned());
        }
    }
    pub fn toggle_fold(&mut self, project: &Path) {
        if let Some(i) = self.folded_projects.iter().position(|p| p == project) {
            self.folded_projects.remove(i);
        } else {
            self.folded_projects.push(project.to_owned());
        }
    }
    pub fn remove_recent(&mut self, project: &Path) {
        self.projects.retain(|p| p != project);
        self.pinned_projects.retain(|p| p != project);
        self.folded_projects.retain(|p| p != project);
        if self.last_project.as_deref() == Some(project) {
            self.last_project = None;
        }
        // Sessions are deliberately retained in history.
    }
    pub fn session_order(&self, project: Option<&Path>, archived: bool) -> Vec<usize> {
        let mut indices: Vec<_> = self
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                !s.deleted && s.archived == archived && project.is_none_or(|p| s.project == p)
            })
            .map(|(i, _)| i)
            .collect();
        indices.sort_by(|a, b| {
            let a_session = &self.sessions[*a];
            let b_session = &self.sessions[*b];
            b_session
                .favorite
                .cmp(&a_session.favorite)
                .then_with(|| b_session.last_activity().cmp(a_session.last_activity()))
                .then_with(|| b.cmp(a))
        });
        indices
    }
    pub fn restore_session(&self, project: &Path) -> Option<usize> {
        let id = self.last_session.as_ref()?;
        self.sessions
            .iter()
            .position(|s| &s.id == id && !s.deleted && !s.archived && s.project == project)
    }
    pub fn create(&mut self, path: &Path) -> usize {
        self.sessions.push(Session {
            id: Uuid::new_v4().to_string(),
            project: path.to_owned(),
            title: "新对话".into(),
            created: now(),
            updated: now(),
            readonly: self.readonly,
            follow_runtime_approval: self.follow_runtime_approval,
            model: self.model.clone(),
            thinking: self.thinking.clone(),
            ..Default::default()
        });
        self.sessions.len() - 1
    }
}

const MAX_DOCUMENT_BYTES: u64 = 2_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileStamp {
    bytes: u64,
    modified: Option<SystemTime>,
}
impl FileStamp {
    fn new(meta: &fs::Metadata) -> Self {
        Self {
            bytes: meta.len(),
            modified: meta.modified().ok(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiskState {
    Current,
    Changed,
    Missing,
    Unreadable,
}
impl DiskState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Current => "",
            Self::Changed => "磁盘内容已修改",
            Self::Missing => "磁盘文件已删除",
            Self::Unreadable => "磁盘文件不可读取或路径已变化",
        }
    }
}

/// 只用于非破坏性的外部变更提示。保存仍然逐字核对原始内容，不能以哈希替代冲突校验。
#[derive(Clone, Debug)]
pub struct FileWatch {
    pub root: PathBuf,
    pub path: PathBuf,
    pub revision: Uuid,
    baseline: u64,
    last_seen: Option<FileStamp>,
    pub state: DiskState,
}
impl FileWatch {
    pub fn inspect(mut self, deep: bool) -> Self {
        match file_stamp(&self.root, &self.path) {
            Ok(stamp) => {
                if deep || self.last_seen.as_ref() != Some(&stamp) {
                    match read_checked(&self.root, &self.path, &stamp) {
                        Ok(value) => {
                            self.state = if fingerprint(&value) == self.baseline {
                                DiskState::Current
                            } else {
                                DiskState::Changed
                            };
                            self.last_seen = Some(stamp);
                        }
                        Err(_) => {
                            self.last_seen = None;
                            self.state = DiskState::Unreadable;
                        }
                    }
                }
            }
            Err(_) => {
                self.last_seen = None;
                self.state = if self.path.try_exists().is_ok_and(|exists| !exists) {
                    DiskState::Missing
                } else {
                    DiskState::Unreadable
                };
            }
        }
        self
    }
}
fn fingerprint(text: &str) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hash);
    hash.finish()
}
fn file_stamp(root: &Path, path: &Path) -> Result<FileStamp> {
    ensure!(
        root.canonicalize()? == root
            && path.starts_with(root)
            && path.canonicalize()? == path
            && path.is_file(),
        "不允许通过符号链接或项目外路径编辑文件"
    );
    let meta = path.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_DOCUMENT_BYTES,
        "文件超过 2 MB 或不是普通文件"
    );
    Ok(FileStamp::new(&meta))
}
fn read_checked(root: &Path, path: &Path, expected: &FileStamp) -> Result<String> {
    let mut bytes = Vec::with_capacity(expected.bytes as usize);
    let file = fs::File::open(path)?;
    ensure!(
        &FileStamp::new(&file.metadata()?) == expected,
        "打开期间文件已变化，请重试"
    );
    file.take(MAX_DOCUMENT_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_DOCUMENT_BYTES as usize && !bytes.contains(&0),
        "文件过大或含有二进制内容"
    );
    ensure!(
        &file_stamp(root, path)? == expected,
        "读取期间文件已变化，请重试"
    );
    Ok(String::from_utf8(bytes)?)
}

pub struct Document {
    pub root: PathBuf,
    pub path: PathBuf,
    pub original: String,
    revision: Uuid,
    baseline: Option<FileStamp>,
}
impl Document {
    pub fn open(root: &Path, path: &Path) -> Result<Self> {
        let canonical_root = root.canonicalize()?;
        let relative = if path.is_absolute() {
            path.strip_prefix(root)
                .or_else(|_| path.strip_prefix(&canonical_root))?
        } else {
            path
        };
        ensure!(
            relative
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
            "只能打开项目内的文件"
        );
        let path = canonical_root.join(relative);
        let baseline = file_stamp(&canonical_root, &path)?;
        let original = read_checked(&canonical_root, &path, &baseline)?;
        Ok(Self {
            root: canonical_root,
            path,
            original,
            revision: Uuid::new_v4(),
            baseline: Some(baseline),
        })
    }

    pub fn watcher(&self) -> FileWatch {
        FileWatch {
            root: self.root.clone(),
            path: self.path.clone(),
            revision: self.revision,
            baseline: fingerprint(&self.original),
            last_seen: self.baseline.clone(),
            state: DiskState::Current,
        }
    }
    pub fn save(&mut self, text: String, backup: &Path) -> Result<()> {
        ensure!(
            text.len() <= MAX_DOCUMENT_BYTES as usize && !text.contains('\0'),
            "文件过大或含有二进制内容"
        );
        self.verify_original()?;
        fs::create_dir_all(backup)?;
        atomic(
            &backup.join(Uuid::new_v4().to_string()),
            &serde_json::to_vec(&(&self.path, &self.original))?,
        )?;
        self.verify_original()?;
        atomic(&self.path, text.as_bytes())?;
        self.original = text;
        self.revision = Uuid::new_v4();
        // 写入已经完成，即使其它程序恰好删除/改动文件也保留刚保存的基准文本；
        // 下一次探测会提示变化，下一次保存仍会做准确的内容比对。
        self.baseline = file_stamp(&self.root, &self.path).ok();
        Ok(())
    }
    fn verify_original(&self) -> Result<()> {
        let stamp = file_stamp(&self.root, &self.path).context("文件路径已变化，请先重新打开")?;
        ensure!(
            read_checked(&self.root, &self.path, &stamp)? == self.original,
            "文件已被其他程序修改，请先重新打开"
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::default();
        let p = dir.path();
        s.visit(p.into());
        s.visit(p.into());
        let i = s.create(p);
        s.sessions[i].add("你", "你好");
        s.save(p).unwrap();
        let s = Store::load(p).unwrap();
        assert_eq!(s.projects.len(), 1);
        assert_eq!(s.sessions[0].messages[0].text, "你好");
    }
    #[test]
    fn project_and_session_restore() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        let mut s = Store::default();
        s.visit(a.clone());
        s.visit(b.clone());
        s.toggle_pin(&a);
        assert_eq!(s.grouped_projects(), vec![&a, &b]);
        let first = s.create(&a);
        let second = s.create(&a);
        s.sessions[first].favorite = true;
        s.last_session = Some(s.sessions[first].id.clone());
        s.last_project = Some(a.clone());
        s.layout.right_visible = false;
        assert_eq!(s.session_order(Some(&a), false), vec![first, second]);
        s.sessions[second].deleted = true;
        s.save(dir.path()).unwrap();
        let mut s = Store::load(dir.path()).unwrap();
        assert_eq!(s.restore_session(&a), Some(first));
        assert_eq!(s.session_order(Some(&a), false), vec![first]);
        assert!(!s.layout.right_visible);
        s.remove_recent(&a);
        assert_eq!(s.sessions.len(), 2, "移出项目不能删除历史会话");
        assert_eq!(s.restore_session(&a), Some(first));
    }
    #[test]
    fn layout_pref_defaults_and_clamps() {
        let mut s: Store = serde_json::from_str("{}").unwrap();
        assert!(s.layout.right_visible);
        assert!(s.checkpoints);
        s.layout.left_width = -5.;
        s.layout.right_width = 800.;
        s.layout.terminal_height = f32::NAN;
        s.layout.normalize();
        assert_eq!(s.layout.left_width, 190.);
        assert_eq!(s.layout.right_width, 470.);
        assert_eq!(s.layout.terminal_height, 215.);
    }
    #[test]
    fn store_lock_prevents_second_writer() {
        let dir = tempfile::tempdir().unwrap();
        let first = acquire_store_lock(dir.path()).unwrap();
        assert!(acquire_store_lock(dir.path()).is_err());
        drop(first);
        assert!(acquire_store_lock(dir.path()).is_ok());
    }
    #[test]
    fn conflicts() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("file");
        fs::write(&p, "one").unwrap();
        let mut doc = Document::open(d.path(), &p).unwrap();
        doc.save("two".into(), &d.path().join("backup")).unwrap();
        fs::write(&p, "three").unwrap();
        assert!(doc.save("four".into(), d.path()).is_err());
        assert_eq!(fs::read_to_string(p).unwrap(), "three");
    }
    #[test]
    fn external_watch_is_advisory_and_save_rechecks_exact_text() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("document.txt");
        fs::write(&file, "one").unwrap();
        let mut doc = Document::open(dir.path(), &file).unwrap();
        let watch = doc.watcher();
        assert_eq!(watch.clone().inspect(true).state, DiskState::Current);
        fs::write(&file, "two").unwrap(); // 同长度修改，强制探测不依赖时间戳分辨率
        assert_eq!(watch.clone().inspect(true).state, DiskState::Changed);
        assert!(
            doc.save("mine".into(), &dir.path().join("backups"))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "two");
        fs::remove_file(&file).unwrap();
        assert_eq!(watch.inspect(true).state, DiskState::Missing);
    }
}
