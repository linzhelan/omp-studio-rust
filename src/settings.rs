//! GPUI management for native OMP configuration. Runtime commands remain authoritative
//! for sign-in / OAuth / MCP diagnostics; the GUI does not invent desktop RPC extensions.
#[path = "settings_login.rs"]
mod login;
#[path = "settings_mcp_trace.rs"]
mod mcp_trace;
#[path = "settings_native.rs"]
mod native;
#[path = "settings_probe.rs"]
pub(crate) mod probe;
#[path = "settings_storage.rs"]
mod storage;
#[path = "settings_strict_gui.rs"]
mod strict_gui;
#[path = "settings_strict_install_ui.rs"]
mod strict_install_ui;
#[path = "settings_update.rs"]
mod updates;
use super::*;
use native::{
    Auth, Inventory, McpEdit, McpMutation, McpRow, PluginKind, PluginRow, PluginScope, PluginState,
    ProviderEdit, ProviderRow, Scope, SkillPreview, SkillRow, Transport,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Section {
    #[default]
    General,
    Appearance,
    Models,
    Behavior,
    Permissions,
    Mcp,
    Skills,
    Terminal,
    Git,
    Shortcuts,
    Storage,
    Runtime,
    About,
}
impl Section {
    const GROUPS: &'static [(&'static str, &'static [Self])] = &[
        (
            "工作台",
            &[
                Self::General,
                Self::Appearance,
                Self::Models,
                Self::Behavior,
                Self::Permissions,
            ],
        ),
        (
            "开发能力",
            &[
                Self::Mcp,
                Self::Skills,
                Self::Terminal,
                Self::Git,
                Self::Shortcuts,
            ],
        ),
        ("系统", &[Self::Storage, Self::Runtime, Self::About]),
    ];
    fn label(self) -> &'static str {
        match self {
            Self::General => "常规",
            Self::Appearance => "外观",
            Self::Models => "模型与服务商",
            Self::Behavior => "AI 行为",
            Self::Permissions => "工具权限",
            Self::Mcp => "MCP",
            Self::Skills => "Skills / 插件",
            Self::Terminal => "终端",
            Self::Git => "Git",
            Self::Shortcuts => "快捷键",
            Self::Storage => "存储与缓存",
            Self::Runtime => "Runtime / 账号",
            Self::About => "关于与更新",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::General => "管理应用启动和当前工作区。",
            Self::Appearance => "调整原生工作台的面板显示和布局，自动保存偏好。",
            Self::Models => "配置 OMP 服务商、默认模型和收藏；联网操作需要明确确认。",
            Self::Behavior => "为新建对话选择默认模型与思考强度。",
            Self::Permissions => "选择 OMP 工具访问模式与原生审批策略。",
            Self::Mcp => "管理全局或项目 MCP 配置、测试连接并查看工具列表。",
            Self::Skills => "管理原生技能、插件和已审查的技能更新。",
            Self::Terminal => "管理聊天内终端面板偏好，查看系统终端入口。",
            Self::Git => "在工作台审查 Git 变更并管理右侧栏默认视图。",
            Self::Shortcuts => "查看当前版本实际支持的键盘操作。",
            Self::Storage => "查看本地存储状态、历史记录与代码快照偏好。",
            Self::Runtime => "检测 OMP 运行时、管理账号与官方登录。",
            Self::About => "了解应用版本、许可证和软件更新。",
        }
    }
    fn icon(self) -> I {
        match self {
            Self::General => I::Settings2,
            Self::Appearance => I::Palette,
            Self::Models => I::Bot,
            Self::Behavior => I::Settings,
            Self::Permissions => I::CircleCheck,
            Self::Mcp => I::Globe,
            Self::Skills => I::BookOpen,
            Self::Terminal => I::SquareTerminal,
            Self::Git => I::Replace,
            Self::Shortcuts => I::ALargeSmall,
            Self::Storage => I::FolderClosed,
            Self::Runtime => I::Inspector,
            Self::About => I::Info,
        }
    }
    fn scroll_id(self) -> &'static str {
        match self {
            Self::General => "settings-general",
            Self::Appearance => "settings-appearance",
            Self::Models => "settings-models",
            Self::Behavior => "settings-behavior",
            Self::Permissions => "settings-permissions",
            Self::Mcp => "settings-mcp",
            Self::Skills => "settings-skills",
            Self::Terminal => "settings-terminal",
            Self::Git => "settings-git",
            Self::Shortcuts => "settings-shortcuts",
            Self::Storage => "settings-storage",
            Self::Runtime => "settings-runtime",
            Self::About => "settings-about",
        }
    }
    fn needs_inventory(self) -> bool {
        matches!(
            self,
            Self::Models | Self::Mcp | Self::Skills | Self::Runtime
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct SettingsLayout {
    compact: bool,
    nav_width: f32,
}
impl SettingsLayout {
    fn fit(width: f32) -> Self {
        let compact = width < 790.;
        Self {
            compact,
            nav_width: if compact {
                0.
            } else if width < 1020. {
                164.
            } else {
                184.
            },
        }
    }
}
#[derive(Default)]
pub struct Panel {
    storage: storage::Panel,
    updates: updates::Panel,
    section: Section,
    scope: Scope,
    external_editor_busy: bool,
    external_editor_review: Option<EditorReview>,
    inventory: Option<Inventory>,
    busy: bool,
    attempted: bool,
    loaded_project: PathBuf,
    model_page: usize,
    favorites_only: bool,
    model_detail: Option<String>,
    catalog_confirm: bool,
    provider_api: String,
    provider_auth: Auth,
    discovery: bool,
    ollama: bool,
    reasoning: bool,
    images: bool,
    editing_provider: Option<String>,
    editing_provider_context: Option<ProviderContext>,
    editing_model: Option<native::ConfigModel>,
    confirm_provider: Option<ProviderContext>,
    provider_save_pending: Option<ProviderSaveReview>,
    provider_write: Option<String>,
    confirm_model: Option<(String, native::ConfigModel)>,
    mcp_transport: Transport,
    editing_mcp: Option<(Scope, String)>,
    confirm_mcp: Option<PendingMcpMutation>,
    mcp_test_pending: Option<PendingMcpTest>,
    active_mcp: Option<ActiveProbe>,
    mcp_history: mcp_trace::History,
    mcp_history_selection: Option<mcp_trace::Identity>,
    mcp_active_identity: Option<mcp_trace::Identity>,
    mcp_transfer: Option<(bool, Scope, String)>,
    mcp_restart_pending: Option<(usize, String)>,
    mcp_restart: Option<McpRestart>,
    mcp_restart_status: String,
    preview: Option<SkillPreview>,
    skill_editing: bool,
    skill_context_epoch: u64,
    skill_activation_waiting: Option<PathBuf>,
    skill_activation_ready: Option<PendingSkillActivation>,
    confirm_skill: Option<PathBuf>,
    skill_update_pending: Option<SkillRow>,
    skill_restore_pending: Option<SkillRow>,
    skill_update_ready: Option<native::PreparedSkillUpdate>,
    plugin_confirm: Option<(PathBuf, String, PathBuf)>,
    plugin_toggle_pending: Option<(PluginRow, bool)>,
    plugin_report: Option<PluginReport>,
    plugin_filter: Option<PluginScope>,
    plugin_status: String,
    probe_pending: Option<native::ModelRow>,
    active_probe: Option<ActiveProbe>,
    probe_result: Option<(String, String, bool)>,
    account_runtime: String,
    account_binary: Option<PathBuf>,
    account_busy: bool,
    account_providers: Vec<probe::LoginProvider>,
    account_provider: Option<String>,
    accounts: Vec<probe::Account>,
    confirm_logout: Option<probe::Account>,
    account_status: String,
    auth_enable_pending: Option<native::AuthPreferenceReview>,
    auth_login_pending: Option<login::Intent>,
    auth_login_wait: Option<Arc<AtomicBool>>,
    auth_login_unresolved: bool,
    runtime_restore_pending: Option<String>,
    pending_runtime_field: Option<String>,
}
struct EditorReview {
    editor: crate::file_actions::ExternalEditor,
    projects: Vec<PathBuf>,
    previous: Option<crate::file_actions::ExternalEditor>,
}
#[derive(Clone)]
struct ProviderContext {
    project: PathBuf,
    runtime: String,
    agent: PathBuf,
    stamp: native::ModelStamp,
    selected: Option<ProviderRow>,
}
impl ProviderContext {
    fn guard(&self) -> native::ProviderGuard {
        native::ProviderGuard::new(&self.stamp, self.selected.as_ref())
    }
    fn matches_inventory(&self, inventory: &Inventory) -> bool {
        self.project == inventory.project
            && self.runtime == inventory.runtime
            && self.agent == inventory.agent
            && inventory.models_stamp.as_ref() == Some(&self.stamp)
            && self
                .selected
                .as_ref()
                .is_none_or(|row| inventory.providers.iter().any(|p| p.same_revision(row)))
    }
}
struct ProviderSaveReview {
    context: ProviderContext,
    edit: ProviderEdit,
    changes_route: bool,
}
#[derive(Default)]
struct ProviderImpact {
    default: bool,
    active: usize,
    unknown: usize,
    scheduled: usize,
    histories: usize,
    favorites: usize,
    terminal_or_account: bool,
}
fn provider_key_known(key: &str) -> bool {
    key.split_once('/')
        .is_some_and(|(provider, model)| !provider.is_empty() && !model.is_empty())
}
fn provider_key_matches(id: &str, key: &str) -> bool {
    key.split_once('/')
        .is_some_and(|(provider, model)| provider == id && !model.is_empty())
}
impl ProviderImpact {
    fn blockers(&self, destructive: bool) -> Vec<String> {
        let mut result = Vec::new();
        if destructive && self.default {
            result.push("该服务商仍用于 Studio 默认模型，请先选择另一服务商的默认模型。".into());
        }
        if self.active > 0 {
            result.push(format!(
                "仍有 {} 个连接中的会话使用该服务商，请先结束或断开。",
                self.active
            ));
        }
        if self.unknown > 0 {
            result.push(format!(
                "有 {} 个仍无法核对模型目标的连接，请先结束或断开。",
                self.unknown
            ));
        }
        if destructive && self.scheduled > 0 {
            result.push(format!(
                "仍有 {} 个定时任务使用该服务商，请先取消或完成。",
                self.scheduled
            ));
        }
        if self.terminal_or_account {
            result.push("还有 OMP 配置终端或账号操作进行中，请先结束。".into());
        }
        result
    }
    fn summary(&self) -> String {
        format!(
            "默认：{} · 已连接 {} · 待明确连接 {} · 定时 {} · 已保存历史 {} · 收藏 {}",
            if self.default {
                "使用中"
            } else {
                "未使用"
            },
            self.active,
            self.unknown,
            self.scheduled,
            self.histories,
            self.favorites
        )
    }
}
struct PendingSkillActivation {
    review: native::SkillActivationReview,
    project: PathBuf,
    agent: PathBuf,
    runtime: String,
    epoch: u64,
}
struct PluginReport {
    project: PathBuf,
    runtime: String,
    agent: PathBuf,
    at: String,
    rows: Vec<PluginRow>,
}
struct PendingMcpMutation {
    row: McpRow,
    identity: mcp_trace::Identity,
    mutation: McpMutation,
}
struct PendingMcpTest {
    row: McpRow,
    identity: mcp_trace::Identity,
}
struct McpRestart {
    index: usize,
    id: String,
    project: PathBuf,
    runtime: String,
    started: Instant,
    reopen: bool,
    timeout_reported: bool,
}
struct ActiveProbe {
    key: String,
    cancel: Arc<AtomicBool>,
}
impl Drop for ActiveProbe {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Panel {
    pub(crate) fn provider_write_active(&self) -> bool {
        self.provider_write.is_some()
    }
    pub fn select_runtime(&mut self) {
        self.section = Section::Runtime;
    }
    pub fn select_models(&mut self) {
        self.section = Section::Models;
    }

    /// Read only the existing in-memory user-confirmed probe observation.
    /// Discovery, saved model IDs, and prior probe results for another
    /// project/runtime/model are not model connection proof.
    pub(crate) fn model_probe_observation(
        &self,
        key: &str,
        project: &Path,
        runtime: &str,
    ) -> Option<bool> {
        let (tested_key, _, success) = self.probe_result.as_ref()?;
        if key.is_empty()
            || tested_key != key
            || self.busy
            || self.active_probe.is_some()
            || !self.inventory.as_ref().is_some_and(|inv| {
                inv.project == project
                    && inv.runtime == runtime
                    && inv.models.iter().any(|model| model.key() == key)
            })
        {
            return None;
        }
        Some(*success)
    }
    pub fn poll_update_progress(&mut self) -> bool {
        self.updates.progress_changed()
    }
    pub fn section_needs_inventory(&self) -> bool {
        self.section.needs_inventory()
    }
    pub fn reset_model_page(&mut self) {
        self.model_page = 0;
    }
    pub fn needs_refresh(&self) -> bool {
        !self.attempted && !self.busy
    }
    pub fn project_matches(&self, project: &Path) -> bool {
        self.attempted && self.loaded_project == project
    }
    fn api(&self) -> &str {
        if self.provider_api.is_empty() {
            "openai-completions"
        } else {
            &self.provider_api
        }
    }
}
/// Native settings controls wrap at small window widths rather than clipping
/// Chinese labels or squeezing a form input into an unusable sliver.
fn settings_row() -> Div {
    row().flex_wrap().gap_2()
}
fn action(
    cx: &C,
    id: impl Into<String>,
    label: impl Into<String>,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let destructive = label.contains("删除")
        || label.contains("卸载")
        || label.contains("退出账号")
        || label.contains("退出登录")
        || label.contains("退出指定账号");
    let fg = if destructive { RED } else { BLUE };
    row()
        .id(SharedString::from(id.into()))
        .cursor_pointer()
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(8.))
        .px_2()
        .h(px(29.))
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_size(px(12.))
        .text_color(rgb(fg))
        .hover(move |d| {
            d.bg(rgb(if destructive { 0xfff1f2 } else { TINT }))
                .text_color(rgb(fg))
        })
        .child(label)
        .on_click(cx.listener(move |s, _, w, cx| {
            s.status.clear();
            let result = f(s, w, cx);
            s.report(result);
            s.dirty = true;
            s.usage_stale = true;
            cx.notify();
        }))
}
fn choice(
    cx: &C,
    id: impl Into<String>,
    label: impl Into<String>,
    active: bool,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    click(cx, id, f)
        .border_1()
        .rounded(px(8.))
        .border_color(rgb(if active { 0xaac4fd } else { LINE }))
        .px_3()
        .h(px(33.))
        .text_size(px(13.))
        .flex_shrink_0()
        .whitespace_nowrap()
        .when(active, |d| {
            d.bg(rgb(TINT))
                .text_color(rgb(BLUE))
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon(I::Check).size(px(14.)))
        })
        .when(!active, |d| d.bg(white()).text_color(rgb(INK)))
        .child(label.into())
}
fn field(s: &Studio, id: &'static str, label: &'static str) -> Div {
    col()
        .gap_1()
        .min_w_0()
        .child(
            text(label)
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(s.input(id))
}
fn section_title(label: &str, description: &str) -> Div {
    col().gap_1().child(title(label)).child(hint(description))
}
fn preference_switch(
    cx: &C,
    id: &'static str,
    label: &str,
    description: &str,
    current: bool,
    set: impl Fn(&mut Studio, bool) + 'static,
) -> Div {
    settings_row()
        .gap_3()
        .child(
            col()
                .flex_1()
                .min_w(px(190.))
                .gap_1()
                .child(
                    text(label)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.)),
                )
                .child(hint(description)),
        )
        .child(
            click(cx, id, move |s, _, _| {
                ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                set(s, !current);
                s.dirty = true;
                s.save();
                Ok(())
            })
            .gap_2()
            .rounded(px(8.))
            .px_2()
            .py_1()
            .flex_shrink_0()
            .child(hint(if current { "已开启" } else { "已关闭" }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .w(px(34.))
                    .h(px(20.))
                    .p(px(3.))
                    .rounded_full()
                    .bg(rgb(if current { BLUE } else { 0xcbd5e1 }))
                    .when(current, |d| d.justify_end())
                    .when(!current, |d| d.justify_start())
                    .child(div().size(px(14.)).rounded_full().bg(white())),
            ),
        )
}
fn empty_state(icon_name: I, label: &str, detail: &str) -> Div {
    col()
        .items_center()
        .gap_2()
        .py_5()
        .px_2()
        .child(badge(icon_name).bg(rgb(GRAY)).text_color(rgb(DIM)))
        .child(text(label).font_weight(FontWeight::SEMIBOLD))
        .child(hint(detail))
}
fn note(label: &str, color: u32) -> Div {
    settings_row()
        .items_start()
        .gap_2()
        .bg(rgb(if color == RED { 0xfff1f2 } else { GRAY }))
        .rounded(px(8.))
        .p_3()
        .child(
            icon(if color == RED {
                I::TriangleAlert
            } else {
                I::Info
            })
            .text_color(rgb(color)),
        )
        .child(
            text(label)
                .text_size(px(12.))
                .text_color(rgb(color))
                .flex_1()
                .min_w(px(185.)),
        )
}

impl Studio {
    pub fn refresh_settings(&mut self) {
        self.reload_settings(false);
    }
    fn reload_settings(&mut self, online: bool) {
        if self.settings_panel.busy {
            return;
        }
        self.settings_panel.catalog_confirm = false;
        self.settings_panel.plugin_confirm = None;
        self.settings_panel.plugin_toggle_pending = None;
        self.settings_panel.confirm_model = None;
        self.settings_panel.confirm_provider = None;
        self.settings_panel.provider_save_pending = None;
        self.settings_panel.probe_pending = None;
        self.settings_panel.probe_result = None;
        self.settings_panel.confirm_mcp = None;
        self.settings_panel.skill_activation_ready = None;
        self.settings_panel.auth_enable_pending = None;
        self.settings_panel.auth_login_pending = None;
        if !self.project.is_dir() && self.settings_panel.scope != Scope::User {
            self.settings_panel.scope = Scope::User;
            self.settings_panel.editing_mcp = None;
            self.clear_skill_context();
        }
        if self.settings_panel.loaded_project != self.project
            || self
                .settings_panel
                .inventory
                .as_ref()
                .is_some_and(|inv| inv.runtime != self.store.runtime)
        {
            self.clear_skill_context();
            self.settings_panel.plugin_report = None;
            self.settings_panel.plugin_status.clear();
        }
        self.settings_panel.busy = true;
        self.settings_panel.attempted = true;
        self.settings_panel.loaded_project = self.project.clone();
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let p = project.clone();
        let r = runtime.clone();
        let expected = if online {
            self.settings_panel
                .inventory
                .as_ref()
                .filter(|i| i.project == project && i.runtime == runtime)
                .map(|i| i.agent.clone())
        } else {
            None
        };
        self.job(
            move || {
                Ok((|| {
                    if online {
                        ensure!(
                            expected.as_ref() == Some(&native::agent_dir(&project)?),
                            "OMP 配置目录或项目已改变；请先刷新本地配置并重新确认"
                        );
                    }
                    native::inventory(runtime, project, online)
                })())
            },
            move |s, result| {
                s.settings_panel.busy = false;
                if s.project != p || s.store.runtime != r {
                    s.settings_panel.attempted = false;
                    return;
                }
                match result {
                    Ok(inv) => {
                        let queried = inv.online_catalog;
                        s.settings_panel.mcp_history.observe_inventory(
                            &inv,
                            &s.runtime_path,
                            &s.version,
                        );
                        s.settings_panel.inventory = Some(inv);
                        // Offline inventory status is visible within settings. Avoid
                        // shifting every navigation row when the background read completes.
                        if queried {
                            s.info("已完成明确触发的 OMP 目录查询");
                        } else if s.page != Settings {
                            s.info("已读取本地 OMP 配置（在线目录需明确查询）");
                        } else if !s.error {
                            s.status.clear();
                        }
                    }
                    Err(err) => {
                        s.settings_panel.mcp_history.invalidate_context(&p, &r);
                        s.settings_panel.inventory = None;
                        s.report(Err(err));
                    }
                }
            },
        );
    }
    fn settings_work(
        &mut self,
        message: &'static str,
        work: impl FnOnce(&Path, &Path) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        ensure!(
            !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none(),
            "请等待当前配置、MCP 测试或会话重开操作完成"
        );
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新 OMP 配置")?;
        ensure!(
            inv.project == self.project && inv.runtime == self.store.runtime,
            "项目或 Runtime 已改变，请刷新"
        );
        let agent = inv.agent.clone();
        let project = self.project.clone();
        let p = project.clone();
        let ticket = self.begin_project_io(&p, "配置写入")?;
        self.invalidate_project_snapshots(&p, "任务期间更改项目配置");
        let runtime = self.store.runtime.clone();
        let r = runtime.clone();
        self.settings_panel.busy = true;
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ensure!(
                        native::agent_dir(&project)? == agent,
                        "OMP 配置目录已改变，请刷新后再操作"
                    );
                    work(&agent, &project)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("配置后台操作异常终止")));
                let inventory = result
                    .is_ok()
                    .then(|| native::inventory(runtime, project, false));
                Ok((result, inventory))
            },
            move |s, (result, inventory)| {
                s.end_project_io(&p, ticket);
                s.settings_panel.busy = false;
                s.settings_panel.provider_write = None;
                if s.project != p || s.store.runtime != r {
                    // A successful write may have changed an unselected project's
                    // MCP definitions; do not resurrect its old observations.
                    if result.is_ok() {
                        s.settings_panel.mcp_history.invalidate_context(&p, &r);
                    }
                    s.settings_panel.attempted = false;
                    match result {
                        Ok(()) => s.info(message),
                        Err(e) => s.report(Err(e)),
                    };
                    return;
                }
                match result {
                    Err(e) => s.report(Err(e)),
                    Ok(()) => {
                        s.settings_panel.preview = None;
                        s.settings_panel.skill_editing = false;
                        if let Some(Ok(i)) = inventory {
                            s.settings_panel.mcp_history.observe_inventory(
                                &i,
                                &s.runtime_path,
                                &s.version,
                            );
                            s.settings_panel.inventory = Some(i);
                            s.info(message);
                        } else {
                            s.settings_panel.mcp_history.invalidate_context(&p, &r);
                            s.settings_panel.inventory = None;
                            s.info(format!("{message}；请刷新目录确认"));
                        }
                    }
                }
            },
        );
        Ok(())
    }
    fn settings_terminal(
        &mut self,
        label: &str,
        args: &[&str],
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(
            !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成"
        );
        ensure!(!self.project_io_busy(&self.project), "等待项目快照操作完成");
        self.invalidate_project_snapshots(&self.project.clone(), "任务期间启动 OMP 配置终端");
        let binary = rpc::resolve_binary(self.store.runtime.trim())?;
        let term = Terminal::omp(
            &self.project,
            binary.to_str().context("运行时路径不是 UTF-8")?,
            label,
            args,
        )?;
        self.term = self.terminals.len();
        self.terminals.push(term);
        self.page = Shell;
        w.focus(&self.focus);
        cx.notify();
        Ok(())
    }
    fn settings_preset(
        &mut self,
        preset: &str,
        url: &str,
        api: &str,
        local: bool,
        w: &mut Window,
        cx: &mut C,
    ) {
        self.settings_panel.editing_provider = None;
        self.settings_panel.editing_provider_context = None;
        self.settings_panel.provider_save_pending = None;
        self.settings_panel.editing_model = None;
        self.settings_panel.confirm_provider = None;
        self.settings_panel.confirm_model = None;
        self.settings_panel.provider_api = api.into();
        self.settings_panel.provider_auth = if local { Auth::None } else { Auth::Env };
        self.settings_panel.discovery = local;
        self.settings_panel.ollama = local;
        self.settings_panel.reasoning = false;
        self.settings_panel.images = false;
        self.set("provider_id", preset.to_owned(), w, cx);
        self.set("provider_url", url.to_owned(), w, cx);
        self.set("provider_model", "", w, cx);
        self.set("provider_label", "", w, cx);
        self.set("provider_context", "", w, cx);
        self.set("provider_output", "", w, cx);
        self.set("provider_env", "", w, cx);
    }
    fn set_default_provider_model(&mut self, key: &str, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.save_enabled, "本地工作台设置为只读，不能保存");
        ensure!(
            !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成"
        );
        ensure!(
            self.settings_panel
                .inventory
                .as_ref()
                .is_some_and(|i| i.project == self.project
                    && i.runtime == self.store.runtime
                    && i.models.iter().any(|m| m.key() == key)),
            "模型目录已改变，请刷新后重新选择"
        );
        self.store.model = key.to_owned();
        self.set("model", key.to_owned(), w, cx);
        self.info("已设置新会话默认模型；当前会话模型不变，连接能力仍需验证");
        self.dirty = true;
        self.save();
        Ok(())
    }
    fn provider_context(&self, selected: Option<&ProviderRow>) -> Result<ProviderContext> {
        ensure!(!self.settings_panel.busy, "请等待当前配置读取或写入完成");
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新本地模型配置")?;
        ensure!(
            inv.project == self.project && inv.runtime == self.store.runtime,
            "项目或 Runtime 已改变，请刷新"
        );
        let stamp = inv
            .models_stamp
            .clone()
            .context("无法核验模型配置版本，请先刷新")?;
        if let Some(row) = selected {
            ensure!(
                inv.providers.iter().any(|p| p.same_revision(row)),
                "服务商已变更，请先刷新并重新选择"
            );
        }
        Ok(ProviderContext {
            project: inv.project.clone(),
            runtime: inv.runtime.clone(),
            agent: inv.agent.clone(),
            stamp,
            selected: selected.cloned(),
        })
    }
    fn require_provider_context(&self, context: &ProviderContext) -> Result<()> {
        ensure!(
            !self.settings_panel.busy
                && self.project == context.project
                && self.store.runtime == context.runtime
                && self
                    .settings_panel
                    .inventory
                    .as_ref()
                    .is_some_and(|inv| context.matches_inventory(inv)),
            "服务商审核已过时，项目、Runtime 或配置已改变；请刷新并重新选择"
        );
        Ok(())
    }
    fn provider_impact(&self, id: &str) -> ProviderImpact {
        let mut impact = ProviderImpact {
            default: provider_key_matches(id, &self.store.model),
            histories: self
                .store
                .sessions
                .iter()
                .filter(|s| !s.deleted && provider_key_matches(id, &s.model))
                .count(),
            scheduled: self
                .store
                .sessions
                .iter()
                .filter(|s| {
                    !s.deleted && s.scheduled.is_some() && provider_key_matches(id, &s.model)
                })
                .count(),
            favorites: self
                .store
                .model_favorites
                .iter()
                .filter(|key| provider_key_matches(id, key))
                .count(),
            terminal_or_account: self
                .terminals
                .iter()
                .any(|t| t.is_omp_session() && !t.closed)
                || self.settings_panel.account_busy
                || self.settings_panel.auth_login_wait.is_some()
                || self.settings_panel.auth_login_unresolved,
            ..Default::default()
        };
        impact.unknown += self.forking_sessions.len();
        for (i, agent) in &self.agents {
            let current = &agent.state.current;
            let recorded = self.store.sessions.get(*i).map(|s| s.model.as_str());
            if provider_key_matches(id, current)
                || recorded.is_some_and(|key| provider_key_matches(id, key))
            {
                impact.active += 1;
            } else if !provider_key_known(current) {
                // Even an apparently ready Agent with an unqualified model
                // cannot establish that it is unrelated to the provider.
                impact.unknown += 1;
            }
        }
        impact
    }
    fn require_durable_provider_dependencies(&mut self) -> Result<()> {
        ensure!(
            !self.save(),
            "工作台默认模型或任务设置保存失败，未修改服务商"
        );
        ensure!(
            self.save_thread.is_none() && !self.dirty,
            "正在保存工作台默认模型或任务设置；保存后请再次确认"
        );
        Ok(())
    }
    fn provider_write(
        &mut self,
        id: String,
        message: &'static str,
        work: impl FnOnce(&Path, &Path) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        ensure!(
            self.settings_panel.provider_write.is_none(),
            "请等待当前服务商保存或删除完成"
        );
        self.settings_panel.provider_write = Some(id);
        let result = self.settings_work(message, work);
        if result.is_err() {
            self.settings_panel.provider_write = None;
        }
        result
    }
    fn edit_provider(
        &mut self,
        row: &ProviderRow,
        index: Option<usize>,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        let context = self.provider_context(Some(row))?;
        self.settings_panel.editing_provider_context = Some(context);
        self.settings_panel.provider_save_pending = None;
        self.settings_panel.editing_provider = Some(row.id.clone());
        self.settings_panel.confirm_provider = None;
        self.settings_panel.provider_auth = Auth::Retain;
        self.settings_panel.provider_api = row.api.clone();
        self.settings_panel.discovery = row.discovery;
        self.settings_panel.ollama = row.url.contains("11434");
        self.set("provider_id", row.id.clone(), w, cx);
        self.set("provider_url", row.url.clone(), w, cx);
        self.set("provider_env", "", w, cx);
        let model = index.and_then(|i| row.models.get(i));
        self.settings_panel.editing_model = model.cloned();
        self.settings_panel.confirm_model = None;
        self.settings_panel.reasoning = model.is_some_and(|m| m.reasoning);
        self.settings_panel.images = model.is_some_and(|m| m.images);
        self.set(
            "provider_model",
            model.map(|m| m.id.clone()).unwrap_or_default(),
            w,
            cx,
        );
        self.set(
            "provider_label",
            model.map(|m| m.name.clone()).unwrap_or_default(),
            w,
            cx,
        );
        self.set(
            "provider_context",
            model
                .filter(|m| m.context > 0)
                .map(|m| m.context.to_string())
                .unwrap_or_default(),
            w,
            cx,
        );
        self.set(
            "provider_output",
            model
                .filter(|m| m.output > 0)
                .map(|m| m.output.to_string())
                .unwrap_or_default(),
            w,
            cx,
        );
        Ok(())
    }
    fn review_provider_save(&mut self, cx: &C) -> Result<()> {
        ensure!(
            self.save_enabled && self.settings_panel.active_probe.is_none(),
            "等待模型连接测试结束后再修改配置；历史必须可保存"
        );
        let edit = ProviderEdit {
            id: self.val("provider_id", cx).trim().into(),
            url: self.val("provider_url", cx).trim().into(),
            api: self.settings_panel.api().into(),
            model: self.val("provider_model", cx).trim().into(),
            label: self.val("provider_label", cx).trim().into(),
            context: self.val("provider_context", cx).trim().into(),
            output: self.val("provider_output", cx).trim().into(),
            env: self.val("provider_env", cx).trim().into(),
            auth: self.settings_panel.provider_auth,
            discovery: self.settings_panel.discovery,
            ollama: self.settings_panel.ollama,
            reasoning: self.settings_panel.reasoning,
            images: self.settings_panel.images,
            editing: self.settings_panel.editing_provider.clone(),
            expected_model: self.settings_panel.editing_model.clone(),
        };
        native::validate_provider_edit(&edit)?;
        let context = if edit.editing.is_some() {
            self.settings_panel
                .editing_provider_context
                .clone()
                .context("请重新选择已有服务商")?
        } else {
            self.provider_context(None)?
        };
        self.require_provider_context(&context)?;
        ensure!(
            context.selected.as_ref().is_none_or(|p| p.id == edit.id),
            "不可更改已有服务商 ID；请选择新建"
        );
        let changes_route = context.selected.as_ref().is_some_and(|p| {
            p.url != edit.url
                || p.api != edit.api
                || p.discovery != edit.discovery
                || edit.auth != Auth::Retain
        });
        if context.selected.is_none() {
            ensure!(
                self.settings_panel
                    .inventory
                    .as_ref()
                    .is_some_and(|i| i.providers.iter().all(|p| p.id != edit.id)),
                "该服务商已存在，请选择编辑"
            );
        }
        self.settings_panel.confirm_provider = None;
        self.settings_panel.confirm_model = None;
        self.settings_panel.provider_save_pending = Some(ProviderSaveReview {
            context,
            edit,
            changes_route,
        });
        Ok(())
    }
    fn apply_provider(&mut self) -> Result<()> {
        ensure!(
            self.save_enabled && self.settings_panel.active_probe.is_none(),
            "等待模型测试结束；历史必须可保存"
        );
        let pending = self
            .settings_panel
            .provider_save_pending
            .as_ref()
            .context("请先审核保存内容")?;
        self.require_provider_context(&pending.context)?;
        let impact = self.provider_impact(&pending.edit.id);
        if pending.context.selected.is_some() {
            ensure!(
                impact.blockers(pending.changes_route).is_empty(),
                "服务商使用状态已改变，请取消并重新审核"
            );
        } else {
            ensure!(
                !impact.terminal_or_account,
                "请先结束 OMP 配置终端或账号操作"
            );
        }
        if pending.changes_route {
            self.require_durable_provider_dependencies()?;
        }
        let pending = self.settings_panel.provider_save_pending.take().unwrap();
        let guard = pending.context.guard();
        let id = pending.edit.id.clone();
        self.settings_panel.probe_result = None;
        self.settings_panel.probe_pending = None;
        self.provider_write(
            id,
            "服务商配置已保存；新会话使用最新 OMP 配置。编辑后请重新选择该行获取最新版本",
            move |agent, _| native::save_provider(agent, pending.edit, &guard),
        )
    }
    fn review_provider_delete(&mut self, row: &ProviderRow) -> Result<()> {
        ensure!(
            self.save_enabled && self.settings_panel.active_probe.is_none(),
            "等待模型测试结束；历史必须可保存"
        );
        let context = self.provider_context(Some(row))?;
        self.settings_panel.provider_save_pending = None;
        self.settings_panel.confirm_model = None;
        self.settings_panel.confirm_provider = Some(context);
        Ok(())
    }
    fn remove_configured_provider(&mut self) -> Result<()> {
        ensure!(
            self.save_enabled && self.settings_panel.active_probe.is_none(),
            "等待模型测试结束；历史必须可保存"
        );
        let review = self
            .settings_panel
            .confirm_provider
            .as_ref()
            .context("请先审核删除的服务商")?;
        self.require_provider_context(review)?;
        let row = review.selected.as_ref().context("服务商审核不完整")?;
        ensure!(
            self.provider_impact(&row.id).blockers(true).is_empty(),
            "服务商仍被使用，请取消并重新审核"
        );
        let id = row.id.clone();
        let guard = review.guard();
        self.require_durable_provider_dependencies()?;
        self.settings_panel.confirm_provider = None;
        self.settings_panel.probe_result = None;
        self.settings_panel.probe_pending = None;
        if self.settings_panel.editing_provider.as_deref() == Some(id.as_str()) {
            self.settings_panel.editing_provider = None;
            self.settings_panel.editing_provider_context = None;
            self.settings_panel.editing_model = None;
        }
        self.provider_write(
            id.clone(),
            "已删除所审查服务商的完整定义；未注销独立账号，其它配置、历史及收藏保留",
            move |agent, _| native::delete_provider(agent, &id, &guard),
        )
    }
    fn remove_configured_model(&mut self) -> Result<()> {
        ensure!(
            self.save_enabled && self.settings_panel.active_probe.is_none(),
            "等待模型测试结束；历史必须可保存"
        );
        let (provider, selected) = self
            .settings_panel
            .confirm_model
            .clone()
            .context("请先确认删除的手动模型")?;
        let key = format!("{provider}/{}", selected.id);
        ensure!(
            self.store.model != key,
            "该模型仍是 Studio 默认模型，请先选择新的默认模型"
        );
        ensure!(
            !self.agents.iter().any(|(index, a)| a.state.current == key
                || (!a.state.ready && a.state.current.is_empty())
                || self
                    .store
                    .sessions
                    .get(*index)
                    .is_some_and(|s| s.model == key)),
            "该模型仍被运行中的 OMP 会话使用，或连接目标尚未明确；请先结束/断开会话"
        );
        ensure!(
            !self
                .store
                .sessions
                .iter()
                .any(|s| !s.deleted && s.model == key && s.scheduled.is_some()),
            "该模型仍有定时任务，请先取消或完成"
        );
        self.settings_panel.confirm_model = None;
        self.settings_panel.probe_result = None;
        self.settings_panel.probe_pending = None;
        if self.settings_panel.editing_provider.as_deref() == Some(provider.as_str())
            && self
                .settings_panel
                .editing_model
                .as_ref()
                .is_some_and(|m| m.id == selected.id)
        {
            self.settings_panel.editing_provider = None;
            self.settings_panel.editing_provider_context = None;
            self.settings_panel.editing_model = None;
        }
        self.settings_work(
            "已仅删除手动模型定义；服务商、凭据和其它配置保留（原生发现或覆盖仍可能列出该模型）",
            move |agent, _| native::delete_model(agent, &provider, &selected),
        )
    }

    fn edit_mcp(&mut self, row: &McpRow, w: &mut Window, cx: &mut C) {
        self.settings_panel.scope = row.scope;
        self.settings_panel.mcp_transport = row.transport;
        self.settings_panel.editing_mcp = Some((row.scope, row.name.clone()));
        self.settings_panel.confirm_mcp = None;
        self.set("mcp_name", row.name.clone(), w, cx);
        self.set("mcp_target", row.target.clone(), w, cx);
        // Existing arguments and credentials stay hidden. Blank fields preserve them.
        self.set("mcp_args", "", w, cx);
        self.set("mcp_env", "", w, cx);
    }
    fn apply_mcp(&mut self, cx: &C) -> Result<()> {
        let scope = self.settings_panel.scope;
        let edit = McpEdit {
            scope,
            name: self.val("mcp_name", cx).trim().into(),
            target: self.val("mcp_target", cx).trim().into(),
            args: self.val("mcp_args", cx),
            env: self.val("mcp_env", cx),
            transport: self.settings_panel.mcp_transport,
            editing: self
                .settings_panel
                .editing_mcp
                .as_ref()
                .filter(|(s, _)| *s == scope)
                .map(|(_, n)| n.clone()),
        };
        self.settings_work(
            "已保存服务定义（已关闭），审核命令后显式启用",
            move |agent, project| native::save_mcp(agent, project, edit),
        )
    }
    fn clear_skill_context(&mut self) {
        let panel = &mut self.settings_panel;
        panel.skill_context_epoch = panel.skill_context_epoch.wrapping_add(1);
        panel.preview = None;
        panel.skill_editing = false;
        panel.confirm_skill = None;
        panel.skill_activation_waiting = None;
        panel.skill_activation_ready = None;
        panel.skill_update_pending = None;
        panel.skill_restore_pending = None;
        panel.plugin_confirm = None;
        panel.plugin_toggle_pending = None;
        self.discard_skill_stage();
    }
    fn change_settings_scope(&mut self, scope: Scope, cx: &C) -> Result<()> {
        if self.settings_panel.scope == scope {
            return Ok(());
        }
        if self.settings_panel.skill_editing
            && self
                .settings_panel
                .preview
                .as_ref()
                .is_some_and(|p| self.val("skill_body", cx) != p.original)
        {
            anyhow::bail!("技能内容尚未保存；请先保存或明确放弃修改再切换范围");
        }
        self.settings_panel.scope = scope;
        self.settings_panel.editing_mcp = None;
        self.settings_panel.confirm_mcp = None;
        self.settings_panel.mcp_test_pending = None;
        self.settings_panel.mcp_history_selection = None;
        self.clear_skill_context();
        Ok(())
    }
    fn open_skill_preview(&mut self, row: SkillRow, cx: &C) -> Result<()> {
        ensure!(!self.settings_panel.busy, "请等待当前操作完成");
        ensure!(
            !self.settings_panel.skill_editing
                || self
                    .settings_panel
                    .preview
                    .as_ref()
                    .is_none_or(|p| self.val("skill_body", cx) == p.original),
            "技能内容尚未保存；请先保存或放弃修改"
        );
        let scope = self.settings_panel.scope;
        ensure!(row.native == Some(scope), "技能范围已经改变，请重新选择");
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新原生技能目录")?;
        ensure!(
            inv.project == self.project && inv.runtime == self.store.runtime,
            "项目或 Runtime 已改变，请刷新"
        );
        let agent = inv.agent.clone();
        let p = self.project.clone();
        let project = p.clone();
        let runtime = self.store.runtime.clone();
        let epoch = self.settings_panel.skill_context_epoch;
        self.settings_panel.busy = true;
        self.job(
            move || {
                Ok((|| {
                    ensure!(
                        native::agent_dir(&project)? == agent,
                        "OMP 配置目录已改变，请刷新"
                    );
                    native::skill_preview(&agent, &project, row)
                })())
            },
            move |s, result| {
                s.settings_panel.busy = false;
                if s.project != p
                    || s.store.runtime != runtime
                    || s.settings_panel.scope != scope
                    || s.settings_panel.skill_context_epoch != epoch
                {
                    return;
                }
                match result {
                    Ok(preview) => {
                        s.settings_panel.preview = Some(preview);
                        s.settings_panel.skill_editing = false;
                    }
                    Err(e) => s.report(Err(e)),
                }
            },
        );
        Ok(())
    }
    fn setting_scope(&self, cx: &C) -> Div {
        let scope = self.settings_panel.scope;
        group()
            .child(tab(cx, "全局", scope == Scope::User, |s, _, cx| {
                s.change_settings_scope(Scope::User, cx)
            }))
            .when(self.project.is_dir(), |d| {
                d.child(tab(
                    cx,
                    "当前项目",
                    scope == Scope::Project,
                    |s, _, cx| s.change_settings_scope(Scope::Project, cx),
                ))
            })
    }
    fn choose_external_editor(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.save_enabled, "本地工作台设置为只读，不能保存");
        ensure!(
            crate::file_actions::trusted_editor_available(),
            "此平台尚不支持自选外部 IDE"
        );
        ensure!(
            !self.settings_panel.external_editor_busy,
            "正在验证编辑器，请稍候"
        );
        self.settings_panel.external_editor_review = None;
        self.settings_panel.external_editor_busy = true;
        let projects = self.editor_project_roots();
        let previous = self.store.external_editor.clone();
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择已安装并信任的原生编辑器可执行文件".into()),
        });
        let executor = cx.background_executor().clone();
        cx.spawn_in(w, async move |weak, cx| {
            let selected = paths.await;
            let result = match selected {
                Ok(Ok(Some(paths))) if paths.len() == 1 => {
                    let path = paths[0].clone();
                    let roots = projects.clone();
                    executor
                        .spawn(async move {
                            crate::file_actions::ExternalEditor::select(&path, &roots).map(Some)
                        })
                        .await
                }
                Ok(Ok(None)) => Ok(None),
                _ => Err(anyhow::anyhow!("未能选择一份原生编辑器程序")),
            };
            let _ = weak.update_in(cx, |s, _, cx| {
                s.settings_panel.external_editor_busy = false;
                if !s.save_enabled
                    || s.page != Settings
                    || s.settings_panel.section != Section::General
                    || s.editor_project_roots() != projects
                    || s.store.external_editor != previous
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Some(editor)) => {
                        s.settings_panel.external_editor_review = Some(EditorReview {
                            editor,
                            projects,
                            previous,
                        });
                    }
                    Ok(None) => {}
                    Err(error) => s.report(Err(error)),
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
    fn confirm_external_editor(
        &mut self,
        expected: &crate::file_actions::ExternalEditor,
    ) -> Result<()> {
        ensure!(self.save_enabled, "本地工作台设置为只读，不能保存");
        ensure!(
            self.page == Settings
                && self.settings_panel.section == Section::General
                && crate::file_actions::trusted_editor_available(),
            "工作台或当前平台已改变，请重新选择"
        );
        let review = self
            .settings_panel
            .external_editor_review
            .as_ref()
            .context("请先选择并验证编辑器")?;
        ensure!(
            &review.editor == expected
                && review.projects == self.editor_project_roots()
                && review.previous == self.store.external_editor,
            "编辑器或项目范围已改变，请重新选择"
        );
        self.store.external_editor = Some(expected.clone());
        self.settings_panel.external_editor_review = None;
        self.dirty = true;
        self.save();
        self.info("已保存可信外部 IDE 设置，不会自动执行");
        Ok(())
    }
    fn external_editor_settings(&self, cx: &C) -> Div {
        let available = crate::file_actions::trusted_editor_available();
        let configured = self.store.external_editor.as_ref();
        let busy = self.settings_panel.external_editor_busy;
        let mut panel = card()
            .child(section_title(
                "可信外部 IDE",
                "可选已安装的原生编辑器。只传入一个已验证项目文本文件的绝对路径，不接受命令、脚本或项目内程序；只有手动从文件菜单选择才启动。",
            ))
            .child(hint(
                "编辑器更新后必须重新选择并信任；程序自身的插件、配置和行为由用户信任，不是沙箱。",
            ));
        if let Some(editor) = configured {
            panel = panel
                .child(text(editor.path.display().to_string()))
                .child(hint(format!("SHA-256: {}", editor.fingerprint())));
        } else {
            panel = panel.child(hint("未设置自选编辑器；保留原有系统文本编辑动作可用性。"));
        }
        if !available {
            panel = panel.child(note(
                "当前平台未提供可验证程序身份的自选 IDE 启动方式。",
                DIM,
            ));
        }
        if busy {
            return panel.child(pill("正在后台验证所选程序…"));
        }
        if let Some(review) = self.settings_panel.external_editor_review.as_ref() {
            let expected = review.editor.clone();
            panel = panel
                .child(note(
                    "核对以下实际路径和 SHA-256 后，明确确认信任此原生程序。",
                    BLUE,
                ))
                .child(text(review.editor.path.display().to_string()))
                .child(hint(format!("SHA-256: {}", review.editor.fingerprint())))
                .child(
                    settings_row()
                        .when(self.save_enabled && available, |row| {
                            row.child(action(
                                cx,
                                "editor-trust-confirm",
                                "信任并启用",
                                move |s, _, _| s.confirm_external_editor(&expected),
                            ))
                        })
                        .child(action(cx, "editor-trust-cancel", "取消", |s, _, _| {
                            s.settings_panel.external_editor_review = None;
                            Ok(())
                        })),
                );
        } else if self.save_enabled {
            panel = panel.child(
                settings_row()
                    .when(available, |row| {
                        row.child(action(
                            cx,
                            "editor-trust-picker",
                            "选择原生编辑器",
                            |s, w, cx| s.choose_external_editor(w, cx),
                        ))
                    })
                    .when(configured.is_some(), |row| {
                        let expected = configured.cloned();
                        row.child(action(
                            cx,
                            "editor-trust-clear",
                            "清除自选编辑器",
                            move |s, _, _| {
                                ensure!(
                                    s.save_enabled && s.store.external_editor == expected,
                                    "编辑器设置已改变或不可保存"
                                );
                                s.store.external_editor = None;
                                s.settings_panel.external_editor_review = None;
                                s.dirty = true;
                                s.save();
                                Ok(())
                            },
                        ))
                    }),
            );
        }
        panel
    }

    fn general_settings(&self, cx: &C) -> Div {
        col()
            .gap_4()
            .child(
                card()
                    .child(section_title(
                        "启动与恢复",
                        "关闭恢复不会删除历史会话；仍会打开最近项目，并可以从会话历史继续。",
                    ))
                    .child(preference_switch(
                        cx,
                        "startup-restore",
                        "恢复上次对话",
                        "重新启动后自动选中上次打开的、未归档的会话。",
                        self.store.restore_session_on_startup,
                        |s, on| s.store.restore_session_on_startup = on,
                    ))
                    .when(self.store.sessions.is_empty(), |d| {
                        d.child(preference_switch(
                            cx,
                            "startup-onboarding",
                            "首页新手提示",
                            "仅无历史会话时显示。可随时关闭，不会改动 Runtime、项目或模型配置。",
                            !self.store.onboarding_dismissed,
                            |s, on| s.store.onboarding_dismissed = !on,
                        ))
                    }),
            )
            .child(
                card()
                    .child(section_title(
                        "后台会话通知",
                        "应用内提醒始终可用；本机系统通知为可选补充，只发送固定状态文字，不包含会话名称、提示词、路径、审批内容或密钥。",
                    ))
                    .when(self.system_notices.supported(), |d| {
                        d.child(preference_switch(
                            cx,
                            "background-system-notifications",
                            "Windows 本机系统通知",
                            "后台任务完成、中止或等待用户操作时，可请求 Windows 显示通知。短时间多个事件会合并；关闭应用后不会继续发送。",
                            self.store.background_system_notifications,
                            |s, on| {
                                s.store.background_system_notifications = on;
                                s.system_notices.set_enabled(on);
                                if on {
                                    // Existing unresolved input pre-dates this opt-in.
                                    // Remember it without emitting a new OS alert.
                                    for (&index, agent) in &s.agents {
                                        if !agent.state.requests.is_empty()
                                            && let Some(session) = s.store.sessions.get(index)
                                        {
                                            s.system_notices.observe(
                                                index,
                                                &session.id,
                                                crate::background_notices::Kind::NeedsInput,
                                                false,
                                            );
                                        }
                                    }
                                }
                            },
                        ))
                    })
                    .child(hint(self.system_notices.status_label()))
                    .child(hint("系统免打扰与通知设置可能抑制横幅；收到或未收到系统横幅都可在应用内查看真实状态。")),
            )
            .child(
                card()
                    .child(section_title(
                        "当前工作区",
                        "所有 AI 会话、文件和 Git 操作均按当前本地项目隔离。",
                    ))
                    .child(
                        settings_row()
                            .child(badge(I::FolderOpen))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w(px(180.))
                                    .gap_1()
                                    .child(text(if self.project.is_dir() {
                                        name(&self.project)
                                    } else {
                                        "尚未打开项目".into()
                                    }))
                                    .child(hint(if self.project.is_dir() {
                                        self.project.display().to_string()
                                    } else {
                                        "选择一个本地目录开始工作。".into()
                                    })),
                            )
                            .child(btn(cx, "选择项目", I::FolderOpen, |s, w, cx| {
                                s.choose(w, cx);
                                Ok(())
                            })),
                    )
                    .child(
                        settings_row()
                            .child(jump(cx, "最近项目", I::Folder, Connect))
                            .child(jump(cx, "会话历史", I::Undo2, History)),
                    ),
            )
            .child(self.external_editor_settings(cx))
    }

    fn appearance_settings(&self, cx: &C) -> Div {
        let layout = &self.store.layout;
        let mut presets = settings_row();
        for (preset, label, left, right, bottom) in [
            ("compact", "紧凑", 205., 245., 185.),
            ("standard", "标准", 228., 280., 215.),
            ("spacious", "宽松", 285., 350., 275.),
        ] {
            let active = (layout.left_width - left).abs() < 1.
                && (layout.right_width - right).abs() < 1.
                && (layout.terminal_height - bottom).abs() < 1.;
            presets = presets.child(choice(
                cx,
                format!("layout-{preset}"),
                label,
                active,
                move |s, _, _| {
                    ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                    s.store.layout.left_width = left;
                    s.store.layout.right_width = right;
                    s.store.layout.terminal_height = bottom;
                    s.dirty = true;
                    s.save();
                    Ok(())
                },
            ));
        }
        col()
            .gap_4()
            .child(
                card()
                    .child(section_title(
                        "主题",
                        "当前版本以高可读性的浅色工作台为主，遵循系统显示缩放。",
                    ))
                    .child(
                        settings_row()
                            .child(badge(I::Sun))
                            .child(
                                col()
                                    .flex_1()
                                    .gap_1()
                                    .child(text("浅色 · Fluent"))
                                    .child(hint("白色主面板、浅灰导航、蓝色选中状态")),
                            )
                            .child(pill("当前主题")),
                    )
                    .child(hint("深色主题尚未提供。")),
            )
            .child(
                card()
                    .child(section_title(
                        "工作台面板",
                        "偏好会记住。窄窗口会暂时隐藏空间不足的右侧栏，不覆盖保存的宽度。",
                    ))
                    .child(preference_switch(
                        cx,
                        "appearance-left",
                        "展开左侧项目与会话导航",
                        "关闭后仍保留快捷导航图标。",
                        !self.collapsed,
                        |s, on| {
                            s.collapsed = !on;
                            s.store.layout.left_collapsed = !on;
                        },
                    ))
                    .child(div().h(px(1.)).bg(rgb(LINE)))
                    .child(preference_switch(
                        cx,
                        "appearance-right",
                        "显示右侧文件与变更",
                        "空间足够的对话窗口显示右栏。",
                        layout.right_visible,
                        |s, on| s.store.layout.right_visible = on,
                    ))
                    .child(div().h(px(1.)).bg(rgb(LINE)))
                    .child(preference_switch(
                        cx,
                        "appearance-terminal",
                        "显示底部终端",
                        "仅改变对话面板显示偏好，不会启动或关闭终端进程。",
                        self.split,
                        |s, on| {
                            s.split = on;
                            s.store.layout.terminal_visible = on;
                        },
                    )),
            )
            .child(
                card()
                    .child(section_title(
                        "面板尺寸",
                        "可选尺寸组合，也可以在对话工作台直接拖动分隔线。",
                    ))
                    .child(presets)
                    .child(hint(format!(
                        "左侧 {:.0} px · 右侧 {:.0} px · 终端 {:.0} px",
                        layout.left_width, layout.right_width, layout.terminal_height
                    )))
                    .child(settings_row().child(btn(
                        cx,
                        "恢复默认布局",
                        I::Undo2,
                        |s, _, _| {
                            ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                            s.store.layout = data::LayoutPrefs::default();
                            s.collapsed = false;
                            s.split = false;
                            s.dirty = true;
                            s.save();
                            Ok(())
                        },
                    ))),
            )
    }

    fn behavior_settings(&self, cx: &C) -> Div {
        let mut levels = settings_row();
        for (level, label) in [
            ("", "自动"),
            ("off", "关闭"),
            ("low", "低"),
            ("medium", "中"),
            ("high", "高"),
            ("xhigh", "极高"),
        ] {
            levels = levels.child(choice(
                cx,
                format!("default-thinking-{level}"),
                label,
                self.store.thinking == level,
                move |s, _, _| {
                    ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                    s.store.thinking = level.into();
                    s.dirty = true;
                    s.save();
                    Ok(())
                },
            ));
        }
        col()
            .gap_4()
            .child(
                card()
                    .child(section_title(
                        "新对话默认模型",
                        "新建会话继承默认设置。已运行会话以其 OMP 返回的实际模型配置为准。",
                    ))
                    .child(field(
                        self,
                        "model",
                        "模型标识（提供商/模型 ID；留空由 OMP 选择）",
                    ))
                    .child(
                        settings_row()
                            .child(primary_btn(
                                cx,
                                "保存默认模型",
                                I::Check,
                                |s, _, cx| {
                                    ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                                    s.store.model = s.val("model", cx).trim().into();
                                    s.dirty = true;
                                    s.save();
                                    s.info("默认模型已更新；新建会话生效");
                                    Ok(())
                                },
                            ))
                            .child(btn(
                                cx,
                                "管理模型与服务商",
                                I::ArrowRight,
                                |s, _, _| {
                                    s.settings_panel.section = Section::Models;
                                    if !s.settings_panel.project_matches(&s.project)
                                        && !s.settings_panel.busy
                                    {
                                        s.refresh_settings();
                                    }
                                    Ok(())
                                },
                            )),
                    )
                    .child(hint(format!(
                        "当前默认：{}",
                        if self.store.model.is_empty() {
                            "跟随 OMP".into()
                        } else {
                            self.store.model.clone()
                        }
                    ))),
            )
            .child(
                card()
                    .child(section_title(
                        "默认思考强度",
                        "实际可用的思考级别由所选模型与 OMP 运行时决定。",
                    ))
                    .child(levels)
                    .child(hint("选择后自动保存，应用于新建会话。")),
            )
    }

    fn permissions_settings(&self, cx: &C) -> Div {
        col().gap_4()
            .child(card().child(section_title("新对话工具模式","此设置只影响之后创建的会话；当前会话可在对话选项中单独调整。"))
                .child(settings_row().child(choice(cx,"access-chat","仅对话",self.store.readonly,|s,_,_|{
                    ensure!(s.save_enabled,"本地工作台设置为只读，不能保存");
                    s.store.readonly=true;s.dirty=true;s.save();Ok(())
                })).child(choice(cx,"access-tools","使用 OMP 工具",!self.store.readonly,|s,_,_|{
                    ensure!(s.save_enabled,"本地工作台设置为只读，不能保存");
                    s.store.readonly=false;s.dirty=true;s.save();Ok(())
                })))
                .child(note("仅对话不会默认加载项目扩展和工具；主动执行原生指令仍可能启动子进程。工具模式仅应在信任项目、运行时与配置时开启。",DIM)))
            .child(card().child(section_title("工具审批","Studio 使用原生 OMP 权限机制，不提供自动代为同意的选项。"))
                .child(settings_row().child(choice(cx,"approval-ask","每次询问",!self.store.follow_runtime_approval,|s,_,_|{
                    ensure!(s.save_enabled,"本地工作台设置为只读，不能保存");
                    s.store.follow_runtime_approval=false;s.dirty=true;s.save();Ok(())
                })).child(choice(cx,"approval-native","遵循 OMP 设置",self.store.follow_runtime_approval,|s,_,_|{
                    ensure!(s.save_enabled,"本地工作台设置为只读，不能保存");
                    s.store.follow_runtime_approval=true;s.dirty=true;s.save();Ok(())
                })))
                .child(note("默认每次询问（OMP always-ask）。选择遵循 OMP 设置后，工具权限由现有运行时策略决定；Studio 不绕过确认。",DIM)))
            .child(card().child(section_title("任务开始前的保护","代码快照在本机记录项目改动前的可恢复状态。"))
                .child(preference_switch(cx,"permissions-checkpoints","任务前自动快照","可能包含项目敏感文件，存储在本地 Studio 数据目录。",self.store.checkpoints,|s,on|s.store.checkpoints=on)))
    }

    fn terminal_settings(&self, cx: &C) -> Div {
        col().gap_4()
            .child(card().child(section_title("对话内终端","终端在原生窗口中运行，使用当前项目作为工作目录。"))
                .child(preference_switch(cx,"terminal-panel","默认显示底部终端","关闭面板不会停止终端中正在运行的命令。",self.split,|s,on|{s.split=on;s.store.layout.terminal_visible=on;}))
                .child(hint(format!("已保存的终端面板高度：{:.0} px，可在工作台拖动调整。",self.store.layout.terminal_height)))
                .child(settings_row().child(jump(cx,"打开终端",I::SquareTerminal,Shell))
                    .child(jump(cx,"SSH / WSL 入口",I::Globe,Connect))))
            .child(card().child(section_title("终端使用说明","当前本地终端使用平台默认启动方式；SSH、WSL 保留在连接与项目页。"))
                .child(text(if cfg!(windows){"本地终端：Windows PowerShell"}else{"本地终端：系统 SHELL（缺省时使用 /bin/sh）"}))
                .child(hint("滚轮 / Shift+PgUp 查看历史 · 拖动文本选择 · Ctrl+Shift+V 粘贴。终端输入焦点内不会截获全局工作台快捷键。")))
    }

    fn git_settings(&self, cx: &C) -> Div {
        col()
            .gap_4()
            .child(
                card()
                    .child(section_title(
                        "对话右侧变更视图",
                        "在工作台中快速查看当前项目文件或 Git 工作区差异。",
                    ))
                    .child(
                        settings_row()
                            .child(choice(
                                cx,
                                "right-files",
                                "文件树",
                                !self.store.layout.right_changes,
                                |s, _, _| {
                                    ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                                    s.store.layout.right_changes = false;
                                    s.dirty = true;
                                    s.save();
                                    Ok(())
                                },
                            ))
                            .child(choice(
                                cx,
                                "right-diff",
                                "Git 变更",
                                self.store.layout.right_changes,
                                |s, _, _| {
                                    ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                                    s.store.layout.right_changes = true;
                                    s.dirty = true;
                                    s.save();
                                    Ok(())
                                },
                            )),
                    )
                    .child(hint(
                        "这是右侧栏开启时的默认视图。不会执行 Git 命令、提交、拉取或推送。",
                    ))
                    .child(settings_row().child(jump(cx, "打开 Git 变更页", I::Replace, Git))),
            )
            .child(
                card()
                    .child(section_title(
                        "当前项目",
                        "Git 页支持工作区差异、分支、提交、暂存、工作树和安全审查。",
                    ))
                    .child(text(if self.project.is_dir() {
                        name(&self.project)
                    } else {
                        "尚未打开项目".into()
                    }))
                    .child(hint(
                        "工作区已有修改与 AI 快照是不同记录；恢复前请审查待恢复文件。",
                    )),
            )
    }

    fn shortcuts_settings(&self) -> Div {
        let mut list = card().child(section_title(
            "工作台快捷键",
            "以下是当前版本实际绑定；文本输入法或终端正在处理按键时优先交给该组件。",
        ));
        for (keys, label) in [
            ("N", "新建对话"),
            ("O", "打开项目"),
            ("K", "搜索会话历史"),
            ("P", "快速打开文件 / 文件名搜索"),
            ("B", "展开或折叠左侧栏"),
            ("Shift+B", "显示或隐藏右侧栏（对话）"),
            ("J", "显示或隐藏终端"),
            ("S", "保存当前文件"),
            ("Shift+S", "保存全部文件"),
            ("W", "关闭当前文件"),
            ("F", "搜索历史 / 查找编辑器内容"),
            ("Shift+F", "项目全局内容搜索"),
            (",", "打开设置"),
        ] {
            let binding = format!(
                "{}{keys}",
                if cfg!(target_os = "macos") {
                    "⌘+"
                } else {
                    "Ctrl+"
                }
            );
            list = list.child(
                settings_row()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .py_2()
                    .child(text(label).flex_1().min_w(px(160.)))
                    .child(
                        text(binding)
                            .text_size(px(12.))
                            .px_2()
                            .py_1()
                            .rounded(px(8.))
                            .bg(rgb(GRAY)),
                    ),
            );
        }
        col().gap_4().child(list).child(
            card()
                .child(section_title(
                    "对话输入与退出",
                    "Enter 发送、Shift+Enter 换行；中文输入法组合状态下确认选字时不会发送。",
                ))
                .child(settings_row().child(pill("Enter")).child(text("发送消息")))
                .child(
                    settings_row()
                        .child(pill("Shift+Enter"))
                        .child(text("换行")),
                )
                .child(
                    settings_row()
                        .child(pill("Esc"))
                        .child(text("关闭当前菜单 / 搜索控件")),
                ),
        )
    }

    fn storage_settings(&self, cx: &C) -> Div {
        let directory = home();
        let sessions = self.store.sessions.iter().filter(|s| !s.deleted).count();
        let messages: usize = self
            .store
            .sessions
            .iter()
            .filter(|s| !s.deleted)
            .map(|s| s.messages.len())
            .sum();
        col().gap_4()
            .child(card().child(section_title("本地数据","工作台历史、草稿和界面偏好保存在本机数据目录；原生 OMP 配置与账号凭据由 OMP 管理。"))
                .child(settings_row().child(pill(format!("{sessions} 个历史会话"))).child(pill(format!("{messages} 条本地消息")))
                    .child(text(if self.save_enabled{"本地数据可写"}else{"本地数据只读"}).text_color(rgb(if self.save_enabled{GREEN}else{RED}))))
                .child(hint(directory.display().to_string()))
                .child(settings_row().child(btn(cx,"查看数据目录",I::FolderOpen,|_,_,cx|{let path=home();ensure!(path.is_dir(),"数据目录尚未创建");cx.reveal_path(&path);Ok(())}))
                    .child(btn(cx,"复制目录路径",I::Copy,|_,_,cx|{cx.write_to_clipboard(ClipboardItem::new_string(home().display().to_string()));Ok(())}))))
            .child(card().child(section_title("代码快照","在本机记录任务前的代码，用于审查和安全恢复。"))
                .child(preference_switch(cx,"storage-checkpoints","自动创建任务快照","关闭只影响未来任务，现有快照与项目文件不会删除。",self.store.checkpoints,|s,on|s.store.checkpoints=on))
                .child(note("数据目录可能包含项目文件和历史敏感内容。请自行备份并谨慎共享。",DIM)))
            .child(self.snapshot_storage_card(cx))
    }
    fn start_model_test(&mut self) -> Result<()> {
        ensure!(
            !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成"
        );
        ensure!(
            self.settings_panel.active_probe.is_none(),
            "请等待当前测试完成"
        );
        ensure!(
            self.settings_panel.auth_login_wait.is_none()
                && !self.settings_panel.auth_login_unresolved,
            "请完成并确认独立账号登录窗口结束，再发送模型测试"
        );
        let target = self
            .settings_panel
            .probe_pending
            .take()
            .context("请先选择模型")?;
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先读取模型列表")?;
        ensure!(
            inv.runtime == self.store.runtime
                && inv.project == self.project
                && inv.models.iter().any(|m| m.key() == target.key()),
            "模型目录已改变，请刷新后重试"
        );
        let agent = inv.agent.clone();
        let stamp = inv
            .models_stamp
            .clone()
            .context("无法核验模型配置版本，请刷新本地配置")?;
        let project = self.project.clone();
        let expected_project = project.clone();
        let expected_runtime = self.store.runtime.clone();
        let binary = rpc::resolve_binary(&expected_runtime)?;
        let runtime = binary.to_str().context("Runtime 路径无法读取")?.to_owned();
        let key = target.key();
        let display_key = key.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.settings_panel.probe_result = None;
        self.settings_panel.active_probe = Some(ActiveProbe {
            key,
            cancel: cancel.clone(),
        });
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ensure!(
                        native::agent_dir(&project)? == agent,
                        "OMP 配置目录已改变，请刷新"
                    );
                    ensure!(
                        native::model_stamp(&agent)? == stamp,
                        "模型配置已改变；未发送测试请求，请刷新并重新确认"
                    );
                    let result = probe::test_model(
                        &runtime,
                        &target.provider,
                        &target.id,
                        &target.key(),
                        &cancel,
                    );
                    ensure!(
                        native::agent_dir(&project)? == agent
                            && native::model_stamp(&agent)? == stamp,
                        "测试期间模型配置已改变；旧配置的结果不能证明当前连接"
                    );
                    result
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("测试进程异常终止")));
                Ok((result, cancel.load(Ordering::Acquire)))
            },
            move |s, (result, cancelled)| {
                let cancelled = cancelled
                    || s.settings_panel
                        .active_probe
                        .as_ref()
                        .is_some_and(|p| p.cancel.load(Ordering::Acquire));
                s.settings_panel.active_probe = None;
                if s.project != expected_project
                    || s.store.runtime != expected_runtime
                    || rpc::resolve_binary(&s.store.runtime).ok().as_ref() != Some(&binary)
                {
                    return;
                }
                let (message, success) = if cancelled {
                    (
                        "测试已取消。已发送的服务端请求可能仍计费。".to_owned(),
                        false,
                    )
                } else {
                    match result {
                        Ok(r) => (
                            format!(
                                "实际模型回复成功（{} 毫秒）{}",
                                r.elapsed_ms,
                                if r.exact_ok {
                                    " · 返回 OK"
                                } else {
                                    " · 返回非空文本"
                                }
                            ),
                            true,
                        ),
                        Err(e) => (format!("实际模型测试失败：{e}"), false),
                    }
                };
                s.settings_panel.probe_result = Some((display_key, message, success));
            },
        );
        Ok(())
    }
    fn login_operation_ready(&self) -> Result<()> {
        ensure!(
            !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成"
        );
        ensure!(
            !self.settings_panel.account_busy
                && self.settings_panel.auth_login_wait.is_none()
                && !self.settings_panel.auth_login_unresolved
                && self.settings_panel.active_probe.is_none()
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none(),
            "请先完成原账号操作；若已停止等待，须确认原登录窗口已结束"
        );
        Ok(())
    }

    fn require_account_binary(&self) -> Result<PathBuf> {
        self.login_operation_ready()?;
        let exact = rpc::resolve_binary(&self.store.runtime)?;
        ensure!(
            self.settings_panel.account_runtime == self.store.runtime
                && self.settings_panel.account_binary.as_ref() == Some(&exact),
            "OMP 运行时已改变，请重新读取登录服务商"
        );
        Ok(exact)
    }

    fn load_account_providers(&mut self) -> Result<()> {
        self.login_operation_ready()?;
        let expected = self.store.runtime.clone();
        let binary = rpc::resolve_binary(&expected)?;
        let runtime = binary.to_str().context("运行时路径无法读取")?.to_owned();
        self.settings_panel.account_busy = true;
        self.settings_panel.account_runtime = expected.clone();
        self.settings_panel.account_binary = Some(binary.clone());
        self.settings_panel.account_provider = None;
        self.settings_panel.accounts.clear();
        self.settings_panel.confirm_logout = None;
        self.settings_panel.account_providers.clear();
        self.settings_panel.account_status = "正在读取 OMP 登录服务商".into();
        self.job(
            move || Ok(probe::providers(&runtime)),
            move |s, result| {
                s.settings_panel.account_busy = false;
                if s.store.runtime != expected
                    || rpc::resolve_binary(&s.store.runtime).ok().as_ref() != Some(&binary)
                {
                    s.settings_panel.account_binary = None;
                    return;
                }
                match result {
                    Ok(rows) => {
                        s.settings_panel.account_status = format!(
                            "已读取 {} 个登录服务商；存在认证来源不等于已存储 OAuth 账号",
                            rows.len()
                        );
                        s.settings_panel.account_providers = rows;
                    }
                    Err(error) => s.settings_panel.account_status = format!("读取失败：{error}"),
                }
            },
        );
        Ok(())
    }
    fn load_provider_accounts(&mut self, provider: String) -> Result<()> {
        let binary = self.require_account_binary()?;
        ensure!(
            self.settings_panel
                .account_providers
                .iter()
                .any(|p| p.id == provider),
            "该服务商未在 OMP 列表中"
        );
        let runtime = binary.to_str().context("运行时路径无法读取")?.to_owned();
        let expected = self.store.runtime.clone();
        let p = provider.clone();
        self.settings_panel.account_busy = true;
        self.settings_panel.account_provider = Some(provider);
        self.settings_panel.accounts.clear();
        self.settings_panel.confirm_logout = None;
        self.settings_panel.account_status = "正在读取账号列表".into();
        self.job(
            move || Ok(probe::accounts(&runtime, &p)),
            move |s, result| {
                s.settings_panel.account_busy = false;
                if s.store.runtime != expected {
                    return;
                }
                match result {
                    Ok(rows) => {
                        s.settings_panel.account_status = format!(
                            "已读取 {} 个已存储账号；环境变量等外部凭据不在此列表",
                            rows.len()
                        );
                        s.settings_panel.accounts = rows;
                    }
                    Err(e) => s.settings_panel.account_status = format!("读取失败：{e}"),
                }
            },
        );
        Ok(())
    }
    fn confirm_account_logout(&mut self) -> Result<()> {
        let binary = self.require_account_binary()?;
        let account = self
            .settings_panel
            .confirm_logout
            .take()
            .context("未选择退出的账号")?;
        let provider = self
            .settings_panel
            .account_provider
            .clone()
            .context("未选择服务商")?;
        ensure!(
            self.settings_panel
                .accounts
                .iter()
                .any(|a| a.id == account.id
                    && a.label == account.label
                    && a.oauth == account.oauth
                    && a.stored_provider == account.stored_provider),
            "账号目录已改变，请刷新"
        );
        let runtime = binary.to_str().context("运行时路径无法读取")?.to_owned();
        let expected = self.store.runtime.clone();
        self.settings_panel.account_busy = true;
        self.settings_panel.account_status = "正在退出指定账号；请勿重复操作".into();
        self.job(
            move || Ok(probe::logout(&runtime, &provider, &account)),
            move |s, result| {
                s.settings_panel.account_busy = false;
                // A partial failure or timeout can still remove the local credential.
                // Invalidate views and require an explicit refresh rather than retry automatically.
                s.settings_panel.account_provider = None;
                s.settings_panel.account_providers.clear();
                s.settings_panel.accounts.clear();
                s.settings_panel.attempted = false;
                s.settings_panel.inventory = None;
                if s.store.runtime != expected {
                    return;
                }
                s.settings_panel.account_status = match result {
                    Ok(true) => {
                        "本地凭据已由 OMP 移除，但远端撤销失败；请在服务商官网检查授权并刷新列表"
                            .into()
                    }
                    Ok(false) => {
                        "OMP 确认账号已退出。请刷新列表及模型目录；现有会话可能需要重新启动。"
                            .into()
                    }
                    Err(e) => format!("退出结果未知或失败：{e}。请刷新核对，不要重复退出。"),
                };
            },
        );
        Ok(())
    }
    fn request_official_login(&mut self, provider: Option<String>) -> Result<()> {
        self.login_operation_ready()?;
        if let Some(id) = provider.as_deref() {
            self.require_account_binary()?;
            ensure!(
                self.settings_panel
                    .account_providers
                    .iter()
                    .any(|p| p.id == id && p.available),
                "请选择官方列表中仍可登录的提供商"
            );
        }
        self.settings_panel.auth_login_pending = Some(login::Intent::new(
            &self.store.runtime,
            &self.project,
            provider,
        )?);
        Ok(())
    }

    fn verified_login_intent(&self) -> Result<login::Intent> {
        self.login_operation_ready()?;
        let pending = self
            .settings_panel
            .auth_login_pending
            .as_ref()
            .context("请先确认官方登录")?;
        pending.verify(&self.store.runtime, &self.project)?;
        if let Some(id) = pending.provider.as_deref() {
            let exact = self.require_account_binary()?;
            ensure!(
                exact == pending.binary
                    && self
                        .settings_panel
                        .account_providers
                        .iter()
                        .any(|p| p.id == id && p.available),
                "提供商列表或 Runtime 已改变，请重新查询"
            );
        }
        Ok(pending.clone())
    }

    fn invalidate_after_login_handoff(&mut self) {
        let p = &mut self.settings_panel;
        p.account_runtime = self.store.runtime.clone();
        p.account_binary = None;
        p.account_providers.clear();
        p.account_provider = None;
        p.accounts.clear();
        p.confirm_logout = None;
        p.inventory = None;
        p.probe_result = None;
        p.attempted = false;
    }

    fn open_official_login(&mut self) -> Result<()> {
        let intent = self.verified_login_intent()?;
        ensure!(
            login::can_launch(),
            "未找到已支持的独立系统终端，请复制官方命令手动打开"
        );
        self.settings_panel.auth_login_pending = None;
        self.invalidate_after_login_handoff();
        let stop = Arc::new(AtomicBool::new(false));
        self.settings_panel.auth_login_wait = Some(stop.clone());
        self.settings_panel.account_status = format!(
            "正在启动独立 OMP 登录窗口：{}。请在系统终端/浏览器内完成；Studio 不接收账号密钥、授权码或终端输出。",
            intent.label()
        );
        let setting = intent.setting.clone();
        self.job(move || Ok(login::run(&intent,&stop)),move |s,result|{
            let p=&mut s.settings_panel;
            p.auth_login_wait=None;
            if s.store.runtime!=setting {return;}
            p.auth_login_unresolved=!cfg!(windows)||matches!(&result,Ok(login::Outcome::Unconfirmed)|Err(_));
            p.account_status=match result {
                Ok(login::Outcome::Exited(Some(0))) => "独立 OMP 登录进程或系统终端启动器已退出（退出码 0），不等于确认已登录。确认原窗口结束后请主动读取服务商，再查看实际储存的账号；运行中的聊天可能需要重新连接。".into(),
                Ok(login::Outcome::Exited(Some(n))) => format!("独立登录进程或系统终端启动器已退出（退出码 {n}）；可能取消、失败或部分写入。请确认原窗口结束并刷新核对账号，勿重复操作。"),
                Ok(login::Outcome::Exited(None)) => "独立登录进程或系统终端启动器已退出；无法确认退出码或登录结果。请确认原窗口结束并刷新账号。".into(),
                Ok(login::Outcome::Unconfirmed) => "停止等待登录窗口（或等待超时），原窗口可能仍在运行。请在独立终端正常取消/关闭并核对服务商授权，然后确认窗口已经结束。".into(),
                Err(e) => format!("无法完整确认官方登录窗口：{e}。如出现外部窗口先关闭，再核对账号；也可复制官方命令手动执行。"),
            };
        });
        Ok(())
    }

    fn copy_official_login(&mut self, cx: &mut C) -> Result<()> {
        let intent = self.verified_login_intent()?;
        let command = intent.manual_command()?;
        cx.write_to_clipboard(ClipboardItem::new_string(command));
        self.settings_panel.auth_login_pending = None;
        self.invalidate_after_login_handoff();
        self.settings_panel.auth_login_unresolved = true;
        self.settings_panel.account_status="已复制不含密钥的官方登录命令。请在独立系统终端粘贴并运行、亲自完成/取消登录；不要粘贴到 Studio 对话。完成后确认窗口结束，再主动刷新账号。".into();
        Ok(())
    }

    fn login_confirmation(&self, cx: &C) -> Div {
        let Some(intent) = &self.settings_panel.auth_login_pending else {
            return col();
        };
        card().child(title(format!("确认打开官方登录：{}？",intent.label())))
            .child(hint("使用已核对的 OMP 可执行文件和提供商 ID，在独立系统终端中执行官方 login；OMP 可能自动打开授权浏览器、联网刷新模型或解析用户配置的凭据命令。仅由你完成授权，不要向 Studio 对话/表单粘贴密钥、验证码或重定向地址。"))
            .child(hint("凭据由官方 OMP 或配置的凭据代理保存；即使启用加密偏好，官方 Runtime 仍可能回退到未加密存储。退出码 0 不是登录成功或加密证明；添加同一账号可能更新已有凭据。"))
            .when(!login::can_launch(),|d|d.child(hint("此平台未发现已支持的独立系统终端，请复制官方命令并在自己的终端运行。")))
            .child(settings_row()
                .child(action(cx,"official-login-cancel","取消",|s,_,_|{s.settings_panel.auth_login_pending=None;Ok(())}))
                .when(login::can_launch(),|d|d.child(action(cx,"official-login-confirm","确认打开独立登录窗口",|s,_,_|s.open_official_login())))
                .child(action(cx,"official-login-copy","复制官方登录命令",|s,_,cx|s.copy_official_login(cx))))
    }

    fn accounts_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let matching = state.account_runtime == self.store.runtime;
        let mut panel=card().child(section_title("已登录账号","点击后启动 OMP 官方 RPC，运行时可能联系模型提供商刷新目录或解析配置中的凭据命令；账号列表仅显示服务商和账号标识，不读取或显示密钥。退出可能撤销远端授权。"))
            .child(settings_row()
                .when(state.auth_login_wait.is_none() && !state.auth_login_unresolved,|d|d.child(primary_btn(cx,"读取 / 刷新登录服务商",I::Redo2,|s,_,_|s.load_account_providers())))
                .when(state.auth_login_wait.is_some(),|d|d.child(action(cx,"official-login-stop-wait","停止等待外部窗口",|s,_,_|{if let Some(wait)=&s.settings_panel.auth_login_wait{wait.store(true,Ordering::Release);}Ok(())})))
                .when(state.auth_login_unresolved,|d|d.child(action(cx,"official-login-window-finished","我已完成或关闭外部登录窗口",|s,_,_|{s.settings_panel.auth_login_unresolved=false;s.settings_panel.account_status="请主动刷新登录服务商，核对实际账号状态；取消/关闭窗口不代表远端授权已撤销。".into();Ok(())})))
                .child(spacer()).when(state.account_busy,|d| d.child(hint("处理中…"))))
            .when(matching && !state.account_status.is_empty(),|d|d.child(hint(&state.account_status)));
        if matching && state.account_providers.is_empty() && !state.account_busy {
            panel = panel.child(empty_state(
                I::CircleUser,
                if state.account_status.is_empty() {
                    "尚未读取账号列表"
                } else {
                    "暂无可显示的登录服务商"
                },
                "只有点击读取服务商后，才会通过 OMP 官方接口查询。",
            ));
        }
        if matching {
            for provider in &state.account_providers {
                let id = provider.id.clone();
                let login_id = provider.id.clone();
                let active = state.account_provider.as_deref() == Some(provider.id.as_str());
                panel = panel.child(
                    settings_row()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .py_2()
                        .child(
                            col()
                                .flex_1()
                                .min_w(px(185.))
                                .child(text(if provider.name.is_empty() {
                                    provider.id.clone()
                                } else {
                                    provider.name.clone()
                                }))
                                .child(hint(format!(
                                    "{} · {}",
                                    provider.id,
                                    if provider.authenticated {
                                        "存在认证来源"
                                    } else if provider.available {
                                        "可登录"
                                    } else {
                                        "不可用"
                                    }
                                ))),
                        )
                        .child(action(
                            cx,
                            format!("account-provider-{}", provider.id),
                            if active {
                                "刷新账号"
                            } else {
                                "查看账号"
                            },
                            move |s, _, _| s.load_provider_accounts(id.clone()),
                        ))
                        .when(
                            provider.available
                                && !state.account_busy
                                && state.auth_login_wait.is_none()
                                && !state.auth_login_unresolved,
                            |d| {
                                d.child(action(
                                    cx,
                                    format!("login-provider-{}", provider.id),
                                    if provider.authenticated {
                                        "添加 / 重新登录"
                                    } else {
                                        "登录此服务商"
                                    },
                                    move |s, _, _| s.request_official_login(Some(login_id.clone())),
                                ))
                            },
                        ),
                );
                if state
                    .auth_login_pending
                    .as_ref()
                    .and_then(|p| p.provider.as_deref())
                    == Some(provider.id.as_str())
                {
                    panel = panel.child(self.login_confirmation(cx));
                }
                if active {
                    let mut list = col().gap_2().pl_4();
                    for account in &state.accounts {
                        let a = account.clone();
                        let label = if account.label.is_empty() {
                            format!("账号 #{}", account.id)
                        } else {
                            account.label.clone()
                        };
                        list = list.child(
                            settings_row()
                                .child(col().flex_1().min_w(px(185.)).child(text(label)).child(
                                    hint(format!(
                                        "凭据 #{} · {} · {}",
                                        account.id,
                                        if account.oauth { "OAuth" } else { "API Key" },
                                        account.stored_provider
                                    )),
                                ))
                                .child(action(
                                    cx,
                                    format!("logout-{}-{}", provider.id, account.id),
                                    "退出账号",
                                    move |s, _, _| {
                                        ensure!(!s.settings_panel.account_busy, "请等待当前操作");
                                        s.settings_panel.confirm_logout = Some(a.clone());
                                        Ok(())
                                    },
                                )),
                        );
                    }
                    if state.accounts.is_empty() && !state.account_busy {
                        list = list.child(hint("此服务商暂无可显示的账号。"));
                    }
                    if let Some(a) = &state.confirm_logout {
                        list = list.child(
                            card()
                                .child(
                                    text(format!("确认退出 {} · 凭据 #{}？", provider.id, a.id))
                                        .text_color(rgb(RED)),
                                )
                                .child(hint(
                                    "此操作可能撤销服务端授权并影响当前正在使用此账号的会话。",
                                ))
                                .child(
                                    settings_row()
                                        .child(action(cx, "logout-cancel", "取消", |s, _, _| {
                                            s.settings_panel.confirm_logout = None;
                                            Ok(())
                                        }))
                                        .child(action(
                                            cx,
                                            "logout-confirm",
                                            "确认退出指定账号",
                                            |s, _, _| s.confirm_account_logout(),
                                        )),
                                ),
                        );
                    }
                    panel = panel.child(list);
                }
            }
        }
        panel.child(hint("账号由 OMP 自动选择与轮换，同一账号可能被更新。登录完成后请手动刷新实际账号。Studio 不提供秘密输入或凭据存储证明；登录只能通过独立官方窗口。"))
    }
    fn request_local_encryption_preference(&mut self) -> Result<()> {
        ensure!(!self.settings_panel.busy, "请等待当前配置操作");
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先读取本地 OMP 配置")?;
        ensure!(
            inv.project == self.project && inv.runtime == self.store.runtime,
            "配置已改变，请刷新"
        );
        let posture = inv.auth_posture.as_ref().context("无法确认加密偏好")?;
        self.settings_panel.auth_enable_pending = Some(
            posture
                .review()
                .context("当前有环境覆盖、已请求加密或配置不可安全修改")?,
        );
        Ok(())
    }
    fn apply_local_encryption_preference(&mut self) -> Result<()> {
        let review = self
            .settings_panel
            .auth_enable_pending
            .take()
            .context("请先确认启用偏好")?;
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新本地配置")?;
        ensure!(
            inv.project == self.project
                && inv.runtime == self.store.runtime
                && inv
                    .auth_posture
                    .as_ref()
                    .and_then(native::AuthPosture::review)
                    .as_ref()
                    == Some(&review),
            "配置范围或加密偏好已改变，请重新确认"
        );
        self.settings_work(
            "已保存 auth.encrypt=true 加密偏好；未检查实际存储、未迁移任何凭据",
            move |a, p| native::enable_preference(a, p, &review),
        )
    }
    fn auth_security_card(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let posture = state
            .inventory
            .as_ref()
            .and_then(|i| i.auth_posture.as_ref());
        let mut card=card()
            .child(section_title("凭据安全","仅在本机读取 OMP 加密配置偏好；不读取 API Key、令牌、认证数据库或 OS 凭据库，不启动 OMP 进程。"))
            .child(text("加密偏好 = 请求尝试加密，不证明凭据已加密。OMP 19.9.2 在系统凭据库不可用时仍可能写入未加密凭据。").text_color(rgb(RED)));
        if let Some(p) = posture {
            let risk = matches!(
                p.preference,
                native::EncryptionPreference::Disabled | native::EncryptionPreference::Unknown
            );
            card=card.child(text(p.preference.label()).text_color(rgb(if risk{RED}else{INK})))
                .child(hint(format!("偏好来源：{}",p.source)))
                .child(hint(format!("本地配置：{}",p.config_file.display())))
                .when(p.broker,|d|d.child(hint("检测到外部凭据服务配置（不显示地址或令牌、不连接）。本地加密偏好不代表远端存储安全。")))
                .when(p.broker_uncertain,|d|d.child(hint("发现 .env 可能配置外部凭据服务；未读取其值、未连接。")))
                .when(p.preference==native::EncryptionPreference::Disabled,|d|d.child(hint("当前偏好关闭。官方 OMP 在此模式下还可能解除已加密的本地凭据；请先审核偏好后再登录。")))
                .when(p.can_enable,|d|d.child(action(cx,"auth-pref-enable","开启加密偏好",|s,_,_|s.request_local_encryption_preference())));
            if !p.can_enable && p.preference != native::EncryptionPreference::Requested {
                card=card.child(hint("无法在此可靠覆盖环境/配置。请先审核 OMP_AUTH_ENCRYPT 或 .env 等配置，再刷新本地偏好。"));
            }
        } else {
            card = card.child(hint(
                "尚未安全读取本地加密偏好。即使 OMP 能登录，也不能据此证明其存储安全。",
            ));
        }
        if let Some(review) = &state.auth_enable_pending {
            let path = review.config_file();
            card=card.child(div().border_1().border_color(rgb(LINE)).rounded_md().p_3().flex().flex_col().gap_2()
                .child(title("确认修改加密偏好？"))
                .child(hint(format!("只将 {} 的 auth.encrypt 设为布尔值 true，保留其他键。YAML 格式及注释会重新序列化。",path.display())))
                .child(hint("确认仅对本次读取的配置版本有效；若配置、项目或凭据服务状态改变，请刷新后重新审核。"))
                .child(hint("不会读取、导入、迁移或重新加密已有凭据；未来 OMP 写入时仍可能回退到未加密存储。"))
                .child(settings_row().child(action(cx,"auth-pref-cancel","取消",|s,_,_|{s.settings_panel.auth_enable_pending=None;Ok(())}))
                    .child(action(cx,"auth-pref-confirm","确认仅保存偏好",|s,_,_|s.apply_local_encryption_preference()))));
        }
        card.child(settings_row().child(btn(cx,"刷新本地偏好",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())}))
            .child(btn(cx,"官方凭据说明",I::ExternalLink,|_,_,cx|{cx.open_url("https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/providers.md");Ok(())})))
            .child(hint("普通 OMP 模式仍不采集 API Key。官方登录由用户主动打开，仍须确认操作系统凭据库及存储策略。如本机通过独立严格配置门禁，可选择下方独立入口；不会迁移普通凭据。"))
            .child(strict_gui::status_card(cx))
    }
    /// Runtime selection is a whole-Studio decision. Do not change the
    /// executable underneath another native session or configuration job.
    fn runtime_change_blockers(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.save_enabled {
            out.push("本地工作台设置为只读，不能保存 Runtime 路径。".into());
        }
        if !self.agents.is_empty() {
            out.push(format!(
                "还有 {} 个 OMP 会话连接；请完成任务并在对应对话的选项中断开会话（历史保留）。",
                self.agents.len()
            ));
        }
        let terminals = self
            .terminals
            .iter()
            .filter(|t| t.is_omp_session() && !t.closed)
            .count();
        if terminals > 0 {
            out.push(format!(
                "还有 {terminals} 个 Studio 启动的 OMP 终端，请正常退出后关闭。"
            ));
        }
        let scheduled = self
            .store
            .sessions
            .iter()
            .filter(|s| !s.deleted && s.scheduled.is_some())
            .count();
        if scheduled > 0 {
            out.push(format!("还有 {scheduled} 个定时发送，请取消或完成。"));
        }
        if !self.forking_sessions.is_empty()
            || !self.pending_snapshots.is_empty()
            || !self.finishing_snapshots.is_empty()
            || !self.project_io.is_empty()
            || self.git_busy
        {
            out.push("会话分支、项目快照或文件/Git 操作尚未完成。".into());
        }
        let settings = &self.settings_panel;
        if settings.busy
            || settings.account_busy
            || settings.auth_login_wait.is_some()
            || settings.auth_login_unresolved
            || settings.active_probe.is_some()
            || settings.active_mcp.is_some()
            || settings.mcp_restart.is_some()
        {
            out.push("请等待账号、模型、MCP 或其他原生配置操作结束。".into());
        }
        if settings.updates.runtime_busy() || self.pending > self.quiet_pending {
            out.push("仍有后台操作未完成，请等待或取消。".into());
        }
        out
    }
    fn ensure_runtime_change_ready(&self) -> Result<()> {
        let blockers = self.runtime_change_blockers();
        ensure!(
            blockers.is_empty(),
            "不能切换 Runtime：{}",
            blockers.join("\n")
        );
        Ok(())
    }
    /// Applies either an explicitly typed/restored path or a freshly verified
    /// installed runtime. Prior settings and files are not deleted. The view
    /// field is synchronised on the next UI render, including worker completions.
    fn commit_runtime_setting(&mut self, setting: String, verified: Option<rpc::RuntimeInfo>) {
        if self.store.runtime != setting {
            self.store.previous_runtime = Some(self.store.runtime.clone());
            self.store.runtime = setting.clone();
        }
        self.settings_panel.pending_runtime_field = Some(setting);
        self.settings_panel.runtime_restore_pending = None;
        self.settings_panel.auth_enable_pending = None;
        self.settings_panel.auth_login_pending = None;
        self.settings_panel.account_binary = None;
        self.settings_panel.account_providers.clear();
        self.settings_panel.account_provider = None;
        self.settings_panel.accounts.clear();
        self.settings_panel.probe_result = None;
        self.settings_panel.probe_pending = None;
        self.settings_panel.confirm_logout = None;
        self.settings_panel.mcp_history.clear();
        self.settings_panel.mcp_history_selection = None;
        self.settings_panel.mcp_active_identity = None;
        self.settings_panel.mcp_test_pending = None;
        self.settings_panel.mcp_restart_pending = None;
        self.settings_panel.mcp_transfer = None;
        self.settings_panel.skill_update_pending = None;
        self.settings_panel.skill_restore_pending = None;
        self.discard_skill_stage();
        self.settings_panel.attempted = false;
        self.settings_panel.inventory = None;
        self.dirty = true;
        self.save();
        if let Some(info) = verified {
            self.version = info.version;
            self.runtime_path = info.path.display().to_string();
            self.runtime_error.clear();
        } else {
            self.detect();
        }
    }
    pub(crate) fn sync_runtime_setting_field(&mut self, w: &mut Window, cx: &mut C) {
        if let Some(setting) = self.settings_panel.pending_runtime_field.take() {
            self.set("runtime", setting, w, cx);
        }
    }
    fn disconnect_idle_runtime_agents(&mut self) -> Result<()> {
        ensure!(
            self.forking_sessions.is_empty()
                && self.pending_snapshots.is_empty()
                && self.finishing_snapshots.is_empty()
                && self.project_io.is_empty()
                && self.settings_panel.mcp_restart.is_none(),
            "请等待会话或项目后台操作"
        );
        ensure!(
            self.agents
                .values()
                .all(|agent| agent.can_graceful_restart()),
            "仍有 OMP 会话未明确处于空闲稳定状态，请等待或单独断开"
        );
        // The existing Agent drop path attempts EOF and reaps owned children.
        // Do not block the render thread while closing several idle runtimes.
        let agents = std::mem::take(&mut self.agents);
        self.chat_approvals.clear();
        self.rebuild_image_budget();
        self.job(
            move || {
                drop(agents);
                Ok(())
            },
            |s, ()| s.info("已断开此前明确空闲的 OMP 会话；历史记录保留"),
        );
        Ok(())
    }
    fn runtime_settings(&self, cx: &C) -> Div {
        col().gap_4().child(card()
            .child(settings_row().child(badge(I::Bot)).child(title("oh-my-pi Runtime")).child(spacer()).child(pill(&self.version)))
            .child(field(self,"runtime","运行时完整路径（留空自动查找）"))
            .child(hint(format!("当前检测路径：{}",self.runtime_path)))
            .when(self.settings_panel.inventory.is_some(),|d|d.child(hint(format!("本地 OMP 配置目录：{}",self.settings_panel.inventory.as_ref().unwrap().agent.display()))))
            .when(!self.runtime_error.is_empty(),|d|d.child(text(&self.runtime_error).text_color(rgb(RED))))
            .child(settings_row().child(primary_btn(cx,"保存并检查",I::Redo2,|s,_,cx|{
                s.ensure_runtime_change_ready()?;
                let setting=s.val("runtime",cx).trim().to_owned();
                ensure!(setting.is_empty()||Path::new(&setting).is_absolute(),"请填写绝对路径或留空自动查找");
                s.commit_runtime_setting(setting,None);Ok(())
            })).child(btn(cx,"安装说明",I::ExternalLink,|_,_,cx|{
                cx.open_url("https://github.com/can1357/oh-my-pi#install");Ok(())
            })))
            .child(hint("切换 Runtime 需先断开现有 OMP 会话；便携版默认仍优先使用同目录 omp.exe。下方可安装已下载且校验的官方独立版本。"))
            .when(!self.agents.is_empty(),|d|d.child(action(cx,"runtime-disconnect-idle","断开全部明确空闲的 OMP 会话",|s,_,_|s.disconnect_idle_runtime_agents())))
            .when(self.store.previous_runtime.is_some(),|d|{
                let previous=self.store.previous_runtime.as_ref().unwrap();
                d.child(hint(format!("上一个 Runtime 设置：{}",if previous.is_empty(){"自动查找（优先内置）"}else{previous.as_str()})))
                    .child(action(cx,"runtime-restore-previous","恢复上一个 Runtime 设置",|s,_,_|{
                        s.settings_panel.runtime_restore_pending=s.store.previous_runtime.clone();Ok(())
                    }))
            })
            .when(self.settings_panel.runtime_restore_pending.is_some(),|d|d.child(card().child(title("确认恢复旧 Runtime 设置？"))
                .child(hint("将重新检测以前选中的路径；不会删除新版本或覆盖内置 Runtime。若旧路径已失效，诊断会提示。"))
                .child(settings_row().child(action(cx,"runtime-restore-cancel","取消",|s,_,_|{s.settings_panel.runtime_restore_pending=None;Ok(())}))
                .child(action(cx,"runtime-restore-confirm","确认恢复并检查",|s,_,_|{
                    s.ensure_runtime_change_ready()?;
                    let previous=s.settings_panel.runtime_restore_pending.clone().context("请先确认恢复")?;
                    ensure!(s.store.previous_runtime.as_ref()==Some(&previous),"上一次 Runtime 设置已改变，请重新确认");
                    s.commit_runtime_setting(previous,None);Ok(())
                })))))
            .when(!self.runtime_change_blockers().is_empty(),|d|d.child(col().gap_1()
                .children(self.runtime_change_blockers().into_iter().map(|reason|hint(reason))))))
            .child(card().child(section_title("账号与运行时诊断","使用 OMP 自身登录与凭据库；官方登录由独立系统控制台或终端完成，不捕获输入输出。其他内置诊断终端会显示原生命令输出，请勿用于输入密钥。"))
                .child(settings_row()
                    .when(self.settings_panel.auth_login_wait.is_none()&&!self.settings_panel.auth_login_unresolved,|d|d.child(primary_btn(cx,"选择提供商 · 官方登录",I::Globe,|s,_,_|s.request_official_login(None))))
                    .child(btn(cx,"模型诊断",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP 模型",&["models"],w,cx))))
                .child(settings_row()
                    .child(btn(cx,"官方渠道检查（不安装）",I::Redo2,|s,w,cx|s.settings_terminal("OMP 官方更新检查",&["update","--check"],w,cx)))
                    .child(btn(cx,"打开 OMP 终端",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP",&[],w,cx))))
                .child(hint("在下方账号列表可点选具体提供商，直接进入该服务商官方登录。请使用独立系统终端（而非 Studio 内置终端）完成原生账号授权；Studio 不收集密钥。")))
            .when(self.settings_panel.auth_login_pending.as_ref().is_some_and(|i|i.provider.is_none()),|d|d.child(self.login_confirmation(cx)))
            .child(self.auth_security_card(cx))
            .child(self.accounts_settings(cx))
            .child(self.runtime_update_card(cx))
    }
    fn models_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let inv = state.inventory.as_ref();
        let mut catalog = card()
            .child(section_title(
                if inv.is_some_and(|i|i.online_catalog) {"OMP 模型目录与本地配置"}else{"本地配置模型"},
                if inv.is_some_and(|i|i.online_catalog) {"明确查询的 OMP 目录可能使用缓存；未列出的本地定义仍可查看，均不等于实际连接成功。"}else{"只读取 models.yml / models.yaml 中的自定义模型，不启动 OMP、不联系提供商；内置/发现模型须明确查询。"},
            ))
            .child(settings_row().child(btn(cx,"登录内置服务商 / 管理账号",I::Globe,|s,_,_|{s.settings_panel.select_runtime();s.refresh_settings();Ok(())})))
            .child(settings_row().child(div().flex_1().min_w(px(190.)).child(self.input("model_search"))).child(btn(
                cx,
                "刷新本地配置",
                I::Redo2,
                |s, _, _| {
                    s.refresh_settings();
                    Ok(())
                },
            )))
            .child(
                settings_row()
                    .child(choice(
                        cx,
                        "model-favorites",
                        "仅收藏",
                        state.favorites_only,
                        |s, _, _| {
                            s.settings_panel.favorites_only = !s.settings_panel.favorites_only;
                            s.settings_panel.model_page = 0;
                            Ok(())
                        },
                    ))
                    .child(spacer())
                    .child(btn(cx, "在线查询目录", I::Globe, |s, _, _| {
                        ensure!(!s.settings_panel.busy && s.settings_panel.inventory.as_ref().is_some_and(|i|i.project==s.project&&i.runtime==s.store.runtime),"请先读取当前本地配置");
                        s.settings_panel.catalog_confirm=true;
                        Ok(())
                    })),
            )
            .child(hint(
                "默认只读本地配置。在线目录查询可能访问多个已配置或内置提供商（不只当前模型），需要明确确认。OMP 普通 models 查询禁用 !command 凭据解析；Studio 不执行强制 models refresh。",
            ))
            .child(hint("实际连接测试：在独立无工具会话发送固定短消息，核对所选模型真实回复。仅在确认后发起，可能产生 Token 用量和计费。"));
        if state.catalog_confirm {
            catalog=catalog.child(card().child(title("确认在线查询目录？"))
                .child(hint("OMP 可能联系多个内置和已配置提供商以发现模型或读取缓存。将使用 OMP 原有认证流程，不触发强制刷新或 !command 凭据命令。仅在信任此运行时和配置时继续。"))
                .child(settings_row().child(action(cx,"catalog-cancel","取消",|s,_,_|{s.settings_panel.catalog_confirm=false;Ok(())}))
                    .child(action(cx,"catalog-confirm","确认在线查询一次",|s,_,_|{ensure!(!s.settings_panel.busy&&s.settings_panel.catalog_confirm,"请先确认查询");s.settings_panel.catalog_confirm=false;s.reload_settings(true);Ok(())}))));
        }
        if let Some(pending) = &state.probe_pending {
            catalog=catalog.child(card().child(text(format!("测试 {}？",pending.key())))
                .child(hint("将通过 OMP 联系模型服务并解析其凭据。运行时启动还可能刷新其他内置/已配置模型目录、解析配置中的凭据命令；不会发送项目文件或历史对话，不加载 MCP / Skills。仅限可信配置，取消不能撤销已发生的计费。"))
                .child(settings_row().child(action(cx,"model-test-cancel-pending","取消",|s,_,_|{s.settings_panel.probe_pending=None;Ok(())}))
                    .child(action(cx,"model-test-confirm","确认发送测试请求",|s,_,_|s.start_model_test()))));
        }
        if let Some(active) = &state.active_probe {
            catalog = catalog.child(
                settings_row()
                    .child(hint(format!("正在测试 {}（最长 60 秒）", active.key)))
                    .child(spacer())
                    .child(action(
                        cx,
                        "model-test-cancel",
                        "取消测试",
                        |s, _, _| {
                            if let Some(active) = &s.settings_panel.active_probe {
                                active.cancel.store(true, Ordering::Release);
                            }
                            Ok(())
                        },
                    )),
            );
        }
        if let Some((key, result, ok)) = &state.probe_result {
            catalog = catalog.child(
                card()
                    .child(text(key.clone()))
                    .child(text(result.clone()).text_color(rgb(if *ok { 0x16A34A } else { RED }))),
            );
        }
        if let Some(inv) = inv {
            let q = self.val("model_search", cx).to_lowercase();
            let mut models: Vec<_> = inv
                .models
                .iter()
                .filter(|m| {
                    let key = m.key();
                    (!state.favorites_only || self.store.model_favorites.contains(&key))
                        && format!("{} {} {}", key, m.name, m.provider)
                            .to_lowercase()
                            .contains(&q)
                })
                .collect();
            models.sort_by_key(|m| !self.store.model_favorites.contains(&m.key()));
            let total = models.len();
            let start = (state.model_page * 40).min(total.saturating_sub(1) / 40 * 40);
            for m in models.iter().skip(start).take(40) {
                let key = m.key();
                let favorite = self.store.model_favorites.contains(&key);
                let current = self.store.model == key;
                let k = key.clone();
                let set_key = key.clone();
                let test_target = (**m).clone();
                let detail_key = key.clone();
                let detail_open = state.model_detail.as_deref() == Some(key.as_str());
                catalog = catalog.child(
                    settings_row()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .py_2()
                        .child(
                            col()
                                .flex_1()
                                .min_w(px(185.))
                                .gap_1()
                                .child(
                                    text(if m.name.is_empty() {
                                        m.id.clone()
                                    } else {
                                        m.name.clone()
                                    })
                                    .truncate(),
                                )
                                .child(hint(format!("{} · {}", key, m.limits_label())).truncate())
                                .child(hint(m.source_label(inv.online_catalog))),
                        )
                        .child(action(
                            cx,
                            format!("model-detail-{key}"),
                            if detail_open {
                                "收起详情"
                            } else {
                                "详情"
                            },
                            move |s, _, _| {
                                if s.settings_panel.model_detail.as_deref()
                                    == Some(detail_key.as_str())
                                {
                                    s.settings_panel.model_detail = None;
                                } else {
                                    s.settings_panel.model_detail = Some(detail_key.clone());
                                }
                                Ok(())
                            },
                        ))
                        .child(action(
                            cx,
                            format!("fav-{key}"),
                            if favorite { "已收藏" } else { "收藏" },
                            move |s, _, _| {
                                ensure!(s.save_enabled, "本地工作台设置为只读，不能保存");
                                if s.store.model_favorites.contains(&k) {
                                    s.store.model_favorites.retain(|v| v != &k);
                                } else {
                                    s.store.model_favorites.push(k.clone());
                                }
                                s.dirty = true;
                                s.save();
                                Ok(())
                            },
                        ))
                        .when(state.active_probe.is_none(), |d| {
                            d.child(action(
                                cx,
                                format!("test-{key}"),
                                "测试",
                                move |s, _, _| {
                                    ensure!(
                                        s.settings_panel.active_probe.is_none(),
                                        "请等待当前连接测试"
                                    );
                                    s.settings_panel.probe_pending = Some(test_target.clone());
                                    Ok(())
                                },
                            ))
                        })
                        .child(action(
                            cx,
                            format!("default-{key}"),
                            if current { "默认" } else { "设为默认" },
                            move |s, w, cx| s.set_default_provider_model(&set_key, w, cx),
                        )),
                );
                if detail_open {
                    let mut detail = card()
                        .p_2()
                        .gap_1()
                        .child(text(format!(
                            "{} · {}",
                            key,
                            m.source_label(inv.online_catalog)
                        )))
                        .child(hint(m.limits_label()));
                    for line in m.detail_lines() {
                        detail = detail.child(hint(line).whitespace_normal());
                    }
                    catalog = catalog.child(detail);
                }
            }
            if models.is_empty() {
                catalog = catalog.child(empty_state(
                    I::Bot,
                    "没有匹配的模型",
                    "调整搜索条件、配置自定义服务商，或明确发起在线查询。",
                ));
            }
            if models.len() > 40 {
                catalog = catalog.child(
                    settings_row()
                        .child(btn(cx, "上一页", I::Undo2, move |s, _, _| {
                            s.settings_panel.model_page = (start / 40).saturating_sub(1);
                            Ok(())
                        }))
                        .child(hint(format!(
                            "{}–{} / {}",
                            start + 1,
                            (start + 40).min(models.len()),
                            models.len()
                        )))
                        .child(spacer())
                        .child(btn(cx, "下一页", I::ArrowRight, move |s, _, _| {
                            if start + 40 < total {
                                s.settings_panel.model_page = start / 40 + 1;
                            }
                            Ok(())
                        })),
                );
            }
        } else {
            catalog = catalog.child(empty_state(
                I::Bot,
                if state.busy {
                    "正在读取本地配置"
                } else {
                    "尚未读取模型目录"
                },
                "点击刷新本地配置，不会向模型服务发起请求。",
            ));
        }

        let mut form=card().child(section_title("自定义服务商 / 模型","直接更新 OMP 的 models.yml / models.yaml，保留未编辑字段，保存会重排 YAML 格式和注释。"))
            .child(settings_row().child(btn(cx,"OpenAI",I::Plus,|s,w,cx|{
                s.settings_preset("my-openai","https://api.openai.com/v1","openai-completions",false,w,cx);Ok(())
            })).child(btn(cx,"Anthropic",I::Plus,|s,w,cx|{
                s.settings_preset("my-anthropic","https://api.anthropic.com","anthropic-messages",false,w,cx);Ok(())
            })).child(btn(cx,"Gemini",I::Plus,|s,w,cx|{
                s.settings_preset("my-gemini","https://generativelanguage.googleapis.com/v1beta","google-generative-ai",false,w,cx);Ok(())
            }))).child(settings_row()
                .child(btn(cx,"DeepSeek",I::Plus,|s,w,cx|{
                    s.settings_preset("my-deepseek","https://api.deepseek.com","openai-completions",false,w,cx);Ok(())
                })).child(btn(cx,"OpenRouter",I::Plus,|s,w,cx|{
                    s.settings_preset("my-openrouter","https://openrouter.ai/api/v1","openai-completions",false,w,cx);Ok(())
                })).child(btn(cx,"Ollama",I::Plus,|s,w,cx|{
                    s.settings_preset("my-ollama","http://localhost:11434/v1","openai-completions",true,w,cx);Ok(())
                })).child(btn(cx,"自定义",I::Plus,|s,w,cx|{
                    s.settings_preset("","","openai-completions",false,w,cx);Ok(())
                })))
            .child(field(self,"provider_id","服务商 ID"))
            .child(field(self,"provider_url","Base URL（不包含密钥或查询参数）"));
        let mut api = settings_row();
        for (value, label) in [
            ("openai-completions", "Chat Completions"),
            ("openai-responses", "Responses"),
            ("anthropic-messages", "Anthropic"),
            ("google-generative-ai", "Gemini"),
        ] {
            api = api.child(choice(
                cx,
                format!("api-{value}"),
                label,
                state.api() == value,
                move |s, _, _| {
                    s.settings_panel.provider_api = value.into();
                    if value != "openai-completions" && value != "openai-responses" {
                        s.settings_panel.discovery = false;
                    }
                    Ok(())
                },
            ));
        }
        form=form.child(api).child(settings_row()
            .child(choice(cx,"auth-env","环境变量凭据",state.provider_auth==Auth::Env,|s,_,_|{s.settings_panel.provider_auth=Auth::Env;Ok(())}))
            .child(choice(cx,"auth-none","无认证 / 本地",state.provider_auth==Auth::None,|s,_,_|{s.settings_panel.provider_auth=Auth::None;Ok(())}))
            .when(state.editing_provider.is_some(),|d|d.child(choice(cx,"auth-retain","保留原认证",state.provider_auth==Auth::Retain,|s,_,_|{s.settings_panel.provider_auth=Auth::Retain;Ok(())}))))
            .when(state.provider_auth==Auth::Env,|d|d.child(field(self,"provider_env","API Key 环境变量名（如 MY_PROVIDER_KEY，不填写密钥本身）")))
            .child(hint("内置服务商请使用独立 OMP 官方登录。自定义服务商可引用您已配置的系统环境变量；Studio 不采集密钥。环境变量不提供隔离：原生 shell、MCP 和扩展可能继承；仅对话模式中主动执行相关原生命令仍可能暴露变量。请只在完全可信配置中使用。"))
            .child(field(self,"provider_model","模型 ID（启用发现或仅修改已有服务商时可留空）"))
            .when(state.editing_model.is_some(),|d|d.child(hint("当前编辑已选手动模型。保持原模型 ID，若需新模型请从服务商行选择编辑 / 添加模型。空 Token 参数由 OMP 原生决定。")))
            .child(field(self,"provider_label","模型显示名（可选）"))
            .child(settings_row().child(field(self,"provider_context","上下文 Token（留空由 OMP 决定）").flex_1().min_w(px(140.)))
                .child(field(self,"provider_output","最大输出 Token（留空由 OMP 决定）").flex_1().min_w(px(140.))))
            .child(settings_row()
                .child(choice(cx,"provider-reasoning","推理能力",state.reasoning,|s,_,_|{s.settings_panel.reasoning = !s.settings_panel.reasoning;Ok(())}))
                .child(choice(cx,"provider-images","图片输入",state.images,|s,_,_|{s.settings_panel.images = !s.settings_panel.images;Ok(())}))
                .child(choice(cx,"provider-discovery","自动发现",state.discovery,|s,_,_|{s.settings_panel.discovery = !s.settings_panel.discovery;Ok(())})))
            .child(primary_btn(cx,"审核保存服务商 / 模型",I::Check,|s,_,cx|s.review_provider_save(cx)));
        if let Some(pending) = &state.provider_save_pending {
            let impact = self.provider_impact(&pending.edit.id);
            let mut blockers = if pending.context.selected.is_some() {
                impact.blockers(pending.changes_route)
            } else if impact.terminal_or_account {
                vec!["请先结束 OMP 配置终端或账号操作。".into()]
            } else {
                Vec::new()
            };
            if self.require_provider_context(&pending.context).is_err() {
                blockers.push("配置、项目或 Runtime 已改变，请取消并刷新后重新审核。".into());
            }
            if state.active_probe.is_some() || !self.save_enabled {
                blockers.push("当前模型测试尚未结束或工作台设置只读。".into());
            }
            form = card()
                .child(title("确认保存所审核的服务商配置"))
                .child(text(format!("服务商：{} · {}", pending.edit.id, if pending.context.selected.is_some() {"编辑已有"} else {"新增"})))
                .child(hint(format!("手动模型：{} · 接口类型：{}", if pending.edit.model.is_empty() {"未新增模型"} else {"填写了模型定义"}, pending.edit.api)))
                .child(hint(impact.summary()))
                .child(hint("仅保存原生模型配置。其他服务商、历史与账号凭据不被修改或迁移；不连接模型，不执行凭据命令。"))
                .when(pending.changes_route, |d|d.child(hint("地址、接口、认证方式或发现设置有改动。请确认表单中的目标可信；新连接将按修改后的路由使用原生认证。")))
                .child(hint("认证字段值不会在此显示。若表单需修改，请取消并重新审核。"));
            for blocker in &blockers {
                form = form.child(text(blocker.clone()).text_color(rgb(RED)));
            }
            form = form.child(
                settings_row()
                    .child(action(cx, "provider-save-cancel", "取消", |s, _, _| {
                        s.settings_panel.provider_save_pending = None;
                        Ok(())
                    }))
                    .when(blockers.is_empty(), |d| {
                        d.child(action(
                            cx,
                            "provider-save-confirm",
                            "确认仅保存配置",
                            |s, _, _| s.apply_provider(),
                        ))
                    }),
            );
        }
        let mut providers = card().child(title("已写入的原生服务商"));
        if let Some(inv) = inv {
            for p in &inv.providers {
                let p_copy = p.clone();
                let delete_row = p.clone();
                let confirm = state
                    .confirm_provider
                    .as_ref()
                    .and_then(|c| c.selected.as_ref())
                    .is_some_and(|row| row.id == p.id);
                providers = providers.child(
                    settings_row()
                        .child(
                            col()
                                .flex_1()
                                .min_w(px(185.))
                                .child(text(&p.id))
                                .child(hint(format!("{} · {}", p.api, p.model_count_label()))),
                        )
                        .child(action(
                            cx,
                            format!("edit-provider-{}", p.id),
                            "编辑 / 添加模型",
                            move |s, w, cx| s.edit_provider(&p_copy, None, w, cx),
                        ))
                        .child(action(
                            cx,
                            format!("delete-provider-{}", p.id),
                            if confirm {
                                "正在审核"
                            } else {
                                "审核删除"
                            },
                            move |s, _, _| s.review_provider_delete(&delete_row),
                        )),
                );
                if confirm {
                    if let Some(review) = state.confirm_provider.as_ref() {
                        if let Some(selected) = review.selected.as_ref() {
                            let impact = self.provider_impact(&selected.id);
                            let mut blockers = impact.blockers(true);
                            if self.require_provider_context(review).is_err() {
                                blockers.push(
                                    "配置、项目或 Runtime 已改变，请取消并刷新后重新审核。".into(),
                                );
                            }
                            if state.active_probe.is_some() || !self.save_enabled {
                                blockers.push("当前模型测试尚未结束或工作台设置只读。".into());
                            }
                            let mut review_card = card()
                                .child(title("确认仅删除此服务商的原生定义？"))
                                .child(text(format!("{} · {}",selected.id,selected.model_count_label())))
                                .child(hint(impact.summary()))
                                .child(hint("删除此服务商的完整定义、其手动模型及定义内的认证字段。不会注销独立 OMP 账号，也不会删除其它服务商的凭据、历史或收藏。原生内置或覆盖模型仍可能存在；历史会话再次使用前请重新选择可用模型。"));
                            for blocker in &blockers {
                                review_card =
                                    review_card.child(text(blocker.clone()).text_color(rgb(RED)));
                            }
                            providers = providers.child(
                                review_card.child(
                                    settings_row()
                                        .child(action(
                                            cx,
                                            "provider-delete-cancel",
                                            "取消",
                                            |s, _, _| {
                                                s.settings_panel.confirm_provider = None;
                                                Ok(())
                                            },
                                        ))
                                        .when(blockers.is_empty(), |d| {
                                            d.child(action(
                                                cx,
                                                "provider-delete-confirm",
                                                "确认仅删除服务商",
                                                |s, _, _| s.remove_configured_provider(),
                                            ))
                                        }),
                                ),
                            );
                        }
                    }
                }
                for (index, m) in p.models.iter().enumerate() {
                    let p_copy = p.clone();
                    let delete_provider = p.id.clone();
                    let delete_model = m.clone();
                    let confirming = state
                        .confirm_model
                        .as_ref()
                        .is_some_and(|(id, row)| id == &p.id && row.id == m.id);
                    providers = providers.child(
                        settings_row()
                            .pl_4()
                            .child(hint(&m.id))
                            .child(spacer())
                            .child(action(
                                cx,
                                format!("edit-model-{}/{}", p.id, m.id),
                                "编辑模型",
                                move |s, w, cx| s.edit_provider(&p_copy, Some(index), w, cx),
                            ))
                            .child(action(
                                cx,
                                format!("delete-model-{}/{}", p.id, m.id),
                                "删除模型",
                                move |s, _, _| {
                                    s.settings_panel.confirm_provider = None;
                                    s.settings_panel.provider_save_pending = None;
                                    s.settings_panel.confirm_model =
                                        Some((delete_provider.clone(), delete_model.clone()));
                                    Ok(())
                                },
                            )),
                    );
                    if confirming {
                        providers=providers.child(card().child(title(format!("只删除手动模型 {}/{}？",p.id,m.id)))
                            .child(hint("仅移除选中的原生 models 定义；不删除服务商、账号凭据、其它模型、发现配置或覆盖规则。该模型可能因发现/覆盖继续出现；历史及其模型选择保留。若是 Studio 默认或活跃/定时会话模型，请先安全改选。"))
                            .child(settings_row()
                                .child(action(cx,"delete-config-model-cancel","取消",|s,_,_|{s.settings_panel.confirm_model=None;Ok(())}))
                                .child(action(cx,"delete-config-model-confirm","确认仅删除此模型",|s,_,_|s.remove_configured_model()))));
                    }
                }
            }
            if inv.providers.is_empty() {
                providers = providers.child(empty_state(
                    I::Building2,
                    "尚未设置自定义服务商",
                    "可从上方预设开始填写；密钥由 OMP 原生认证管理。",
                ));
            }
        } else {
            providers = providers.child(hint("读取本地原生配置后显示已保存的服务商。"));
        }
        col().gap_4().child(catalog).child(form).child(providers)
    }
    fn mcp_identity(&self, row: &McpRow) -> Option<mcp_trace::Identity> {
        let inv = self.settings_panel.inventory.as_ref()?;
        if inv.project != self.project
            || inv.runtime != self.store.runtime
            || !inv
                .mcps
                .iter()
                .any(|r| r.scope == row.scope && r.same_revision(row))
        {
            return None;
        }
        Some(mcp_trace::Identity::for_row(
            &inv.project,
            &inv.agent,
            &inv.runtime,
            &self.runtime_path,
            &self.version,
            row,
        ))
    }

    fn review_mcp_mutation(&mut self, row: &McpRow, mutation: McpMutation) -> Result<()> {
        ensure!(
            !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none(),
            "请等待 MCP 操作完成"
        );
        ensure!(
            row.scope == self.settings_panel.scope,
            "范围已改变，请重新选择"
        );
        let identity = self.mcp_identity(row).context("服务配置已改变，请刷新")?;
        self.settings_panel.mcp_test_pending = None;
        self.settings_panel.confirm_mcp = Some(PendingMcpMutation {
            row: row.clone(),
            identity,
            mutation,
        });
        Ok(())
    }
    fn confirm_mcp_mutation(&mut self) -> Result<()> {
        let pending = self
            .settings_panel
            .confirm_mcp
            .take()
            .context("请先审核服务配置")?;
        ensure!(
            pending.row.scope == self.settings_panel.scope
                && self.mcp_identity(&pending.row).as_ref() == Some(&pending.identity),
            "服务配置或范围已改变，请刷新并重新审核"
        );
        self.settings_work(
            "已保存原生 MCP 配置；未启动、停止或重连任何服务",
            move |a, p| native::mutate_mcp(a, p, &pending.row, pending.mutation),
        )
    }
    fn start_mcp_test(&mut self) -> Result<()> {
        ensure!(
            !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none()
                && self.settings_panel.active_probe.is_none()
                && !self.settings_panel.account_busy,
            "请等待当前 MCP 或其他配置操作"
        );
        ensure!(!self.project_io_busy(&self.project), "请等待项目后台操作");
        let pending = self
            .settings_panel
            .mcp_test_pending
            .take()
            .context("请选择服务")?;
        let target = pending.row;
        let identity = pending.identity;
        ensure!(
            self.mcp_identity(&target).as_ref() == Some(&identity)
                && target.scope == self.settings_panel.scope
                && target.enabled,
            "配置、项目或运行时已改变，请刷新后重新确认"
        );
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新原生配置")?;
        let expected_runtime = PathBuf::from(&self.runtime_path);
        ensure!(expected_runtime.is_absolute(), "请先确认 OMP 运行时已就绪");
        let agent = inv.agent.clone();
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let key = format!("{} · {}", target.scope.label(), target.name);
        let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let cancel = Arc::new(AtomicBool::new(false));
        self.settings_panel.active_mcp = Some(ActiveProbe {
            key,
            cancel: cancel.clone(),
        });
        self.settings_panel.mcp_active_identity = Some(identity.clone());
        self.settings_panel.mcp_history_selection = Some(identity.clone());
        let done_target = target.clone();
        self.job(
            move || {
                Ok(probe::test_mcp(
                    &runtime,
                    &expected_runtime,
                    &agent,
                    &project,
                    &target,
                    &cancel,
                ))
            },
            move |s, mut diagnostic| {
                if s.settings_panel
                    .active_mcp
                    .as_ref()
                    .is_some_and(|p| p.cancel.load(Ordering::Acquire))
                {
                    diagnostic.cancel();
                }
                s.settings_panel.active_mcp = None;
                s.settings_panel.mcp_active_identity = None;
                s.settings_panel.mcp_history.record(mcp_trace::Attempt::new(
                    identity.clone(),
                    at,
                    diagnostic,
                ));
                // A refresh may have observed newer definitions while the
                // worker completed. Reconcile again before presenting status.
                if let Some(inv) = s.settings_panel.inventory.as_ref() {
                    s.settings_panel.mcp_history.observe_inventory(
                        inv,
                        &s.runtime_path,
                        &s.version,
                    );
                }
                if s.mcp_identity(&done_target).as_ref() == Some(&identity)
                    && s.settings_panel.scope == identity.scope()
                {
                    s.settings_panel.mcp_history_selection = Some(identity);
                }
            },
        );
        Ok(())
    }
    fn mcp_history_details(&self, cx: &C) -> Option<Div> {
        let state = &self.settings_panel;
        let selected = state.mcp_history_selection.as_ref()?;
        let inv = state.inventory.as_ref()?;
        let row = inv
            .mcps
            .iter()
            .find(|r| r.scope == state.scope && self.mcp_identity(r).as_ref() == Some(selected))?;
        let reports = state.mcp_history.recent(selected).collect::<Vec<_>>();
        if reports.is_empty() {
            return None;
        }
        let mut d = card()
            .child(settings_row().child(title(format!("{} · {} · 最近独立诊断", row.scope.label(), row.name)))
                .child(spacer()).child(action(cx, "mcp-hide-history", "收起记录", |s, _, _| {
                    s.settings_panel.mcp_history_selection = None;
                    Ok(())
                })))
            .child(hint("同一服务的最近 3 次结果，仅保存在本次 Studio 运行内。配置变化后的旧记录标为失效，不作为当前配置的证据；共享 daemon 与其他会话是否在线仍未知。记录不保存原始 RPC、服务 stderr、地址、参数或认证值。"));
        for (i, attempt) in reports.iter().enumerate() {
            let diagnostic = &attempt.diagnostic;
            let color = if attempt.superseded() {
                DIM
            } else {
                match diagnostic.outcome {
                    mcp_trace::Outcome::Verified => GREEN,
                    mcp_trace::Outcome::Cancelled => DIM,
                    _ => RED,
                }
            };
            let mut entry = col()
                .gap_1()
                .p_2()
                .border_b_1()
                .border_color(rgb(LINE))
                .child(
                    text(format!(
                        "{} · {} · {} 毫秒{}",
                        attempt.at,
                        diagnostic.outcome.label(),
                        diagnostic.elapsed_ms,
                        if attempt.superseded() {
                            " · 旧记录，配置变化或无法复核"
                        } else {
                            ""
                        }
                    ))
                    .text_color(rgb(color)),
                );
            for step in &diagnostic.passed {
                entry = entry.child(hint(format!(
                    "+{} ms · 已通过：{}",
                    step.elapsed_ms,
                    step.stage.label()
                )));
            }
            if diagnostic.outcome != mcp_trace::Outcome::Verified {
                entry = entry.child(hint(format!("结束阶段：{}", diagnostic.last.label())));
                if diagnostic.outcome == mcp_trace::Outcome::Cancelled {
                    entry = entry.child(hint("测试已取消；目标可能已经收到连接请求。"));
                } else {
                    entry =
                        entry.child(hint("不代表服务离线；需要详细原因请显式打开官方终端诊断。"));
                }
            }
            if let Some(count) = diagnostic.count {
                entry = entry.child(hint(format!(
                    "本次 OMP 确认工具数：{count}；不是当前连接状态。"
                )));
            }
            if i == 0 && !attempt.superseded() && diagnostic.outcome == mcp_trace::Outcome::Verified
            {
                for tool in &diagnostic.tools {
                    entry = entry.child(hint(format!("• {tool}")));
                }
                entry = entry.child(hint(
                    "仅显示最近一次成功结果中前 200 个安全格式工具名，不执行这些工具。",
                ));
            }
            d = d.child(entry);
        }
        Some(d)
    }

    fn mcp_official_terminal(
        &mut self,
        target: &McpRow,
        lifecycle: bool,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(
            !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none()
                && self.settings_panel.active_probe.is_none()
                && !self.settings_panel.account_busy,
            "请等待 MCP 诊断"
        );
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新配置")?;
        ensure!(
            inv.project == self.project
                && inv.runtime == self.store.runtime
                && target.scope == self.settings_panel.scope,
            "配置已改变，请刷新"
        );
        ensure!(
            target.name.len() <= 80
                && target
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                && !target.name.starts_with('-'),
            "无效的 MCP 服务名"
        );
        // Diagnostics remain headless/no-tools. The separately confirmed TUI
        // lifecycle entry permits startup of this named service only; it is
        // not the current RPC process and does not send a prompt.
        if lifecycle {
            ensure!(
                native::agent_dir(&self.project)? == inv.agent,
                "OMP 配置目录已改变，请刷新"
            );
            native::verify_mcp_test(&inv.agent, &self.project, target)?;
        }
        let mut args = vec![
            "--no-session",
            "--no-extensions",
            "--no-skills",
            "--no-rules",
            "--no-context-files",
            "--no-lsp",
            "--only-mcp",
            target.name.as_str(),
        ];
        if !lifecycle {
            args.push("--no-tools");
        }
        if target.scope == Scope::User {
            args.push("--untrusted-project");
        }
        self.settings_terminal(
            if lifecycle {
                "OMP TUI 单服务管理"
            } else {
                "OMP MCP 单服务诊断"
            },
            &args,
            w,
            cx,
        )?;
        self.info(if lifecycle {format!("独立 TUI：先用 /mcp list 核对来源和状态，再按需执行 /mcp reconnect {} 或 /mcp reload。共享 daemon 可能影响其他会话。",target.name)}else{format!("先输入 /mcp list 核对范围，再输入 /mcp test {}。此终端不会自动启动 MCP。",target.name)});
        Ok(())
    }
    fn mcp_transfer_confirm(&mut self, cx: &C) -> Result<()> {
        let (import, scope, path) = self
            .settings_panel
            .mcp_transfer
            .take()
            .context("请先选择导入或导出")?;
        ensure!(
            scope == self.settings_panel.scope && path == self.val("mcp_json_path", cx).trim(),
            "文件或配置范围已改变，请再次确认"
        );
        let file = PathBuf::from(path);
        self.settings_work(
            if import {
                "已导入关闭状态的服务；请逐项审核"
            } else {
                "已保存连接模板，不含参数、凭据或认证字段"
            },
            move |a, p| {
                if import {
                    native::import_mcp(a, p, scope, &file)
                } else {
                    native::export_mcp_template(a, p, scope, &file)
                }
            },
        )
    }
    fn begin_mcp_session_restart(&mut self, cx: &mut C) -> Result<()> {
        ensure!(
            self.settings_panel.mcp_restart.is_none()
                && !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.active_probe.is_none()
                && !self.settings_panel.account_busy,
            "请等待当前 MCP / 模型 / 账号 / 配置操作"
        );
        let (i, id) = self
            .settings_panel
            .mcp_restart_pending
            .clone()
            .context("请先确认会话重开")?;
        ensure!(self.session == Some(i), "当前会话已改变，请重新选择");
        let session = self.store.sessions.get(i).context("会话不存在")?;
        ensure!(
            self.save_enabled
                && !session.deleted
                && !session.archived
                && !session.readonly
                && session.id == id
                && session.project == self.project,
            "只能重开当前项目的工具模式会话"
        );
        ensure!(
            session.scheduled.is_none()
                && !self.pending_snapshots.contains_key(&i)
                && !self.finishing_snapshots.contains_key(&i)
                && !self.project_io_busy(&self.project)
                && !self.git_busy,
            "请等待定时发送、快照或项目操作完成"
        );
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let agent = self
            .agents
            .get(&i)
            .context("当前会话尚未启动 OMP；不会自动启动")?;
        ensure!(
            agent.state.session_id == id && agent.can_graceful_restart(),
            "当前 OMP 未确认完全空闲；请先刷新会话能力并结束任务、请求和队列"
        );
        self.keep_draft(cx);
        // save() only reports a completed asynchronous write's failure. Do
        // not treat a queued write as durable, and do not block the UI thread.
        ensure!(!self.save(), "历史保存失败，未关闭会话");
        ensure!(
            self.save_thread.is_none() && !self.dirty,
            "正在保存历史与草稿；保存完成后请再次确认重开，原会话仍然运行"
        );
        self.agents
            .get_mut(&i)
            .context("会话已断开")?
            .begin_graceful_restart()?;
        self.settings_panel.mcp_restart_pending = None;
        self.settings_panel.mcp_restart = Some(McpRestart {
            index: i,
            id,
            project,
            runtime,
            started: Instant::now(),
            reopen: true,
            timeout_reported: false,
        });
        self.settings_panel.mcp_restart_status =
            "已请求 OMP 通过 stdin EOF 正常退出；等待实际进程结束，不强制终止。".into();
        Ok(())
    }
    /// Called instead of the ordinary Agent poll for one intentionally closing
    /// session. Never drop a still-running process or start a replacement early.
    pub(crate) fn poll_mcp_restart(&mut self, i: usize) -> Option<bool> {
        let task = self.settings_panel.mcp_restart.as_ref()?;
        if task.index != i {
            return None;
        }
        let result = {
            let agents = &mut self.agents;
            let sessions = &mut self.store.sessions;
            let budget = &mut self.media_budget;
            agents
                .get_mut(&i)
                .map(|a| a.poll_graceful_restart(&mut sessions[i], budget))
        };
        match result {
            Some(Ok((_, Some((safe, status))))) => {
                let task = self.settings_panel.mcp_restart.take().unwrap();
                // Child has been reaped. Dropping this Agent no longer sends
                // a kill. It is safe to release its cached media accounting.
                self.drop_agent(i);
                self.dirty = true;
                let still_selected = self.session == Some(i)
                    && self.project == task.project
                    && self.store.runtime == task.runtime
                    && self.store.sessions.get(i).is_some_and(|s| {
                        !s.deleted
                            && !s.archived
                            && !s.readonly
                            && s.id == task.id
                            && s.project == task.project
                            && s.scheduled.is_none()
                    });
                if safe
                    && task.reopen
                    && still_selected
                    && self.save_enabled
                    && !self.project_io_busy(&task.project)
                    && !self.pending_snapshots.contains_key(&i)
                    && !self.finishing_snapshots.contains_key(&i)
                {
                    let reopened = self.agent(i).is_ok();
                    self.settings_panel.mcp_restart_status=if reopened{"原 OMP 已正常退出，已请求重开同一会话 ID；等待运行时初始化。MCP 服务在线状态仍须独立验证。"}else{"原 OMP 已正常退出，但新 Runtime 启动失败；历史未删除，可检查运行时后重试。"}.into();
                } else if safe {
                    self.settings_panel.mcp_restart_status="原 OMP 已正常退出；已取消重开或配置/选择已变化。下一次主动运行会话时才重新启动。".into();
                } else {
                    self.settings_panel.mcp_restart_status = format!(
                        "原 OMP 进程已结束（{status}），但未确认安全完整退出，未自动重开。请检查会话历史后手动继续。"
                    );
                }
                Some(true)
            }
            Some(Ok((changed, None))) => {
                self.dirty |= changed; // any final RPC messages remain in the local transcript
                let task = self.settings_panel.mcp_restart.as_mut().unwrap();
                if !task.timeout_reported && task.started.elapsed() > Duration::from_secs(15) {
                    task.timeout_reported = true;
                    self.settings_panel.mcp_restart_status="OMP 尚未正常退出；仍在等待，不强制终止，也不会提前打开第二个 Runtime。可取消自动重开。若退出 Studio，将按应用退出策略清理其子进程。".into();
                    return Some(true);
                }
                Some(changed)
            }
            Some(Err(_)) => {
                let msg = "暂时无法确认 OMP 进程状态；保留原进程引用，不强制终止或重开。";
                let changed = self.settings_panel.mcp_restart_status != msg;
                self.settings_panel.mcp_restart_status = msg.into();
                Some(changed)
            }
            None => {
                self.settings_panel.mcp_restart = None;
                self.settings_panel.mcp_restart_status =
                    "原会话连接已不存在；未自动启动 Runtime。".into();
                Some(true)
            }
        }
    }
    fn mcp_session_card(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let mut d=card().child(section_title("当前会话 MCP 能力","仅显示已运行的 RPC 会话提供的实际能力证据，不自动启动 Runtime 或连接 MCP 服务。"))
            .child(hint("官方 OMP 19.9.2 标准 RPC 不返回逐服务运行状态。可选 Studio 扩展仅报告当前管理器实际观察；不将工具清单或配置误当在线状态。"));
        if let Some(task) = &state.mcp_restart {
            d=d.child(card().child(text(format!("正在等待会话 {} 正常退出…",task.id)))
                .child(hint(&state.mcp_restart_status))
                .child(action(cx,"mcp-restart-cancel-reopen",if task.reopen{"取消自动重开（仍等待原进程退出）"}else{"已取消自动重开"},|s,_,_|{
                    if let Some(t)=&mut s.settings_panel.mcp_restart{t.reopen=false;}
                    s.settings_panel.mcp_restart_status="已取消自动重开；stdin 已关闭，不能恢复原连接，仍安全等待进程退出。".into();Ok(())
                })));
        } else if !state.mcp_restart_status.is_empty() {
            d = d.child(hint(&state.mcp_restart_status));
        }
        let Some(i) = self.session else {
            return d.child(hint("请先在侧栏选择会话。此页不会创建或启动会话。"));
        };
        let Some(session) = self.store.sessions.get(i) else {
            return d.child(hint("当前会话已不存在。"));
        };
        d = d.child(text(format!(
            "{} · {}",
            session.title,
            if session.readonly {
                "只对话模式，不加载 MCP"
            } else {
                "工具模式"
            }
        )));
        let Some(agent) = self.agents.get(&i) else {
            return d.child(hint(
                "当前没有运行中的 OMP；下次主动发送任务时才启动并应用配置。",
            ));
        };
        if !agent.state.ready || agent.state.session_id != session.id {
            return d.child(hint(
                "运行时尚未就绪或会话身份未确认，不显示当前 MCP 能力。",
            ));
        }
        d = d.child(
            settings_row()
                .child(action(
                    cx,
                    "mcp-inventory-refresh",
                    if agent.mcp_inventory_pending() {
                        "读取能力中…"
                    } else {
                        "刷新会话能力（只读）"
                    },
                    move |s, _, _| {
                        ensure!(
                            s.session == Some(i) && s.settings_panel.mcp_restart.is_none(),
                            "请选择当前运行中的会话"
                        );
                        s.agents
                            .get_mut(&i)
                            .context("会话未启动")?
                            .refresh_mcp_inventory()
                    },
                ))
                .when(!session.readonly && state.mcp_restart.is_none(), |r| {
                    r.child(action(
                        cx,
                        "mcp-session-restart",
                        "应用配置：重开整会话 Runtime",
                        move |s, _, _| {
                            ensure!(s.session == Some(i), "当前会话已改变");
                            let id = s.store.sessions[i].id.clone();
                            s.settings_panel.mcp_restart_pending = Some((i, id));
                            Ok(())
                        },
                    ))
                }),
        );
        if !session.readonly {
            if !agent.state.mcp_disconnect_notice.is_empty() {
                d = d.child(hint(&agent.state.mcp_disconnect_notice));
            }
            match agent.state.mcp_runtime.as_ref() {
                Some(observation) if observation.available => {
                    d = d.child(text(format!("Runtime 单服务状态 · {} 项", observation.servers.len())))
                        .child(hint(format!("最近读取于 {} 秒前；管理器连接状态与上次 Host 上报不同，不主动探测、启动或刷新服务。", observation.received.elapsed().as_secs())));
                    for server in &observation.servers {
                        let status = match server.status {
                            "connected" => "连接已就绪",
                            "connecting" => "连接中",
                            _ => "未连接",
                        };
                        let origin = if server.origin == "mounted" {
                            "动态挂载"
                        } else {
                            "配置"
                        };
                        let mut row = card().child(text(format!(
                            "{} · {} · {} · {} · {} 个工具",
                            server.name, origin, server.transport, status, server.tool_count
                        )));
                        if let Some(upstream) = &server.upstream {
                            let pid = upstream
                                .pid
                                .map(|pid| format!(" · 上次 PID {pid}"))
                                .unwrap_or_default();
                            row = row.child(hint(format!(
                                "Host 上次报告：{} · {} 个会话连接{pid}（非实时验证）",
                                upstream.state, upstream.links
                            )));
                        }
                        if state.mcp_restart.is_none() && state.mcp_restart_pending.is_none() {
                            if let Some(review_id) =
                                agent.state.mcp_disconnect_review_id(&server.name)
                            {
                                let name = server.name.clone();
                                let session_id = session.id.clone();
                                let cancel_name = name.clone();
                                let cancel_session = session_id.clone();
                                row = row.child(hint("仅断开本次会话中的这一个独占 stdio 连接；不删除配置、不杀死 PID、不启动或重连。下次重开会话时配置仍可能生效。审核很快过期。"))
                                    .child(settings_row()
                                        .child(action(cx, format!("mcp-disconnect-confirm-{}", server.name), "确认断开此连接", move |s, _, _| {
                                            ensure!(s.session == Some(i) && s.settings_panel.mcp_restart.is_none() &&
                                                s.settings_panel.mcp_restart_pending.is_none(), "会话或重开状态已改变");
                                            let current = s.store.sessions.get(i).context("会话已不存在")?;
                                            ensure!(current.id == session_id && !current.readonly && !current.deleted && !current.archived, "会话已改变");
                                            s.agents.get_mut(&i).context("会话未启动")?.confirm_mcp_disconnect(current, &name, review_id)
                                        }))
                                        .child(action(cx, format!("mcp-disconnect-cancel-{}", server.name), "取消审核", move |s, _, _| {
                                            ensure!(s.session == Some(i) && s.store.sessions.get(i).is_some_and(|v| v.id == cancel_session), "会话已改变");
                                            let a = s.agents.get_mut(&i).context("会话未启动")?;
                                            ensure!(a.state.mcp_disconnect_review_id(&cancel_name) == Some(review_id), "审核已改变或过期");
                                            a.state.cancel_mcp_disconnect_review();
                                            a.state.mcp_disconnect_notice = "审核已取消；未发送断开请求".into();
                                            Ok(())
                                        })));
                            } else if observation.may_review(&server.name)
                                && agent.can_graceful_restart()
                            {
                                let name = server.name.clone();
                                let session_id = session.id.clone();
                                row = row.child(action(
                                    cx,
                                    format!("mcp-disconnect-review-{}", server.name),
                                    "审核断开此连接",
                                    move |s, _, _| {
                                        ensure!(
                                            s.session == Some(i)
                                                && s.settings_panel.mcp_restart.is_none()
                                                && s.settings_panel.mcp_restart_pending.is_none(),
                                            "会话或重开状态已改变"
                                        );
                                        let current =
                                            s.store.sessions.get(i).context("会话已不存在")?;
                                        ensure!(
                                            current.id == session_id
                                                && !current.readonly
                                                && !current.deleted
                                                && !current.archived,
                                            "会话已改变"
                                        );
                                        s.agents
                                            .get_mut(&i)
                                            .context("会话未启动")?
                                            .request_mcp_disconnect_review(current, &name)
                                    },
                                ));
                            }
                        }
                        if state.mcp_restart.is_none()
                            && state.mcp_restart_pending.is_none()
                            && let Some(maintenance) = server.maintenance
                            && observation.may_action(&server.name, maintenance)
                        {
                            let name = server.name.clone();
                            let session_id = session.id.clone();
                            if let Some(review_id) =
                                agent.state.mcp_action_review_id(&name, maintenance)
                            {
                                let cancel_name = name.clone();
                                let cancel_session = session_id.clone();
                                row = row.child(hint("仅原生管理器中已存在、无认证和环境覆盖的独立 stdio 配置。确认后 OMP 会按原配置连接或重启所选服务，可能启动该服务进程；不会修改配置、执行工具或自动重试。审核很快过期。"))
                                    .child(settings_row()
                                        .child(action(cx, format!("mcp-maintenance-confirm-{}", server.name), format!("确认{}此服务", maintenance.label()), move |s, _, _| {
                                            ensure!(s.session == Some(i) && s.settings_panel.mcp_restart.is_none() && s.settings_panel.mcp_restart_pending.is_none(), "会话或重开状态已改变");
                                            let current = s.store.sessions.get(i).context("会话已不存在")?;
                                            ensure!(current.id == session_id && !current.readonly && !current.deleted && !current.archived, "会话已改变");
                                            s.agents.get_mut(&i).context("会话未启动")?.confirm_mcp_action(current, &name, maintenance, review_id)
                                        }))
                                        .child(action(cx, format!("mcp-maintenance-cancel-{}", server.name), "取消维护审核", move |s, _, _| {
                                            ensure!(s.session == Some(i) && s.store.sessions.get(i).is_some_and(|v| v.id == cancel_session), "会话已改变");
                                            let a = s.agents.get_mut(&i).context("会话未启动")?;
                                            ensure!(a.state.mcp_action_review_id(&cancel_name, maintenance) == Some(review_id), "审核已改变或过期");
                                            a.state.cancel_mcp_disconnect_review();
                                            a.state.mcp_disconnect_notice = "审核已取消；未发送维护请求".into();
                                            Ok(())
                                        })));
                            } else if agent.can_graceful_restart() {
                                row = row.child(action(
                                    cx,
                                    format!("mcp-maintenance-review-{}", server.name),
                                    format!("审核{}此服务", maintenance.label()),
                                    move |s, _, _| {
                                        ensure!(
                                            s.session == Some(i)
                                                && s.settings_panel.mcp_restart.is_none()
                                                && s.settings_panel.mcp_restart_pending.is_none(),
                                            "会话或重开状态已改变"
                                        );
                                        let current =
                                            s.store.sessions.get(i).context("会话已不存在")?;
                                        ensure!(
                                            current.id == session_id
                                                && !current.readonly
                                                && !current.deleted
                                                && !current.archived,
                                            "会话已改变"
                                        );
                                        s.agents
                                            .get_mut(&i)
                                            .context("会话未启动")?
                                            .request_mcp_action_review(current, &name, maintenance)
                                    },
                                ));
                            }
                        }
                        d = d.child(row);
                    }
                    if observation.omitted > 0 {
                        d = d.child(hint(format!(
                            "另有 {} 项未显示（数量或标签安全限制）；不是完整服务清单。",
                            observation.omitted
                        )));
                    }
                }
                Some(_) => {
                    d = d.child(hint("Studio 扩展未能观察到可用 MCP 管理器，运行状态未知。"))
                }
                None => {
                    d = d.child(hint(
                        "未收到受支持的 Studio MCP 状态扩展。官方运行时仍使用下面的只读能力证据。",
                    ))
                }
            }
        }
        if agent.state.mcp_tools_observed {
            d=d.child(text(format!("顶层 MCP 工具名 · {}",agent.state.mcp_top_level_tools.len())))
                .child(hint("只列 get_state.dumpTools 中符合 OMP MCP 命名的顶层工具。默认挂载到 bash/eval 的 MCP 工具不在此字段，空列表不代表未连接。"));
            for name in agent.state.mcp_top_level_tools.iter().take(100) {
                d = d.child(hint(format!("• {name}")));
            }
        } else {
            d = d.child(hint("尚未收到顶层工具清单，连接状态未知。"));
        }
        if agent.state.mcp_commands_observed {
            let prompts = agent.state.mcp_prompt_names();
            d=d.child(text(format!("已注册 MCP prompt 指令 · {}",prompts.len())))
                .child(hint("来自当前 RPC get_available_commands / available_commands_update 的 mcp_prompt 类型。它说明运行时注册了指令，不保证服务器此刻在线；仅显示安全格式名称。"));
            for prompt in prompts.iter().take(100) {
                d = d.child(hint(format!("• /{prompt}")));
            }
        } else {
            d = d.child(hint("尚未收到运行时 MCP prompt 指令目录。"));
        }
        d=d.child(hint("运行时能力未暴露项目/全局来源映射；下方原生配置和独立单服务测试是不同的证据，不能混用。"));
        if state.mcp_restart_pending.as_ref() == Some(&(i, session.id.clone())) {
            d=d.child(card().child(title("确认重开整个 OMP 会话 Runtime？"))
                .child(hint("仅当 OMP 明确已稳定空闲、无队列/请求/审批/快照时才关闭 stdin，等原进程正常退出，再以同一会话 ID 启动。不会强制结束旧进程，不会执行模型提示。"))
                .child(hint("新 Runtime 可能启动多个已启用的 MCP 服务、联系远端、解析凭据命令及模型目录；共享 MCP daemon 的连接可能影响其他会话。不是单服务重连，也不是在线状态证明。"))
                .child(settings_row().child(action(cx,"mcp-session-restart-cancel","取消",|s,_,_|{s.settings_panel.mcp_restart_pending=None;Ok(())}))
                    .child(action(cx,"mcp-session-restart-confirm","确认正常重开整会话",|s,_,cx|s.begin_mcp_session_restart(cx)))));
        }
        d
    }
    fn mcp_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let mut servers=card().child(section_title("MCP 服务","原生配置状态包含全局覆盖；实时连接需对单个服务进行独立测试。"))
            .child(self.setting_scope(cx))
            .child(settings_row().child(btn(cx,"官方 MCP 说明",I::ExternalLink,|_,_,cx|{
                cx.open_url("https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/mcp-config.md");Ok(())
            })).child(btn(cx,"刷新配置",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())})))
            .when(!state.mcp_history.is_empty() && state.active_mcp.is_none(), |d| {
                d.child(action(cx, "mcp-history-clear", "清空本次所有诊断记录", |s, _, _| {
                    s.settings_panel.mcp_history.clear();
                    s.settings_panel.mcp_history_selection = None;
                    Ok(())
                }))
            })
            .child(hint("单服务测试通过 OMP 官方 /mcp test 建立临时连接与工具列表，不执行任何 MCP 工具。仅确认后执行；其他会话的实时状态、OAuth 与原始日志由运行中的 OMP 管理。诊断需要 OMP 已配置可用默认模型；不会向该模型发消息。修改配置需重启相关会话。测试记录对应上次读取的定义和覆盖项；外部修改请刷新配置，不核验环境凭据或实时状态。"));
        if let Some(pending) = state.confirm_mcp.as_ref().filter(|p| {
            p.row.scope == state.scope && self.mcp_identity(&p.row).as_ref() == Some(&p.identity)
        }) {
            let row = &pending.row;
            let effect = match pending.mutation {
                McpMutation::Enable => {
                    "将允许 OMP 在以后启动或重新发现 MCP 时连接此服务，可能执行外部程序或联系远端。仅信任的服务才可启用；全局定义启用时移除同名全局禁用项；本次不启动服务。"
                }
                McpMutation::Disable => {
                    "仅修改原生启用配置；不会停止已运行的服务。全局定义关闭时移除同名全局启用项，可能影响项目定义。"
                }
                McpMutation::Delete => {
                    "仅删除此范围内的定义及其附属配置，保留独立账号、其他定义及全局同名覆盖。不会停止正在运行的服务；其他来源仍可能提供同名服务。"
                }
            };
            servers = servers.child(card()
                .child(text(format!("确认{}：{} · {}", pending.mutation.label(), row.scope.label(), row.name)))
                .child(hint(format!("{} · {} · {}", row.transport.value(),
                    if row.enabled {"配置开启"} else {"配置关闭"}, row.hidden_fields_label())))
                .when(!row.note.is_empty(), |d| d.child(hint(&row.note)))
                .child(hint(effect))
                .child(hint("参数和凭据值不会显示；请自行核对原生定义，未审核或不可信时取消。确认时会重新校验定义与全局覆盖。"))
                .child(settings_row()
                    .child(action(cx, "mcp-mutation-cancel", "取消", |s, _, _| {
                        s.settings_panel.confirm_mcp = None; Ok(())
                    }))
                    .child(action(cx, "mcp-mutation-confirm", "确认修改配置", |s, _, _| {
                        s.confirm_mcp_mutation()
                    }))));
        }
        if let Some(pending) = state.mcp_test_pending.as_ref().filter(|p| {
            p.row.scope == state.scope && self.mcp_identity(&p.row).as_ref() == Some(&p.identity)
        }) {
            let fallback = pending.row.clone();
            let lifecycle = pending.row.clone();
            let fallback_identity = pending.identity.clone();
            let lifecycle_identity = pending.identity.clone();
            let pending = &pending.row;
            servers=servers.child(card().child(text(format!("确认连接 {} · {}？",pending.scope.label(),pending.name)))
                .child(hint(format!("目标：{}。诊断可能运行此服务外部程序或联系远端，并启动 OMP（其模型目录初始化可能联系其他提供商或解析配置中的凭据命令）。请确认信任服务和运行时配置。",pending.target)))
                .child(settings_row().child(action(cx,"mcp-test-cancel-pending","取消",|s,_,_|{s.settings_panel.mcp_test_pending=None;Ok(())}))
                    .child(action(cx,"mcp-test-confirm","确认连接与列出工具",|s,_,_|s.start_mcp_test()))
                    .child(action(cx,"mcp-test-terminal","官方终端诊断",move |s,w,cx|{ensure!(s.mcp_identity(&fallback).as_ref()==Some(&fallback_identity),"配置已变化，请重新确认");s.settings_panel.mcp_test_pending=None;s.mcp_official_terminal(&fallback,false,w,cx)}))
                    .child(action(cx,"mcp-tui-lifecycle","确认打开独立 TUI 服务管理",move |s,w,cx|{ensure!(s.mcp_identity(&lifecycle).as_ref()==Some(&lifecycle_identity),"配置已变化，请重新确认");s.settings_panel.mcp_test_pending=None;s.mcp_official_terminal(&lifecycle,true,w,cx)})))
                .child(hint("独立 TUI 服务管理可能在启动时连接所选服务；可手动使用 /mcp list、/mcp reconnect、/mcp reload。它不是当前 RPC 会话，共享 daemon 可能影响其他会话。")));
        }
        if let Some(active) = &state.active_mcp {
            servers = servers.child(
                settings_row()
                    .child(hint(format!("正在诊断 {}（最长 60 秒）", active.key)))
                    .child(spacer())
                    .child(action(cx, "mcp-test-cancel", "取消测试", |s, _, _| {
                        if let Some(a) = &s.settings_panel.active_mcp {
                            a.cancel.store(true, Ordering::Release);
                        }
                        Ok(())
                    })),
            );
        }
        if let Some(history) = self.mcp_history_details(cx) {
            servers = servers.child(history);
        }
        if let Some(inv) = state.inventory.as_ref() {
            let mut count = 0;
            for m in inv.mcps.iter().filter(|m| m.scope == state.scope) {
                count += 1;
                let edit = m.clone();
                let test = m.clone();
                let n = m.name.clone();
                let toggle = m.clone();
                let remove = m.clone();
                let scope = m.scope;
                let enabled = m.enabled;
                let identity = self.mcp_identity(m);
                let latest = identity
                    .as_ref()
                    .and_then(|id| state.mcp_history.latest(id));
                let stale = identity
                    .as_ref()
                    .is_some_and(|id| state.mcp_history.stale(id));
                let active = identity
                    .as_ref()
                    .is_some_and(|id| state.mcp_active_identity.as_ref() == Some(id));
                let summary = if active {
                    ("正在进行独立测试".into(), DIM)
                } else if let Some(attempt) = latest {
                    let color = match attempt.diagnostic.outcome {
                        mcp_trace::Outcome::Verified => GREEN,
                        mcp_trace::Outcome::Cancelled => DIM,
                        _ => RED,
                    };
                    (
                        format!(
                            "{} · {} · {} ms；非实时在线状态",
                            attempt.at,
                            attempt.diagnostic.outcome.label(),
                            attempt.diagnostic.elapsed_ms
                        ),
                        color,
                    )
                } else if stale {
                    ("旧测试不适用（配置变化或无法复核）；请重新测试".into(), RED)
                } else {
                    ("此配置尚无独立测试记录".into(), DIM)
                };
                servers = servers.child(
                    settings_row()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .py_2()
                        .child(
                            col()
                                .flex_1()
                                .min_w(px(185.))
                                .child(text(&m.name))
                                .child(
                                    hint(format!(
                                        "{} · {} · {}{}",
                                        m.transport.value(),
                                        scope.label(),
                                        if enabled {
                                            "配置开启"
                                        } else {
                                            "配置关闭"
                                        },
                                        if m.note.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" · {}", m.note)
                                        }
                                    ))
                                    .truncate(),
                                )
                                .child(hint(summary.0).text_color(rgb(summary.1))),
                        )
                        .when_some(
                            identity.clone().filter(|_| latest.is_some() || stale),
                            |d, key| {
                                d.child(action(
                                    cx,
                                    format!("mcp-history-{}-{n}", scope.label()),
                                    "测试记录",
                                    move |s, _, _| {
                                        s.settings_panel.mcp_history_selection = Some(key.clone());
                                        Ok(())
                                    },
                                ))
                            },
                        )
                        .when(enabled && state.active_mcp.is_none(), |d| {
                            d.child(action(
                                cx,
                                format!("mcp-test-{n}"),
                                "连接测试",
                                move |s, _, _| {
                                    ensure!(
                                        !s.settings_panel.busy
                                            && s.settings_panel.active_mcp.is_none(),
                                        "请等待 MCP 操作"
                                    );
                                    let identity =
                                        s.mcp_identity(&test).context("服务配置已改变，请刷新")?;
                                    s.settings_panel.confirm_mcp = None;
                                    s.settings_panel.mcp_test_pending = Some(PendingMcpTest {
                                        row: test.clone(),
                                        identity,
                                    });
                                    Ok(())
                                },
                            ))
                        })
                        .child(action(
                            cx,
                            format!("mcp-edit-{n}"),
                            "编辑",
                            move |s, w, cx| {
                                s.edit_mcp(&edit, w, cx);
                                Ok(())
                            },
                        ))
                        .child(action(
                            cx,
                            format!("mcp-toggle-{n}"),
                            if enabled {
                                "审核后关闭"
                            } else {
                                "审核后启用"
                            },
                            move |s, _, _| {
                                s.review_mcp_mutation(
                                    &toggle,
                                    if enabled {
                                        McpMutation::Disable
                                    } else {
                                        McpMutation::Enable
                                    },
                                )
                            },
                        ))
                        .child(action(
                            cx,
                            format!("mcp-delete-{}", m.name),
                            "审核后删除",
                            move |s, _, _| s.review_mcp_mutation(&remove, McpMutation::Delete),
                        )),
                );
            }
            if count == 0 {
                servers = servers.child(empty_state(
                    I::Globe,
                    "此范围暂无 MCP 服务",
                    "可添加命令行、HTTP 或 SSE 服务；新定义保持关闭，等待审核。",
                ));
            }
        } else {
            servers = servers.child(empty_state(
                I::Globe,
                if state.busy {
                    "正在读取配置"
                } else {
                    "尚未读取 MCP 配置"
                },
                "使用刷新配置读取原生本地文件。",
            ));
        }
        let form=card().child(section_title("添加或编辑原生服务","新建/编辑后保持关闭；服务命令和地址必须由你审核，启用时 OMP 才可运行或连接。"))
            .child(settings_row()
                .child(choice(cx,"stdio","命令行",state.mcp_transport==Transport::Stdio,|s,_,_|{s.settings_panel.mcp_transport=Transport::Stdio;Ok(())}))
                .child(choice(cx,"http","HTTP",state.mcp_transport==Transport::Http,|s,_,_|{s.settings_panel.mcp_transport=Transport::Http;Ok(())}))
                .child(choice(cx,"sse","SSE",state.mcp_transport==Transport::Sse,|s,_,_|{s.settings_panel.mcp_transport=Transport::Sse;Ok(())}))
                .child(spacer())
                .child(action(cx,"new-mcp","清空 / 新建",|s,w,cx|{
                    s.settings_panel.editing_mcp=None;
                    for id in ["mcp_name","mcp_target","mcp_args","mcp_env"] {s.set(id,"",w,cx);}
                    Ok(())
                })))
            .child(field(self,"mcp_name","服务名称"))
            .child(field(self,"mcp_target",if state.mcp_transport==Transport::Stdio{"程序路径 / 命令名"}else{"HTTPS 服务地址"}))
            .when(state.mcp_transport==Transport::Stdio,|d|d
                .child(field(self,"mcp_args","参数 JSON 字符串数组（空白保留旧值，[] 清空）"))
                .child(field(self,"mcp_env","环境变量 JSON 对象（仅系统变量引用，空白保留，{} 清空）")))
            .child(hint("编辑不会显示旧凭据；变更程序或 URL 时清除旧凭据和参数，防止向其他端点转发。远程认证使用 OMP OAuth。"))
            .child(primary_btn(cx,"保存服务配置",I::Check,|s,_,cx|s.apply_mcp(cx)));
        let mut transfer=card().child(section_title("JSON 导入 / 导出","导入仅支持无明文认证的基础原生定义，不覆盖同名服务，全部保持关闭；不复制全局启用覆盖。导出为连接骨架模板，不是凭据备份。"))
            .child(field(self,"mcp_json_path","本地 JSON 绝对路径（导出目标不得存在）"))
            .child(settings_row()
                .child(action(cx,"mcp-import-start","导入 JSON",|s,_,cx|{let p=s.val("mcp_json_path",cx).trim().to_owned();ensure!(!p.is_empty(),"请输入 JSON 文件路径");s.settings_panel.mcp_transfer=Some((true,s.settings_panel.scope,p));Ok(())}))
                .child(action(cx,"mcp-export-start","导出连接模板",|s,_,cx|{let p=s.val("mcp_json_path",cx).trim().to_owned();ensure!(!p.is_empty(),"请输入新 JSON 文件路径");s.settings_panel.mcp_transfer=Some((false,s.settings_panel.scope,p));Ok(())})));
        if let Some((import, scope, path)) = &state.mcp_transfer {
            transfer=transfer.child(card().child(text(format!("{} · {}",scope.label(),path)))
                .child(hint(if *import{"确认导入此文件。请先确认文件不含密钥；任意命令参数的内容无法自动识别全部秘密。服务不会自动运行。"}else{"确认导出本地模板。不包含 args/env/headers/OAuth 等字段。命令路径或 URL 路径本身仍可能含敏感信息，请勿随意分享。"}))
                .child(settings_row().child(action(cx,"mcp-transfer-cancel","取消",|s,_,_|{s.settings_panel.mcp_transfer=None;Ok(())}))
                    .child(action(cx,"mcp-transfer-confirm",if *import{"确认导入关闭状态"}else{"确认导出模板"},|s,_,cx|s.mcp_transfer_confirm(cx)))));
        }
        col()
            .gap_4()
            .child(self.mcp_session_card(cx))
            .child(servers)
            .child(form)
            .child(transfer)
    }
    fn cancel_skill_activation(&mut self) {
        if self
            .settings_panel
            .skill_activation_waiting
            .take()
            .is_some()
        {
            self.settings_panel.skill_context_epoch =
                self.settings_panel.skill_context_epoch.wrapping_add(1);
        }
        self.settings_panel.skill_activation_ready = None;
    }
    fn review_skill_activation(&mut self, row: SkillRow, cx: &C) -> Result<()> {
        ensure!(
            !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none(),
            "请等待当前配置操作完成"
        );
        ensure!(
            !self.settings_panel.skill_editing
                || self
                    .settings_panel
                    .preview
                    .as_ref()
                    .is_none_or(|p| self.val("skill_body", cx) == p.original),
            "技能内容尚未保存；请先保存或放弃修改"
        );
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新原生技能目录")?;
        let scope = self.settings_panel.scope;
        ensure!(
            !row.enabled
                && row.native == Some(scope)
                && inv.project == self.project
                && inv.runtime == self.store.runtime
                && inv.skills.iter().any(|r| r.file == row.file
                    && r.name == row.name
                    && r.native == row.native
                    && !r.enabled),
            "技能、范围或项目已经改变，请刷新"
        );
        let agent = inv.agent.clone();
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let expected_project = project.clone();
        let expected_agent = agent.clone();
        let epoch = self.settings_panel.skill_context_epoch;
        self.settings_panel.confirm_skill = None;
        self.settings_panel.skill_activation_ready = None;
        self.settings_panel.skill_activation_waiting = Some(row.file.clone());
        self.settings_panel.busy = true;
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ensure!(
                        native::agent_dir(&project)? == agent,
                        "OMP 配置目录已改变，请刷新"
                    );
                    native::prepare_skill_activation(&agent, &project, &row)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("技能审核操作异常终止")));
                Ok(result)
            },
            move |s, result| {
                s.settings_panel.busy = false;
                let waiting = s.settings_panel.skill_activation_waiting.take();
                if s.project != expected_project
                    || s.store.runtime != runtime
                    || s.settings_panel.scope != scope
                    || s.settings_panel.skill_context_epoch != epoch
                    || waiting.is_none()
                {
                    return;
                }
                match result {
                    Ok(review) => {
                        s.settings_panel.skill_activation_ready = Some(PendingSkillActivation {
                            review,
                            project: expected_project,
                            agent: expected_agent,
                            runtime,
                            epoch,
                        });
                    }
                    Err(e) => s.report(Err(e)),
                }
            },
        );
        Ok(())
    }
    fn apply_selected_skill_activation(&mut self, cx: &C) -> Result<()> {
        ensure!(
            !self.settings_panel.skill_editing
                || self
                    .settings_panel
                    .preview
                    .as_ref()
                    .is_none_or(|p| self.val("skill_body", cx) == p.original),
            "技能内容尚未保存；请先保存或放弃修改"
        );
        let pending = self
            .settings_panel
            .skill_activation_ready
            .take()
            .context("请先审核完整技能目录")?;
        let row = pending.review.row();
        ensure!(
            row.native == Some(self.settings_panel.scope)
                && pending.project == self.project
                && pending.runtime == self.store.runtime
                && pending.epoch == self.settings_panel.skill_context_epoch
                && self
                    .settings_panel
                    .inventory
                    .as_ref()
                    .is_some_and(|inv| inv.agent == pending.agent
                        && inv.project == pending.project
                        && inv.runtime == pending.runtime
                        && inv.skills.iter().any(|r| r.file == row.file
                            && r.name == row.name
                            && r.native == row.native
                            && !r.enabled)),
            "技能审核范围或项目已经改变，请刷新并重新审核"
        );
        self.settings_work(
            "技能目录已启用；OMP 在后续发现时才可能读取，不执行技能",
            move |a, p| native::apply_skill_activation(a, p, pending.review),
        )
    }
    fn skill_activation_card(&self, pending: &PendingSkillActivation, cx: &C) -> Div {
        let row = pending.review.row();
        let (files, bytes, executable) = pending.review.stats();
        let command = pending
            .review
            .command_name()
            .chars()
            .take(160)
            .collect::<String>();
        let mut d = card()
            .child(title(format!("审核启用：{}", row.name)))
            .child(hint(format!("{} · 原生技能名：{}", self.settings_panel.scope.label(), command)))
            .child(hint(format!("关闭目录 → 原生 skills/{}；{} 个文件 · {} 字节", row.name, files, bytes)))
            .child(hint("已计算本次文件内容和支持的文件属性指纹。不是安全认证；必须核对 SKILL.md 和所有附带文件，确认来源可信。审核不会执行技能或联系网络。"))
            .child(hint("启用后，OMP 后续发现可能将技能指令提供给 AI，并可能按其权限执行工具。现有会话不保证立即加载。确认时若内容已变化，需重新审核。"));
        if cfg!(unix) {
            d = d.child(hint(format!("Unix 执行权限文件：{executable}")));
        } else {
            d = d.child(hint(
                "Windows 检查只读属性；不判断脚本是否可执行或 ACL 是否安全。",
            ));
        }
        d.child(
            settings_row()
                .child(action(
                    cx,
                    "skill-activation-cancel",
                    "取消",
                    |s, _, _| {
                        s.cancel_skill_activation();
                        Ok(())
                    },
                ))
                .child(action(
                    cx,
                    "skill-activation-confirm",
                    "确认启用所审核目录",
                    |s, _, cx| s.apply_selected_skill_activation(cx),
                )),
        )
    }
    fn discard_skill_stage(&mut self) {
        if let Some(stage) = self.settings_panel.skill_update_ready.take() {
            std::thread::spawn(move || drop(stage));
        }
    }
    fn prepare_selected_skill_update(&mut self, restore: bool) -> Result<()> {
        ensure!(
            !self.settings_panel.busy && self.settings_panel.active_mcp.is_none(),
            "请等待当前配置操作完成"
        );
        let row = if restore {
            self.settings_panel.skill_restore_pending.take()
        } else {
            self.settings_panel.skill_update_pending.take()
        }
        .context("请选择技能")?;
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新原生技能目录")?;
        ensure!(
            inv.project == self.project
                && inv.runtime == self.store.runtime
                && row.native == Some(self.settings_panel.scope),
            "项目、作用域或 Runtime 已改变，请刷新"
        );
        let agent = inv.agent.clone();
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let expected_project = project.clone();
        let expected_scope = self.settings_panel.scope;
        let expected_epoch = self.settings_panel.skill_context_epoch;
        self.settings_panel.busy = true;
        self.discard_skill_stage();
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ensure!(
                        native::agent_dir(&project)? == agent,
                        "OMP 配置目录已改变，请刷新"
                    );
                    if restore {
                        native::prepare_skill_restore(&agent, &project, &row)
                    } else {
                        native::prepare_skill_update(&agent, &project, &row)
                    }
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("技能暂存操作异常终止")));
                Ok(result)
            },
            move |s, result| {
                s.settings_panel.busy = false;
                if s.project != expected_project
                    || s.store.runtime != runtime
                    || s.settings_panel.scope != expected_scope
                    || s.settings_panel.skill_context_epoch != expected_epoch
                {
                    if let Ok(stage) = result {
                        std::thread::spawn(move || drop(stage));
                    }
                    return;
                }
                match result {
                    Ok(stage) => {
                        s.settings_panel.skill_update_ready = Some(stage);
                        s.info("暂存检查已完成；原技能未修改，请审查预览");
                    }
                    Err(error) => s.report(Err(error)),
                }
            },
        );
        Ok(())
    }
    fn apply_selected_skill_update(&mut self) -> Result<()> {
        ensure!(!self.settings_panel.busy, "请等待当前配置操作");
        let prepared = self
            .settings_panel
            .skill_update_ready
            .take()
            .context("没有已暂存的更新")?;
        ensure!(prepared.changed(), "仓库仍是同一提交，无需更新");
        self.settings_panel.preview = None;
        self.settings_panel.skill_editing = false;
        self.settings_work(
            if prepared.is_restore() {
                "已恢复旧版本，当前版本也已备份；恢复版本保持关闭"
            } else {
                "技能已更新，旧版本及原启用状态已备份；新版本保持关闭"
            },
            move |agent, project| native::apply_skill_update(agent, project, prepared),
        )
    }
    fn query_installed_plugin_report(&mut self) -> Result<()> {
        let confirmed = self
            .settings_panel
            .plugin_confirm
            .as_ref()
            .context("请先明确确认本地 OMP 插件查询")?;
        ensure!(
            !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none(),
            "请等待其他配置操作完成"
        );
        ensure!(!self.project_io_busy(&self.project), "请等待项目后台操作");
        let inventory = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新本地 OMP 配置")?;
        ensure!(
            inventory.project == self.project
                && inventory.runtime == self.store.runtime
                && confirmed.0 == inventory.project
                && confirmed.1 == inventory.runtime
                && confirmed.2 == inventory.agent,
            "项目、Runtime 或配置目录已改变，请刷新和重新确认"
        );
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let agent = inventory.agent.clone();
        let p = project.clone();
        let r = runtime.clone();
        let a = agent.clone();
        self.settings_panel.plugin_confirm = None;
        self.settings_panel.plugin_toggle_pending = None;
        self.settings_panel.plugin_report = None;
        self.settings_panel.plugin_status = "正在运行明确请求的本地插件列表命令…".into();
        self.settings_panel.busy = true;
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    native::installed_plugins(&runtime, &project, &agent)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("插件查询后台操作异常终止")));
                Ok(result)
            },
            move |s, result| {
                s.settings_panel.busy = false;
                if s.project != p
                    || s.store.runtime != r
                    || !s
                        .settings_panel
                        .inventory
                        .as_ref()
                        .is_some_and(|i| i.agent == a)
                {
                    s.settings_panel.plugin_report = None;
                    s.settings_panel.plugin_status.clear();
                    s.settings_panel.attempted = false;
                    return;
                }
                match result {
                    Ok(rows) => {
                        s.settings_panel.plugin_status.clear();
                        s.settings_panel.plugin_report = Some(PluginReport {
                            project: p,
                            runtime: r,
                            agent: a,
                            at: data::now(),
                            rows,
                        });
                        s.info("已读取 OMP 本地插件注册信息；未加载或运行插件");
                    }
                    Err(error) => {
                        s.settings_panel.plugin_status = format!("{error:#}");
                        s.report(Err(error));
                    }
                }
            },
        );
        Ok(())
    }

    fn request_plugin_toggle(&mut self, row: PluginRow, enabled: bool) -> Result<()> {
        ensure!(
            !self.settings_panel.busy
                && self.settings_panel.active_mcp.is_none()
                && self.settings_panel.mcp_restart.is_none(),
            "请等待其他配置操作完成"
        );
        let report = self
            .settings_panel
            .plugin_report
            .as_ref()
            .context("请先明确读取插件列表")?;
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新本地配置")?;
        ensure!(
            report.project == self.project
                && report.runtime == self.store.runtime
                && inv.project == report.project
                && inv.runtime == report.runtime
                && inv.agent == report.agent,
            "项目、Runtime 或配置目录已改变，请重新读取"
        );
        ensure!(
            row.kind == PluginKind::Marketplace
                && row.toggle.is_some()
                && report.rows.contains(&row),
            "此插件注册来源未核验，不能直接启停"
        );
        self.settings_panel.plugin_confirm = None;
        self.settings_panel.plugin_toggle_pending = Some((row, enabled));
        Ok(())
    }

    fn confirm_plugin_toggle(&mut self) -> Result<()> {
        let (row, enabled) = self
            .settings_panel
            .plugin_toggle_pending
            .clone()
            .context("请先选择明确的插件和范围")?;
        self.request_plugin_toggle(row.clone(), enabled)?;
        ensure!(!self.project_io_busy(&self.project), "请等待项目后台操作");
        let report = self
            .settings_panel
            .plugin_report
            .as_ref()
            .context("请重新读取插件列表")?;
        let p = report.project.clone();
        let r = report.runtime.clone();
        let a = report.agent.clone();
        let (project, runtime, agent) = (p.clone(), r.clone(), a.clone());
        self.settings_panel.plugin_toggle_pending = None;
        self.settings_panel.plugin_report = None;
        self.settings_panel.plugin_status =
            "正在重验原配置并执行确认的原生插件注册状态修改…".into();
        self.settings_panel.busy = true;
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    native::toggle_installed_plugin(&runtime, &project, &agent, &row, enabled)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("插件修改操作异常终止；请重新读取核对")));
                Ok(result)
            },
            move |s, result| {
                s.settings_panel.busy = false;
                if s.project != p
                    || s.store.runtime != r
                    || !s
                        .settings_panel
                        .inventory
                        .as_ref()
                        .is_some_and(|i| i.agent == a)
                {
                    s.settings_panel.plugin_report = None;
                    s.settings_panel.plugin_status.clear();
                    s.settings_panel.attempted = false;
                    s.info("插件操作已结束；原项目配置可能已改变，请在原项目重新读取核对");
                    return;
                }
                match result {
                    Ok(rows) => {
                        s.settings_panel.plugin_status.clear();
                        s.settings_panel.plugin_report = Some(PluginReport {
                            project: p,
                            runtime: r,
                            agent: a,
                            at: data::now(),
                            rows,
                        });
                        s.info("指定范围插件注册状态已核验；原有会话不自动重启或加载插件");
                    }
                    Err(error) => {
                        s.settings_panel.plugin_status = format!("{error:#}");
                        s.report(Err(error));
                    }
                }
            },
        );
        Ok(())
    }

    fn plugin_settings_card(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let report = state.plugin_report.as_ref().filter(|report| {
            report.project == self.project
                && report.runtime == self.store.runtime
                && state.inventory.as_ref().is_some_and(|i| {
                    i.project == report.project
                        && i.runtime == report.runtime
                        && i.agent == report.agent
                })
        });
        let mut card = card()
            .child(section_title(
                "已安装插件 · OMP 原生",
                "主动查询官方 19.9.2 本地注册信息（包 / 本地链接、全局或项目市场记录），不查询在线市场，不自动启动扩展。配置启用仅表示 OMP 列表报告状态，不代表文件健康或当前会话已加载。",
            ))
            .child(settings_row()
                .child(btn(cx, if report.is_some() { "重新读取原生插件" } else { "读取原生插件" }, I::Redo2, |s, _, _| {
                    ensure!(!s.settings_panel.busy, "请等待其他配置操作完成");
                    let inv = s.settings_panel.inventory.as_ref().context("请先刷新本地 OMP 配置")?;
                    ensure!(inv.project == s.project && inv.runtime == s.store.runtime, "项目或 Runtime 已改变，请刷新");
                    s.settings_panel.plugin_toggle_pending = None;
                    s.settings_panel.plugin_confirm = Some((inv.project.clone(), inv.runtime.clone(), inv.agent.clone()));
                    Ok(())
                }))
                .child(btn(cx, "官方插件列表", I::SquareTerminal, |s, w, cx| s.settings_terminal("OMP 插件", &["plugin", "list"], w, cx)))
                .child(btn(cx, "插件诊断", I::SquareTerminal, |s, w, cx| s.settings_terminal("OMP 诊断", &["plugin", "doctor"], w, cx))));
        if state.plugin_confirm.as_ref().is_some_and(|(p, r, a)| {
            p == &self.project
                && r == &self.store.runtime
                && state.inventory.as_ref().is_some_and(|i| &i.agent == a)
        }) {
            card = card.child(col().p_3().gap_2().border_1().border_color(rgb(0xe1c68e)).rounded_md()
                .child(hint("仅对可信的当前 Runtime/项目执行 omp --version 与 omp plugin list --json。OMP 会读取本地配置及插件注册文件，可能产生日志；不安装、更新、启停插件或导入扩展，不查询在线市场。Studio 仅保留安全列表字段，不显示插件路径、设置、凭据默认值或原始输出。"))
                .child(settings_row()
                    .child(action(cx, "plugin-query-cancel", "取消", |s, _, _| { s.settings_panel.plugin_confirm = None; Ok(()) }))
                    .child(action(cx, "plugin-query-confirm", "确认读取本地列表", |s, _, _| s.query_installed_plugin_report()))));
        }
        if let Some((target, enabled)) = state.plugin_toggle_pending.as_ref()
            && report.is_some_and(|report| report.rows.contains(target))
        {
            let word = if *enabled { "启用" } else { "关闭" };
            card = card.child(col().p_3().gap_2().border_1().border_color(rgb(0xe1c68e)).rounded_md()
                .child(text(format!("确认{word} {} · {}？", target.scope.label(), target.id)))
                .child(hint(format!("仅修改此范围、此完整标识的 {} 条市场注册及对应运行包启用状态。{} 不安装、卸载、下载、运行插件或重启会话；启用后的新会话可能加载扩展，请确认信任插件。请先结束其他 OMP 配置编辑；若配置已变化将拒绝执行。", target.record_count,
                    if target.scope == PluginScope::Project { "不应改变全局注册状态；关闭项目副本后，已启用的同名全局副本可能恢复优先。" }
                    else { "这是全局配置操作，可能影响其他项目的新会话；项目副本优先规则仍有效。" })))
                .child(settings_row()
                    .child(action(cx, "plugin-toggle-cancel", "取消", |s, _, _| {s.settings_panel.plugin_toggle_pending = None; Ok(())}))
                    .child(action(cx, "plugin-toggle-confirm", format!("确认{word}指定范围"), |s, _, _| s.confirm_plugin_toggle()))));
        }
        if !state.plugin_status.is_empty() {
            card = card.child(note(
                &state.plugin_status,
                if state.busy { DIM } else { RED },
            ));
        }
        if let Some(report) = report {
            card = card
                .child(hint(format!(
                    "上次明确查询：{} · 共 {} 条原生记录。状态不是持续监控，外部更改后请重新查询。",
                    report.at,
                    report.rows.len()
                )))
                .child(
                    group()
                        .child(tab(
                            cx,
                            "全部插件",
                            state.plugin_filter.is_none(),
                            |s, _, _| {
                                s.settings_panel.plugin_filter = None;
                                s.settings_panel.plugin_toggle_pending = None;
                                Ok(())
                            },
                        ))
                        .child(tab(
                            cx,
                            "全局插件",
                            state.plugin_filter == Some(PluginScope::User),
                            |s, _, _| {
                                s.settings_panel.plugin_filter = Some(PluginScope::User);
                                s.settings_panel.plugin_toggle_pending = None;
                                Ok(())
                            },
                        ))
                        .child(tab(
                            cx,
                            "项目插件",
                            state.plugin_filter == Some(PluginScope::Project),
                            |s, _, _| {
                                s.settings_panel.plugin_filter = Some(PluginScope::Project);
                                s.settings_panel.plugin_toggle_pending = None;
                                Ok(())
                            },
                        )),
                );
            let matching = report
                .rows
                .iter()
                .filter(|row| state.plugin_filter.is_none_or(|scope| scope == row.scope))
                .collect::<Vec<_>>();
            for row in matching.iter().take(120) {
                let mut versions = row
                    .versions
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" · ");
                if row.versions.len() > 5 {
                    versions.push_str(&format!(" · 另有 {} 版本", row.versions.len() - 5));
                }
                let color = match row.state {
                    PluginState::Enabled => GREEN,
                    PluginState::Disabled => DIM,
                    PluginState::Mixed => RED,
                };
                let mut item = col()
                    .gap_1()
                    .flex_1()
                    .min_w(px(185.))
                    .child(text(&row.id))
                    .child(hint(format!(
                        "{} · {} · 版本 {} · {} 条记录",
                        row.scope.label(),
                        row.kind.label(),
                        versions,
                        row.record_count
                    )));
                if row.kind == PluginKind::Package {
                    item = item.child(hint(match row.feature_count {
                        Some(n) => format!("OMP 报告选择了 {n} 项特性（此项目生效配置可能含覆盖）"),
                        None => "特性由 OMP 默认值决定；此项目生效配置可能含覆盖".into(),
                    }));
                }
                if row.shadowed_by_project {
                    item = item.child(
                        hint("OMP 报告当前项目安装优先；全局记录被覆盖").text_color(rgb(DIM)),
                    );
                }
                if row.kind == PluginKind::Package {
                    item = item.child(hint("包 / 链接的 CLI --scope=project 仍会改全局，不提供项目启停；请使用官方插件管理并核对作用范围。"));
                } else if row.toggle.is_none() {
                    item = item.child(hint(
                        "无法精确核验直接注册文件或安装来源；请使用官方插件管理。",
                    ));
                }
                let mut rendered = settings_row()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(item)
                    .child(
                        text(row.state.label())
                            .text_color(rgb(color))
                            .text_size(px(12.)),
                    );
                if row.kind == PluginKind::Marketplace && row.toggle.is_some() && !state.busy {
                    for enabled in [true, false] {
                        let wanted = if enabled {
                            PluginState::Enabled
                        } else {
                            PluginState::Disabled
                        };
                        if row.state == wanted {
                            continue;
                        }
                        let chosen = (*row).clone();
                        rendered = rendered.child(action(
                            cx,
                            format!("plugin-toggle-{}-{}-{enabled}", row.scope.label(), row.id),
                            if enabled {
                                "启用注册"
                            } else {
                                "关闭注册"
                            },
                            move |s, _, _| s.request_plugin_toggle(chosen.clone(), enabled),
                        ));
                    }
                }
                card = card.child(rendered);
            }
            if matching.is_empty() {
                card = card.child(hint(
                    "此查询范围没有 OMP 返回的注册记录。其他来源请使用官方技能 / 插件界面。",
                ));
            }
            if matching.len() > 120 {
                card = card.child(hint(
                    "界面仅显示前 120 条；可切换范围，或打开官方插件列表查看完整结果。",
                ));
            }
        } else if state.plugin_status.is_empty() {
            card = card.child(hint("尚未查询。普通设置刷新不会运行 OMP 插件命令。"));
        }
        card.child(hint("只有已核验的直接市场注册可逐条确认启停。其他布局、包 / 链接、卸载或升级请使用官方 OMP 管理入口并核对范围。现有会话不会因此自动重启或加载插件。"))
    }
    fn skills_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let mut list=card().child(section_title("已安装 Skills","仅扫描原生全局/项目技能文件夹，不启动 OMP 或插件发现；其他来源请通过明确打开的 OMP 官方界面管理。目录开启不代表当前会话一定加载。"))
            .child(self.setting_scope(cx))
            .child(settings_row().child(div().flex_1().min_w(px(190.)).child(self.input("skill_search"))).child(btn(cx,"刷新列表",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())})))
            .child(settings_row().child(btn(cx,"OMP 官方技能发现",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP Skills",&["skill","list"],w,cx))));
        if let Some(inv) = state.inventory.as_ref() {
            let q = self.val("skill_search", cx).to_lowercase();
            let rows = inv.skills.iter().filter(|r| {
                r.native.is_none_or(|s| s == state.scope)
                    && format!("{} {} {}", r.name, r.command_name, r.description)
                        .to_lowercase()
                        .contains(&q)
            });
            let mut visible_count = 0;
            for (i, r) in rows.enumerate().take(150) {
                visible_count += 1;
                let preview = r.clone();
                let update = r.clone();
                let restore = r.clone();
                let toggle = r.clone();
                let remove = r.clone();
                let confirmed = state.confirm_skill.as_ref() == Some(&r.file);
                list = list.child(
                    settings_row()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .child(
                            col()
                                .flex_1()
                                .min_w(px(185.))
                                .child(text(&r.name).truncate())
                                .when(r.command_name != r.name, |d| {
                                    d.child(
                                        hint(format!("原生技能名：{}", r.command_name)).truncate(),
                                    )
                                })
                                .when_some(r.validation_error.as_ref(), |d, e| {
                                    d.child(
                                        text(e).text_color(rgb(RED)).text_size(px(12.)).truncate(),
                                    )
                                })
                                .when(
                                    r.validation_error.is_none() && !r.frontmatter_enabled,
                                    |d| {
                                        d.child(
                                            hint("SKILL.md enabled: false；原生 OMP 不会发现")
                                                .truncate(),
                                        )
                                    },
                                )
                                .child(
                                    hint(format!(
                                        "{} · {} · {}",
                                        r.source,
                                        if r.enabled {
                                            "目录开启"
                                        } else {
                                            "已关闭"
                                        },
                                        r.description
                                    ))
                                    .truncate(),
                                )
                                .when(r.provenance.is_some(), |d| {
                                    let receipt = r.provenance.as_ref().unwrap();
                                    d.child(
                                        hint(format!(
                                            "{} · {}",
                                            receipt.source,
                                            &receipt.commit[..receipt.commit.len().min(12)]
                                        ))
                                        .truncate(),
                                    )
                                    .when(
                                        receipt.backup.is_some(),
                                        |d| {
                                            d.child(
                                                hint(format!(
                                                    "备份：{}",
                                                    receipt.backup.as_deref().unwrap_or_default()
                                                ))
                                                .truncate(),
                                            )
                                        },
                                    )
                                })
                                .when(r.native.is_some() && r.provenance.is_none(), |d| {
                                    d.child(
                                        hint("无可靠 GitHub 来源记录；仅支持手动备份重装")
                                            .truncate(),
                                    )
                                }),
                        )
                        .when(
                            r.provenance.is_some() && r.native.is_some() && !state.busy,
                            |d| {
                                d.child(action(
                                    cx,
                                    format!("skill-update-{i}"),
                                    "检查更新",
                                    move |s, _, _| {
                                        ensure!(!s.settings_panel.busy, "请等待当前配置操作");
                                        s.discard_skill_stage();
                                        s.settings_panel.skill_restore_pending = None;
                                        s.settings_panel.skill_update_pending =
                                            Some(update.clone());
                                        Ok(())
                                    },
                                ))
                            },
                        )
                        .when(
                            r.native.is_some()
                                && r.provenance.as_ref().is_some_and(|p| p.backup.is_some())
                                && !state.busy,
                            |d| {
                                d.child(action(
                                    cx,
                                    format!("skill-restore-{i}"),
                                    "恢复上版",
                                    move |s, _, _| {
                                        ensure!(!s.settings_panel.busy, "请等待当前配置操作");
                                        s.discard_skill_stage();
                                        s.settings_panel.skill_update_pending = None;
                                        s.settings_panel.skill_restore_pending =
                                            Some(restore.clone());
                                        Ok(())
                                    },
                                ))
                            },
                        )
                        .child(action(
                            cx,
                            format!("skill-preview-{i}"),
                            "预览",
                            move |s, _, cx| s.open_skill_preview(preview.clone(), cx),
                        ))
                        .when(r.native.is_some(), |d| {
                            d.child(action(
                                cx,
                                format!("skill-toggle-{i}"),
                                if r.enabled {
                                    "关闭"
                                } else {
                                    "检查并审核启用"
                                },
                                move |s, _, cx| {
                                    let row = toggle.clone();
                                    if row.enabled {
                                        s.settings_work(
                                            "技能目录已关闭；新会话重新发现",
                                            move |a, p| native::toggle_skill(a, p, &row),
                                        )
                                    } else {
                                        s.review_skill_activation(row, cx)
                                    }
                                },
                            ))
                            .child(action(
                                cx,
                                format!("skill-remove-{i}"),
                                if confirmed { "确认卸载" } else { "卸载" },
                                move |s, _, _| {
                                    if s.settings_panel.confirm_skill.as_ref() != Some(&remove.file)
                                    {
                                        s.settings_panel.confirm_skill = Some(remove.file.clone());
                                        return Ok(());
                                    }
                                    let row = remove.clone();
                                    s.settings_panel.confirm_skill = None;
                                    s.settings_work(
                                        "已卸载（移至原生配置目录的 .studio-removed-skills）",
                                        move |a, p| native::uninstall_skill(a, p, &row),
                                    )
                                },
                            ))
                        }),
                );
                if state.skill_activation_waiting.as_ref() == Some(&r.file) {
                    list = list.child(settings_row().child(hint("正在本地核对技能目录…")).child(
                        action(
                            cx,
                            "skill-activation-discard-scan",
                            "取消审核",
                            |s, _, _| {
                                s.cancel_skill_activation();
                                Ok(())
                            },
                        ),
                    ));
                }
                if let Some(pending) = state.skill_activation_ready.as_ref().filter(|p| {
                    p.review.row().file == r.file
                        && p.review.row().native == Some(state.scope)
                        && p.project == self.project
                        && p.runtime == self.store.runtime
                        && p.epoch == state.skill_context_epoch
                }) {
                    list = list.child(self.skill_activation_card(pending, cx));
                }
            }
            if visible_count == 0 {
                list = list.child(empty_state(
                    I::BookOpen,
                    "没有匹配的 Skills",
                    "切换范围或搜索关键词；也可从本地目录或 GitHub 安装并审核。",
                ));
            } else if visible_count >= 150 {
                list = list.child(hint("仅显示前 150 项，可输入关键词筛选更多。"));
            }
        } else {
            list = list.child(empty_state(
                I::BookOpen,
                if state.busy {
                    "正在读取技能目录"
                } else {
                    "尚未读取技能目录"
                },
                "刷新仅扫描本地文件，不执行技能。",
            ));
        }
        let install = card()
            .child(section_title(
                "安装 Skills",
                "安装前检查 SKILL.md 和附带脚本。只复制文件，不执行任何脚本，默认安装到关闭目录。",
            ))
            .child(pill(format!("安装目标：{}",state.scope.label())))
            .child(field(
                self,
                "skill_path",
                "本地技能目录或 HTTPS GitHub 仓库根地址",
            ))
            .child(field(
                self,
                "skill_name",
                "技能目录名（英文、数字、短横线）",
            ))
            .child(hint(
                "同名不会覆盖。新 GitHub 安装记录公开仓库及提交。没有可靠来源记录或已有本地修改的旧技能，请手动备份重装。",
            ))
            .child(primary_btn(
                cx,
                "安装（保持关闭）",
                I::Plus,
                |s, _, cx| {
                    let source = s.val("skill_path", cx).trim().to_owned();
                    let name = s.val("skill_name", cx).trim().to_owned();
                    let scope = s.settings_panel.scope;
                    s.settings_work("技能已安装并保持关闭", move |a, p| {
                        native::install_skill(a, p, scope, &source, &name)
                    })
                },
            ));
        let mut result = col()
            .gap_4()
            .child(self.plugin_settings_card(cx))
            .child(list)
            .child(install);
        if let Some(pending) = &state.skill_update_pending {
            if let Some(receipt) = &pending.provenance {
                result=result.child(card().child(title(format!("检查 {} 更新",pending.name)))
                    .child(hint(format!("来源：{} · 当前提交：{}",receipt.source,receipt.commit)))
                    .child(hint(format!("原目录：{}",pending.file.parent().unwrap_or(&pending.file).display())))
                    .child(hint("已记录来源，下载前还会核对当前目录的文件与权限指纹；有本地修改、无法证明提交继承关系或内容不安全则拒绝。只下载和检查，不运行脚本。"))
                    .child(settings_row().child(action(cx,"skill-update-cancel","取消",|s,_,_|{s.settings_panel.skill_update_pending=None;Ok(())}))
                        .child(action(cx,"skill-update-download","确认下载暂存版本",|s,_,_|s.prepare_selected_skill_update(false)))));
            }
        }
        if let Some(pending) = &state.skill_restore_pending {
            if let Some(receipt) = &pending.provenance {
                result=result.child(card().child(title(format!("恢复 {} 的上个备份",pending.name)))
                    .child(hint(format!("当前提交：{}",receipt.commit)))
                    .child(hint(format!("待检查备份：{}",receipt.backup.as_deref().unwrap_or_default())))
                    .child(hint("仅在本机检查 Studio 原生备份目录与来源记录，核对备份和当前版本指纹。不联网、不执行脚本。当前版本如果存在本地修改将不自动替换。"))
                    .child(settings_row().child(action(cx,"skill-restore-cancel","取消",|s,_,_|{s.settings_panel.skill_restore_pending=None;Ok(())}))
                        .child(action(cx,"skill-restore-stage","检查并暂存备份",|s,_,_|s.prepare_selected_skill_update(true)))));
            }
        }
        if let Some(stage) = &state.skill_update_ready {
            let (files, bytes, executables) = stage.stats();
            let mut review = card()
                .child(title(if stage.is_restore() {
                    "恢复备份审查（本地）"
                } else {
                    "暂存版本审查"
                }))
                .child(hint(format!("来源：{}", stage.source())))
                .child(hint(format!(
                    "当前提交：{}\n拟安装提交：{}",
                    stage.old_commit(),
                    stage.new_commit()
                )))
                .child(hint(format!("原目录：{}", stage.original().display())))
                .child(hint(format!("暂存目录：{}", stage.staged_dir().display())))
                .when(stage.is_restore(), |d| {
                    d.child(hint(format!(
                        "原备份：{}；备份创建时：{}。恢复后仍保持关闭。",
                        stage
                            .restore_from()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                        if stage.restored_was_enabled() == Some(true) {
                            "启用"
                        } else {
                            "关闭"
                        }
                    )))
                })
                .child(hint(format!(
                    "{} 个文件 · {} 字节 · 仓库中 {} 个可执行文件（复制时不保留 Unix 执行权限）",
                    files, bytes, executables
                )))
                .child(hint(if stage.was_enabled() {
                    "旧版此前启用；会随备份记录。新版默认关闭，须重新审查后启用。"
                } else {
                    "旧版此前关闭；新版也保持关闭。"
                }))
                .child(hint("暂存 SKILL.md 内容（不执行）："))
                .child(mono(stage.preview.chars().take(12000).collect::<String>()))
                .child(hint(
                    "文件清单（最多 200 项；可在上述暂存目录进一步审查脚本）",
                ));
            for item in &stage.manifest {
                review = review.child(hint(item));
            }
            review = review.child(
                settings_row()
                    .child(action(
                        cx,
                        "skill-stage-cancel",
                        "丢弃暂存",
                        |s, _, _| {
                            s.discard_skill_stage();
                            Ok(())
                        },
                    ))
                    .when(stage.changed(), |d| {
                        d.child(action(
                            cx,
                            "skill-stage-apply",
                            if stage.is_restore() {
                                "备份当前并恢复旧版（关闭）"
                            } else {
                                "备份旧版并安装关闭版本"
                            },
                            |s, _, _| s.apply_selected_skill_update(),
                        ))
                    })
                    .when(!stage.changed(), |d| {
                        d.child(hint("当前提交已经是最新，无需更新"))
                    }),
            );
            result = result.child(review);
        }
        if let Some(preview) = state.preview.as_ref().filter(|p| {
            p.row.native == Some(state.scope)
                && state
                    .inventory
                    .as_ref()
                    .is_some_and(|i| i.project == self.project && i.runtime == self.store.runtime)
        }) {
            let original = preview.original.clone();
            let skill = preview.row.clone();
            let mut detail = card()
                .child(title(format!("{} / SKILL.md", skill.name)))
                .child(pill(format!("范围：{}", skill.source)))
                .child(hint(skill.file.display().to_string()))
                .child(
                    settings_row()
                        .child(btn(
                            cx,
                            if state.skill_editing && self.val("skill_body", cx) != preview.original
                            {
                                "放弃修改并关闭"
                            } else {
                                "关闭预览"
                            },
                            I::Close,
                            |s, _, _| {
                                s.settings_panel.preview = None;
                                s.settings_panel.skill_editing = false;
                                Ok(())
                            },
                        ))
                        .when(skill.native.is_some(), |d| {
                            d.child(btn(cx, "编辑", I::File, move |s, w, cx| {
                                s.set("skill_body", original.clone(), w, cx);
                                s.settings_panel.skill_editing = true;
                                Ok(())
                            }))
                        }),
                );
            if state.skill_editing {
                detail = detail.child(self.input("skill_body")).child(primary_btn(
                    cx,
                    "保存 SKILL.md",
                    I::Check,
                    |s, _, cx| {
                        let preview = s.settings_panel.preview.clone().context("预览已关闭")?;
                        ensure!(
                            preview.row.native == Some(s.settings_panel.scope),
                            "技能范围已经改变，请重新预览"
                        );
                        let content = s.val("skill_body", cx);
                        s.settings_work("技能内容已保存", move |a, p| {
                            native::save_skill(a, p, preview, content)
                        })
                    },
                ));
            } else {
                let content: String = preview.original.chars().take(30000).collect();
                detail = detail.child(mono(content));
                if preview.original.chars().count() > 30000 {
                    detail = detail.child(hint("预览较长，已截断显示；编辑时保留完整文件。"));
                }
            }
            result = result.child(detail);
        }
        result
    }
    fn settings_nav(&self, section: Section, compact: bool, cx: &C) -> Stateful<Div> {
        let active = self.settings_panel.section == section;
        row()
            .id(SharedString::from(format!(
                "settings-nav-{}",
                section.scroll_id()
            )))
            .h(px(32.))
            .px_2()
            .gap_2()
            .rounded(px(8.))
            .cursor_pointer()
            .flex_shrink_0()
            .whitespace_nowrap()
            .text_size(px(13.))
            .when(active, |d| {
                d.bg(rgb(TINT))
                    .text_color(rgb(BLUE))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |d| d.text_color(rgb(INK)))
            .hover(|d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
            .when(!compact, |d| {
                d.child(div().h(px(19.)).w(px(3.)).rounded_full().bg(rgb(if active {
                    BLUE
                } else {
                    GRAY
                })))
            })
            .child(icon(section.icon()).size(px(15.)))
            .child(section.label())
            .on_click(cx.listener(move |s, _, _, cx| {
                s.settings_panel.section = section;
                s.settings_panel.plugin_confirm = None;
                s.settings_panel.plugin_toggle_pending = None;
                if !s.error {
                    s.status.clear();
                }
                if section.needs_inventory()
                    && !s.settings_panel.project_matches(&s.project)
                    && !s.settings_panel.busy
                {
                    s.refresh_settings();
                }
                cx.notify();
            }))
    }

    pub(crate) fn settings_view(&self, width: f32, cx: &C) -> Stateful<Div> {
        let state = &self.settings_panel;
        let section = state.section;
        let layout = SettingsLayout::fit(width);
        let menu = if layout.compact {
            let mut nav = settings_row().gap_1();
            for (_, sections) in Section::GROUPS {
                for section in *sections {
                    nav = nav.child(self.settings_nav(*section, true, cx));
                }
            }
            col()
                .flex_shrink_0()
                .gap_1()
                .p_2()
                .bg(rgb(GRAY))
                .rounded(px(8.))
                .child(hint("设置分类"))
                .child(nav)
        } else {
            let mut list = scroll_list("settings-nav-scroll").gap_1();
            for (label, sections) in Section::GROUPS {
                list = list.child(hint(*label).px_2().pt_2().pb_1());
                for section in *sections {
                    list = list.child(self.settings_nav(*section, false, cx));
                }
            }
            col()
                .w(px(layout.nav_width))
                .flex_shrink_0()
                .h_full()
                .min_h_0()
                .p_2()
                .gap_1()
                .bg(rgb(GRAY))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(LINE))
                .child(
                    row()
                        .px_2()
                        .py_2()
                        .gap_2()
                        .child(icon(I::Settings).text_color(rgb(BLUE)))
                        .child(title("设置中心").text_size(px(15.))),
                )
                .child(div().h(px(1.)).mx_2().bg(rgb(LINE)))
                .child(list)
        };

        let main = match section {
            Section::General => self.general_settings(cx),
            Section::Appearance => self.appearance_settings(cx),
            Section::Models => self.models_settings(cx),
            Section::Behavior => self.behavior_settings(cx),
            Section::Permissions => self.permissions_settings(cx),
            Section::Mcp => self.mcp_settings(cx),
            Section::Skills => self.skills_settings(cx),
            Section::Terminal => self.terminal_settings(cx),
            Section::Git => self.git_settings(cx),
            Section::Shortcuts => self.shortcuts_settings(),
            Section::Storage => self.storage_settings(cx),
            Section::Runtime => self.runtime_settings(cx),
            Section::About => self.studio_update_view(cx),
        };
        let heading = settings_row()
            .items_start()
            .gap_3()
            .when(!layout.compact, |d| {
                d.child(badge(section.icon()).size(px(42.)))
            })
            .child(
                col()
                    .flex_1()
                    .min_w(px(190.))
                    .gap_1()
                    .child(title(section.label()).text_size(px(22.)))
                    .child(hint(section.description())),
            )
            .when(section.needs_inventory() && state.busy, |d| {
                d.child(pill("后台处理中"))
            })
            .when(
                section.needs_inventory()
                    && !state.busy
                    && state.inventory.as_ref().is_some_and(|i| {
                        i.project == self.project && i.runtime == self.store.runtime
                    }),
                |d| {
                    d.child(pill(
                        if state.inventory.as_ref().is_some_and(|i| i.online_catalog) {
                            "目录已查询"
                        } else {
                            "本地配置已读取"
                        },
                    ))
                },
            );
        let mut content = scroll_list(section.scroll_id()).gap_3();
        if !self.save_enabled {
            content=content.child(note("工作台本地数据为只读，无法持久化工作台偏好。OMP 原生配置操作仍需通过各页的独立检查。",RED));
        }
        if section.needs_inventory() {
            let changed = state
                .inventory
                .as_ref()
                .is_some_and(|i| i.project != self.project || i.runtime != self.store.runtime);
            if changed {
                content = content.child(note("配置范围已变化，请先刷新本地配置再修改。", RED));
            }
            if !state.busy && (changed || state.inventory.is_none()) {
                content = content.child(
                    card().p_3().child(
                        settings_row()
                            .child(
                                col()
                                    .flex_1()
                                    .min_w(px(185.))
                                    .gap_1()
                                    .child(text("本地 OMP 配置尚未就绪"))
                                    .child(hint("刷新只读取本地配置，不发起模型连接测试。")),
                            )
                            .child(btn(cx, "刷新本地配置", I::Redo2, |s, _, _| {
                                s.refresh_settings();
                                Ok(())
                            })),
                    ),
                );
            }
            if let Some(inv) = state.inventory.as_ref() {
                for warning in &inv.warnings {
                    content = content.child(note(warning, DIM));
                }
            }
        }
        let detail = col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(!layout.compact, |d| d.h_full())
            .gap_3()
            .child(heading)
            .child(div().h(px(1.)).bg(rgb(LINE)))
            .child(content.child(main));
        let root = if layout.compact {
            col().gap_3()
        } else {
            row().items_start().gap_4()
        };
        root.id("settings-page")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(menu)
            .child(detail)
    }
}

#[cfg(test)]
mod settings_layout_tests {
    use super::{Section, SettingsLayout};
    #[test]
    fn compact_settings_nav_keeps_content_width() {
        let compact = SettingsLayout::fit(620.);
        assert!(compact.compact);
        assert_eq!(compact.nav_width, 0.);
        let desktop = SettingsLayout::fit(920.);
        assert!(!desktop.compact);
        assert_eq!(desktop.nav_width, 164.);
        let wider = SettingsLayout::fit(1260.);
        assert_eq!(wider.nav_width, 184.);
    }
    #[test]
    fn every_real_section_has_unique_navigation_and_scroll_identity() {
        let sections: Vec<_> = Section::GROUPS
            .iter()
            .flat_map(|(_, items)| items.iter().copied())
            .collect();
        assert_eq!(sections.len(), 13);
        let ids: std::collections::HashSet<_> =
            sections.iter().map(|section| section.scroll_id()).collect();
        assert_eq!(ids.len(), sections.len());
        assert!(Section::Models.needs_inventory());
        assert!(Section::Mcp.needs_inventory());
        assert!(!Section::Appearance.needs_inventory());
        assert!(!Section::About.needs_inventory());
    }
}

#[cfg(test)]
mod provider_lifecycle_tests {
    use super::{Panel, ProviderImpact, provider_key_known, provider_key_matches};
    #[test]
    fn exact_provider_prefix_and_dependency_policy() {
        assert!(provider_key_matches("my-local", "my-local/model"));
        assert!(provider_key_matches("my-local", "my-local/vendor/model"));
        assert!(!provider_key_matches("my-local", "my-local-other/model"));
        assert!(!provider_key_matches("my-local", "my-local"));
        assert!(!provider_key_matches("my-local", "my-local/"));
        assert!(!provider_key_known("/model"));
        assert!(!provider_key_known("my-local/"));
        assert!(provider_key_known("my-local/vendor/model"));
        let mut impact = ProviderImpact {
            default: true,
            scheduled: 2,
            histories: 8,
            favorites: 3,
            ..Default::default()
        };
        assert_eq!(impact.blockers(true).len(), 2);
        assert!(
            impact.blockers(false).is_empty(),
            "metadata editing must preserve default and scheduled identity without reroute"
        );
        impact.active = 1;
        impact.unknown = 1;
        impact.terminal_or_account = true;
        assert_eq!(impact.blockers(false).len(), 3);
        assert_eq!(impact.blockers(true).len(), 5);
    }
    #[test]
    fn local_provider_write_latch_blocks_other_entry_points_until_cleared() {
        let mut panel = Panel::default();
        assert!(!panel.provider_write_active());
        panel.provider_write = Some("synthetic".into());
        assert!(panel.provider_write_active());
        panel.provider_write = None;
        assert!(!panel.provider_write_active());
    }
}

#[cfg(test)]
#[path = "provider_native_tests.rs"]
mod provider_native_tests;

#[cfg(test)]
#[path = "mcp_review_native_tests.rs"]
mod mcp_review_native_tests;

#[cfg(test)]
#[path = "skill_activation_native_tests.rs"]
mod skill_activation_native_tests;
