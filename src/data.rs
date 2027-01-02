use anyhow::{Context, Result, ensure};
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    io::{Read, Write},
    ops::{Deref, DerefMut},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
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
/// Responsive allocation is transient. Resizing a window never overwrites the
/// user's chosen dimensions, and both side panels can be restored at a larger size.
#[derive(Clone, Copy, Debug)]
pub struct LayoutFit {
    pub left: f32,
    pub workspace: f32,
    pub center: f32,
    pub right: Option<f32>,
    pub terminal: Option<f32>,
}

impl LayoutPrefs {
    pub fn fit(
        &self,
        width: f32,
        height: f32,
        collapsed: bool,
        terminal: bool,
        chat: bool,
    ) -> LayoutFit {
        let width = width.max(320.);
        let left = if collapsed {
            64.
        } else {
            self.left_width.min((width - 580.).max(190.))
        };
        let workspace = (width - left - if collapsed { 0. } else { 5. }).max(0.);
        // Preserve a full usable composer and 230px files/changes at minimum.
        let right = (chat && self.right_visible && workspace >= 715.)
            .then(|| self.right_width.min(workspace - 485.));
        let center = workspace - right.map_or(0., |right| right + 5.);
        let terminal =
            (chat && terminal).then(|| self.terminal_height.min((height - 385.).max(150.)));
        LayoutFit {
            left,
            workspace,
            center,
            right,
            terminal,
        }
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
    pub restore_session_on_startup: bool,
    /// Opt-in local Windows system notices; in-app notices are always available.
    pub background_system_notifications: bool,
    /// Hide the optional first-run guidance on Home without affecting setup.
    pub onboarding_dismissed: bool,
    pub update_watch: crate::update_watch::Preferences,
    pub projects: Vec<PathBuf>,
    pub sessions: Vec<Session>,
    pub runtime: String,
    /// Previous explicit runtime setting; an empty string means automatic/bundled.
    pub previous_runtime: Option<String>,
    /// User-reviewed installed native executable; no shell command or secret.
    pub(crate) external_editor: Option<crate::file_actions::ExternalEditor>,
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
    pub usage_days: usize,
}
impl Default for Store {
    fn default() -> Self {
        Self {
            checkpoints: true,
            restore_session_on_startup: true,
            background_system_notifications: false,
            onboarding_dismissed: false,
            update_watch: crate::update_watch::Preferences::default(),
            projects: Vec::new(),
            sessions: Vec::new(),
            runtime: String::new(),
            previous_runtime: None,
            external_editor: None,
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
            usage_days: 7,
        }
    }
}

/// Persisted proof of a native OMP fork; the aggregate baseline belongs
/// to its parent and must not be counted a second time.
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct ForkOrigin {
    pub parent_id: String,
    pub native_file: PathBuf,
    pub inherited_tokens: u64,
    pub inherited_cost: f64,
    #[serde(default)]
    pub recorded_tokens: u64,
    #[serde(default)]
    pub recorded_cost: f64,
    /// Node forks preserve the exact OMP source path (whole forks use UUID).
    #[serde(default)]
    pub entry_id: Option<String>,
    #[serde(default)]
    pub parent_reference: Option<String>,
}

// Process-local identity for the contents of a recorded conversation. It
// changes on every mutable list access, not on a wall-clock timestamp. The
// transparent wrapper serializes to the existing JSON message array: no new
// persisted field, no migration, and no source/image hashing.
static NEXT_HISTORY_REVISION: AtomicU64 = AtomicU64::new(1);
fn next_history_revision() -> u64 {
    NEXT_HISTORY_REVISION.fetch_add(1, Ordering::Relaxed)
}
#[derive(Deserialize, Serialize)]
#[serde(transparent)]
pub struct SessionHistory {
    records: Vec<Message>,
    #[serde(skip, default = "next_history_revision")]
    revision: u64,
}
impl Default for SessionHistory {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            revision: next_history_revision(),
        }
    }
}
impl Clone for SessionHistory {
    fn clone(&self) -> Self {
        Self {
            records: self.records.clone(),
            revision: next_history_revision(),
        }
    }
}
impl From<Vec<Message>> for SessionHistory {
    fn from(records: Vec<Message>) -> Self {
        Self {
            records,
            revision: next_history_revision(),
        }
    }
}
impl SessionHistory {
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}
impl Deref for SessionHistory {
    type Target = Vec<Message>;
    fn deref(&self) -> &Self::Target {
        &self.records
    }
}
impl DerefMut for SessionHistory {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // Indexing, get_mut, push, truncate, and mutable iteration all
        // pass this boundary. Even a no-op mutable borrow is conservative.
        self.revision = next_history_revision();
        &mut self.records
    }
}
impl<'a> IntoIterator for &'a SessionHistory {
    type Item = &'a Message;
    type IntoIter = std::slice::Iter<'a, Message>;
    fn into_iter(self) -> Self::IntoIter {
        self.records.iter()
    }
}
impl<'a> IntoIterator for &'a mut SessionHistory {
    type Item = &'a mut Message;
    type IntoIter = std::slice::IterMut<'a, Message>;
    fn into_iter(self) -> Self::IntoIter {
        self.deref_mut().iter_mut()
    }
}
impl IntoIterator for SessionHistory {
    type Item = Message;
    type IntoIter = std::vec::IntoIter<Message>;
    fn into_iter(self) -> Self::IntoIter {
        self.records.into_iter()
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
    pub messages: SessionHistory,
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
    pub fork_origin: Option<ForkOrigin>,
    /// Canonical native journal identity verified during connection, a completed turn, or fork.
    pub native_session_file: Option<PathBuf>,
}
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(default)]
pub struct Message {
    pub snapshot: Option<String>,
    pub original_prompt: Option<String>,
    pub role: String,
    pub text: String,
    pub images: Vec<crate::media::InlineImage>,
    pub images_omitted: usize,
    pub time: String,
    pub tokens: u64,
    // Only native assistant message_end can populate these fields. Older history
    // remains unattributed instead of being assigned the session's current model.
    pub usage_provider: Option<String>,
    pub usage_model: Option<String>,
    pub usage_cost: Option<f64>,
}

