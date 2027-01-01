#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod chat;
mod data;
mod popout;
mod rpc;
mod timeline;
mod tools;
mod ui;
mod workspace;

use anyhow::{Context as _, Result, ensure};
use data::{Document, Store, home, name};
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
    time::Duration,
};
use ui::*;
use workspace::{Repo, Terminal};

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
}
use Page::*;
type C<'a> = Context<'a, Studio>;
type Field = Entity<InputState>;
type Update = Box<dyn FnOnce(&mut Studio) + Send>;
struct Studio {
    store: Store,
    save_enabled: bool,
    dirty: bool,
    page: Page,
    project: PathBuf,
    session: Option<usize>,
    agents: HashMap<usize, Agent>,
    fields: HashMap<String, Field>,
    status: String,
    error: bool,
    collapsed: bool,
    tx: Sender<Update>,
    rx: Receiver<Update>,
    pending: usize,
    scroll: ScrollHandle,
    expanded: HashSet<(usize, usize)>,
    archive: bool,
    period: usize,
    snapshot: Option<(timeline::Snapshot, Vec<PathBuf>)>,
    files: Vec<PathBuf>,
    hits: Vec<(PathBuf, usize, String)>,
    content_search: bool,
    doc: Option<Document>,
    repo: Repo,
    patch: String,
    git_tab: usize,
    terminals: Vec<Terminal>,
    term: usize,
    focus: FocusHandle,
    attachments: HashMap<usize, Vec<PathBuf>>,
    split: bool,
    show_options: bool,
    show_picker: bool,
    version: String,
}
impl Studio {
    fn new(w: &mut Window, cx: &mut C) -> Self {
        let load = Store::load(&home());
        let save_enabled = load.is_ok();
        let status = load
            .as_ref()
            .err()
            .map(|e| format!("历史记录读取失败，已暂停保存以保护原文件。{e}"))
            .unwrap_or_default();
        let mut store = load.unwrap_or_default();
        for session in &mut store.sessions {
            if let Some((_, message)) = session.scheduled.take() {
                session.add("应用已退出，定时发送已取消", message);
            }
        }
        if let Some(p) = std::env::args_os()
            .nth(1)
            .and_then(|p| std::fs::canonicalize(p).ok())
            .filter(|p| p.is_dir())
        {
            store.visit(p);
        }
        let project = store
            .projects
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            store,
            project,
            page: Home,
            save_enabled,
            dirty: true,
            status,
            error: !save_enabled,
            session: None,
            agents: HashMap::new(),
            fields: HashMap::new(),
            collapsed: false,
            tx,
            rx,
            pending: 0,
            scroll: ScrollHandle::new(),
            expanded: HashSet::new(),
            archive: false,
            period: 7,
            snapshot: None,
            files: vec![],
            hits: vec![],
            content_search: false,
            doc: None,
            repo: Repo::default(),
            patch: String::new(),
            git_tab: 0,
            attachments: HashMap::new(),
            terminals: vec![],
            term: 0,
            focus: cx.focus_handle(),
            split: false,
            show_options: false,
            show_picker: false,
            version: "检测中".into(),
        };
        for (id, placeholder) in [
            ("prompt", "描述你想完成的任务…"),
            ("search", "搜索对话标题和内容"),
            ("filter", "输入文件名或内容"),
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
            ("attached", "输入图片或文本路径"),
            ("branch", "新分支名称"),
            ("tree", "新工作树的目录路径"),
        ] {
            let initial = match id {
                "runtime" => app.store.runtime.clone(),
                "model" => app.store.model.clone(),
                _ => String::new(),
            };
            let field = cx.new(|cx| {
                let f = InputState::new(w, cx)
                    .placeholder(placeholder)
                    .default_value(initial);
                if id == "prompt" {
                    f.auto_grow(3, 10)
                } else {
                    f
                }
            });
            cx.subscribe_in(&field, w, move |this, _, ev: &InputEvent, w, cx| {
                if matches!(ev, InputEvent::Change) {
                    if id == "prompt" {
                        this.keep_draft(cx);
                    }
                    cx.notify();
                }
                if id == "prompt"
                    && matches!(ev, InputEvent::PressEnter { secondary: true })
                    && this.session.is_some()
                {
                    let r = this.submit(w, cx);
                    this.report(r);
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
            let mut tick = 0u32;
            loop {
                Timer::after(Duration::from_millis(75)).await;
                tick = tick.wrapping_add(1);
                if this.update(cx, |s, cx| s.poll(tick, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let handle = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            handle
                .update(cx, |studio, cx| {
                    if studio.check_doc(cx).is_err() {
                        studio.page = Files;
                        studio.info("文件有未保存的更改。请先保存或放弃修改再关闭。");
                        cx.notify();
                        return false;
                    }
                    studio.keep_draft(cx);
                    studio.save();
                    true
                })
                .unwrap_or(true)
        });
        app.detect();
        app
    }
    fn detect(&mut self) {
        let bin = rpc::binary(&self.store.runtime);
        self.version = "检测中".into();
        self.job(
            move || {
                Ok(rpc::command(bin)
                    .arg("--version")
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_else(|| "未找到 omp".into()))
            },
            |s, v| s.version = v,
        );
    }
    fn job<T: Send + 'static>(
        &mut self,
        run: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        let tx = self.tx.clone();
        self.pending += 1;
        thread::spawn(move || {
            let result = run();
            let _ = tx.send(Box::new(move |s| match result {
                Ok(data) => done(s, data),
                Err(e) => s.report(Err(e)),
            }));
        });
    }
    fn poll(&mut self, tick: u32, cx: &mut C) {
        let mut redraw = false;
        while let Ok(update) = self.rx.try_recv() {
            self.pending -= 1;
            update(self);
            redraw = true;
        }
        for i in self.agents.keys().copied().collect::<Vec<_>>() {
            let s = &mut self.store.sessions[i];
            let agent = self.agents.get_mut(&i).unwrap();
            match agent.poll(s) {
                Ok(false) => continue,
                Ok(true) => {
                    if self.session == Some(i) && self.page == Chat {
                        agent.state.unread = false;
                        self.scroll.scroll_to_bottom();
                    }
                }
                Err(e) => {
                    s.add("错误", format!("{e:#}"));
                    self.agents.remove(&i);
                }
            }
            self.dirty = true;
            redraw = true;
        }
        for t in &mut self.terminals {
            redraw |= t.poll();
        }
        if tick % 14 == 0 {
            let now = chrono::Local::now().timestamp();
            for i in 0..self.store.sessions.len() {
                if self.store.sessions[i]
                    .scheduled
                    .as_ref()
                    .is_some_and(|(t, _)| *t <= now)
                    && !self.agents.get(&i).is_some_and(|a| a.state.busy)
                {
                    let (_, text) = self.store.sessions[i].scheduled.take().unwrap();
                    if let Err(e) = self.dispatch(i, text.clone(), false) {
                        self.store.sessions[i].add("发送失败", format!("{e:#}\n{text}"));
                    }
                    self.dirty = true;
                    redraw = true;
                }
            }
            if self.dirty {
                self.save();
                redraw = true;
            }
        }
        if redraw {
            cx.notify();
        }
    }
    fn save(&mut self) {
        if self.save_enabled {
            let result = self.store.save(&home());
            self.report(result);
        }
        self.dirty = false;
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
        if let Some(i) = self.session {
            self.store.sessions[i].draft = self.val("prompt", cx);
            self.dirty = true;
        }
    }
    fn check_doc(&self, cx: &App) -> Result<()> {
        ensure!(
            self.doc
                .as_ref()
                .is_none_or(|d| d.original == self.val("editor", cx)),
            "请先保存文件，或在文件页放弃修改"
        );
        Ok(())
    }
    fn visit(&mut self, p: PathBuf, w: &mut Window, cx: &mut C) -> Result<()> {
        self.check_doc(cx)?;
        ensure!(p.is_dir(), "找不到项目文件夹");
        self.keep_draft(cx);
        self.project = p.canonicalize()?;
        self.store.visit(self.project.clone());
        self.session = None;
        self.doc = None;
        self.snapshot = None;
        self.files.clear();
        self.hits.clear();
        self.repo = Repo::default();
        self.patch.clear();
        self.split = false;
        self.set("filter", "", w, cx);
        self.set("commit", "", w, cx);
        self.set("prompt", "", w, cx);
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
        if matches!(p, Chat | Files | Git | Shell) && !self.project.is_dir() {
            self.page = Connect;
            self.info("先选择一个本地项目");
            return Ok(());
        }
        match p {
            Chat if self.session.is_none() => return self.create(w, cx),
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
        self.page = p;
        Ok(())
    }
    fn create(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        if !self.project.is_dir() {
            self.page = Connect;
            self.info("先选择一个本地项目");
            return Ok(());
        }
        let i = self.store.create(&self.project);
        self.select(i, w, cx)
    }
    fn select(&mut self, i: usize, w: &mut Window, cx: &mut C) -> Result<()> {
        let p = self.store.sessions[i].project.clone();
        if p != self.project {
            self.visit(p, w, cx)?;
        }
        self.keep_draft(cx);
        self.session = Some(i);
        self.set("minutes", "", w, cx);
        self.set("reply", "", w, cx);
        self.set("prompt", self.store.sessions[i].draft.clone(), w, cx);
        self.set("title", self.store.sessions[i].title.clone(), w, cx);
        self.show_options = false;
        self.show_picker = false;
        self.page = Chat;
        if let Some(a) = self.agents.get_mut(&i) {
            a.state.unread = false;
        }
        self.scroll.scroll_to_bottom();
        self.dirty = true;
        Ok(())
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        if self.dirty {
            self.save();
        }
    }
}
fn main() {
    Application::new().with_assets(StudioAssets).run(|cx| {
        gpui_component::init(cx);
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
                cx.quit()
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
