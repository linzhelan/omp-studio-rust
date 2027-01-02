#![recursion_limit = "256"]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod background_notices;
mod chat;
mod composer_chrome;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod composer_design_native_tests;
mod composer_keys;
#[cfg(test)]
mod composer_native_tests;
mod data;
mod editor_find;
mod editor_quote;
mod entry_fork;
mod file_actions;
mod file_tree;
mod git_ai;
mod media;
mod native_fork;
mod onboarding;
mod popout;
mod quote_literal;
mod rpc;
mod session_export;
mod settings;
mod strict_download;
mod strict_route_presets;
mod strict_session_ui;
mod system_notices;
mod terminal_quote;
mod timeline;
mod tools;
mod ui;
mod update_watch;
mod workspace;

use anyhow::{Context as _, Result, ensure};
use composer_keys::{
    CompleteComposer, ComposerNewline, SendPrompt, is_composing as composer_is_composing,
};
use data::{Document, FileWatch, Store, home, name};
use gpui::{prelude::*, *};
use gpui_component::{
    Icon, IconName as I, Root, Theme, ThemeMode,
    input::{Input, InputEvent, InputState},
};
use gpui_component_assets::Assets;
use rpc::{Agent, string};
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use ui::*;
use workspace::{Repo, Terminal};

gpui::actions!(studio, [FindEditor, FindNext, FindPrevious, CloseFind]);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Chat,
    History,
    Agents,
    Files,
    Git,
    Shell,
    Connect,
    Settings,
    Usage,
    Timeline,
    NativeEntries,
}
use Page::*;
type C<'a> = Context<'a, Studio>;
type Field = Entity<InputState>;
type Update = Box<dyn FnOnce(&mut Studio) -> bool + Send>;
#[derive(Clone, Debug)]
enum EditorView {
    Edit,
    Preview,
    Comparison {
        request: uuid::Uuid,
        title: String,
        text: String,
    },
}
struct EditorTab {
    doc: Document,
    field: Field,
    watch: FileWatch,
    view: EditorView,
}