#[derive(Clone, Default, Debug)]
pub struct UsageMetric {
    pub tokens: u64,
    pub responses: usize,
    pub prompts: usize,
    pub cost: f64,
    pub cost_reports: usize,
}

impl UsageMetric {
    fn record_response(&mut self, message: &Message) {
        self.responses += 1;
        self.tokens = self.tokens.saturating_add(message.tokens);
        if let Some(cost) = message
            .usage_cost
            .filter(|cost| cost.is_finite() && *cost >= 0.)
        {
            self.cost = (self.cost + cost).min(f64::MAX);
            self.cost_reports += 1;
        }
    }

    pub fn cost_label(&self) -> String {
        if self.cost_reports == 0 {
            "未报告".into()
        } else if self.cost_reports < self.responses {
            format!("${:.4}（部分）", self.cost)
        } else {
            format!("${:.4}", self.cost)
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModelUsage {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub metric: UsageMetric,
}
impl ModelUsage {
    pub fn label(&self) -> String {
        match (&self.provider, &self.model) {
            (Some(provider), Some(model)) => format!("{provider}/{model}"),
            (None, Some(model)) => format!("{model} · 服务商未报告"),
            (Some(provider), None) => format!("{provider} · 模型未报告"),
            (None, None) => "历史 / 未报告模型".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct UsageSummary {
    pub days: Vec<UsageMetric>,
    pub period: UsageMetric,
    pub models: Vec<ModelUsage>,
    pub session_count: usize,
    pub session_tokens: u64,
    pub session_cost: f64,
    pub has_cost_report: bool,
    pub unattributed_tokens: u64,
    pub today: NaiveDate,
}

impl UsageSummary {
    /// Per-day and model statistics use individual assistant event records.
    /// Runtime session aggregates may include older/native history not in Studio,
    /// so we show those separately and never impute missing timestamps or models.
    pub fn collect(sessions: &[Session], today: NaiveDate, days: usize) -> Self {
        let days = if days == 30 { 30 } else { 7 };
        let mut summary = Self {
            days: vec![UsageMetric::default(); days],
            period: UsageMetric::default(),
            models: Vec::new(),
            session_count: 0,
            session_tokens: 0,
            session_cost: 0.,
            has_cost_report: false,
            unattributed_tokens: 0,
            today,
        };
        let mut models = BTreeMap::<(Option<String>, Option<String>), UsageMetric>::new();
        let mut all_event_tokens = 0u64;
        for session in sessions.iter().filter(|s| !s.deleted) {
            summary.session_count += 1;
            summary.session_tokens = summary.session_tokens.saturating_add(session.tokens);
            if session.cost.is_finite() && session.cost >= 0. {
                summary.session_cost = (summary.session_cost + session.cost).min(f64::MAX);
                summary.has_cost_report |= session.cost > 0.;
            }
            for message in &session.messages {
                if message.role == "OMP" {
                    all_event_tokens = all_event_tokens.saturating_add(message.tokens);
                    summary.has_cost_report |= message
                        .usage_cost
                        .is_some_and(|cost| cost.is_finite() && cost >= 0.);
                }
                let Some(date) = message
                    .time
                    .get(..10)
                    .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
                else {
                    continue;
                };
                let age = (today - date).num_days();
                if age < 0 || age >= days as i64 {
                    continue;
                }
                let day = &mut summary.days[days - 1 - age as usize];
                if message.role == "你" {
                    day.prompts += 1;
                    summary.period.prompts += 1;
                } else if message.role == "OMP" {
                    day.record_response(message);
                    summary.period.record_response(message);
                    let provider = message
                        .usage_provider
                        .as_ref()
                        .filter(|value| !value.is_empty())
                        .cloned();
                    let model = message
                        .usage_model
                        .as_ref()
                        .filter(|value| !value.is_empty())
                        .cloned();
                    models
                        .entry((provider, model))
                        .or_default()
                        .record_response(message);
                }
            }
        }
        summary.unattributed_tokens = summary.session_tokens.saturating_sub(all_event_tokens);
        summary.models = models
            .into_iter()
            .map(|((provider, model), metric)| ModelUsage {
                provider,
                model,
                metric,
            })
            .collect();
        summary.models.sort_by(|a, b| {
            b.metric
                .tokens
                .cmp(&a.metric.tokens)
                .then_with(|| b.metric.responses.cmp(&a.metric.responses))
        });
        summary
    }

    pub fn aggregate_cost_label(&self) -> String {
        if self.has_cost_report {
            format!("${:.4}", self.session_cost)
        } else {
            "未报告".into()
        }
    }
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
    /// Whole-fork OMP v19.9.2 statistics include the copied transcript.
    /// Keep the delta above its verified baseline; never lower the branch's
    /// directly reported new usage if native context is compacted or edited.
    pub fn record_runtime_usage(&mut self, tokens: u64, cost: Option<f64>) {
        if let Some(origin) = &mut self.fork_origin {
            // Aggregate refreshes can arrive just before a message_end event:
            // increment only the new-event counter, not the aggregate delta.
            origin.recorded_tokens = origin.recorded_tokens.saturating_add(tokens);
            self.tokens = self.tokens.max(origin.recorded_tokens);
            if let Some(value) = cost {
                origin.recorded_cost = (origin.recorded_cost + value).min(f64::MAX);
                self.cost = self.cost.max(origin.recorded_cost);
            }
        } else {
            self.tokens = self.tokens.saturating_add(tokens);
            if let Some(value) = cost {
                self.cost = (self.cost + value).min(f64::MAX);
            }
        }
    }

    pub fn apply_runtime_usage(&mut self, tokens: Option<u64>, cost: Option<f64>) {
        if let Some(origin) = &self.fork_origin {
            if let Some(value) = tokens {
                self.tokens = self
                    .tokens
                    .max(value.saturating_sub(origin.inherited_tokens));
            }
            if let Some(value) = cost {
                self.cost = self.cost.max((value - origin.inherited_cost).max(0.));
            }
        } else {
            if let Some(value) = tokens {
                self.tokens = value;
            }
            if let Some(value) = cost {
                self.cost = value;
            }
        }
    }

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
            images: Vec::new(),
            images_omitted: 0,
            time: self.updated.clone(),
            tokens: 0,
            usage_provider: None,
            usage_model: None,
            usage_cost: None,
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
            .map(|m| {
                let media = if m.images.is_empty() && m.images_omitted == 0 {
                    String::new()
                } else {
                    format!(
                        "\n[{} 张本地图片，{} 张未显示；导出文本不包含图片数据]",
                        m.images.len(),
                        m.images_omitted
                    )
                };
                format!("### {} · {}\n\n{}{}\n\n", m.role, m.time, m.text, media)
            })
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
        let mut image_budget = crate::media::Budget::default();
        for session in &mut store.sessions {
            for message in &mut session.messages {
                message.images_omitted = message.images_omitted.saturating_add(
                    crate::media::restore(&mut message.images, &mut image_budget),
                );
            }
        }
        store.layout.normalize();
        if store.usage_days != 30 {
            store.usage_days = 7;
        }
        Ok(store)
    }
    pub fn prune_failed_media(&mut self) -> bool {
        let mut changed = false;
        for session in &mut self.sessions {
            // The decoder completion alone doesn't change exported history.
            // Only take a mutable history borrow when this session has
            // something to remove. Other sessions retain their revisions.
            if !session
                .messages
                .iter()
                .any(|message| message.images.iter().any(|image| image.failed()))
            {
                continue;
            }
            for message in &mut session.messages {
                let old = message.images.len();
                message.images.retain(|image| !image.failed());
                let removed = old - message.images.len();
                if removed > 0 {
                    message.images_omitted = message.images_omitted.saturating_add(removed);
                    changed = true;
                }
            }
        }
        changed
    }
    pub fn image_budget(&self) -> crate::media::Budget {
        let mut budget = crate::media::Budget::default();
        for image in self
            .sessions
            .iter()
            .flat_map(|s| &s.messages)
            .flat_map(|m| &m.images)
        {
            budget.account(image);
        }
        budget
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        atomic(&dir.join("studio.json"), &serde_json::to_vec(self)?)
    }
    /// A dedicated update-handoff save: standard atomic fsync + rename, then
    /// read the just-published JSON back and compare it byte-for-byte. This
    /// proves the actual current serialized state reached the profile path;
    /// it does not claim to survive a hardware failure or later external edits.
    pub fn save_verified_handoff(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join("studio.json");
        let expected = serde_json::to_vec(self)?;
        atomic(&path, &expected)?;
        let written = fs::read(&path).context("更新交接：无法重新读取保存的工作台数据")?;
        ensure!(
            written == expected,
            "更新交接：重新读取的数据与本次保存内容不一致"
        );
        Ok(())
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
    pub fn startup_session(&self, project: &Path) -> Option<usize> {
        if self.restore_session_on_startup {
            self.restore_session(project)
        } else {
            None
        }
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
    fn optional_onboarding_preference_migrates_and_round_trips() {
        let old: Store = serde_json::from_str("{}").unwrap();
        assert!(!old.onboarding_dismissed);
        assert!(crate::onboarding::show(
            old.onboarding_dismissed,
            old.sessions.len()
        ));
        let mut store = old;
        store.onboarding_dismissed = true;
        let restored: Store = serde_json::from_slice(&serde_json::to_vec(&store).unwrap()).unwrap();
        assert!(restored.onboarding_dismissed);
        assert!(!crate::onboarding::show(
            restored.onboarding_dismissed,
            restored.sessions.len()
        ));
    }
    #[test]
    fn guarded_handoff_save_verifies_current_serialized_draft_and_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::default();
        let i = store.create(&dir.path().join("synthetic-project"));
        store.sessions[i].draft = "unfinished user draft".into();
        store.save_verified_handoff(dir.path()).unwrap();
        assert_eq!(
            fs::read(dir.path().join("studio.json")).unwrap(),
            serde_json::to_vec(&store).unwrap()
        );
        store.sessions[i].draft = "new draft".into();
        store.save_verified_handoff(dir.path()).unwrap();
        let saved: Store =
            serde_json::from_slice(&fs::read(dir.path().join("studio.json")).unwrap()).unwrap();
        assert_eq!(saved.sessions[i].draft, "new draft");
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, b"not a directory").unwrap();
        assert!(store.save_verified_handoff(&blocked).is_err());
        assert_eq!(fs::read(&blocked).unwrap(), b"not a directory");
    }
    #[test]
    fn usage_distinguishes_legacy_and_native_models() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let mut store = Store::default();
        let i = store.create(Path::new("demo"));
        let session = &mut store.sessions[i];
        session.model = "must-not-be-inferred".into();
        session.tokens = 300;
        session.cost = 0.25;
        session.add("你", "question");
        session.messages.last_mut().unwrap().time = "2026-12-31 10:00".into();
        session.add("OMP", "older");
        let msg = session.messages.last_mut().unwrap();
        msg.time = "2026-12-30 10:00".into();
        msg.tokens = 40;
        session.add("OMP", "new");
        let msg = session.messages.last_mut().unwrap();
        msg.time = "2026-12-31 10:01".into();
        msg.tokens = 60;
        msg.usage_provider = Some("native".into());
        msg.usage_model = Some("example".into());
        msg.usage_cost = Some(0.125);
        session.add("OMP", "future");
        let msg = session.messages.last_mut().unwrap();
        msg.time = "2027-01-01 10:00".into();
        msg.tokens = 20;
        let usage = UsageSummary::collect(&store.sessions, today, 7);
        assert_eq!(usage.period.tokens, 100);
        assert_eq!(usage.period.responses, 2);
        assert_eq!(usage.period.prompts, 1);
        assert_eq!(usage.period.cost_reports, 1);
        assert_eq!(usage.days.last().unwrap().tokens, 60);
        assert_eq!(usage.session_tokens, 300);
        assert_eq!(usage.session_cost, 0.25);
        assert_eq!(usage.unattributed_tokens, 180);
        assert_eq!(usage.models[0].label(), "native/example");
        assert_eq!(usage.models[1].label(), "历史 / 未报告模型");
        assert_eq!(usage.models[1].metric.cost_label(), "未报告");
    }
    #[test]
    fn usage_empty_deleted_and_invalid_cost() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let mut store = Store::default();
        let i = store.create(Path::new("test"));
        store.sessions[i].deleted = true;
        store.sessions[i].tokens = 500;
        let i = store.create(Path::new("test"));
        store.sessions[i].add("OMP", "zero");
        let m = store.sessions[i].messages.last_mut().unwrap();
        m.time = "2026-12-31 00:00".into();
        m.usage_cost = Some(-1.);
        let usage = UsageSummary::collect(&store.sessions, today, 99);
        assert_eq!(usage.days.len(), 7);
        assert_eq!(usage.session_count, 1);
        assert_eq!(usage.session_tokens, 0);
        assert_eq!(usage.period.cost_reports, 0);
        assert_eq!(usage.aggregate_cost_label(), "未报告");
    }
    #[test]
    fn message_history_revision_is_local_and_legacy_array_unchanged() {
        let mut session = Session::default();
        session.add("你", "old text");
        let initial = session.messages.revision();
        let updated = session.updated.clone();
        let encoded = serde_json::to_value(&session).unwrap();
        assert!(encoded["messages"].is_array());
        assert_eq!(encoded["messages"][0]["text"], "old text");
        assert!(encoded.get("history_revision").is_none());
        let restored: Session = serde_json::from_value(encoded.clone()).unwrap();
        assert_ne!(restored.messages.revision(), initial);
        assert_eq!(serde_json::to_value(&restored).unwrap(), encoded);
        let cloned = session.clone();
        assert_ne!(cloned.messages.revision(), initial);
        assert_eq!(serde_json::to_value(&cloned).unwrap(), encoded);
        session.messages[0].text = "new text".into();
        assert_ne!(session.messages.revision(), initial);
        assert_eq!(session.messages.len(), 1);
        assert_eq!(session.updated, updated);
        let edited = session.messages.revision();
        for message in &mut session.messages {
            message.images_omitted += 1;
        }
        assert_ne!(session.messages.revision(), edited);
        let iterated = session.messages.revision();
        session.messages = vec![Message {
            text: "replacement".into(),
            ..Default::default()
        }]
        .into();
        assert_ne!(session.messages.revision(), iterated);
        assert_eq!(session.messages.len(), 1);
        assert_eq!(session.updated, updated);
    }
    #[test]
    fn system_notification_preference_defaults_off_and_round_trips() {
        let mut store = Store::default();
        assert!(!store.background_system_notifications);
        let mut old = serde_json::to_value(&store).unwrap();
        old.as_object_mut()
            .unwrap()
            .remove("background_system_notifications");
        let restored: Store = serde_json::from_value(old).unwrap();
        assert!(!restored.background_system_notifications);
        store.background_system_notifications = true;
        let restored: Store =
            serde_json::from_value(serde_json::to_value(&store).unwrap()).unwrap();
        assert!(restored.background_system_notifications);
    }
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
    fn automatic_update_preference_defaults_off_and_persists_attempt() {
        use crate::update_watch::{BuildIdentity, Channel, Outcome};
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::default();
        assert!(!store.update_watch.enabled);
        store.update_watch.enabled = true;
        store.update_watch.channel = Channel::Stable;
        let build = BuildIdentity::new("0.1.2", None);
        let attempt = store
            .update_watch
            .reserve(123, build.clone(), true)
            .unwrap();
        assert!(
            store
                .update_watch
                .finish(&attempt, 125, Outcome::failed("offline"))
        );
        store.save(dir.path()).unwrap();
        let loaded = Store::load(dir.path()).unwrap();
        assert!(loaded.update_watch.enabled);
        assert_eq!(loaded.update_watch.channel, Channel::Stable);
        assert!(!loaded.update_watch.due(126));
        assert_eq!(
            loaded
                .update_watch
                .current_result(&build)
                .unwrap()
                .outcome
                .kind,
            crate::update_watch::OutcomeKind::Failed
        );
        let old: Store = serde_json::from_str("{}").unwrap();
        assert!(!old.update_watch.enabled);
    }
    #[test]
    fn startup_session_preference_persists_without_deleting_history() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        let mut store = Store::default();
        let i = store.create(&project);
        store.last_session = Some(store.sessions[i].id.clone());
        assert_eq!(store.startup_session(&project), Some(i));
        store.restore_session_on_startup = false;
        store.save(dir.path()).unwrap();
        let restored = Store::load(dir.path()).unwrap();
        assert!(!restored.restore_session_on_startup);
        assert_eq!(restored.startup_session(&project), None);
        assert_eq!(restored.restore_session(&project), Some(i));
        let legacy: Store = serde_json::from_str("{}").unwrap();
        assert!(legacy.restore_session_on_startup);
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
    fn responsive_layout_keeps_preferences() {
        let mut layout = LayoutPrefs::default();
        layout.left_width = 360.;
        layout.right_width = 420.;
        layout.terminal_height = 400.;
        let narrow = layout.fit(900., 620., false, true, true);
        assert!(narrow.right.is_none());
        assert!(narrow.workspace >= 560.);
        let collapsed = layout.fit(900., 620., true, true, true);
        assert!(collapsed.right.is_some());
        assert!(collapsed.center >= 480.);
        let wide = layout.fit(1800., 1000., false, true, true);
        assert_eq!(wide.left, 360.);
        assert_eq!(wide.right, Some(420.));
        assert_eq!(wide.terminal, Some(400.));
        assert_eq!(layout.fit(1800., 1000., false, true, false).right, None);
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
