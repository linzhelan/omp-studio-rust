use anyhow::{Context, Result, ensure};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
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

pub struct Document {
    pub root: PathBuf,
    pub path: PathBuf,
    pub original: String,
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
        let joined = canonical_root.join(relative);
        let path = joined.canonicalize()?;
        ensure!(
            path == joined && path.starts_with(&canonical_root) && path.is_file(),
            "不允许通过符号链接或项目外路径编辑文件"
        );
        ensure!(path.metadata()?.len() <= 2_000_000, "文件超过 2 MB");
        let original = fs::read_to_string(&path)?;
        ensure!(!original.contains('\0'), "无法编辑二进制文件");
        Ok(Self {
            root: canonical_root,
            path,
            original,
        })
    }
    pub fn save(&mut self, text: String, backup: &Path) -> Result<()> {
        ensure!(
            text.len() <= 2_000_000 && !text.contains('\0'),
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
        Ok(())
    }
    fn verify_original(&self) -> Result<()> {
        ensure!(
            self.root.canonicalize()? == self.root
                && self.path.starts_with(&self.root)
                && self.path.canonicalize()? == self.path
                && self.path.is_file()
                && self.path.metadata()?.len() <= 2_000_000
                && fs::read_to_string(&self.path)? == self.original,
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
}
