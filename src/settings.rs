//! GPUI management for native OMP configuration. Runtime commands remain authoritative
//! for sign-in / OAuth / MCP diagnostics; the GUI does not invent desktop RPC extensions.
#[path = "settings_native.rs"]
mod native;
#[path = "settings_probe.rs"]
pub(crate) mod probe;
#[path = "settings_update.rs"]
mod updates;
use super::*;
use native::{
    Auth, Inventory, McpEdit, McpRow, ProviderEdit, ProviderRow, Scope, SkillPreview, SkillRow,
    Transport,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Section {
    #[default]
    General,
    Models,
    Mcp,
    Skills,
    Runtime,
    About,
}
#[derive(Default)]
pub struct Panel {
    updates: updates::Panel,
    section: Section,
    scope: Scope,
    inventory: Option<Inventory>,
    busy: bool,
    attempted: bool,
    loaded_project: PathBuf,
    model_page: usize,
    favorites_only: bool,
    catalog_confirm: bool,
    provider_api: String,
    provider_auth: Auth,
    discovery: bool,
    ollama: bool,
    reasoning: bool,
    images: bool,
    editing_provider: Option<String>,
    confirm_provider: Option<String>,
    mcp_transport: Transport,
    editing_mcp: Option<(Scope, String)>,
    confirm_mcp: Option<(Scope, String)>,
    mcp_test_pending: Option<McpRow>,
    active_mcp: Option<ActiveProbe>,
    mcp_result: Option<(String, String, Vec<String>, bool)>,
    mcp_transfer: Option<(bool, Scope, String)>,
    preview: Option<SkillPreview>,
    skill_editing: bool,
    confirm_skill: Option<PathBuf>,
    skill_update_pending: Option<SkillRow>,
    skill_restore_pending: Option<SkillRow>,
    skill_update_ready: Option<native::PreparedSkillUpdate>,
    probe_pending: Option<native::ModelRow>,
    active_probe: Option<ActiveProbe>,
    probe_result: Option<(String, String, bool)>,
    account_runtime: String,
    account_busy: bool,
    account_providers: Vec<probe::LoginProvider>,
    account_provider: Option<String>,
    accounts: Vec<probe::Account>,
    confirm_logout: Option<probe::Account>,
    account_status: String,
    auth_enable_pending: Option<(PathBuf, PathBuf)>,
    auth_login_pending: Option<(String, PathBuf)>,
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
    pub fn select_runtime(&mut self) {
        self.section = Section::Runtime;
    }
    pub fn poll_update_progress(&mut self) -> bool {
        self.updates.progress_changed()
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
fn action(
    cx: &C,
    id: impl Into<String>,
    label: impl Into<String>,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    click(cx, id, f)
        .border_1()
        .border_color(rgb(LINE))
        .px_2()
        .py_1()
        .text_size(px(12.))
        .text_color(rgb(BLUE))
        .child(label.into())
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
        .border_color(rgb(LINE))
        .px_3()
        .py_2()
        .text_size(px(13.))
        .when(active, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
        .when(!active, |d| d.bg(white()).text_color(rgb(INK)))
        .child(label.into())
}
fn field(s: &Studio, id: &'static str, label: &'static str) -> Div {
    col().gap_1().child(hint(label)).child(s.input(id))
}
fn section_title(label: &str, description: &str) -> Div {
    col().gap_1().child(title(label)).child(hint(description))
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
        self.settings_panel.auth_enable_pending = None;
        self.settings_panel.auth_login_pending = None;
        if self.settings_panel.loaded_project != self.project {
            self.settings_panel.skill_update_pending = None;
            self.settings_panel.skill_restore_pending = None;
            self.discard_skill_stage();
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
                        let message = if inv.online_catalog {
                            "已完成明确触发的 OMP 目录查询"
                        } else {
                            "已读取本地 OMP 配置（在线目录需明确查询）"
                        };
                        s.settings_panel.inventory = Some(inv);
                        s.info(message);
                    }
                    Err(err) => {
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
            !self.settings_panel.busy && self.settings_panel.active_mcp.is_none(),
            "请等待当前配置或 MCP 测试操作完成"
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
                if s.project != p || s.store.runtime != r {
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
                            s.settings_panel.inventory = Some(i);
                            s.info(message);
                        } else {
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
        self.settings_panel.confirm_provider = None;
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
    fn edit_provider(
        &mut self,
        row: &ProviderRow,
        index: Option<usize>,
        w: &mut Window,
        cx: &mut C,
    ) {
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
    }
    fn apply_provider(&mut self, cx: &C) -> Result<()> {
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
        };
        self.settings_work(
            "服务商配置已保存；新会话使用最新 OMP 配置",
            move |agent, _| native::save_provider(agent, edit),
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
    fn open_skill_preview(&mut self, row: SkillRow) -> Result<()> {
        ensure!(!self.settings_panel.busy, "请等待当前操作完成");
        self.settings_panel.busy = true;
        let p = self.project.clone();
        self.job(
            move || Ok(native::skill_preview(row)),
            move |s, result| {
                s.settings_panel.busy = false;
                if s.project != p {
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
            .child(tab(cx, "全局", scope == Scope::User, |s, _, _| {
                s.settings_panel.scope = Scope::User;
                s.settings_panel.editing_mcp = None;
                s.settings_panel.skill_update_pending = None;
                s.settings_panel.skill_restore_pending = None;
                s.discard_skill_stage();
                Ok(())
            }))
            .when(self.project.is_dir(), |d| {
                d.child(tab(
                    cx,
                    "当前项目",
                    scope == Scope::Project,
                    |s, _, _| {
                        s.settings_panel.scope = Scope::Project;
                        s.settings_panel.editing_mcp = None;
                        s.settings_panel.skill_update_pending = None;
                        s.settings_panel.skill_restore_pending = None;
                        s.discard_skill_stage();
                        Ok(())
                    },
                ))
            })
    }
    fn general_settings(&self, cx: &C) -> Div {
        let mut levels = group();
        for (level, label) in [
            ("", "自动"),
            ("off", "关闭"),
            ("low", "低"),
            ("medium", "中"),
            ("high", "高"),
            ("xhigh", "极高"),
        ] {
            levels = levels.child(tab(
                cx,
                label,
                self.store.thinking == level,
                move |s, _, _| {
                    s.store.thinking = level.into();
                    s.save();
                    Ok(())
                },
            ));
        }
        let access = group()
            .child(tab(cx, "仅对话", self.store.readonly, |s, _, _| {
                s.store.readonly = true;
                s.save();
                Ok(())
            }))
            .child(tab(
                cx,
                "使用 OMP 工具",
                !self.store.readonly,
                |s, _, _| {
                    s.store.readonly = false;
                    s.save();
                    Ok(())
                },
            ));
        col().gap_4().child(card()
            .child(section_title("新对话默认设置","新会话继承默认值；已运行会话的模型和工具以 OMP 实际返回为准。"))
            .child(field(self,"model","模型标识（提供商/模型 ID，留空由 OMP 选择）"))
            .child(row().child(hint("思考强度")).child(levels))
            .child(row().child(hint("工作模式")).child(access))
            .child(row().child(hint("工具审批")).child(group()
                .child(tab(cx,"每次询问",!self.store.follow_runtime_approval,|s,_,_|{
                    s.store.follow_runtime_approval=false;s.save();Ok(())
                }))
                .child(tab(cx,"遵循 OMP 设置",self.store.follow_runtime_approval,|s,_,_|{
                    s.store.follow_runtime_approval=true;s.save();Ok(())
                }))))
            .child(hint("默认使用 OMP 原生 always-ask；选择遵循 OMP 设置则由既有运行时策略决定。新会话生效，Studio 从不自动同意。"))
            .child(primary_btn(cx,"保存默认设置",I::Check,|s,_,cx|{
                s.store.model=s.val("model",cx).trim().into();
                s.save();s.info("默认设置已保存");Ok(())
            })))
            .child(card().child(row().child(title("任务前代码快照")).child(spacer())
                .child(group().child(tab(cx,"关闭",!self.store.checkpoints,|s,_,_|{s.store.checkpoints=false;s.save();Ok(())}))
                .child(tab(cx,"开启",self.store.checkpoints,|s,_,_|{s.store.checkpoints=true;s.save();Ok(())}))))
                .child(hint("开启后按会话记录本机代码备份，备份可能含项目敏感内容。")))
    }
    fn start_model_test(&mut self) -> Result<()> {
        ensure!(
            self.settings_panel.active_probe.is_none(),
            "请等待当前测试完成"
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
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let expected_runtime = runtime.clone();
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
                    probe::test_model(
                        &runtime,
                        &target.provider,
                        &target.id,
                        &target.key(),
                        &cancel,
                    )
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
                if s.store.runtime != expected_runtime {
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
    fn load_account_providers(&mut self) -> Result<()> {
        ensure!(!self.settings_panel.account_busy, "请等待当前账号操作");
        let runtime = self.store.runtime.clone();
        let expected = runtime.clone();
        self.settings_panel.account_busy = true;
        self.settings_panel.account_runtime = runtime.clone();
        self.settings_panel.account_provider = None;
        self.settings_panel.accounts.clear();
        self.settings_panel.confirm_logout = None;
        self.settings_panel.account_providers.clear();
        self.settings_panel.account_status = "正在读取 OMP 登录服务商".into();
        self.job(
            move || Ok(probe::providers(&runtime)),
            move |s, result| {
                s.settings_panel.account_busy = false;
                if s.store.runtime != expected {
                    return;
                }
                match result {
                    Ok(rows) => {
                        s.settings_panel.account_status =
                            format!("已读取 {} 个登录服务商", rows.len());
                        s.settings_panel.account_providers = rows;
                    }
                    Err(error) => s.settings_panel.account_status = format!("读取失败：{error}"),
                }
            },
        );
        Ok(())
    }
    fn load_provider_accounts(&mut self, provider: String) -> Result<()> {
        ensure!(
            !self.settings_panel.account_busy
                && self.settings_panel.account_runtime == self.store.runtime,
            "请等待账号操作或重新读取服务商"
        );
        ensure!(
            self.settings_panel
                .account_providers
                .iter()
                .any(|p| p.id == provider),
            "该服务商未在 OMP 列表中"
        );
        let runtime = self.store.runtime.clone();
        let expected = runtime.clone();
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
        ensure!(
            !self.settings_panel.account_busy
                && self.settings_panel.account_runtime == self.store.runtime,
            "账号目录已改变，请刷新"
        );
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
                .any(|a| a.id == account.id && a.label == account.label),
            "账号目录已改变，请刷新"
        );
        let runtime = self.store.runtime.clone();
        let expected = runtime.clone();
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
    fn accounts_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let matching = state.account_runtime == self.store.runtime;
        let mut panel=card().child(section_title("已登录账号","点击后启动 OMP 官方 RPC，运行时可能联系模型提供商刷新目录或解析配置中的凭据命令；账号列表仅显示服务商和账号标识，不读取或显示密钥。退出可能撤销远端授权。"))
            .child(row().child(primary_btn(cx,"读取登录服务商",I::Redo2,|s,_,_|s.load_account_providers())).child(spacer())
                .when(state.account_busy,|d| d.child(hint("处理中…"))))
            .when(matching && !state.account_status.is_empty(),|d|d.child(hint(&state.account_status)));
        if matching {
            for provider in &state.account_providers {
                let id = provider.id.clone();
                let active = state.account_provider.as_deref() == Some(provider.id.as_str());
                panel = panel.child(
                    row()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .py_2()
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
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
                        )),
                );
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
                            row()
                                .child(col().flex_1().min_w_0().child(text(label)).child(hint(
                                    format!(
                                        "凭据 #{} · {}",
                                        account.id,
                                        if account.oauth { "OAuth" } else { "API Key" }
                                    ),
                                )))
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
                                    row()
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
        panel.child(hint("账号由 OMP 自动选择与轮换。添加账号请走官方登录；Studio 设置表单不采集密钥。OMP RPC 不支持安全秘密输入。"))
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
        ensure!(
            posture.can_enable,
            "当前有环境覆盖、已请求加密或配置不可安全修改"
        );
        self.settings_panel.auth_enable_pending =
            Some((inv.agent.clone(), posture.config_file.clone()));
        Ok(())
    }
    fn apply_local_encryption_preference(&mut self) -> Result<()> {
        let (agent, path) = self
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
                && inv.agent == agent
                && inv
                    .auth_posture
                    .as_ref()
                    .is_some_and(|p| p.can_enable && p.config_file == path),
            "配置范围或加密偏好已改变，请重新确认"
        );
        self.settings_work(
            "已保存 auth.encrypt=true 加密偏好；未检查实际存储、未迁移任何凭据",
            move |a, p| native::enable_preference(a, p),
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
        if let Some((_, path)) = &state.auth_enable_pending {
            card=card.child(div().border_1().border_color(rgb(LINE)).rounded_md().p_3().flex().flex_col().gap_2()
                .child(title("确认修改加密偏好？"))
                .child(hint(format!("只将 {} 的 auth.encrypt 设为布尔值 true，保留其他键。YAML 格式及注释会重新序列化。",path.display())))
                .child(hint("不会读取、导入、迁移或重新加密已有凭据；未来 OMP 写入时仍可能回退到未加密存储。"))
                .child(row().child(action(cx,"auth-pref-cancel","取消",|s,_,_|{s.settings_panel.auth_enable_pending=None;Ok(())}))
                    .child(action(cx,"auth-pref-confirm","确认仅保存偏好",|s,_,_|s.apply_local_encryption_preference()))));
        }
        card.child(row().child(btn(cx,"刷新本地偏好",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())}))
            .child(btn(cx,"官方凭据说明",I::ExternalLink,|_,_,cx|{cx.open_url("https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/providers.md");Ok(())})))
            .child(hint("Studio 尚不提供安全的图形化密钥录入。OMP 的官方登录由用户主动打开，仍须确认操作系统凭据库及其存储策略。"))
    }
    fn runtime_settings(&self, cx: &C) -> Div {
        col().gap_4().child(card()
            .child(row().child(badge(I::Bot)).child(title("oh-my-pi Runtime")).child(spacer()).child(pill(&self.version)))
            .child(field(self,"runtime","运行时完整路径（留空自动查找）"))
            .child(hint(format!("当前检测路径：{}",self.runtime_path)))
            .when(self.settings_panel.inventory.is_some(),|d|d.child(hint(format!("本地 OMP 配置目录：{}",self.settings_panel.inventory.as_ref().unwrap().agent.display()))))
            .when(!self.runtime_error.is_empty(),|d|d.child(text(&self.runtime_error).text_color(rgb(RED))))
            .child(row().child(primary_btn(cx,"保存并检查",I::Redo2,|s,_,cx|{
                ensure!(!s.settings_panel.account_busy && s.settings_panel.active_probe.is_none() && s.settings_panel.active_mcp.is_none(),"请等待账号操作或取消连接测试后再切换 Runtime");
                s.store.runtime=s.val("runtime",cx).trim().into();s.save();s.detect();
                s.settings_panel.auth_enable_pending=None;s.settings_panel.auth_login_pending=None;s.settings_panel.probe_result=None;s.settings_panel.probe_pending=None;s.settings_panel.confirm_logout=None;s.settings_panel.mcp_result=None;s.settings_panel.mcp_test_pending=None;s.settings_panel.mcp_transfer=None;s.settings_panel.skill_update_pending=None;s.settings_panel.skill_restore_pending=None;s.discard_skill_stage();
                s.settings_panel.attempted=false;s.settings_panel.inventory=None;Ok(())
            })).child(btn(cx,"安装说明",I::ExternalLink,|_,_,cx|{
                cx.open_url("https://github.com/can1357/oh-my-pi#install");Ok(())
            })))
            .child(hint("Runtime 的安装与更新由官方安装器/更新命令负责。便携版请保留同目录的 omp.exe。")))
            .child(card().child(section_title("账号与运行时诊断","使用 OMP 自身登录、凭据库及交互提示，Studio 不读取令牌、密钥或认证导出。"))
                .child(row()
                    .child(primary_btn(cx,"登录账号 / OAuth",I::Globe,|s,_,_|{s.settings_panel.auth_login_pending=Some((s.store.runtime.clone(),s.project.clone()));Ok(())}))
                    .child(btn(cx,"模型诊断",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP 模型",&["models"],w,cx))))
                .child(row()
                    .child(btn(cx,"官方渠道检查（不安装）",I::Redo2,|s,w,cx|s.settings_terminal("OMP 官方更新检查",&["update","--check"],w,cx)))
                    .child(btn(cx,"打开 OMP 终端",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP",&[],w,cx))))
                .child(hint("官方登录支持 OAuth 和服务商实际支持的密钥输入。在 Windows 中，OMP 可使用 Windows 凭据管理器保护其加密主密钥。")))
            .when(self.settings_panel.auth_login_pending.is_some(),|d|d.child(card().child(title("确认打开 OMP 官方登录？"))
                .child(hint("这将启动 OMP 官方进程；运行时可能联系提供商或解析配置的凭据命令。Studio 不采集密钥。即使加密偏好开启，OMP 仍可能在系统凭据库不可用时回退到未加密存储。"))
                .child(row().child(action(cx,"official-login-cancel","取消",|s,_,_|{s.settings_panel.auth_login_pending=None;Ok(())}))
                    .child(action(cx,"official-login-confirm","确认打开官方登录",|s,w,cx|{
                        ensure!(s.settings_panel.auth_login_pending.take()==Some((s.store.runtime.clone(),s.project.clone())),"运行时或项目已改变，请重新确认");
                        s.settings_terminal("OMP 登录",&["login"],w,cx)
                    })))))
            .child(self.auth_security_card(cx))
            .child(self.accounts_settings(cx))
            .child(self.runtime_update_card(cx))
    }
    fn models_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let inv = state.inventory.as_ref();
        let mut catalog = card()
            .child(section_title(
                if inv.is_some_and(|i|i.online_catalog) {"本次查询的 OMP 模型目录"}else{"本地配置模型"},
                if inv.is_some_and(|i|i.online_catalog) {"仅来自本次明确触发的 OMP 查询，可能为缓存目录，不代表实际连接成功。"}else{"只读取 models.yml / models.yaml 中的自定义模型，不启动 OMP、不联系提供商；内置/发现模型须明确查询。"},
            ))
            .child(row().child(self.input("model_search")).child(btn(
                cx,
                "刷新本地配置",
                I::Redo2,
                |s, _, _| {
                    s.refresh_settings();
                    Ok(())
                },
            )))
            .child(
                row()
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
                .child(row().child(action(cx,"catalog-cancel","取消",|s,_,_|{s.settings_panel.catalog_confirm=false;Ok(())}))
                    .child(action(cx,"catalog-confirm","确认在线查询一次",|s,_,_|{ensure!(!s.settings_panel.busy&&s.settings_panel.catalog_confirm,"请先确认查询");s.settings_panel.catalog_confirm=false;s.reload_settings(true);Ok(())}))));
        }
        if let Some(pending) = &state.probe_pending {
            catalog=catalog.child(card().child(text(format!("测试 {}？",pending.key())))
                .child(hint("将通过 OMP 联系模型服务并解析其凭据。运行时启动还可能刷新其他内置/已配置模型目录、解析配置中的凭据命令；不会发送项目文件或历史对话，不加载 MCP / Skills。仅限可信配置，取消不能撤销已发生的计费。"))
                .child(row().child(action(cx,"model-test-cancel-pending","取消",|s,_,_|{s.settings_panel.probe_pending=None;Ok(())}))
                    .child(action(cx,"model-test-confirm","确认发送测试请求",|s,_,_|s.start_model_test()))));
        }
        if let Some(active) = &state.active_probe {
            catalog = catalog.child(
                row()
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
                catalog = catalog.child(
                    row()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .py_2()
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    text(if m.name.is_empty() {
                                        m.id.clone()
                                    } else {
                                        m.name.clone()
                                    })
                                    .truncate(),
                                )
                                .child(
                                    hint(format!(
                                        "{} · 上下文 {} · 输出 {}{}",
                                        key,
                                        m.context_window,
                                        m.max_tokens,
                                        if m.reasoning { " · 思考" } else { "" }
                                    ))
                                    .truncate(),
                                ),
                        )
                        .child(action(
                            cx,
                            format!("fav-{key}"),
                            if favorite { "已收藏" } else { "收藏" },
                            move |s, _, _| {
                                if s.store.model_favorites.contains(&k) {
                                    s.store.model_favorites.retain(|v| v != &k);
                                } else {
                                    s.store.model_favorites.push(k.clone());
                                }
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
                            move |s, w, cx| {
                                s.store.model = set_key.clone();
                                s.set("model", set_key.clone(), w, cx);
                                s.save();
                                Ok(())
                            },
                        )),
                );
            }
            if models.is_empty() {
                catalog = catalog.child(hint(
                    "当前目录没有匹配模型。可配置自定义服务商，或明确发起在线查询。",
                ));
            }
            if models.len() > 40 {
                catalog = catalog.child(
                    row()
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
            catalog = catalog.child(hint("请先读取本地配置。"));
        }

        let mut form=card().child(section_title("自定义服务商 / 模型","直接更新 OMP 的 models.yml / models.yaml，保留未编辑字段，保存会重排 YAML 格式和注释。"))
            .child(row().child(btn(cx,"OpenAI",I::Plus,|s,w,cx|{
                s.settings_preset("my-openai","https://api.openai.com/v1","openai-completions",false,w,cx);Ok(())
            })).child(btn(cx,"Anthropic",I::Plus,|s,w,cx|{
                s.settings_preset("my-anthropic","https://api.anthropic.com","anthropic-messages",false,w,cx);Ok(())
            })).child(btn(cx,"Gemini",I::Plus,|s,w,cx|{
                s.settings_preset("my-gemini","https://generativelanguage.googleapis.com/v1beta","google-generative-ai",false,w,cx);Ok(())
            }))).child(row()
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
        let mut api = row();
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
        form=form.child(api).child(row()
            .child(choice(cx,"auth-env","环境变量凭据",state.provider_auth==Auth::Env,|s,_,_|{s.settings_panel.provider_auth=Auth::Env;Ok(())}))
            .child(choice(cx,"auth-none","无认证 / 本地",state.provider_auth==Auth::None,|s,_,_|{s.settings_panel.provider_auth=Auth::None;Ok(())}))
            .when(state.editing_provider.is_some(),|d|d.child(choice(cx,"auth-retain","保留原认证",state.provider_auth==Auth::Retain,|s,_,_|{s.settings_panel.provider_auth=Auth::Retain;Ok(())}))))
            .when(state.provider_auth==Auth::Env,|d|d.child(field(self,"provider_env","API Key 环境变量名（如 MY_PROVIDER_KEY，不填写密钥本身）")))
            .child(hint("内置服务商请使用 Runtime 页面的 OMP 官方登录。自定义服务商可引用您已配置的系统环境变量；Studio 设置表单不采集密钥。工具启用的 OMP 会话启动的命令可能继承环境变量，请仅在可信环境中使用。"))
            .child(field(self,"provider_model","模型 ID（启用自动发现时可留空）"))
            .child(field(self,"provider_label","模型显示名（可选）"))
            .child(row().child(field(self,"provider_context","上下文 Token").flex_1().min_w_0())
                .child(field(self,"provider_output","最大输出 Token").flex_1().min_w_0()))
            .child(row()
                .child(choice(cx,"provider-reasoning","推理能力",state.reasoning,|s,_,_|{s.settings_panel.reasoning=!s.settings_panel.reasoning;Ok(())}))
                .child(choice(cx,"provider-images","图片输入",state.images,|s,_,_|{s.settings_panel.images=!s.settings_panel.images;Ok(())}))
                .child(choice(cx,"provider-discovery","自动发现",state.discovery,|s,_,_|{s.settings_panel.discovery=!s.settings_panel.discovery;Ok(())})))
            .child(primary_btn(cx,"保存服务商 / 模型",I::Check,|s,_,cx|s.apply_provider(cx)));
        let mut providers = card().child(title("已写入的原生服务商"));
        if let Some(inv) = inv {
            for p in &inv.providers {
                let p_copy = p.clone();
                let pid = p.id.clone();
                let confirm = state.confirm_provider.as_deref() == Some(p.id.as_str());
                providers = providers.child(
                    row()
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(text(&p.id))
                                .child(hint(format!("{} · {} 个手动模型", p.api, p.models.len()))),
                        )
                        .child(action(
                            cx,
                            format!("edit-provider-{}", p.id),
                            "编辑 / 添加模型",
                            move |s, w, cx| {
                                s.edit_provider(&p_copy, None, w, cx);
                                Ok(())
                            },
                        ))
                        .child(action(
                            cx,
                            format!("delete-provider-{}", p.id),
                            if confirm {
                                "确认删除服务商"
                            } else {
                                "删除"
                            },
                            move |s, _, _| {
                                if s.settings_panel.confirm_provider.as_deref()
                                    != Some(pid.as_str())
                                {
                                    s.settings_panel.confirm_provider = Some(pid.clone());
                                    return Ok(());
                                }
                                let id = pid.clone();
                                s.settings_panel.confirm_provider = None;
                                s.settings_work(
                                    "已删除服务商的原生配置，未删除账号凭据",
                                    move |a, _| native::delete_provider(a, &id),
                                )
                            },
                        )),
                );
                for (index, m) in p.models.iter().enumerate() {
                    let p_copy = p.clone();
                    providers =
                        providers.child(row().pl_4().child(hint(&m.id)).child(spacer()).child(
                            action(
                                cx,
                                format!("edit-model-{}/{}", p.id, m.id),
                                "编辑模型",
                                move |s, w, cx| {
                                    s.edit_provider(&p_copy, Some(index), w, cx);
                                    Ok(())
                                },
                            ),
                        ));
                }
            }
            if inv.providers.is_empty() {
                providers = providers.child(hint("尚未设置自定义服务商。"));
            }
        }
        col().gap_4().child(catalog).child(form).child(providers)
    }
    fn start_mcp_test(&mut self) -> Result<()> {
        ensure!(
            !self.settings_panel.busy && self.settings_panel.active_mcp.is_none(),
            "请等待当前 MCP 操作"
        );
        let target = self
            .settings_panel
            .mcp_test_pending
            .take()
            .context("请选择服务")?;
        let inv = self
            .settings_panel
            .inventory
            .as_ref()
            .context("请先刷新原生配置")?;
        ensure!(
            inv.runtime == self.store.runtime
                && inv.project == self.project
                && target.scope == self.settings_panel.scope,
            "配置范围或运行时已改变，请刷新"
        );
        let agent = inv.agent.clone();
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let expected_project = project.clone();
        let expected_runtime = runtime.clone();
        let key = format!("{} · {}", target.scope.label(), target.name);
        let display_key = key.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.settings_panel.active_mcp = Some(ActiveProbe {
            key,
            cancel: cancel.clone(),
        });
        self.settings_panel.mcp_result = None;
        self.job(move || {
            let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
                ensure!(native::agent_dir(&project)?==agent,"OMP 配置目录已改变，请刷新");
                native::verify_mcp_test(&agent,&project,&target)?;
                probe::test_mcp(&runtime,&agent,&project,&target,&cancel)
            })).unwrap_or_else(|_|Err(anyhow::anyhow!("MCP 诊断异常终止")));
            Ok((result,cancel.load(Ordering::Acquire)))
        },move |s,(result,cancelled)|{
            let cancelled=cancelled||s.settings_panel.active_mcp.as_ref().is_some_and(|p|p.cancel.load(Ordering::Acquire));
            s.settings_panel.active_mcp=None;
            if s.project!=expected_project||s.store.runtime!=expected_runtime{return;}
            let (message,tools,ok)=if cancelled {
                ("诊断已取消。外部服务可能已经接收到连接请求。".into(),vec![],false)
            }else{match result {
                Ok(r)=>(format!("OMP 实际连接成功 · {} 个工具 · {} 毫秒。临时诊断连接已结束，不代表其他会话仍在线。",r.count,r.elapsed_ms),r.tools,true),
                Err(e)=>(format!("未验证连接：{e}"),vec![],false),
            }};
            s.settings_panel.mcp_result=Some((display_key,message,tools,ok));
        });
        Ok(())
    }
    fn mcp_official_terminal(&mut self, target: &McpRow, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(
            !self.settings_panel.busy && self.settings_panel.active_mcp.is_none(),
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
        // No MCP auto-start. User enters the exact official command manually.
        let mut args = vec![
            "--no-tools",
            "--no-session",
            "--no-extensions",
            "--no-skills",
            "--no-rules",
            "--no-context-files",
            "--no-lsp",
            "--only-mcp",
            target.name.as_str(),
        ];
        if target.scope == Scope::User {
            args.push("--untrusted-project");
        }
        self.settings_terminal("OMP MCP 单服务诊断", &args, w, cx)?;
        self.info(format!(
            "先输入 /mcp list 核对范围与目标，再输入 /mcp test {}。此终端不会自动启动 MCP。",
            target.name
        ));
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
    fn mcp_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let mut servers=card().child(section_title("MCP 服务","原生配置状态包含全局覆盖；实时连接需对单个服务进行独立测试。"))
            .child(self.setting_scope(cx))
            .child(row().child(btn(cx,"官方 MCP 说明",I::ExternalLink,|_,_,cx|{
                cx.open_url("https://github.com/can1357/oh-my-pi/blob/7b1cdd452dae9650787ed1a42058ea1ee646d643/docs/mcp-config.md");Ok(())
            })).child(btn(cx,"刷新配置",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())})))
            .child(hint("单服务测试通过 OMP 官方 /mcp test 建立临时连接与工具列表，不执行任何 MCP 工具。仅确认后执行；其他会话的实时状态、OAuth 与日志由运行中的 OMP 管理。诊断需要 OMP 已配置可用默认模型；不会向该模型发消息。修改配置需重启相关会话。"));
        if let Some(pending) = &state.mcp_test_pending {
            let fallback = pending.clone();
            servers=servers.child(card().child(text(format!("确认连接 {} · {}？",pending.scope.label(),pending.name)))
                .child(hint(format!("目标：{}。诊断可能运行此服务外部程序或联系远端，并启动 OMP（其模型目录初始化可能联系其他提供商或解析配置中的凭据命令）。请确认信任服务和运行时配置。",pending.target)))
                .child(row().child(action(cx,"mcp-test-cancel-pending","取消",|s,_,_|{s.settings_panel.mcp_test_pending=None;Ok(())}))
                    .child(action(cx,"mcp-test-confirm","确认连接与列出工具",|s,_,_|s.start_mcp_test()))
                    .child(action(cx,"mcp-test-terminal","官方终端诊断",move |s,w,cx|{s.settings_panel.mcp_test_pending=None;s.mcp_official_terminal(&fallback,w,cx)}))));
        }
        if let Some(active) = &state.active_mcp {
            servers = servers.child(
                row()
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
        if let Some((key, result, tools, ok)) = &state.mcp_result {
            let mut status = card()
                .child(text(key.clone()))
                .child(text(result.clone()).text_color(rgb(if *ok { 0x16A34A } else { RED })));
            for tool in tools {
                status = status.child(hint(format!("• {tool}")));
            }
            if *ok {
                status = status.child(hint("仅显示安全格式的前 200 个工具名。"));
            }
            servers = servers.child(status);
        }
        if let Some(inv) = state.inventory.as_ref() {
            let mut count = 0;
            for m in inv.mcps.iter().filter(|m| m.scope == state.scope) {
                count += 1;
                let edit = m.clone();
                let test = m.clone();
                let n = m.name.clone();
                let del = n.clone();
                let scope = m.scope;
                let enabled = m.enabled;
                let confirm = state.confirm_mcp.as_ref() == Some(&(scope, n.clone()));
                servers = servers.child(
                    row()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .py_2()
                        .child(
                            col().flex_1().min_w_0().child(text(&m.name)).child(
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
                            ),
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
                                    s.settings_panel.mcp_test_pending = Some(test.clone());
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
                            if enabled { "关闭" } else { "审核后启用" },
                            move |s, _, _| {
                                let name = n.clone();
                                s.settings_work("MCP 配置状态已保存", move |a, p| {
                                    native::mcp_toggle(a, p, scope, &name, !enabled)
                                })
                            },
                        ))
                        .child(action(
                            cx,
                            format!("mcp-delete-{}", m.name),
                            if confirm { "确认删除" } else { "删除" },
                            move |s, _, _| {
                                if s.settings_panel.confirm_mcp.as_ref()
                                    != Some(&(scope, del.clone()))
                                {
                                    s.settings_panel.confirm_mcp = Some((scope, del.clone()));
                                    return Ok(());
                                }
                                let name = del.clone();
                                s.settings_panel.confirm_mcp = None;
                                s.settings_work("已删除原生 MCP 配置", move |a, p| {
                                    native::delete_mcp(a, p, scope, &name)
                                })
                            },
                        )),
                );
            }
            if count == 0 {
                servers = servers.child(hint("此范围暂无原生 MCP 服务配置。"));
            }
        }
        let form=card().child(section_title("添加或编辑原生服务","新建/编辑后保持关闭；服务命令和地址必须由你审核，启用时 OMP 才可运行或连接。"))
            .child(row()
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
            .child(row()
                .child(action(cx,"mcp-import-start","导入 JSON",|s,_,cx|{let p=s.val("mcp_json_path",cx).trim().to_owned();ensure!(!p.is_empty(),"请输入 JSON 文件路径");s.settings_panel.mcp_transfer=Some((true,s.settings_panel.scope,p));Ok(())}))
                .child(action(cx,"mcp-export-start","导出连接模板",|s,_,cx|{let p=s.val("mcp_json_path",cx).trim().to_owned();ensure!(!p.is_empty(),"请输入新 JSON 文件路径");s.settings_panel.mcp_transfer=Some((false,s.settings_panel.scope,p));Ok(())})));
        if let Some((import, scope, path)) = &state.mcp_transfer {
            transfer=transfer.child(card().child(text(format!("{} · {}",scope.label(),path)))
                .child(hint(if *import{"确认导入此文件。请先确认文件不含密钥；任意命令参数的内容无法自动识别全部秘密。服务不会自动运行。"}else{"确认导出本地模板。不包含 args/env/headers/OAuth 等字段。命令路径或 URL 路径本身仍可能含敏感信息，请勿随意分享。"}))
                .child(row().child(action(cx,"mcp-transfer-cancel","取消",|s,_,_|{s.settings_panel.mcp_transfer=None;Ok(())}))
                    .child(action(cx,"mcp-transfer-confirm",if *import{"确认导入关闭状态"}else{"确认导出模板"},|s,_,cx|s.mcp_transfer_confirm(cx)))));
        }
        col().gap_4().child(servers).child(form).child(transfer)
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
    fn skills_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let mut list=card().child(section_title("已安装 Skills","仅扫描原生全局/项目技能文件夹，不启动 OMP 或插件发现；其他来源请通过明确打开的 OMP 官方界面管理。目录开启不代表当前会话一定加载。"))
            .child(self.setting_scope(cx))
            .child(row().child(self.input("skill_search")).child(btn(cx,"刷新列表",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())})))
            .child(row().child(btn(cx,"插件列表",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP 插件",&["plugin","list"],w,cx)))
                .child(btn(cx,"插件诊断",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP 诊断",&["plugin","doctor"],w,cx)))
                .child(btn(cx,"OMP 官方技能发现",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP Skills",&["skill","list"],w,cx))));
        if let Some(inv) = state.inventory.as_ref() {
            let q = self.val("skill_search", cx).to_lowercase();
            let rows = inv.skills.iter().filter(|r| {
                r.native.is_none_or(|s| s == state.scope)
                    && format!("{} {}", r.name, r.description)
                        .to_lowercase()
                        .contains(&q)
            });
            for (i, r) in rows.enumerate().take(150) {
                let preview = r.clone();
                let update = r.clone();
                let restore = r.clone();
                let toggle = r.clone();
                let remove = r.clone();
                let confirmed = state.confirm_skill.as_ref() == Some(&r.file);
                list = list.child(
                    row()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(text(&r.name).truncate())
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
                            move |s, _, _| s.open_skill_preview(preview.clone()),
                        ))
                        .when(r.native.is_some(), |d| {
                            d.child(action(
                                cx,
                                format!("skill-toggle-{i}"),
                                if r.enabled {
                                    "关闭"
                                } else {
                                    "审核后启用"
                                },
                                move |s, _, _| {
                                    let row = toggle.clone();
                                    s.settings_work(
                                        "技能目录状态已切换；新会话重新发现",
                                        move |a, p| native::toggle_skill(a, p, &row),
                                    )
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
            }
        }
        let install = card()
            .child(section_title(
                "安装 Skills",
                "安装前检查 SKILL.md 和附带脚本。只复制文件，不执行任何脚本，默认安装到关闭目录。",
            ))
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
        let mut result = col().gap_4().child(list).child(install);
        if let Some(pending) = &state.skill_update_pending {
            if let Some(receipt) = &pending.provenance {
                result=result.child(card().child(title(format!("检查 {} 更新",pending.name)))
                    .child(hint(format!("来源：{} · 当前提交：{}",receipt.source,receipt.commit)))
                    .child(hint(format!("原目录：{}",pending.file.parent().unwrap_or(&pending.file).display())))
                    .child(hint("已记录来源，下载前还会核对当前目录的文件与权限指纹；有本地修改、无法证明提交继承关系或内容不安全则拒绝。只下载和检查，不运行脚本。"))
                    .child(row().child(action(cx,"skill-update-cancel","取消",|s,_,_|{s.settings_panel.skill_update_pending=None;Ok(())}))
                        .child(action(cx,"skill-update-download","确认下载暂存版本",|s,_,_|s.prepare_selected_skill_update(false)))));
            }
        }
        if let Some(pending) = &state.skill_restore_pending {
            if let Some(receipt) = &pending.provenance {
                result=result.child(card().child(title(format!("恢复 {} 的上个备份",pending.name)))
                    .child(hint(format!("当前提交：{}",receipt.commit)))
                    .child(hint(format!("待检查备份：{}",receipt.backup.as_deref().unwrap_or_default())))
                    .child(hint("仅在本机检查 Studio 原生备份目录与来源记录，核对备份和当前版本指纹。不联网、不执行脚本。当前版本如果存在本地修改将不自动替换。"))
                    .child(row().child(action(cx,"skill-restore-cancel","取消",|s,_,_|{s.settings_panel.skill_restore_pending=None;Ok(())}))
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
                row()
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
        if let Some(preview) = &state.preview {
            let original = preview.original.clone();
            let skill = preview.row.clone();
            let mut detail = card()
                .child(title(format!("{} / SKILL.md", skill.name)))
                .child(hint(skill.file.display().to_string()))
                .child(
                    row()
                        .child(btn(cx, "关闭预览", I::Close, |s, _, _| {
                            s.settings_panel.preview = None;
                            s.settings_panel.skill_editing = false;
                            Ok(())
                        }))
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
    pub(crate) fn settings_view(&self, cx: &C) -> Stateful<Div> {
        let state = &self.settings_panel;
        let sections = [
            (Section::General, "常规 / AI 行为"),
            (Section::Models, "模型与服务商"),
            (Section::Mcp, "MCP 服务"),
            (Section::Skills, "Skills / 插件"),
            (Section::Runtime, "Runtime / 账号"),
            (Section::About, "关于与更新"),
        ];
        let mut menu = col()
            .w(px(148.))
            .flex_shrink_0()
            .gap_2()
            .child(hint("设置分类"));
        for (section, label) in sections {
            menu = menu.child(choice(
                cx,
                format!("settings-section-{label}"),
                label,
                state.section == section,
                move |s, _, _| {
                    s.settings_panel.section = section;
                    if !s.settings_panel.project_matches(&s.project) && !s.settings_panel.busy {
                        s.refresh_settings();
                    }
                    Ok(())
                },
            ));
        }
        let main = match state.section {
            Section::General => self.general_settings(cx),
            Section::Models => self.models_settings(cx),
            Section::Mcp => self.mcp_settings(cx),
            Section::Skills => self.skills_settings(cx),
            Section::Runtime => self.runtime_settings(cx),
            Section::About => self.studio_update_view(cx),
        };
        let mut content = col().flex_1().min_w_0().gap_3();
        if state.busy {
            content = content.child(pill("正在后台读取 / 保存…"));
        }
        if let Some(inv) = state.inventory.as_ref() {
            if !inv.project.eq(&self.project) || inv.runtime != self.store.runtime {
                content = content.child(text("配置范围已变化，请先刷新").text_color(rgb(RED)));
            }
            for warning in &inv.warnings {
                content = content.child(hint(warning));
            }
        }
        content = content.child(main);
        scroll_list("settings").child(
            div()
                .flex()
                .items_start()
                .gap_4()
                .child(menu)
                .child(content),
        )
    }
}