struct Studio {
    store: Store,
    save_enabled: bool,
    _store_lock: Option<std::fs::File>,
    save_thread: Option<thread::JoinHandle<Result<()>>>,
    save_retry_after: Option<Instant>,
    next_maintenance: Instant,
    media_revision: u64,
    media_budget: media::Budget,
    next_workspace_poll: Instant,
    next_workspace_deep: Instant,
    dirty: bool,
    page: Page,
    project: PathBuf,
    session: Option<usize>,
    agents: HashMap<usize, Agent>,
    agent_hub_view: chat::HubView,
    popout_windows: HashMap<String, AnyWindowHandle>,
    export_windows: HashMap<String, AnyWindowHandle>,
    background_notices: background_notices::Notices,
    system_notices: system_notices::SystemNotices,
    fields: HashMap<String, Field>,
    status: String,
    error: bool,
    collapsed: bool,
    tx: Sender<Update>,
    rx: Receiver<Update>,
    pending: usize,
    quiet_pending: usize,
    scroll: ScrollHandle,
    chat_scrolls: HashMap<usize, ScrollHandle>,
    transcripts: HashMap<usize, chat::TranscriptView>,
    long_messages: HashSet<(usize, usize)>,
    project_menu: Option<PathBuf>,
    session_menu: Option<usize>,
    confirm_delete: Option<usize>,
    expanded: HashSet<(usize, usize)>,
    archive: bool,
    period: usize,
    usage_cache: Option<(Instant, data::UsageSummary)>,
    usage_stale: bool,
    snapshot: Option<timeline::Review>,
    snapshot_history: Option<timeline::HistoryView>,
    pending_snapshots: HashMap<usize, (String, u64)>,
    finishing_snapshots: HashMap<usize, (String, u64)>,
    forking_sessions: HashSet<usize>,
    entry_picker: Option<entry_fork::Picker>,
    project_io: HashMap<PathBuf, (u64, &'static str)>,
    project_io_ticket: u64,
    files: Vec<PathBuf>,
    file_dir: PathBuf,
    file_tree: file_tree::FileTree,
    file_reveal: Option<PathBuf>,
    file_search_query: String,
    file_search_content: bool,
    file_generation: u64,
    file_loading: bool,
    file_truncated: bool,
    right_preview: Option<(PathBuf, String)>,
    preview_generation: u64,
    hits: Vec<(PathBuf, usize, String)>,
    content_search: bool,
    doc: Option<Document>,
    doc_watch: Option<FileWatch>,
    doc_view: EditorView,
    editor_tabs: HashMap<PathBuf, EditorTab>,
    editor_order: Vec<PathBuf>,
    editor_close_pending: Option<PathBuf>,
    editor_find: editor_find::FindState,
    editor_quote: Option<editor_quote::Offer>,
    workspace_watch_generation: u64,
    workspace_watch_busy: bool,
    repo: Repo,
    patch: String,
    git_tab: usize,
    git_generation: u64,
    git_busy: bool,
    git_selection: String,
    git_detail: String,
    git_ai: git_ai::Panel,
    terminals: Vec<Terminal>,
    term: usize,
    terminal_quote: Option<terminal_quote::Offer>,
    focus: FocusHandle,
    workbench_focus: FocusHandle,
    attachments: HashMap<usize, Vec<chat::Attachment>>,
    attachment_import: Option<usize>,
    attachment_compression: HashMap<usize, Vec<chat::Attachment>>,
    attachment_references: HashMap<usize, Vec<chat::ReferenceOffer>>,
    chat_approvals: HashMap<(usize, String), chat::ApprovalDraft>,
    chat_mode: HashMap<usize, bool>,
    chat_panel: Option<chat::ChatPanel>,
    reference_search: chat::ReferenceSearch,
    split: bool,
    show_options: bool,
    show_picker: bool,
    composer_menu: Option<composer_chrome::Menu>,
    main_window: AnyWindowHandle,
    version: String,
    runtime_path: String,
    runtime_error: String,
    settings_panel: settings::Panel,
}
impl Studio {
    fn new(w: &mut Window, cx: &mut C) -> Self {
        let lock = data::acquire_store_lock(&home());
        let load = Store::load(&home());
        let save_enabled = load.is_ok() && lock.is_ok();
        let status = if let Err(e) = &lock {
            format!("无法获取数据写入权限，已暂停保存以保护历史记录。{e:#}")
        } else {
            load.as_ref()
                .err()
                .map(|e| format!("历史记录读取失败，已暂停保存以保护原文件。{e:#}"))
                .unwrap_or_default()
        };
        let mut store = load.unwrap_or_default();
        for session in &mut store.sessions {
            for message in &mut session.messages {
                if message.role == "准备发送" {
                    message.role = "发送失败".into();
                    message
                        .text
                        .push_str("\n应用退出时尚未确认发送，请检查后手动重试。");
                }
            }
            if let Some((_, message)) = session.scheduled.take() {
                session.add("应用已退出，定时发送已取消", message);
            }
        }
        if let Some(p) = std::env::args_os()
            .nth(1)
            .and_then(|p| std::fs::canonicalize(p).ok())
            .filter(|p| p.is_dir())
        {
            if store.last_project.as_ref() != Some(&p) {
                store.last_session = None;
            }
            store.visit(p);
        }
        let project = store
            .last_project
            .clone()
            .filter(|p| p.is_dir())
            .or_else(|| store.projects.iter().find(|p| p.is_dir()).cloned())
            .unwrap_or_default();
        let session = store.startup_session(&project);
        let collapsed = store.layout.left_collapsed;
        let split = store.layout.terminal_visible;
        let period = store.usage_days;
        let (tx, rx) = mpsc::channel();
        let media_budget = store.image_budget();
        let system_notices = system_notices::SystemNotices::new(
            w,
            save_enabled && store.background_system_notifications,
        );
        let mut app = Self {
            store,
            project,
            page: if session.is_some() { Chat } else { Home },
            save_enabled,
            _store_lock: lock.ok(),
            save_thread: None,
            save_retry_after: None,
            next_maintenance: Instant::now(),
            media_revision: 0,
            media_budget,
            next_workspace_poll: Instant::now() + Duration::from_secs(2),
            next_workspace_deep: Instant::now() + Duration::from_secs(30),
            dirty: true,
            status,
            error: !save_enabled,
            session,
            agents: HashMap::new(),
            agent_hub_view: chat::HubView::default(),
            popout_windows: HashMap::new(),
            export_windows: HashMap::new(),
            background_notices: background_notices::Notices::default(),
            system_notices,
            fields: HashMap::new(),
            collapsed,
            tx,
            rx,
            pending: 0,
            quiet_pending: 0,
            scroll: ScrollHandle::new(),
            chat_scrolls: HashMap::new(),
            transcripts: HashMap::new(),
            long_messages: HashSet::new(),
            project_menu: None,
            session_menu: None,
            confirm_delete: None,
            expanded: HashSet::new(),
            archive: false,
            period,
            usage_cache: None,
            usage_stale: true,
            snapshot: None,
            snapshot_history: None,
            pending_snapshots: HashMap::new(),
            finishing_snapshots: HashMap::new(),
            forking_sessions: HashSet::new(),
            entry_picker: None,
            project_io: HashMap::new(),
            project_io_ticket: 0,
            files: vec![],
            file_dir: PathBuf::new(),
            file_tree: file_tree::FileTree::default(),
            file_reveal: None,
            file_search_query: String::new(),
            file_search_content: false,
            file_generation: 0,
            file_loading: false,
            file_truncated: false,
            right_preview: None,
            preview_generation: 0,
            hits: vec![],
            content_search: false,
            doc: None,
            doc_watch: None,
            doc_view: EditorView::Edit,
            editor_tabs: HashMap::new(),
            editor_order: Vec::new(),
            editor_close_pending: None,
            editor_find: editor_find::FindState::default(),
            editor_quote: None,
            workspace_watch_generation: 0,
            workspace_watch_busy: false,
            repo: Repo::default(),
            patch: String::new(),
            git_tab: 0,
            git_generation: 0,
            git_busy: false,
            git_selection: String::new(),
            git_detail: String::new(),
            git_ai: git_ai::Panel::default(),
            attachments: HashMap::new(),
            attachment_import: None,
            attachment_compression: HashMap::new(),
            attachment_references: HashMap::new(),
            chat_approvals: HashMap::new(),
            chat_mode: HashMap::new(),
            chat_panel: None,
            reference_search: chat::ReferenceSearch::default(),
            terminals: vec![],
            term: 0,
            terminal_quote: None,
            focus: cx.focus_handle(),
            workbench_focus: cx.focus_handle(),
            split,
            show_options: false,
            show_picker: false,
            composer_menu: None,
            main_window: w.window_handle(),
            version: "检测中".into(),
            runtime_path: String::new(),
            runtime_error: String::new(),
            settings_panel: settings::Panel::default(),
        };
        for (id, placeholder) in [
            ("prompt", "描述你想完成的任务…"),
            ("search", "搜索对话标题和内容"),
            ("filter", "输入文件名或内容"),
            ("editor_query", "查找当前草稿"),
            ("editor_replace", "替换为（留空表示删除）"),
            ("commit", "简要说明本次改动"),
            ("host", "用户名@主机 或 SSH 别名"),
            ("url", "https:// 或 http://localhost:3000"),
            ("model", "留空跟随 OMP，或输入 provider/model"),
            ("runtime", "自动查找 omp，或填入完整路径"),
            ("folder", "输入项目文件夹路径"),
            ("reply", "输入回答"),
            ("minutes", "分钟"),
            ("title", "对话名称"),
            ("model_search", "搜索已连接的模型"),
            ("attached", "搜索项目文件或文件夹，或输入完整路径"),
            ("prompt_history_search", "搜索发送过的输入"),
            ("conversation_search", "搜索当前对话"),
            ("compact_notes", "可选的压缩重点"),
            ("branch", "新分支名称"),
            ("compare_base", "比较基准，例如 HEAD 或 main"),
            ("compare_target", "目标分支 / 提交（留空比较工作区）"),
            ("tree", "新工作树的目录路径"),
            ("worker_prompt", "给子 Agent 的补充要求"),
            ("worker_search", "搜索 Agent"),
            ("terminal_input", "输入法 / 多字节命令…"),
            ("new_path", "新文件 / 文件夹名称"),
            ("provider_id", "自定义服务商 ID"),
            ("provider_url", "https://…/v1"),
            ("provider_model", "模型 ID"),
            ("provider_label", "模型显示名"),
            ("provider_context", "上下文长度，例如 128000"),
            ("provider_output", "输出 Token，例如 8192"),
            ("provider_env", "API Key 环境变量名"),
            ("mcp_name", "服务名"),
            ("mcp_target", "命令路径或 HTTPS URL"),
            ("mcp_args", "JSON 字符串数组"),
            ("mcp_env", "JSON 环境变量引用映射"),
            ("mcp_json_path", "本地 JSON 绝对路径"),
            ("skill_path", "本地目录或 HTTPS GitHub 地址"),
            ("skill_name", "技能安装目录名"),
            ("skill_search", "搜索技能"),
            ("skill_body", "编辑 SKILL.md"),
        ] {
            let initial = match id {
                "runtime" => app.store.runtime.clone(),
                "compare_base" => "HEAD".into(),
                "model" => app.store.model.clone(),
                "prompt" => app
                    .session
                    .map(|i| app.store.sessions[i].draft.clone())
                    .unwrap_or_default(),
                "title" => app
                    .session
                    .map(|i| app.store.sessions[i].title.clone())
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let field = cx.new(|cx| {
                let f = InputState::new(w, cx)
                    .placeholder(placeholder)
                    .default_value(initial);
                if id == "prompt" {
                    f.auto_grow(2, 8)
                } else if id == "skill_body" {
                    f.auto_grow(5, 16)
                } else {
                    f
                }
            });
            cx.subscribe_in(&field, w, move |this, _, ev: &InputEvent, w, cx| {
                if matches!(ev, InputEvent::Change) {
                    if id == "prompt" {
                        this.keep_draft(cx);
                    } else if id == "attached" {
                        this.schedule_reference_search(cx);
                    } else if id == "model_search" {
                        this.settings_panel.reset_model_page();
                    }
                    cx.notify();
                }
                if matches!(ev, InputEvent::PressEnter { secondary: false }) {
                    let r = match id {
                        "filter" => {
                            this.index(cx);
                            Ok(())
                        }
                        "folder" => this.visit(PathBuf::from(this.val("folder", cx)), w, cx),
                        "url" => this.open_url(cx),
                        "terminal_input" => this.send_terminal_line(w, cx),
                        "compare_base" | "compare_target" => this.request_git_compare(cx),
                        _ => Ok(()),
                    };
                    this.report(r);
                    cx.notify();
                }
            })
            .detach();
            app.fields.insert(id.into(), field);
        }
        cx.spawn(async move |this, cx| {
            let mut interval = Duration::from_millis(75);
            loop {
                Timer::after(interval).await;
                match this.update(cx, |s, cx| {
                    s.poll(cx);
                    s.poll_interval()
                }) {
                    Ok(next) => interval = next,
                    Err(_) => break,
                }
            }
        })
        .detach();
        let handle = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            handle
                .update(cx, |studio, cx| {
                    if studio.handoff_save_in_progress() {
                        studio.info("正在核验安装文件和保存工作台，请等待验证完成或失败后再退出。");
                        cx.notify();
                        return false;
                    }
                    // A fork temporarily owns the native Agent on a worker
                    // thread; do not exit before it is reaped and its new
                    // journal identity is either registered or rejected.
                    if !studio.forking_sessions.is_empty() {
                        studio.info("正在核验原生会话分支；请等待结束后再关闭工作台。");
                        cx.notify();
                        return false;
                    }
                    if let Err(error) = studio.check_doc(cx) {
                        studio.page = Files;
                        studio.report(Err(error));
                        cx.notify();
                        return false;
                    }
                    studio.keep_draft(cx);
                    studio.stop_update_watch_on_close();
                    studio.system_notices.shutdown();
                    studio.cancel_runtime_operation_on_close();
                    studio.flush_save();
                    true
                })
                .unwrap_or(true)
        });
        w.focus(&app.workbench_focus);
        app.detect();
        if app.session.is_some() {
            app.focus_field("prompt", w, cx);
            app.scroll.scroll_to_bottom();
            if let Some(i) = app.session {
                app.chat_scrolls.insert(i, app.scroll.clone());
            }
            app.index(cx);
            if app.store.layout.right_changes {
                app.refresh_git();
            }
        }
        app
    }
    fn detect(&mut self) {
        let setting = self.store.runtime.clone();
        self.version = "检测中".into();
        self.runtime_error.clear();
        self.job(
            move || Ok((setting.clone(), rpc::detect(&setting))),
            |s, (setting, runtime)| {
                if s.store.runtime != setting {
                    return;
                }
                match runtime {
                    Ok(info) => {
                        s.version = info.version;
                        s.runtime_path = info.path.display().to_string();
                        s.runtime_error.clear();
                    }
                    Err(error) => {
                        s.version = "运行时未就绪".into();
                        s.runtime_path.clear();
                        s.runtime_error = format!("{error:#}");
                    }
                }
            },
        );
    }
    fn job<T: Send + 'static>(
        &mut self,
        run: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        self.enqueue_job(
            run,
            move |s, data| {
                done(s, data);
                true
            },
            false,
        );
    }
    /// Periodic background probes must complete accounting without forcing
    /// a UI redraw when their visible state did not change.
    fn job_if_changed<T: Send + 'static>(
        &mut self,
        run: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T) -> bool + Send + 'static,
    ) {
        self.enqueue_job(run, done, true);
    }
    fn enqueue_job<T: Send + 'static>(
        &mut self,
        run: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T) -> bool + Send + 'static,
        quiet: bool,
    ) {
        let tx = self.tx.clone();
        self.pending += 1;
        if quiet {
            self.quiet_pending += 1;
        }
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("后台任务异常终止")));
            let _ = tx.send(Box::new(move |s| {
                if quiet {
                    s.quiet_pending = s.quiet_pending.saturating_sub(1);
                }
                match result {
                    Ok(data) => done(s, data),
                    Err(e) => {
                        s.report(Err(e));
                        true
                    }
                }
            }));
        });
    }
    // The image budget is incrementally maintained. Scanning every historical
    // message each UI poll would defeat the bounded transcript renderer.
    fn rebuild_image_budget(&mut self) {
        let mut budget = self.store.image_budget();
        for (_, image) in self
            .agents
            .values()
            .flat_map(|agent| &agent.state.partial_images)
        {
            budget.account(image);
        }
        self.media_budget = budget;
    }
    fn drop_agent(&mut self, i: usize) {
        if let Some(agent) = self.agents.remove(&i) {
            for (_, image) in &agent.state.partial_images {
                self.media_budget.refund(image);
            }
        }
    }
    fn record_user_images(&mut self, i: usize, j: usize, blocks: &V) {
        if let Some(message) = self
            .store
            .sessions
            .get_mut(i)
            .and_then(|s| s.messages.get_mut(j))
        {
            for image in message.images.drain(..) {
                self.media_budget.refund(&image);
            }
            let (images, omitted) = media::collect(blocks, &mut self.media_budget);
            message.images = images;
            message.images_omitted = omitted;
        }
    }
    fn poll(&mut self, cx: &mut C) {
        let mut redraw = self.page == Settings && self.settings_panel.poll_update_progress();
        while let Ok(update) = self.rx.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            redraw |= update(self);
        }
        let media_revision = media::revision();
        if self.media_revision != media_revision {
            self.media_revision = media_revision;
            // The worker has no access to GUI or session state. Refresh panels
            // here and purge invalid inert persisted bytes on the owning thread.
            if self.store.prune_failed_media() {
                self.rebuild_image_budget();
                self.dirty = true;
            }
            redraw = true;
        }
        let system_enabled = self.system_notices.enabled();
        let system_active = if self.system_notices.application_foreground() {
            cx.active_window()
        } else {
            None
        };
        for i in self.agents.keys().copied().collect::<Vec<_>>() {
            if let Some(changed) = self.poll_mcp_restart(i) {
                redraw |= changed;
                continue;
            }
            let before = self.agents[&i].state.settled_count;
            let was_busy = self.agents[&i].state.busy;
            let was_failed = self.agents[&i].state.turn_failed;
            let had_input = !self.agents[&i].state.requests.is_empty();
            // In-app offscreen semantics stay the same when opt-in is off.
            // With opt-in on, a minimized/unfocused main window is also
            // background. An active independent window for this exact
            // session suppresses the complementary OS notification.
            let id = &self.store.sessions[i].id;
            let system_background = system_notices::is_background_view(
                system_active,
                self.main_window,
                self.page == Chat && self.session == Some(i),
                self.popout_windows.get(id).copied(),
            );
            let background = self.page != Chat
                || self.session != Some(i)
                || (system_enabled && system_background);
            // A request may already be waiting when the user navigates away.
            // Show it while offscreen, without repeatedly evicting notices if
            // the bounded list is completely full.
            if background && had_input && self.background_notices.rows().len() < 16 {
                let session = &self.store.sessions[i];
                if !session.deleted
                    && !session.archived
                    && !self.background_notices.rows().iter().any(|n| {
                        n.id == session.id && n.kind == background_notices::Kind::NeedsInput
                    })
                {
                    if self.background_notices.push(
                        i,
                        &session.id,
                        &session.title,
                        background_notices::Kind::NeedsInput,
                    ) {
                        self.system_notices.observe(
                            i,
                            &session.id,
                            background_notices::Kind::NeedsInput,
                            system_background,
                        );
                    }
                    redraw = true;
                }
            }
            let result = self
                .agents
                .get_mut(&i)
                .unwrap()
                .poll_with_budget(&mut self.store.sessions[i], &mut self.media_budget);
            match result {
                Ok(false) => continue,
                Ok(true) => {
                    let state = &self.agents[&i].state;
                    let settled = state.settled_count;
                    let failed = state.turn_failed;
                    let waiting = !state.requests.is_empty();
                    let unexpected_overlap =
                        state.busy && self.finishing_snapshots.contains_key(&i);
                    let session = &self.store.sessions[i];
                    use background_notices::Kind;
                    if had_input && !waiting {
                        self.background_notices.resolved_input(&session.id);
                        self.system_notices.resolved_input(i, &session.id);
                    }
                    if background && !session.deleted && !session.archived {
                        if !had_input && waiting {
                            if self.background_notices.push(
                                i,
                                &session.id,
                                &session.title,
                                Kind::NeedsInput,
                            ) {
                                self.system_notices.observe(
                                    i,
                                    &session.id,
                                    Kind::NeedsInput,
                                    system_background,
                                );
                            }
                        }
                        if settled > before {
                            if self.background_notices.push(
                                i,
                                &session.id,
                                &session.title,
                                Kind::Completed,
                            ) {
                                self.system_notices.observe(
                                    i,
                                    &session.id,
                                    Kind::Completed,
                                    system_background,
                                );
                            }
                        } else if failed && !was_failed {
                            if self.background_notices.push(
                                i,
                                &session.id,
                                &session.title,
                                Kind::Interrupted,
                            ) {
                                self.system_notices.observe(
                                    i,
                                    &session.id,
                                    Kind::Interrupted,
                                    system_background,
                                );
                            }
                        }
                    }
                    if self.follow_transcript(i) {
                        self.agents.get_mut(&i).unwrap().state.unread = false;
                        self.scroll.scroll_to_bottom();
                    }
                    if failed || unexpected_overlap {
                        self.invalidate_snapshot(i, "运行时报告失败或任务重叠，无法安全归因修改");
                    } else if let Some((_, generation)) = self.pending_snapshots.get(&i)
                        && settled > *generation
                    {
                        self.finish_snapshot(i);
                    }
                    if settled > before && self.project == self.store.sessions[i].project {
                        if self.page == Git
                            || (self.store.layout.right_visible && self.store.layout.right_changes)
                        {
                            self.refresh_git();
                        }
                        if self.page == Files
                            || (self.page == Chat
                                && self.store.layout.right_visible
                                && !self.store.layout.right_changes)
                        {
                            self.index(cx);
                        }
                    }
                }
                Err(e) => {
                    let session = &self.store.sessions[i];
                    self.background_notices.resolved_input(&session.id);
                    self.system_notices.resolved_input(i, &session.id);
                    if background && was_busy && !session.deleted && !session.archived {
                        if self.background_notices.push(
                            i,
                            &session.id,
                            &session.title,
                            background_notices::Kind::Interrupted,
                        ) {
                            self.system_notices.observe(
                                i,
                                &session.id,
                                background_notices::Kind::Interrupted,
                                system_background,
                            );
                        }
                    }
                    self.invalidate_snapshot(i, "运行时退出或连接中断，无法安全确认任务完成");
                    self.store.sessions[i].add("错误", format!("{e:#}"));
                    self.drop_agent(i);
                    self.chat_approvals.retain(|(session, _), _| *session != i);
                }
            }
            self.dirty = true;
            self.usage_stale = true;
            redraw = true;
        }
        let prev = self.background_notices.rows().len();
        self.background_notices.prune(|notice| {
            self.store
                .sessions
                .get(notice.index)
                .is_some_and(|session| {
                    !session.deleted
                        && !session.archived
                        && session.id == notice.id
                        && (notice.kind != background_notices::Kind::NeedsInput
                            || self
                                .agents
                                .get(&notice.index)
                                .is_some_and(|agent| !agent.state.requests.is_empty()))
                })
        });
        redraw |= self.background_notices.rows().len() != prev;
        // Forget resolved/deleted approval identities independently of the
        // bounded in-app rows, and dispatch at most one current, neutral
        // OS notice per interval. No old rows are replayed on enabling.
        let sessions = &self.store.sessions;
        let agents = &self.agents;
        self.system_notices.prune_waiting(|index, id| {
            sessions
                .get(index)
                .is_some_and(|s| s.id == id && !s.deleted && !s.archived)
                && agents
                    .get(&index)
                    .is_some_and(|a| !a.state.requests.is_empty())
        });
        let focus = if self.system_notices.application_foreground() {
            cx.active_window()
        } else {
            None
        };
        let main_window = self.main_window;
        let page = self.page;
        let selected = self.session;
        let popouts = &self.popout_windows;
        redraw |= self
            .system_notices
            .poll(self.background_notices.rows(), |index, id| {
                system_notices::is_background_view(
                    focus,
                    main_window,
                    page == Chat && selected == Some(index),
                    popouts.get(id).copied(),
                )
            });
        // Markdown parses asynchronously and can grow the mounted tail even after
        // the last RPC event. Correct the viewport only if the reader was following.
        redraw |= self.correct_transcript_scroll(cx);
        for t in &mut self.terminals {
            redraw |= t.poll();
        }
        // Keep workspace polling low-frequency even with adaptive UI wakeups.
        if Instant::now() >= self.next_workspace_poll {
            self.next_workspace_poll = Instant::now() + Duration::from_secs(2);
            let deep = Instant::now() >= self.next_workspace_deep;
            if deep {
                self.next_workspace_deep = Instant::now() + Duration::from_secs(30);
            }
            self.poll_workspace(cx, deep);
        }
        if Instant::now() >= self.next_maintenance {
            self.next_maintenance = Instant::now() + Duration::from_secs(1);
            let now = chrono::Local::now().timestamp();
            redraw |= self.poll_update_watch(now);
            for i in 0..self.store.sessions.len() {
                if !self.store.sessions[i].deleted
                    && !self.store.sessions[i].archived
                    && self.store.sessions[i]
                        .scheduled
                        .as_ref()
                        .is_some_and(|(t, _)| *t <= now)
                    && !self.agents.get(&i).is_some_and(|a| a.state.busy)
                    && !self.project_io_busy(&self.store.sessions[i].project)
                {
                    let (_, text) = self.store.sessions[i].scheduled.take().unwrap();
                    if let Err(e) = self.dispatch(i, text.clone(), false) {
                        self.store.sessions[i].add("发送失败", format!("{e:#}\n{text}"));
                    }
                    self.dirty = true;
                    redraw = true;
                }
            }
            if self.dirty || self.save_thread.as_ref().is_some_and(|t| t.is_finished()) {
                let handoff_finished = self.handoff_save_in_progress()
                    && self.save_thread.as_ref().is_some_and(|t| t.is_finished());
                self.usage_stale |= self.dirty;
                redraw |= self.save() || handoff_finished;
            }
        }
        if matches!(self.page, Home | Usage)
            && self.usage_stale
            && self
                .usage_cache
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() >= Duration::from_millis(750))
        {
            redraw = true;
        }
        if redraw {
            cx.notify();
        }
    }
    fn poll_interval(&self) -> Duration {
        let active = self.pending > 0
            || self.agents.values().any(|a| a.state.busy)
            || ((self.page == Shell || (self.page == Chat && self.split))
                && self.terminals.iter().any(|t| !t.closed));
        Duration::from_millis(if active { 75 } else { 250 })
    }
    fn set_usage_period(&mut self, period: usize) {
        self.period = if period == 30 { 30 } else { 7 };
        self.store.usage_days = self.period;
        self.usage_cache = None;
        self.usage_stale = true;
        self.dirty = true;
    }
    fn usage_summary(&mut self) -> data::UsageSummary {
        let today = chrono::Local::now().date_naive();
        let refresh = self.usage_cache.as_ref().is_none_or(|(at, summary)| {
            summary.today != today
                || summary.days.len() != self.period
                || (self.usage_stale && at.elapsed() >= Duration::from_millis(750))
        });
        if refresh {
            let summary = data::UsageSummary::collect(&self.store.sessions, today, self.period);
            self.usage_cache = Some((Instant::now(), summary));
            self.usage_stale = false;
        }
        self.usage_cache.as_ref().unwrap().1.clone()
    }
    fn sync_layout(&mut self) {
        self.store.layout.left_collapsed = self.collapsed;
        self.store.layout.terminal_visible = self.split;
        self.store.layout.normalize();
    }
    fn collect_save(&mut self) -> bool {
        if let Some(worker) = self.save_thread.take() {
            let result = worker
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("保存任务异常终止")));
            let failed = result.is_err();
            if failed {
                self.dirty = true;
                self.save_retry_after = Some(Instant::now() + Duration::from_secs(5));
            } else {
                self.save_retry_after = None;
            }
            self.handoff_save_completed(failed);
            self.report(result);
            return failed;
        }
        false
    }
    /// One coalesced writer per process; serialization and storage happen off the UI thread.
    /// Only a failed write requires another UI frame. Back off disk errors rather
    /// than repeatedly cloning and retrying a large history at the poll frequency.
    fn save(&mut self) -> bool {
        if self.save_thread.as_ref().is_some_and(|t| !t.is_finished()) {
            return false;
        }
        let failed = self.collect_save();
        if !self.dirty || !self.save_enabled {
            self.dirty = false;
            return failed;
        }
        if self
            .save_retry_after
            .is_some_and(|deadline| Instant::now() < deadline)
        {
            return failed;
        }
        self.invalidate_handoff_save_proof();
        self.sync_layout();
        let store = self.store.clone();
        self.dirty = false;
        self.save_thread = Some(thread::spawn(move || store.save(&home())));
        failed
    }
    fn flush_save(&mut self) {
        let _ = self.collect_save();
        if self.save_enabled && self.dirty {
            self.sync_layout();
            let result = self.store.save(&home());
            if result.is_ok() {
                self.dirty = false;
            }
            self.report(result);
        }
    }
    fn report(&mut self, result: Result<()>) {
        if let Err(e) = result {
            self.status = format!("{e:#}");
            self.error = true;
        }
    }
    fn info(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.error = false;
    }
    fn val(&self, key: &str, cx: &App) -> String {
        self.fields[key].read(cx).value().to_string()
    }
    fn set(&self, key: &str, value: impl Into<String>, w: &mut Window, cx: &mut C) {
        let text = value.into();
        self.fields[key].update(cx, |f, cx| f.set_value(text, w, cx));
    }
    fn input(&self, key: &str) -> Input {
        Input::new(&self.fields[key])
    }
    fn keep_draft(&mut self, cx: &App) {
        if let Some(i) = self.session
            && self.store.sessions.get(i).is_some_and(|s| !s.deleted)
        {
            let draft = self.val("prompt", cx);
            if self.store.sessions[i].draft != draft {
                self.store.sessions[i].draft = draft;
                self.dirty = true;
            }
        }
    }
    fn check_doc(&self, cx: &App) -> Result<()> {
        let dirty = self.dirty_documents(cx);
        ensure!(
            dirty.is_empty(),
            "{} 个文件有未保存的修改（{}）。请在文件页保存或关闭草稿后再继续",
            dirty.len(),
            dirty
                .iter()
                .take(3)
                .map(|p| name(p))
                .collect::<Vec<_>>()
                .join("、")
        );
        Ok(())
    }
    fn visit(&mut self, p: PathBuf, w: &mut Window, cx: &mut C) -> Result<()> {
        self.terminal_quote = None;
        self.editor_quote = None;
        self.check_doc(cx)?;
        ensure!(p.is_dir(), "找不到项目文件夹");
        let p = p.canonicalize()?;
        ensure!(
            !self.project_io_busy(&p),
            "项目正在执行后台操作；请等待完成后打开"
        );
        self.keep_draft(cx);
        self.project = p;
        self.entry_picker = None;
        self.git_ai.reset();
        self.store.visit(self.project.clone());
        self.store.last_session = None;
        self.session = None;
        self.session_menu = None;
        self.project_menu = None;
        self.confirm_delete = None;
        self.clear_editor_tabs();
        self.snapshot = None;
        self.snapshot_history = None;
        self.files.clear();
        self.file_tree.reset();
        self.file_reveal = None;
        self.file_search_query.clear();
        self.file_search_content = false;
        self.file_dir.clear();
        self.file_generation = self.file_generation.wrapping_add(1);
        self.file_loading = false;
        self.file_truncated = false;
        self.hits.clear();
        self.content_search = false;
        self.right_preview = None;
        self.preview_generation = self.preview_generation.wrapping_add(1);
        self.repo = Repo::default();
        self.patch.clear();
        self.git_generation = self.git_generation.wrapping_add(1);
        self.git_busy = false;
        self.git_detail.clear();
        self.git_selection.clear();
        if let Some(i) = self
            .terminals
            .iter()
            .rposition(|t| t.project == self.project)
        {
            self.term = i;
        }
        self.set("filter", "", w, cx);
        self.set("commit", "", w, cx);
        self.set("prompt", "", w, cx);
        self.reset_chat_panel(w, cx);
        self.page = Home;
        self.dirty = true;
        Ok(())
    }
    fn choose(&mut self, w: &mut Window, cx: &mut C) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("打开项目".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            let res = paths.await;
            let _ = this.update_in(cx, |s, w, cx| {
                match res {
                    Ok(Ok(Some(paths))) => {
                        if let Some(p) = paths.first() {
                            let result = s.visit(p.clone(), w, cx);
                            s.report(result);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => {
                        s.page = Connect;
                        s.info("系统无法打开文件选择器，请直接填写路径");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn go(&mut self, p: Page, w: &mut Window, cx: &mut C) -> Result<()> {
        self.terminal_quote = None;
        self.editor_quote = None;
        if matches!(p, Chat | Files | Git | Shell | Timeline) && !self.project.is_dir() {
            self.page = Connect;
            self.info("先选择一个本地项目");
            return Ok(());
        }
        if self.page == Chat && p != Chat {
            // Leave the composer focused while the reader is typing. On real
            // navigation, explicitly restore workbench focus so a detached
            // input's caret cannot continue requesting frames.
            w.focus(&self.workbench_focus);
        }
        match p {
            Chat if self.session.is_none() => return self.create(w, cx),
            Chat if self.store.layout.right_visible => {
                if self.store.layout.right_changes {
                    self.refresh_git();
                } else {
                    self.index(cx);
                }
            }
            Settings
                if self.settings_panel.section_needs_inventory()
                    && (self.settings_panel.needs_refresh()
                        || !self.settings_panel.project_matches(&self.project)) =>
            {
                self.refresh_settings()
            }
            Files => self.index(cx),
            Git => self.refresh_git(),
            Shell => {
                if let Some(n) = self
                    .terminals
                    .iter()
                    .rposition(|t| t.project == self.project)
                {
                    self.term = n;
                } else {
                    self.terminal("", w)?;
                }
                w.focus(&self.focus);
            }
            _ => {}
        }
        if p != NativeEntries {
            self.entry_picker = None;
        }
        self.page = p;
        Ok(())
    }
    fn create(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        if !self.project.is_dir() {
            self.page = Connect;
            self.info("先选择一个本地项目");
            return Ok(());
        }
        ensure!(self.save_enabled, "本地历史为只读，不能新建会话");
        let i = self.store.create(&self.project);
        self.select(i, w, cx)
    }
    fn select(&mut self, i: usize, w: &mut Window, cx: &mut C) -> Result<()> {
        self.terminal_quote = None;
        self.editor_quote = None;
        let session = self.store.sessions.get(i).context("找不到会话")?;
        ensure!(
            !self.project_io_busy(&session.project),
            "请等待项目后台操作完成"
        );
        ensure!(!session.deleted, "会话已删除");
        let p = session.project.clone();
        if p != self.project {
            self.visit(p, w, cx)?;
        }
        self.keep_draft(cx);
        self.entry_picker = None;
        self.session = Some(i);
        self.store.last_session =
            (!self.store.sessions[i].archived).then(|| self.store.sessions[i].id.clone());
        self.session_menu = None;
        self.confirm_delete = None;
        self.scroll = self.chat_scrolls.entry(i).or_default().clone();
        self.set("minutes", "", w, cx);
        self.set("reply", "", w, cx);
        self.set("prompt", self.store.sessions[i].draft.clone(), w, cx);
        self.set("title", self.store.sessions[i].title.clone(), w, cx);
        self.show_options = false;
        self.show_picker = false;
        self.reset_chat_panel(w, cx);
        self.page = Chat;
        if !self.store.sessions[i].archived {
            self.focus_field("prompt", w, cx);
        }
        if let Some(a) = self.agents.get_mut(&i) {
            a.state.unread = false;
        }
        self.background_notices
            .read_session(&self.store.sessions[i].id);
        if self.scroll.max_offset().height == px(0.)
            && self.transcripts.entry(i).or_default().timeline.is_tail()
        {
            self.scroll.scroll_to_bottom();
        }
        if self.store.layout.right_visible {
            self.index(cx);
            if self.store.layout.right_changes {
                self.refresh_git();
            }
        }
        self.dirty = true;
        Ok(())
    }
    pub fn toggle_favorite(&mut self, i: usize) -> Result<()> {
        ensure!(self.save_enabled, "本地历史为只读");
        let session = self.store.sessions.get_mut(i).context("找不到会话")?;
        ensure!(!session.deleted, "会话已删除");
        session.favorite = !session.favorite;
        self.dirty = true;
        Ok(())
    }
    pub fn rename_session(&mut self, i: usize, title: String) -> Result<()> {
        ensure!(self.save_enabled, "本地历史为只读");
        let title = title.trim();
        ensure!(
            !title.is_empty() && title.chars().count() <= 80,
            "请输入 1 至 80 字的会话名称"
        );
        let session = self.store.sessions.get_mut(i).context("找不到会话")?;
        ensure!(!session.deleted, "会话已删除");
        session.title = title.to_owned();
        session.updated = data::now();
        self.dirty = true;
        Ok(())
    }
    fn ensure_idle_session(&self, i: usize) -> Result<()> {
        ensure!(
            !self.forking_sessions.contains(&i),
            "原生会话分支正在核验，请等待"
        );
        let session = self.store.sessions.get(i).context("找不到会话")?;
        ensure!(
            !self
                .agents
                .get(&i)
                .is_some_and(|a| a.state.busy || !a.state.requests.is_empty())
                && session.scheduled.is_none(),
            "请先停止运行、完成审批或取消定时任务"
        );
        Ok(())
    }
    pub fn archive_session(&mut self, i: usize) -> Result<()> {
        ensure!(self.save_enabled, "本地历史为只读");
        self.ensure_idle_session(i)?;
        ensure!(!self.store.sessions[i].deleted, "会话已删除");
        ensure!(
            self.attachments.get(&i).is_none_or(Vec::is_empty)
                && self.attachment_import != Some(i)
                && self
                    .attachment_compression
                    .get(&i)
                    .is_none_or(Vec::is_empty)
                && self.attachment_references.get(&i).is_none_or(Vec::is_empty),
            "请先处理、发送或移除待发送附件"
        );
        self.drop_agent(i);
        self.invalidate_snapshot(i, "会话已归档");
        self.store.sessions[i].archived = !self.store.sessions[i].archived;
        if self.session == Some(i) && self.store.sessions[i].archived {
            self.store.last_session = None;
            self.page = History;
        }
        self.session_menu = None;
        self.dirty = true;
        Ok(())
    }
    pub fn delete_session(&mut self, i: usize, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.save_enabled, "本地历史为只读");
        self.ensure_idle_session(i)?;
        self.drop_agent(i);
        self.invalidate_snapshot(i, "本地会话已删除");
        self.attachments.remove(&i);
        self.attachment_compression.remove(&i);
        self.attachment_references.remove(&i);
        self.chat_mode.remove(&i);
        self.chat_scrolls.remove(&i);
        self.transcripts.remove(&i);
        self.long_messages.retain(|(session, _)| *session != i);
        self.chat_approvals.retain(|(session, _), _| *session != i);
        self.expanded.retain(|(session, _)| *session != i);
        let session = &mut self.store.sessions[i];
        session.deleted = true;
        session.archived = true;
        session.favorite = false;
        session.title = "已删除对话".into();
        session.messages.clear();
        session.draft.clear();
        session.popout_draft.clear();
        session.tokens = 0;
        session.cost = 0.;
        if self.store.last_session.as_ref() == Some(&session.id) {
            self.store.last_session = None;
        }
        self.rebuild_image_budget();
        if self.session == Some(i) {
            self.session = None;
            self.set("prompt", "", w, cx);
            self.page = History;
        }
        self.session_menu = None;
        self.confirm_delete = None;
        self.dirty = true;
        self.info("已删除 Studio 本地会话；OMP 自身的原始历史不受影响");
        self.save();
        Ok(())
    }
    fn remove_project(&mut self, project: PathBuf, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.save_enabled, "本地历史为只读");
        if self.project == project {
            self.check_doc(cx)?;
            self.keep_draft(cx);
            self.session = None;
            self.store.last_session = None;
            self.project = PathBuf::new();
            self.git_ai.reset();
            self.clear_editor_tabs();
            self.files.clear();
            self.file_tree.reset();
            self.file_reveal = None;
            self.file_search_query.clear();
            self.file_search_content = false;
            self.file_dir.clear();
            self.hits.clear();
            self.right_preview = None;
            self.preview_generation = self.preview_generation.wrapping_add(1);
            self.repo = Repo::default();
            self.patch.clear();
            self.file_generation = self.file_generation.wrapping_add(1);
            self.git_generation = self.git_generation.wrapping_add(1);
            self.file_loading = false;
            self.git_busy = false;
            self.set("prompt", "", w, cx);
            self.page = Home;
        }
        self.store.remove_recent(&project);
        self.project_menu = None;
        self.dirty = true;
        self.info("已移出最近项目；文件及历史会话均未删除");
        Ok(())
    }
    fn paths_overlap(a: &Path, b: &Path) -> bool {
        !a.as_os_str().is_empty()
            && !b.as_os_str().is_empty()
            && (a.starts_with(b) || b.starts_with(a))
    }

    fn project_io_busy(&self, root: &Path) -> bool {
        self.settings_panel.snapshot_cleanup_running()
            || self.project_io.keys().any(|p| Self::paths_overlap(p, root))
    }

    fn begin_project_io(&mut self, root: &Path, phase: &'static str) -> Result<u64> {
        ensure!(
            !self.project_io_busy(root),
            "项目正在处理快照或文件操作，请等待"
        );
        self.project_io_ticket = self.project_io_ticket.wrapping_add(1);
        let ticket = self.project_io_ticket;
        self.project_io.insert(root.to_owned(), (ticket, phase));
        Ok(ticket)
    }

    fn end_project_io(&mut self, root: &Path, ticket: u64) {
        if self
            .project_io
            .get(root)
            .is_some_and(|(active, _)| *active == ticket)
        {
            self.project_io.remove(root);
        }
    }

    fn invalidate_project_snapshots(&mut self, root: &Path, reason: &str) {
        let ids: HashSet<_> = self
            .pending_snapshots
            .keys()
            .chain(self.finishing_snapshots.keys())
            .copied()
            .filter(|i| {
                self.store
                    .sessions
                    .get(*i)
                    .is_some_and(|s| Self::paths_overlap(&s.project, root))
            })
            .collect();
        for i in ids {
            self.invalidate_snapshot(i, reason);
        }
    }

    /// A rollback point is trusted only between an isolated accepted prompt and the
    /// runtime's explicit successful quiescence. Concurrent sessions are view-only.
    pub fn track_snapshot(&mut self, i: usize, id: &str) {
        let project = self.store.sessions[i].project.clone();
        let dir = home().join("snapshots");
        let overlapping: Vec<_> = self
            .pending_snapshots
            .keys()
            .copied()
            .filter(|j| Self::paths_overlap(&self.store.sessions[*j].project, &project))
            .collect();
        let concurrent = self.agents.iter().any(|(j, agent)| {
            *j != i
                && Self::paths_overlap(&self.store.sessions[*j].project, &project)
                && agent.state.busy
        });
        if concurrent || !overlapping.is_empty() {
            for j in overlapping {
                self.invalidate_snapshot(j, "同一项目同时运行多个任务，无法可靠归因修改");
            }
            let result =
                timeline::Snapshot::invalidate(&project, &dir, id, "同一项目同时运行多个任务");
            self.report(result);
            return;
        }
        if let Some(agent) = self.agents.get(&i) {
            self.pending_snapshots
                .insert(i, (id.to_owned(), agent.state.settled_count));
        } else {
            let result = timeline::Snapshot::invalidate(&project, &dir, id, "运行时连接未建立");
            self.report(result);
        }
    }

    pub fn invalidate_snapshot(&mut self, i: usize, reason: &str) {
        let record = self
            .pending_snapshots
            .remove(&i)
            .or_else(|| self.finishing_snapshots.get(&i).cloned());
        if let Some((id, _)) = record {
            let result = timeline::Snapshot::invalidate(
                &self.store.sessions[i].project,
                &home().join("snapshots"),
                &id,
                reason,
            );
            self.report(result);
        }
    }

    fn finish_snapshot(&mut self, i: usize) {
        let Some((id, _)) = self.pending_snapshots.remove(&i) else {
            return;
        };
        let project = self.store.sessions[i].project.clone();
        let dir = home().join("snapshots");
        let ticket = match self.begin_project_io(&project, "结算快照") {
            Ok(ticket) => ticket,
            Err(error) => {
                let _ = timeline::Snapshot::invalidate(&project, &dir, &id, "项目存在其他文件操作");
                self.report(Err(error));
                return;
            }
        };
        self.finishing_snapshots.insert(i, (id.clone(), ticket));
        let root = project.clone();
        let snap = id.clone();
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    timeline::Snapshot::finish(&root, &dir, &snap)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("快照工作线程异常退出")));
                if result.is_err() {
                    let _ = timeline::Snapshot::invalidate(
                        &root,
                        &dir,
                        &snap,
                        "结束时无法校验文件快照",
                    );
                }
                Ok(result)
            },
            move |s, result| {
                s.end_project_io(&project, ticket);
                if s.finishing_snapshots
                    .get(&i)
                    .is_some_and(|(_, active)| *active == ticket)
                {
                    s.finishing_snapshots.remove(&i);
                }
                s.report(result);
            },
        );
    }
    fn toggle_terminal(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        if self.page != Chat {
            return self.go(if self.page == Shell { Home } else { Shell }, w, cx);
        }
        if self.split {
            self.split = false;
            if self.focus.is_focused(w) {
                w.focus(&self.workbench_focus);
            }
        } else {
            ensure!(self.project.is_dir(), "先打开项目");
            if let Some(i) = self
                .terminals
                .iter()
                .rposition(|t| t.project == self.project)
            {
                self.term = i;
            } else {
                self.terminal("", w)?;
            }
            self.split = true;
            self.page = Chat;
            w.focus(&self.focus);
        }
        self.dirty = true;
        Ok(())
    }
    fn toggle_right(&mut self, cx: &mut C) {
        self.store.layout.right_visible = !self.store.layout.right_visible;
        if self.store.layout.right_visible {
            if self.store.layout.right_changes {
                self.refresh_git();
            } else {
                self.index(cx);
            }
        }
        self.dirty = true;
    }
    /// On a narrow window a requested panel may be temporarily hidden. Clicking
    /// its header control reveals it by collapsing the navigation instead of
    /// silently toggling an invisible preference.
    fn toggle_right_for_window(&mut self, w: &mut Window, cx: &mut C) {
        if self.page != Chat || !self.project.is_dir() {
            return;
        }
        let viewport = w.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let current = self
            .store
            .layout
            .fit(width, height, self.collapsed, self.split, true);
        if current.right.is_some() {
            self.toggle_right(cx);
        } else {
            if !self.store.layout.right_visible {
                self.toggle_right(cx);
            }
            if self
                .store
                .layout
                .fit(width, height, self.collapsed, self.split, true)
                .right
                .is_none()
                && !self.collapsed
            {
                self.collapsed = true;
                self.dirty = true;
            }
            if self
                .store
                .layout
                .fit(width, height, self.collapsed, self.split, true)
                .right
                .is_none()
            {
                self.info("请扩大窗口以显示右侧文件与变更面板。");
            }
        }
    }
    fn preview_file(&mut self, path: PathBuf) {
        self.preview_generation = self.preview_generation.wrapping_add(1);
        let generation = self.preview_generation;
        let root = self.project.clone();
        self.right_preview = Some((path.clone(), "正在读取…".into()));
        self.job(
            move || {
                let result = Document::open(&root, &path)
                    .map(|doc| {
                        let max = doc
                            .original
                            .floor_char_boundary(doc.original.len().min(12000));
                        let truncated = doc.original.len() > max;
                        let mut text = doc.original[..max].to_owned();
                        if truncated {
                            text.push_str("\n… 请在文件页打开完整内容");
                        }
                        text
                    })
                    .unwrap_or_else(|error| format!("无法预览：{error:#}"));
                Ok((generation, path, result))
            },
            |s, (generation, path, text)| {
                if s.preview_generation == generation {
                    s.right_preview = Some((path, text));
                }
            },
        );
    }
    fn focus_field(&self, id: &str, w: &mut Window, cx: &mut C) {
        if let Some(field) = self.fields.get(id) {
            field.update(cx, |f, cx| f.focus(w, cx));
        }
    }
    fn shortcut(&mut self, key: &Keystroke, w: &mut Window, cx: &mut C) -> bool {
        // Never intercept terminal control input or an active IME composition.
        if self.focus.is_focused(w) {
            return false;
        }
        if key.key != "escape" && (!key.modifiers.secondary() || key.modifiers.alt) {
            return false;
        }
        let focused = self
            .fields
            .values()
            .find(|field| field.read(cx).focus_handle(cx).is_focused(w))
            .cloned();
        if focused
            .as_ref()
            .is_some_and(|field| composer_is_composing(field, w, cx))
        {
            return false;
        }
        if self.page == Files && self.editor_quote.is_some() {
            if key.key == "escape" && !key.modifiers.modified() {
                self.editor_quote = None;
                self.focus_field("editor", w, cx);
                return true;
            }
            // Preview is not the hidden editor. Never save/close/search its
            // buffer via a global shortcut while the confirmation is visible.
            if key.modifiers.secondary() && matches!(key.key.as_str(), "s" | "w" | "f") {
                self.info("先确认或取消代码选区预览，再操作编辑器");
                return true;
            }
        }
        if key.key == "escape" && !key.modifiers.modified() {
            if self.page == Files && self.editor_find.open {
                self.editor_find.reset();
                self.focus_field("editor", w, cx);
                return true;
            }
            let open = self.project_menu.is_some()
                || self.session_menu.is_some()
                || self.show_picker
                || self.composer_menu.is_some()
                || self.show_options;
            if open {
                self.project_menu = None;
                self.session_menu = None;
                self.confirm_delete = None;
                self.show_picker = false;
                self.composer_menu = None;
                self.show_options = false;
            }
            return open;
        }
        if !key.modifiers.secondary() || key.modifiers.alt {
            return false;
        }
        let result = match (key.key.as_str(), key.modifiers.shift) {
            ("n", false) => self.create(w, cx),
            ("o", false) => {
                self.choose(w, cx);
                Ok(())
            }
            ("k", false) | ("f", false) if key.key == "k" || self.page != Files => {
                self.page = History;
                self.focus_field("search", w, cx);
                Ok(())
            }
            ("f", false) if self.page == Files && self.doc.is_some() => {
                self.open_editor_find(w, cx)
            }
            ("p", false) | ("f", false) if self.project.is_dir() => {
                self.content_search = false;
                let r = self.go(Files, w, cx);
                if r.is_ok() {
                    self.focus_field("filter", w, cx);
                }
                r
            }
            ("f", true) if self.project.is_dir() => {
                self.content_search = true;
                let r = self.go(Files, w, cx);
                if r.is_ok() {
                    self.focus_field("filter", w, cx);
                }
                r
            }
            ("b", false) => {
                self.collapsed = !self.collapsed;
                self.dirty = true;
                Ok(())
            }
            ("b", true) if self.page == Chat => {
                self.toggle_right_for_window(w, cx);
                Ok(())
            }
            ("j", false) => self.toggle_terminal(w, cx),
            ("s", false) if self.page == Files && self.doc.is_some() => self.save_document(cx),
            ("s", true) if self.page == Files && !self.editor_order.is_empty() => {
                self.save_all_documents(cx)
            }
            ("w", false) if self.page == Files && self.doc.is_some() => {
                let path = self.doc.as_ref().unwrap().path.clone();
                self.request_close_document(&path, cx)
            }
            ("," | "comma", false) => self.go(Settings, w, cx),
            _ => return false,
        };
        self.report(result);
        true
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.stop_update_watch_on_close();
        self.cancel_runtime_operation_on_close();
        for i in self.pending_snapshots.keys().copied().collect::<Vec<_>>() {
            self.invalidate_snapshot(i, "应用关闭，任务未确认结束");
        }
        self.flush_save();
    }
}
fn main() {
    Application::new().with_assets(StudioAssets).run(|cx| {
        gpui_component::init(cx);
        cx.bind_keys([
            KeyBinding::new("ctrl-f", FindEditor, Some("StudioFileEditor > Input")),
            KeyBinding::new("cmd-f", FindEditor, Some("StudioFileEditor > Input")),
            KeyBinding::new("enter", FindNext, Some("StudioFindQuery > Input")),
            KeyBinding::new("shift-enter", FindPrevious, Some("StudioFindQuery > Input")),
            KeyBinding::new("f3", FindNext, Some("StudioFileEditor")),
            KeyBinding::new("f3", FindNext, Some("StudioFindQuery > Input")),
            KeyBinding::new("shift-f3", FindPrevious, Some("StudioFindQuery > Input")),
            KeyBinding::new("shift-f3", FindPrevious, Some("StudioFileEditor")),
            KeyBinding::new("escape", CloseFind, Some("StudioFindQuery > Input")),
        ]);
        composer_keys::bind(cx);
        Theme::change(ThemeMode::Light, None, cx);
        let bounds = Bounds::centered(None, size(px(1180.), px(770.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(620.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("OMP Studio".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |w, cx| {
                let studio = cx.new(|cx| Studio::new(w, cx));
                cx.new(|cx| Root::new(studio, w, cx))
            },
        )
        .unwrap();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                // Linux X11/Wayland window-close callbacks may still own the
                // platform state. Quit on the next event-loop turn, rather
                // than re-entering GPUI's LinuxClient RefCell synchronously.
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                cx.spawn(async |cx| {
                    Timer::after(Duration::from_millis(10)).await;
                    let _ = cx.update(|cx| {
                        if cx.windows().is_empty() {
                            cx.quit();
                        }
                    });
                })
                .detach();
                #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

struct StudioAssets;
impl AssetSource for StudioAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if path == "studio.svg" {
            Ok(Some(std::borrow::Cow::Borrowed(include_bytes!(
                "../assets/studio.svg"
            ))))
        } else {
            Assets.load(path)
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Assets.list(path)
    }
}
