//! GPUI management for native OMP configuration. Runtime commands remain authoritative
//! for sign-in / OAuth / MCP diagnostics; the GUI does not invent desktop RPC extensions.
#[path = "settings_native.rs"]
mod native;
use super::*;
use native::{
    Auth, Inventory, McpEdit, McpRow, ProviderEdit, ProviderRow, Scope, SkillPreview, SkillRow,
    Transport,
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
    section: Section,
    scope: Scope,
    inventory: Option<Inventory>,
    busy: bool,
    attempted: bool,
    loaded_project: PathBuf,
    model_page: usize,
    favorites_only: bool,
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
    preview: Option<SkillPreview>,
    skill_editing: bool,
    confirm_skill: Option<PathBuf>,
}
impl Panel {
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
        self.settings_panel.busy = true;
        self.settings_panel.attempted = true;
        self.settings_panel.loaded_project = self.project.clone();
        let project = self.project.clone();
        let runtime = self.store.runtime.clone();
        let p = project.clone();
        let r = runtime.clone();
        self.job(
            move || Ok(native::inventory(runtime, project, online)),
            move |s, result| {
                s.settings_panel.busy = false;
                if s.project != p || s.store.runtime != r {
                    s.settings_panel.attempted = false;
                    return;
                }
                match result {
                    Ok(inv) => {
                        s.settings_panel.inventory = Some(inv);
                        s.info("已读取 OMP 配置与能力目录");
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
        ensure!(!self.settings_panel.busy, "请等待当前配置操作完成");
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
    fn runtime_settings(&self, cx: &C) -> Div {
        col().gap_4().child(card()
            .child(row().child(badge(I::Bot)).child(title("oh-my-pi Runtime")).child(spacer()).child(pill(&self.version)))
            .child(field(self,"runtime","运行时完整路径（留空自动查找）"))
            .child(hint(format!("当前检测路径：{}",self.runtime_path)))
            .when(!self.runtime_error.is_empty(),|d|d.child(text(&self.runtime_error).text_color(rgb(RED))))
            .child(row().child(primary_btn(cx,"保存并检查",I::Redo2,|s,_,cx|{
                s.store.runtime=s.val("runtime",cx).trim().into();s.save();s.detect();
                s.settings_panel.attempted=false;s.settings_panel.inventory=None;Ok(())
            })).child(btn(cx,"安装说明",I::ExternalLink,|_,_,cx|{
                cx.open_url("https://github.com/can1357/oh-my-pi#install");Ok(())
            })))
            .child(hint("Runtime 的安装与更新由官方安装器/更新命令负责。便携版请保留同目录的 omp.exe。")))
            .child(card().child(section_title("账号与运行时诊断","使用 OMP 自身登录、凭据库及交互提示，Studio 不读取令牌、密钥或认证导出。"))
                .child(row()
                    .child(primary_btn(cx,"登录账号 / OAuth",I::Globe,|s,w,cx|s.settings_terminal("OMP 登录",&["login"],w,cx)))
                    .child(btn(cx,"模型诊断",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP 模型",&["models"],w,cx))))
                .child(row()
                    .child(btn(cx,"检查更新",I::Redo2,|s,w,cx|s.settings_terminal("OMP 更新",&["update"],w,cx)))
                    .child(btn(cx,"打开 OMP 终端",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP",&[],w,cx))))
                .child(hint("账号切换与退出使用 OMP 的登录界面或 /logout，模型与服务商的可用状态由运行时决定。")))
    }
    fn models_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let inv = state.inventory.as_ref();
        let mut catalog = card()
            .child(section_title(
                "可用模型",
                "来源为 OMP 模型目录。目录可用不代表服务端调用已成功。",
            ))
            .child(row().child(self.input("model_search")).child(btn(
                cx,
                "刷新列表",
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
                    .child(btn(cx, "在线发现", I::Globe, |s, _, _| {
                        s.reload_settings(true);
                        Ok(())
                    })),
            )
            .child(hint(
                "在线发现会联系已配置的提供商，并由 OMP 解析其凭据。请仅在信任的配置中使用。",
            ));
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
                catalog = catalog.child(hint("当前目录没有匹配的可用模型，请登录账号或刷新。"));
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
            catalog = catalog.child(hint("请读取 Runtime 目录后查看模型。"));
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
            .child(hint("内置服务商账户请在 Runtime 页面登录；自定义密钥由系统环境或 OMP 自身凭据管理，Studio 不储存明文。"))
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
    fn mcp_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let mut servers=card().child(section_title("MCP 服务","显示原生配置开关，不等同于实时连接状态。其他工具或插件的 MCP 由 OMP 列表管理。"))
            .child(self.setting_scope(cx))
            .child(row().child(btn(cx,"实时列表 / 测试",I::SquareTerminal,|s,w,cx|{
                s.settings_terminal("OMP MCP",&[],w,cx)?;
                s.info("在 OMP 终端输入 /mcp list、/mcp test 服务名、/mcp reconnect 服务名 或 /mcp reauth 服务名");
                Ok(())
            })).child(btn(cx,"刷新配置",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())})))
            .child(hint("服务的启动、连接重试、工具列表、OAuth、日志由运行中的 OMP 管理。修改后新建会话或在 OMP 终端运行 /mcp reload。"));
        if let Some(inv) = state.inventory.as_ref() {
            let mut count = 0;
            for m in inv.mcps.iter().filter(|m| m.scope == state.scope) {
                count += 1;
                let edit = m.clone();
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
                                    "{} · {} · {}",
                                    m.transport.value(),
                                    scope.label(),
                                    if enabled {
                                        "配置开启"
                                    } else {
                                        "配置关闭"
                                    }
                                ))
                                .truncate(),
                            ),
                        )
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
        col().gap_4().child(servers).child(form)
    }
    fn skills_settings(&self, cx: &C) -> Div {
        let state = &self.settings_panel;
        let mut list=card().child(section_title("已安装 Skills","原生全局/项目技能可管理；插件和其他来源通过 OMP 管理。目录开启不代表当前会话一定加载。"))
            .child(self.setting_scope(cx))
            .child(row().child(self.input("skill_search")).child(btn(cx,"刷新列表",I::Redo2,|s,_,_|{s.refresh_settings();Ok(())})))
            .child(row().child(btn(cx,"插件列表",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP 插件",&["plugin","list"],w,cx)))
                .child(btn(cx,"插件诊断",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP 诊断",&["plugin","doctor"],w,cx)))
                .child(btn(cx,"OMP 管理",I::SquareTerminal,|s,w,cx|s.settings_terminal("OMP Skills",&[],w,cx))));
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
                                ),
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
                "同名不会覆盖。更新前先卸载旧版本至恢复目录，再安装新版本并审核启用。",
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
            Section::About => col().child(
                card()
                    .child(title(format!("OMP Studio · {}", env!("CARGO_PKG_VERSION"))))
                    .child(hint(format!(
                        "Studio 会话和编辑备份存储于 {}；账号凭据由 OMP 管理。",
                        home().display()
                    )))
                    .child(
                        row()
                            .child(btn(cx, "项目主页", I::GitHub, |_, _, cx| {
                                cx.open_url("https://github.com/linzhelan/omp-studio-rust");
                                Ok(())
                            }))
                            .child(btn(
                                cx,
                                "查看更新 / 下载",
                                I::ExternalLink,
                                |_, _, cx| {
                                    cx.open_url(
                                        "https://github.com/linzhelan/omp-studio-rust/releases",
                                    );
                                    Ok(())
                                },
                            )),
                    ),
            ),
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
