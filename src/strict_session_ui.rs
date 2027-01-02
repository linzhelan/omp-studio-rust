//! Native restricted-session prototype. This path never constructs a stock
//! Agent, reads a credential, sends raw RPC, or persists chat into Store.
//! The worker alone owns the verified runtime, profile lease and Approval.
#![allow(dead_code)] // optional preview remains separate from ordinary sessions.
use crate::composer_keys::{self, ComposerNewline, SendPrompt};
use crate::rpc::strict_runtime::{
    self as strict, Approval, EditPreview, Event, Failure, Manager, RuntimeMode, Selection,
    StrictSession,
};
use anyhow::anyhow;
use gpui::{prelude::*, *};
use gpui_component::{
    Root,
    input::{Input, InputState},
};
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

// Independent review of the exact Phase14 native restricted session GUI:
// source 5c2b8ed9 / actual hosted run 53239803159. The reviewed runtime
// build/pin/status gates and explicit start consent are still mandatory.
const RELEASE_APPROVED: bool = true;
const DISPLAY_TEXT: usize = 64 * 1024;
const EMPTY_OUTPUT_HINT: &str =
    "模型没有返回内容，自动重试已停止。此轮结束后可手动决定是否再次发送。";
const MAX_HISTORY: usize = 80;
const MAX_HISTORY_BYTES: usize = 512 * 1024;
const MAX_REVIEW_RAW: usize = 64 * 1024;
const MAX_REVIEW_DISPLAY: usize = 128 * 1024;
type StrictResult<T> = std::result::Result<T, Failure>;
type Factory = Box<dyn FnOnce() -> StrictResult<StrictSession> + Send>;
mod review_receipt;
use review_receipt::{Candidate, VerifiedReview};

const BLUE: u32 = 0x2563EB;
const LINE: u32 = 0xE2E8F0;
const INK: u32 = 0x182238;
const DIM: u32 = 0x64748B;
const TINT: u32 = 0xEAF1FF;

const V3_RELEASE_APPROVED: bool = true;
pub(crate) fn available() -> bool {
    available_for(RuntimeMode::ReadWrite)
}
pub(crate) fn available_for(mode: RuntimeMode) -> bool {
    let approved = match mode {
        RuntimeMode::ReadWrite => RELEASE_APPROVED,
        RuntimeMode::ExactEditV3 => V3_RELEASE_APPROVED,
    };
    approved && strict::production_available_for(mode)
}

#[derive(Clone)]
struct Route {
    studio: PathBuf,
    project: PathBuf,
    profile: String,
    selection: Selection,
    exact_edit: bool,
}
impl Route {
    fn mode(&self) -> RuntimeMode {
        if self.exact_edit {
            RuntimeMode::ExactEditV3
        } else {
            RuntimeMode::ReadWrite
        }
    }
    fn valid(&self) -> bool {
        self.studio.is_absolute()
            && self.project.is_absolute()
            && self.profile.len() == 64
            && self
                .profile
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}
pub(crate) fn open(
    studio: PathBuf,
    project: PathBuf,
    profile: String,
    selection: Selection,
    cx: &mut App,
) -> anyhow::Result<()> {
    open_for_mode(
        RuntimeMode::ReadWrite,
        studio,
        project,
        profile,
        selection,
        cx,
    )
}
pub(crate) fn open_for_mode(
    mode: RuntimeMode,
    studio: PathBuf,
    project: PathBuf,
    profile: String,
    selection: Selection,
    cx: &mut App,
) -> anyhow::Result<()> {
    // Check before creating a window, reading a config, or starting a worker.
    if !available_for(mode) {
        return Err(anyhow!(Failure::Disabled.label()));
    }
    let route = Route {
        studio,
        project,
        profile,
        selection,
        exact_edit: mode == RuntimeMode::ExactEditV3,
    };
    let reviewed = route.clone();
    open_inner(
        route,
        false,
        Box::new(move || {
            if !available_for(mode) {
                return Err(Failure::Disabled);
            }
            Manager::production_for(&reviewed.studio, mode)?
                .open_existing(&reviewed.profile, &reviewed.project, &reviewed.selection)?
                .start_new_session_for(mode)
        }),
        cx,
    )?;
    Ok(())
}
#[cfg(test)]
pub(crate) fn open_test(
    studio: PathBuf,
    project: PathBuf,
    profile: String,
    selection: Selection,
    exact_edit: bool,
    factory: impl FnOnce() -> StrictResult<StrictSession> + Send + 'static,
    cx: &mut App,
) -> anyhow::Result<AnyWindowHandle> {
    let (handle, _) = open_inner(
        Route {
            studio,
            project,
            profile,
            selection,
            exact_edit,
        },
        true,
        Box::new(factory),
        cx,
    )?;
    Ok(handle)
}
fn open_inner(
    route: Route,
    synthetic: bool,
    factory: Factory,
    cx: &mut App,
) -> anyhow::Result<(AnyWindowHandle, Entity<Dialog>)> {
    if !route.valid() || (!synthetic && !available_for(route.mode())) {
        return Err(anyhow!(Failure::Profile.label()));
    }
    let bounds = Bounds::centered(None, size(px(860.), px(740.)), cx);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let copy = slot.clone();
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(620.), px(600.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("OMP Studio · 独立严格对话".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |w, cx| {
                let dialog = cx.new(|cx| Dialog::new(route, synthetic, factory, w, cx));
                *copy.borrow_mut() = Some(dialog.clone());
                cx.new(|cx| Root::new(dialog, w, cx))
            },
        )
        .map_err(|_| anyhow!(Failure::Launch.label()))?;
    let dialog = slot
        .borrow_mut()
        .take()
        .ok_or_else(|| anyhow!(Failure::Launch.label()))?;
    Ok((handle.into(), dialog))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Review,
    Starting,
    Ready,
    Sending,
    Busy,
    Stopping,
    Closing,
    Closed,
    Failed(Failure),
}
impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Review => "尚未启动",
            Self::Starting => "核验专用配置并启动中",
            Self::Ready => "已核验 · 可以发送",
            Self::Sending => "等待运行时接受",
            Self::Busy => "执行中",
            Self::Stopping => "正在停止并断开",
            Self::Closing => "等待正常退出",
            Self::Closed => "会话已退出",
            Self::Failed(e) => e.label(),
        }
    }
}

enum Command {
    Prompt(String),
    Answer { serial: u64, approve: bool },
    Stop,
    Close,
}
enum UiEvent {
    Ready(String),
    PromptAccepted,
    PromptRejected,
    TextStart,
    TextDelta(String),
    TextEnd(String),
    Review(ReviewView),
    Answered,
    ToolFinished,
    EditFinished(EditPreview, Option<VerifiedReview>),
    EditRefused,
    EmptyOutput,
    Settled,
    Closed,
    Stopped,
    Failed(Failure),
}
#[derive(Clone)]
struct ReviewView {
    serial: u64,
    tool: String,
    path: String,
    // Complete reversible escaped representation, never a truncation if approval is allowed.
    content: Option<String>,
    bytes: usize,
    allow: bool,
    edit_expected_sha: Option<String>,
    edit_preview: Option<EditPreview>,
}
struct Pending {
    view: ReviewView,
    approval: Approval,
}
fn escape_text(value: &str, exact: bool) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if exact && c == ' ' {
            out.push('·');
        } else if exact && c == '·' {
            out.extend(c.escape_unicode());
        } else if c == '\\' && exact {
            out.push_str("\\\\");
        } else if c == '\n' {
            if exact {
                out.push_str("\\n");
            }
            out.push('\n');
        } else if c.is_control()
            || (c.is_whitespace() && c != ' ')
            || matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
        {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}
fn view_of(serial: u64, approval: &Approval) -> ReviewView {
    let mut allow = approval.tool() == "read" && approval.content().is_none();
    let mut content = None;
    let mut bytes = 0;
    if approval.tool() == "write" {
        if let Some(raw) = approval.content() {
            bytes = raw.len();
            if bytes <= MAX_REVIEW_RAW {
                let rendered = escape_text(raw, true);
                if rendered.len() <= MAX_REVIEW_DISPLAY {
                    content = Some(rendered);
                    allow = true;
                }
            }
        }
    }
    let edit_expected_sha = approval.edit_expected_sha().map(str::to_owned);
    let edit_preview = approval.edit_preview().cloned();
    if approval.tool() == "strict_edit" {
        content = approval
            .edit_review()
            .filter(|s| s.len() <= MAX_REVIEW_DISPLAY);
        bytes = content.as_ref().map_or(0, String::len);
        allow = content.is_some() && edit_expected_sha.is_some() && edit_preview.is_some();
    }
    ReviewView {
        serial,
        tool: approval.tool().to_owned(),
        path: escape_text(approval.path(), true),
        content,
        bytes,
        allow,
        edit_expected_sha,
        edit_preview,
    }
}
fn display_text(raw: &str) -> String {
    let limit = raw.floor_char_boundary(raw.len().min(DISPLAY_TEXT));
    let escaped = escape_text(&raw[..limit], false);
    let end = escaped.floor_char_boundary(escaped.len().min(DISPLAY_TEXT));
    let mut out = escaped[..end].to_owned();
    if limit < raw.len() || end < escaped.len() {
        out.push_str("\n… 本窗口显示截短；运行时原生内容未由此改写");
    }
    out
}
fn assistant_end(v: &Value) -> String {
    let content = &v["message"]["content"];
    if let Some(s) = content.as_str() {
        return display_text(s);
    }
    let mut out = String::new();
    for block in content.as_array().into_iter().flatten() {
        let b = if block["type"] == "text" {
            block["text"].as_str()
        } else {
            block.as_str()
        };
        if let Some(text) = b {
            if !out.is_empty() {
                out.push('\n');
            }
            let remaining = DISPLAY_TEXT.saturating_sub(out.len());
            out.push_str(&text[..text.floor_char_boundary(text.len().min(remaining))]);
            if text.len() > remaining {
                out.push_str("\n… 本窗口显示截短");
                break;
            }
        }
    }
    display_text(&out)
}
fn message_event(v: Value) -> Option<UiEvent> {
    if v["message"]["role"] != "assistant" {
        return None;
    }
    match v["type"].as_str()? {
        "message_start" => Some(UiEvent::TextStart),
        "message_update" if v["assistantMessageEvent"]["type"] == "text_delta" => {
            let delta = v["assistantMessageEvent"]["delta"].as_str()?;
            Some(UiEvent::TextDelta(display_text(delta)))
        }
        "message_end" => Some(UiEvent::TextEnd(assistant_end(&v))),
        _ => None,
    }
}
fn send_event(tx: &SyncSender<UiEvent>, e: UiEvent) -> bool {
    // A saturated/dropped GUI fails closed. Never block while holding a
    // capability or silently lose a pending approval.
    tx.try_send(e).is_ok()
}
fn run_worker(
    factory: Factory,
    commands: Receiver<Command>,
    events: SyncSender<UiEvent>,
    cancel: Arc<AtomicBool>,
    exact_edit: bool,
) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        worker(factory, commands, &events, &cancel, exact_edit)
    }))
    .unwrap_or(Err(Failure::Unconfirmed));
    if let Err(e) = result {
        #[cfg(all(test, windows))]
        strict::record_windows_gui_session_phase("worker_failed", Some(e));
        let _ = send_event(&events, UiEvent::Failed(e));
    }
}
fn worker(
    factory: Factory,
    commands: Receiver<Command>,
    tx: &SyncSender<UiEvent>,
    cancel: &AtomicBool,
    exact_edit: bool,
) -> StrictResult<()> {
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    #[cfg(all(test, windows))]
    strict::record_windows_gui_session_phase("factory_start", None);
    let mut session = factory()?;
    if session.exact_edit_enabled() != exact_edit {
        return Err(Failure::Capability);
    }
    #[cfg(all(test, windows))]
    strict::record_windows_gui_session_phase("factory_ready", None);
    if cancel.load(Ordering::Acquire)
        || !send_event(tx, UiEvent::Ready(session.session_id().to_owned()))
    {
        return Ok(());
    }
    let mut pending: Option<Pending> = None;
    let mut candidate: Option<Candidate> = None;
    let mut serial = 0u64;
    let mut busy = false;
    let mut stopping: Option<Instant> = None;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        } // session Drop terminates its owned child.
        if stopping.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(Failure::Unconfirmed);
        }
        match commands.try_recv() {
            Ok(Command::Prompt(text)) if !busy && stopping.is_none() && pending.is_none() => {
                candidate = None;
                match session.prompt(&text) {
                    Ok(()) => {
                        busy = true;
                    }
                    Err(Failure::Input) => {
                        if !send_event(tx, UiEvent::PromptRejected) {
                            return Ok(());
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(Command::Answer { serial, approve }) if busy && stopping.is_none() => {
                let p = pending.take().ok_or(Failure::Protocol)?;
                if p.view.serial != serial || (approve && !p.view.allow) {
                    return Err(Failure::Protocol);
                }
                let call_id = p.approval.call_id().to_owned();
                session.answer(p.approval, approve)?;
                candidate = if approve && exact_edit && p.view.tool == "strict_edit" {
                    match (p.view.edit_preview, p.view.content) {
                        (Some(preview), Some(json)) => Candidate::new(call_id, preview, json),
                        _ => None,
                    }
                } else {
                    None
                };
                if !send_event(tx, UiEvent::Answered) {
                    return Ok(());
                }
            }
            Ok(Command::Stop) if busy && stopping.is_none() => {
                pending = None;
                candidate = None;
                session.abort()?;
                stopping = Some(Instant::now() + Duration::from_secs(12));
            }
            Ok(Command::Stop) if !busy && pending.is_none() && stopping.is_none() => {
                session.close()?;
                let _ = send_event(tx, UiEvent::Stopped);
                return Ok(());
            }
            Ok(Command::Close) if !busy && pending.is_none() && stopping.is_none() => {
                session.close()?;
                let _ = send_event(tx, UiEvent::Closed);
                return Ok(());
            }
            Ok(_) => return Err(Failure::Protocol),
            Err(TryRecvError::Disconnected) => return Ok(()),
            Err(TryRecvError::Empty) => {}
        }
        let Some(e) = session.next_event(Duration::from_millis(35))? else {
            continue;
        };
        let ui = match e {
            Event::PromptAccepted => Some(UiEvent::PromptAccepted),
            Event::Approval(approval) => {
                candidate = None;
                // A second overlapping approval cannot be uniquely displayed
                // in this limited prototype. Fail closed, no automatic answer.
                if !busy || pending.is_some() || stopping.is_some() {
                    return Err(Failure::Protocol);
                }
                serial = serial.checked_add(1).ok_or(Failure::Protocol)?;
                let view = view_of(serial, &approval);
                pending = Some(Pending {
                    view: view.clone(),
                    approval,
                });
                Some(UiEvent::Review(view))
            }
            Event::Message(v) if stopping.is_none() => message_event(v),
            Event::Message(_) => None,
            Event::EditFinished { call_id, preview } => {
                if pending.is_some() || !exact_edit {
                    return Err(Failure::Protocol);
                }
                let verified = candidate.take().and_then(|c| {
                    if stopping.is_none() {
                        c.confirm(&call_id, &preview)
                    } else {
                        None
                    }
                });
                Some(UiEvent::EditFinished(preview, verified))
            }
            Event::EditRefused => {
                candidate = None;
                if pending.is_some() || !exact_edit {
                    return Err(Failure::Protocol);
                }
                Some(UiEvent::EditRefused)
            }
            Event::ToolFinished => {
                candidate = None;
                if pending.is_some() {
                    return Err(Failure::Protocol);
                }
                Some(UiEvent::ToolFinished)
            }
            Event::Settled | Event::Aborted if stopping.is_some() => {
                // Both are runtime terminal events; no automatic new request.
                // Consume a possible trailing abort acknowledgement before
                // asking the adapter for a verified idle close.
                for _ in 0..16 {
                    if session.next_event(Duration::from_millis(40))?.is_none() {
                        break;
                    }
                }
                session.close()?;
                let _ = send_event(tx, UiEvent::Stopped);
                return Ok(());
            }
            Event::Settled => {
                candidate = None;
                if !busy || pending.is_some() {
                    return Err(Failure::Protocol);
                }
                busy = false;
                Some(UiEvent::Settled)
            }
            Event::Aborted => return Err(Failure::Unconfirmed),
            Event::EmptyOutput => Some(UiEvent::EmptyOutput),
            Event::Notice => None, // never log raw notice/diagnostic.
        };
        if ui.is_some_and(|e| !send_event(tx, e)) {
            return Ok(());
        }
    }
}

struct Channel {
    sender: SyncSender<Command>,
    receiver: Receiver<UiEvent>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Channel {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
#[derive(Clone)]
struct Row {
    title: &'static str,
    text: String,
}
struct Dialog {
    route: Route,
    synthetic: bool,
    factory: Option<Factory>,
    channel: Option<Channel>,
    phase: Phase,
    session: Option<String>,
    prompt: Entity<InputState>,
    pending_prompt: Option<String>,
    review: Option<ReviewView>,
    reviewed_serial: Option<u64>,
    answered_serial: Option<u64>,
    last_edit_review: Option<VerifiedReview>,
    show_edit_review: bool,
    error_hint: Option<&'static str>,
    rows: VecDeque<Row>,
    history_bytes: usize,
    omitted: usize,
    partial: String,
    partial_truncated: bool,
    #[cfg(test)]
    stream_events: u64,
    scroll: ScrollHandle,
    follow: bool,
}
impl Dialog {
    fn new(
        route: Route,
        synthetic: bool,
        factory: Factory,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = cx.new(|cx| {
            InputState::new(w, cx)
                .auto_grow(3, 6)
                .placeholder("输入明确任务；不支持附件、@ 引用或 / 指令")
        });
        Self {
            route,
            synthetic,
            factory: Some(factory),
            channel: None,
            phase: Phase::Review,
            session: None,
            prompt,
            pending_prompt: None,
            review: None,
            reviewed_serial: None,
            answered_serial: None,
            last_edit_review: None,
            show_edit_review: false,
            error_hint: None,
            rows: VecDeque::new(),
            history_bytes: 0,
            omitted: 0,
            partial: String::new(),
            partial_truncated: false,
            #[cfg(test)]
            stream_events: 0,
            scroll: ScrollHandle::new(),
            follow: true,
        }
    }
    fn add(&mut self, title: &'static str, text: String) {
        if text.is_empty() {
            return;
        }
        self.history_bytes = self.history_bytes.saturating_add(text.len());
        self.rows.push_back(Row { title, text });
        while self.rows.len() > MAX_HISTORY || self.history_bytes > MAX_HISTORY_BYTES {
            if let Some(row) = self.rows.pop_front() {
                self.history_bytes = self.history_bytes.saturating_sub(row.text.len());
                self.omitted = self.omitted.saturating_add(1);
            } else {
                break;
            }
        }
    }
    fn finish_partial(&mut self, authoritative: Option<String>) {
        let partial = std::mem::take(&mut self.partial);
        self.partial_truncated = false;
        let result = authoritative.filter(|s| !s.is_empty()).unwrap_or(partial);
        self.add("OMP", result);
    }
    fn clear_edit_review(&mut self) {
        self.last_edit_review = None;
        self.show_edit_review = false;
    }
    fn fail(&mut self, e: Failure) {
        self.clear_edit_review();
        self.phase = Phase::Failed(e);
        self.review = None;
        self.reviewed_serial = None;
        self.answered_serial = None;
        if let Some(raw) = self.pending_prompt.take() {
            self.add("未确认的输入（未自动重试）", display_text(&raw));
            self.error_hint = Some("未收到此提示的正向确认，已保留输入；请勿盲目重复发送。");
        }
        self.finish_partial(None);
        self.channel = None;
    }
    fn start(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Review || (!self.synthetic && !available_for(self.route.mode())) {
            return;
        }
        let Some(factory) = self.factory.take() else {
            return;
        };
        let (sender, commands) = sync_channel(2);
        let (events, receiver) = sync_channel(128);
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let exact_edit = self.route.exact_edit;
        let launched = thread::Builder::new()
            .name("strict-session-worker".into())
            .spawn(move || run_worker(factory, commands, events, worker_cancel, exact_edit));
        if launched.is_err() {
            self.fail(Failure::Launch);
            cx.notify();
            return;
        }
        self.channel = Some(Channel {
            sender,
            receiver,
            cancel,
        });
        self.phase = Phase::Starting;
        let handle = w.window_handle();
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_millis(40)).await;
                let active = handle
                    .update(cx, |_, w, cx| {
                        this.update(cx, |s, cx| s.poll(w, cx)).unwrap_or(false)
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn command(&mut self, command: Command) -> bool {
        self.channel
            .as_ref()
            .is_some_and(|ch| ch.sender.try_send(command).is_ok())
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Ready || composer_keys::is_composing(&self.prompt, w, cx) {
            return;
        }
        let raw = self.prompt.read(cx).value().to_string();
        if raw.trim().is_empty() {
            return;
        }
        if raw.len() > DISPLAY_TEXT {
            self.error_hint = Some("提示最多 64 KiB；未提交。");
            cx.notify();
            return;
        }
        self.clear_edit_review();
        if self.command(Command::Prompt(raw.clone())) {
            self.pending_prompt = Some(raw);
            self.phase = Phase::Sending;
            self.error_hint = None;
        } else {
            self.fail(Failure::Unconfirmed);
        }
        cx.notify();
    }
    fn acknowledge(&mut self, serial: u64, cx: &mut Context<Self>) {
        if self.phase == Phase::Busy
            && self.review.as_ref().is_some_and(|r| {
                r.serial == serial && r.allow && matches!(r.tool.as_str(), "write" | "strict_edit")
            })
            && self.answered_serial != Some(serial)
        {
            self.reviewed_serial = if self.reviewed_serial == Some(serial) {
                None
            } else {
                Some(serial)
            };
            cx.notify();
        }
    }
    fn answer(&mut self, serial: u64, approve: bool, cx: &mut Context<Self>) {
        if self.phase != Phase::Busy || self.answered_serial.is_some() {
            return;
        }
        let Some(r) = self.review.as_ref().filter(|r| r.serial == serial) else {
            return;
        };
        if approve
            && (!r.allow
                || (matches!(r.tool.as_str(), "write" | "strict_edit")
                    && self.reviewed_serial != Some(serial)))
        {
            return;
        }
        if self.command(Command::Answer { serial, approve }) {
            self.answered_serial = Some(serial);
            self.reviewed_serial = None;
        } else {
            self.fail(Failure::Unconfirmed);
        }
        cx.notify();
    }
    fn stop(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Sending | Phase::Busy) {
            return;
        }
        self.clear_edit_review();
        if self.command(Command::Stop) {
            self.phase = Phase::Stopping;
            self.review = None;
            self.reviewed_serial = None;
            self.error_hint = Some("已经递交的审批不能保证撤销；停止后请核对文件。");
        } else {
            self.fail(Failure::Unconfirmed);
        }
        cx.notify();
    }
    fn disconnect(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.phase,
            Phase::Starting | Phase::Sending | Phase::Busy | Phase::Stopping | Phase::Closing
        ) {
            self.fail(Failure::Unconfirmed);
            self.error_hint = Some(
                "已请求后台断开；之前的操作和进程退出结果均未确认，不会自动重试。请核对项目。",
            );
            cx.notify();
        }
    }
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Ready {
            return;
        }
        self.clear_edit_review();
        if self.command(Command::Close) {
            self.phase = Phase::Closing;
        } else {
            self.fail(Failure::Unconfirmed);
        }
        cx.notify();
    }
    fn poll(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        for _ in 0..48 {
            let event = match self.channel.as_ref().map(|ch| ch.receiver.try_recv()) {
                Some(Ok(e)) => e,
                Some(Err(TryRecvError::Empty)) => break,
                Some(Err(TryRecvError::Disconnected)) => {
                    // A final explicit Closed/Stopped/Failed already removes
                    // the channel; other disconnection is unconfirmed.
                    self.fail(Failure::Unconfirmed);
                    changed = true;
                    break;
                }
                None => break,
            };
            changed = true;
            match event {
                UiEvent::Ready(id) => {
                    #[cfg(all(test, windows))]
                    strict::record_windows_gui_session_phase("ui_ready", None);
                    self.session = Some(id);
                    self.phase = Phase::Ready;
                }
                UiEvent::PromptAccepted => {
                    if let Some(raw) = self.pending_prompt.take() {
                        self.add("你", display_text(&raw));
                        self.prompt.update(cx, |f, cx| f.set_value("", w, cx));
                    }
                    // Positive current prompt response, never pipe-write optimism.
                    if self.phase == Phase::Sending {
                        self.phase = Phase::Busy;
                    }
                }
                UiEvent::PromptRejected => {
                    self.pending_prompt = None;
                    if self.phase == Phase::Sending {
                        self.phase = Phase::Ready;
                    }
                    self.error_hint = Some("提示不符合严格字面文本规则；未发送。请编辑输入。");
                }
                UiEvent::TextStart => {
                    self.finish_partial(None);
                }
                UiEvent::TextDelta(text) => {
                    #[cfg(test)]
                    {
                        self.stream_events = self.stream_events.saturating_add(1);
                    }
                    let room = DISPLAY_TEXT.saturating_sub(self.partial.len());
                    if !self.partial_truncated {
                        self.partial
                            .push_str(&text[..text.floor_char_boundary(text.len().min(room))]);
                        if text.len() > room {
                            self.partial_truncated = true;
                            self.partial.push_str("\n… 本窗口显示截短");
                        }
                    }
                }
                UiEvent::TextEnd(text) => self.finish_partial(Some(text)),
                UiEvent::Review(view) => {
                    self.clear_edit_review();
                    if matches!(self.phase, Phase::Busy | Phase::Sending) {
                        self.review = Some(view);
                        self.reviewed_serial = None;
                        self.answered_serial = None;
                    }
                }
                UiEvent::Answered => {
                    self.review = None;
                    self.reviewed_serial = None;
                    self.answered_serial = None;
                    self.add("工具", "一次性决定已递交；尚未确认写入结果。".into());
                }
                UiEvent::EditFinished(p, verified) => {
                    self.clear_edit_review();
                    if matches!(self.phase, Phase::Busy | Phase::Sending) {
                        self.last_edit_review = verified;
                    }
                    self.add(
                        "精确编辑 · 已核验运行时结果",
                        format!(
                            "{}\n修改前 SHA-256：{}（{} 字节）\n修改后 SHA-256：{}（{} 字节）",
                            escape_text(&p.path, true),
                            p.before_sha256,
                            p.before_bytes,
                            p.after_sha256,
                            p.after_bytes
                        ),
                    );
                }
                UiEvent::EditRefused => {
                    self.clear_edit_review();
                    self.add(
                        "精确编辑 · 未确认修改",
                        "运行时拒绝或未执行此次精确编辑；不会重试。".into(),
                    );
                }
                UiEvent::ToolFinished => {
                    self.clear_edit_review();
                    self.add(
                        "工具",
                        "运行时报告工具已结束；这不是文件写入成功的独立确认。".into(),
                    );
                }
                UiEvent::EmptyOutput => {
                    self.error_hint = Some(EMPTY_OUTPUT_HINT);
                    self.add("运行时", EMPTY_OUTPUT_HINT.into());
                }
                UiEvent::Settled => {
                    self.finish_partial(None);
                    if matches!(self.phase, Phase::Busy | Phase::Sending) {
                        self.phase = Phase::Ready;
                    }
                }
                UiEvent::Closed => {
                    self.clear_edit_review();
                    self.channel = None;
                    self.phase = Phase::Closed;
                    break;
                }
                UiEvent::Stopped => {
                    self.clear_edit_review();
                    if let Some(raw) = self.pending_prompt.take() {
                        self.add("未确认的输入（未自动重试）", display_text(&raw));
                    }
                    self.finish_partial(None);
                    self.channel = None;
                    self.phase = Phase::Closed;
                    self.add("会话", "停止后已核验运行时正常退出。".into());
                    break;
                }
                UiEvent::Failed(e) => {
                    self.fail(e);
                    break;
                }
            }
        }
        if changed {
            if self.follow {
                self.scroll.scroll_to_bottom();
            }
            cx.notify();
        }
        self.channel.is_some()
    }
}
fn col() -> Div {
    div().flex().flex_col().gap_2().min_w_0()
}
fn row() -> Div {
    div().flex().items_center().gap_2().min_w_0()
}
fn card() -> Div {
    col()
        .p_3()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(white())
}
fn hint(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(DIM))
        .whitespace_normal()
        .child(s.into())
}
fn button(
    cx: &Context<Dialog>,
    id: &'static str,
    label: &'static str,
    primary: bool,
    enabled: bool,
    f: impl Fn(&mut Dialog, &mut Window, &mut Context<Dialog>) + 'static,
) -> Stateful<Div> {
    let base = row();
    #[cfg(all(test, windows))]
    let base = base.on_children_prepainted(move |bounds, w, _| {
        if let Some(label) = bounds.first() {
            let p = label.center();
            native_button_marker(
                id,
                enabled,
                f32::from(p.x) * w.scale_factor(),
                f32::from(p.y) * w.scale_factor(),
            );
        }
    });
    let b = base
        .id(id)
        .px_3()
        .py_2()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if primary && enabled { BLUE } else { LINE }))
        .bg(rgb(if primary && enabled {
            BLUE
        } else if enabled {
            0xffffff
        } else {
            0xf6f8fb
        }))
        .text_color(rgb(if primary && enabled {
            0xffffff
        } else if enabled {
            INK
        } else {
            DIM
        }))
        .text_size(px(13.))
        .child(label);
    if enabled {
        b.cursor_pointer()
            .hover(move |d| d.bg(rgb(if primary { 0x1d4ed8 } else { TINT })))
            .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
    } else {
        b
    }
}
impl Dialog {
    fn confirmed_edit_review_card(&self, cx: &Context<Self>) -> Option<Div> {
        if self.phase != Phase::Ready {
            return None;
        }
        let receipt = self.last_edit_review.as_ref()?;
        let p = receipt.preview();
        let mut panel = card()
            .child(hint("最近一次已核验精确编辑 · 只读审核记录"))
            .child(hint(format!(
                "{}\n修改前 SHA-256：{}（{} 字节）\n修改后 SHA-256：{}（{} 字节）",
                escape_text(&p.path, true), p.before_sha256, p.before_bytes,
                p.after_sha256, p.after_bytes,
            )))
            .child(hint("这是本轮原有审批与运行时结果，不是当前磁盘内容核验或恢复凭据；不能自动或直接撤销。不保存到磁盘或对话记录。下一次任务、工具操作或退出会清除此记录。"))
            .child(row().flex_wrap()
                .child(button(cx,"strict-result-review",if self.show_edit_review {"收起原始审核片段"}else{"查看原始审核片段（只读）"},false,true,|s,_,cx| {
                    if s.phase == Phase::Ready && s.last_edit_review.is_some() {
                        s.show_edit_review = !s.show_edit_review;
                        cx.notify();
                    }
                }))
                .child(button(cx,"strict-result-forget","清除此审核记录",false,true,|s,_,cx| {
                    s.clear_edit_review();
                    cx.notify();
                })));
        if self.show_edit_review {
            if let Some((old, new)) = receipt.fragment_views() {
                panel = panel.child(hint(
                    "替换前 / 替换后 · 完整原始 JSON 字符串（包括引号和转义）；不是整份文件差异。",
                ));
                for (id, label, value) in [
                    ("strict-result-old", "替换前", old),
                    ("strict-result-new", "替换后", new),
                ] {
                    panel = panel.child(hint(label)).child(
                        div()
                            .id(id)
                            .max_h(px(108.))
                            .overflow_y_scroll()
                            .overflow_x_scroll()
                            .p_2()
                            .border_1()
                            .border_color(rgb(LINE))
                            .bg(rgb(0xf6f8fb))
                            .font_family(if cfg!(windows) {
                                "Consolas"
                            } else {
                                "DejaVu Sans Mono"
                            })
                            .text_size(px(12.))
                            .whitespace_normal()
                            .child(value.to_owned()),
                    );
                }
            } else {
                panel = panel.child(hint(
                    "无法安全拆分原始审核 JSON；仅展示完整原文，不生成猜测的差异。",
                ));
            }
            panel = panel.child(hint("完整审核 JSON（权威原文）")).child(
                div()
                    .id("strict-result-review-json")
                    .max_h(px(190.))
                    .overflow_y_scroll()
                    .overflow_x_scroll()
                    .p_2()
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(0xf6f8fb))
                    .font_family(if cfg!(windows) {
                        "Consolas"
                    } else {
                        "DejaVu Sans Mono"
                    })
                    .text_size(px(12.))
                    .whitespace_normal()
                    .child(receipt.json().to_owned()),
            );
        }
        Some(panel)
    }
    fn review_card(&self, cx: &Context<Self>) -> Option<Div> {
        let r = self.review.as_ref()?;
        let serial = r.serial;
        let pending = self.answered_serial == Some(serial);
        let write = r.tool == "write";
        let edit = r.tool == "strict_edit";
        let enabled = self.phase == Phase::Busy && !pending;
        let allow =
            r.allow && (!(write || edit) || self.reviewed_serial == Some(serial)) && enabled;
        let mut panel = card()
            .border_color(rgb(0xf59e0b))
            .child(
                row()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if edit {
                        "精确文字编辑审批 · v3 实验"
                    } else if write {
                        "文件写入审批"
                    } else {
                        "文件读取审批"
                    }))
                    .child(hint("一次性 · 默认不允许")),
            )
            .child(hint(
                "此决定绑定当前运行时所发出的确切文件调用，不授权后续操作。",
            ))
            .child(
                div()
                    .text_size(px(13.))
                    .whitespace_normal()
                    .child(format!("项目内相对路径：{}", r.path)),
            );
        if edit {
            if let Some(sha) = &r.edit_expected_sha {
                panel = panel.child(hint(format!("修改前 SHA-256：{sha}")));
            }
            if let Some(p) = &r.edit_preview {
                panel = panel.child(hint(format!(
                    "预测修改后 SHA-256：{}（{} → {} 字节）",
                    p.after_sha256, p.before_bytes, p.after_bytes
                )));
            } else {
                panel = panel.child(hint(
                    "没有匹配的最新已审批读取凭据，或文本非唯一/格式不符；只可拒绝。",
                ));
            }
            if let Some(body) = &r.content {
                panel = panel.child(hint("完整不可变 JSON：old_text 与 new_text；Unicode、不可见字符和空格以 JSON 转义显示。滚动查看全部，不会截断后批准。"))
                    .child(div().id(("strict-edit-full-json",serial)).max_h(px(190.)).overflow_y_scroll().overflow_x_scroll().p_2().border_1().border_color(rgb(LINE)).bg(rgb(0xf6f8fb)).font_family(if cfg!(windows){"Consolas"}else{"DejaVu Sans Mono"}).text_size(px(12.)).whitespace_normal().child(body.clone()))
                    .when(r.allow, |d| d.child(button(cx,"strict-reviewed",if self.reviewed_serial==Some(serial){"✓ 已核对完整编辑（点击取消）"}else{"确认已核对完整 JSON 和 SHA-256"},false,enabled,move|s,_,cx|s.acknowledge(serial,cx))));
            } else {
                panel = panel.child(hint("不能完整显示审批内容；只可拒绝。"));
            }
        } else if write {
            panel = panel.child(hint(format!(
                "完整拟写入内容：{} UTF-8 字节；不是与原文件的差异比较。",
                r.bytes
            )));
            if let Some(body) = &r.content {
                panel=panel.child(div().id(("strict-full-content",serial)).max_h(px(178.)).overflow_y_scroll().p_2().border_1().border_color(rgb(LINE)).bg(rgb(0xf6f8fb)).font_family(if cfg!(windows){"Consolas"}else{"DejaVu Sans Mono"}).text_size(px(12.)).whitespace_normal().child(if body.is_empty(){"（空文件）".to_owned()}else{body.clone()}))
                    .child(hint("空格显示 ·（原有 · 会转义）；控制/不可见字符显示为转义；反斜线双写，换行显示为标记及换行。滚动查看完整内容；现有文件可能被覆写。"))
                    .child(button(cx,"strict-reviewed",if self.reviewed_serial==Some(serial){"✓ 已核对完整内容（点击取消）"}else{"确认已核对全部写入内容"},false,enabled,move|s,_,cx|s.acknowledge(serial,cx)));
            } else {
                panel = panel.child(hint(
                    "内容超出此原型可完整显示并审核的范围；只可以拒绝，不允许截断后批准。",
                ));
            }
        }
        panel = panel.child(
            row()
                .flex_wrap()
                .child(button(
                    cx,
                    "strict-deny",
                    "拒绝",
                    false,
                    enabled,
                    move |s, _, cx| s.answer(serial, false, cx),
                ))
                .child(button(
                    cx,
                    "strict-approve",
                    "只允许这一次",
                    true,
                    allow,
                    move |s, _, cx| s.answer(serial, true, cx),
                )),
        );
        if pending {
            panel = panel.child(hint("正在传递一次性决定…"));
        }
        Some(panel)
    }
}
impl Render for Dialog {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let route = &self.route;
        let (context, output) = route.selection.model_limits();
        let mut body=col().size_full().min_h_0().bg(rgb(0xffffff)).p_4().gap_3().text_size(px(14.)).text_color(rgb(INK))
            .child(row().justify_between().child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(20.)).child("独立严格对话")).child(hint(self.phase.label())))
            .child(card().bg(rgb(0xf6f8fb))
                .child(hint(format!("项目：{}",route.project.display())))
                .child(hint(format!("目标：{}/{} · {}",route.selection.provider(),route.selection.model_id(),route.selection.base_url())))
                .child(hint(format!("配置 ID：{} · 上下文 {} / 输出 {} Token",route.profile,context,output)))
                .child(hint(if route.exact_edit { "独立 v3 实验：仅项目内 read/write/strict_edit，逐次审批；无命令、MCP、Skills、扩展、附件、OAuth 或普通 OMP 回退。不迁移 v2；不是操作系统沙箱。" } else { "仅项目内 read/write、逐次审批；无命令、MCP、Skills、附件、 OAuth 或普通 OMP 回退。不是操作系统沙箱。" })))
            .when(self.synthetic,|d|d.child(hint("合成测试会话 · 不使用真实账号或外部模型")))
            .when(self.phase == Phase::Starting, |d| d.child(hint("后台正在逐次核验固定运行时文件、专用配置、加密凭据库和连接状态；较大运行时可能需要一段时间。此时不会发送模型请求，可取消连接。")))
            .when_some(self.session.clone(),|d,id|d.child(hint(format!("当前原生会话 ID：{id}（此窗口不提供重启历史恢复）"))));
        if self.phase == Phase::Review {
            return body.child(card().child(div().font_weight(FontWeight::SEMIBOLD).child("确认启动此配置的独立会话"))
                .child(hint("启动将核验相同专用配置、项目、模型地址及已存在加密 vault。输入任务和批准的文件内容可能发送至上述模型地址；不要输入密码或 API Key。不会改用普通会话。"))
                .child(hint("批准写入可能覆盖项目现有文件；此原型未提供快照回滚。请勿同时在其他会话或编辑器修改同一文件。"))
                .when(route.exact_edit, |d|d.child(hint("独立 v3 实验；必须逐次核验完整 old_text/new_text 与读取所得 SHA，不能改变其他模式的配置。")))
                .child(button(cx,"strict-start",if route.exact_edit {"确认启动独立 v3 编辑试验"}else{"启动严格对话"},true,true,|s,w,cx|s.start(w,cx))));
        }
        let mut history = col().gap_3();
        if self.omitted > 0 {
            history = history.child(hint(format!(
                "较早 {} 条已从此窗口显示移除；不是运行时上下文压缩。",
                self.omitted
            )));
        }
        if self.rows.is_empty() && self.partial.is_empty() {
            history = history.child(hint("在下方输入纯文本任务。只有明确发送才调用模型。"));
        }
        for r in &self.rows {
            history = history.child(
                card()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(r.title),
                    )
                    .child(div().whitespace_normal().child(r.text.clone())),
            );
        }
        if !self.partial.is_empty() {
            history = history.child(
                card()
                    .child(hint("OMP · 正在输出"))
                    .child(div().whitespace_normal().child(self.partial.clone())),
            );
        }
        if let Some(review) = self.review_card(cx) {
            history = history.child(review);
        }
        if let Some(review) = self.confirmed_edit_review_card(cx) {
            history = history.child(review);
        }
        body = body
            .child(
                row()
                    .justify_between()
                    .child(hint("本窗口只在内存中显示；不写入普通会话历史。"))
                    .child(button(
                        cx,
                        "strict-follow",
                        if self.follow {
                            "自动跟随 ✓"
                        } else {
                            "自动跟随"
                        },
                        false,
                        true,
                        |s, _, cx| {
                            s.follow = !s.follow;
                            if s.follow {
                                s.scroll.scroll_to_bottom();
                            }
                            cx.notify();
                        },
                    )),
            )
            .child(
                div()
                    .id("strict-chat-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(history),
            );
        if self.review.is_some() {
            body = body.child(
                row()
                    .justify_between()
                    .child(hint("等待一次性文件审批 · 不会自动允许").text_color(rgb(0xb45309)))
                    .child(button(
                        cx,
                        "strict-approval-jump",
                        "查看审批",
                        false,
                        true,
                        |s, _, cx| {
                            s.scroll.scroll_to_bottom();
                            cx.notify();
                        },
                    )),
            );
        }
        if let Some(error) = self.error_hint {
            body = body.child(hint(error).text_color(rgb(0xdc2626)));
        }
        let show_input = matches!(self.phase, Phase::Ready | Phase::Sending)
            || !self.prompt.read(cx).value().is_empty();
        body = body.child(
            col()
                .key_context("StudioPrompt")
                .on_action(cx.listener(|s, _: &SendPrompt, w, cx| s.submit(w, cx)))
                .on_action(cx.listener(|s, _: &ComposerNewline, w, cx| {
                    if s.phase == Phase::Ready {
                        composer_keys::newline(&s.prompt, w, cx);
                    }
                }))
                .when(show_input, |d| {
                    d.child(Input::new(&self.prompt).disabled(self.phase != Phase::Ready))
                })
                .child(
                    row()
                        .flex_wrap()
                        .child(button(
                            cx,
                            "strict-send",
                            "发送任务",
                            true,
                            self.phase == Phase::Ready,
                            |s, w, cx| s.submit(w, cx),
                        ))
                        .child(button(
                            cx,
                            "strict-stop",
                            "停止并断开",
                            false,
                            matches!(self.phase, Phase::Busy | Phase::Sending),
                            |s, _, cx| s.stop(cx),
                        ))
                        .child(button(
                            cx,
                            "strict-close",
                            "结束会话",
                            false,
                            self.phase == Phase::Ready,
                            |s, _, cx| s.close(cx),
                        ))
                        .child(button(
                            cx,
                            "strict-disconnect",
                            "取消连接",
                            false,
                            matches!(
                                self.phase,
                                Phase::Starting
                                    | Phase::Sending
                                    | Phase::Busy
                                    | Phase::Stopping
                                    | Phase::Closing
                            ),
                            |s, _, cx| s.disconnect(cx),
                        )),
                )
                .child(hint(
                    "Enter 发送 · Shift+Enter 换行；关闭窗口会取消连接，未知操作不自动重试。",
                )),
        );
        body
    }
}

#[cfg(test)]
mod tests {
    use super::{Phase, Route, UiEvent, available, display_text, escape_text, message_event};
    use crate::rpc::strict_runtime::Selection;
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn strict_session_ui_gate_and_display_boundary() {
        assert!(!available());
        let selection = Selection::new(
            "studio",
            "test",
            "https://fixture.example.invalid/v1",
            131072,
            1024,
        )
        .unwrap();
        let mut route = Route {
            studio: PathBuf::from("/fixture/studio"),
            project: PathBuf::from("/fixture/project"),
            profile: "a".repeat(64),
            selection,
            exact_edit: false,
        };
        if cfg!(unix) {
            assert!(route.valid());
        }
        route.profile = "../ordinary".into();
        assert!(!route.valid());
        assert_eq!(
            escape_text("你好\r\n\t\\\u{202e}", true),
            "你好\\u{d}\\n\n\\u{9}\\\\\\u{202e}"
        );
        assert_eq!(display_text("example\\path"), "example\\path");
        assert_eq!(escape_text(" a· ", true), "·a\\u{b7}·");
        assert!(display_text(&"界".repeat(30000)).contains("显示截短"));
        assert!(
            matches!(message_event(json!({"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"stream"}})),Some(UiEvent::TextDelta(t)) if t=="stream")
        );
        assert!(
            matches!(message_event(json!({"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"real text"},{"type":"toolCall","name":"read","arguments":{"secret":"not displayed"}},{"type":"thinking","thinking":"not displayed"}]}})),Some(UiEvent::TextEnd(t)) if t=="real text")
        );
        assert!(message_event(json!({"type":"message_end","message":{"role":"toolResult","content":"not displayed"}})).is_none());
        assert_eq!(Phase::Ready.label(), "已核验 · 可以发送");
    }
}

#[cfg(all(test, unix, target_os = "linux"))]
mod native_fixture_tests {
    use super::{Dialog, Phase, Route, open_inner};
    use crate::rpc::strict_runtime::{GuiFixture, Selection};
    use crate::{StudioAssets, composer_keys};
    use anyhow::{Result, ensure};
    use gpui::{
        AnyWindowHandle, Application, AsyncApp, Entity, EntityInputHandler, Keystroke, Timer,
    };
    use gpui_component::{Theme, ThemeMode};
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    async fn wait_for(
        handle: AnyWindowHandle,
        dialog: &Entity<Dialog>,
        cx: &mut AsyncApp,
        check: impl Fn(&Dialog) -> bool,
    ) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            Timer::after(Duration::from_millis(120)).await;
            let (done, phase) = handle.update(cx, |_, _, cx| {
                let d = dialog.read(cx);
                (check(d), d.phase)
            })?;
            if done {
                return Ok(());
            }
            ensure!(
                !matches!(phase, Phase::Failed(_)),
                "native restricted session failed: {}",
                phase.label()
            );
            ensure!(
                Instant::now() < deadline,
                "native restricted session stage timed out: {}",
                phase.label()
            );
        }
    }
    #[test]
    #[ignore = "requires native Linux GUI with isolated synthetic Python fixture; no real model/vault"]
    fn actual_native_strict_session_ui_read_write_and_deny() {
        let fixture = Arc::new(GuiFixture::new());
        let project = fixture.project().to_path_buf();
        let studio = project.parent().unwrap().join("studio");
        let selection = Selection::new(
            "studio",
            "test",
            "https://fixture.example.invalid/v1",
            131072,
            1024,
        )
        .unwrap();
        let review = fixture
            .manager()
            .unwrap()
            .plan_fresh(&project, selection.clone())
            .unwrap();
        let id = review.profile_id().to_owned();
        let mut entry = review
            .confirm_bootstrap()
            .unwrap()
            .review_import()
            .unwrap()
            .confirm();
        assert!(entry.push("synthetic-fixture-KEY-not-real"));
        drop(entry.submit().unwrap());
        assert!(fixture.imported_once());
        let route = Route {
            studio,
            project: project.clone(),
            profile: id.clone(),
            selection: selection.clone(),
            exact_edit: false,
        };
        let check = Arc::new(AtomicBool::new(false));
        let finished = check.clone();
        Application::new().with_assets(StudioAssets).run(move|cx|{
            gpui_component::init(cx);composer_keys::bind(cx);
            Theme::change(ThemeMode::Light,None,cx);
            let lease=fixture.clone();let p=project.clone();let profile=id.clone();let selected=selection.clone();
            let (handle,dialog)=open_inner(route,true,Box::new(move||{
                let session=lease.manager()?.open_existing(&profile,&p,&selected)?.start_new_session()?;
                // Fixture root is also owned by the running native test.
                Ok(session)
            }),cx).unwrap();
            cx.activate(true);
            cx.spawn(async move|cx|{
                Timer::after(Duration::from_millis(400)).await;
                let result=async{
                    handle.update(cx,|_,w,cx|dialog.update(cx,|d,cx|->Result<()>{
                        ensure!(d.phase==Phase::Review&&d.channel.is_none()&&d.session.is_none(),"worker started before explicit consent");
                        d.start(w,cx);
                        Ok(())
                    }))??;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Ready&&d.session.is_some()).await?;
                    handle.update(cx,|_,w,_|w.activate_window())?;
                    Timer::after(Duration::from_millis(650)).await;
                    handle.update(cx,|_,w,cx|dialog.update(cx,|d,cx|->Result<()>{
                        let field=d.prompt.clone();
                        field.update(cx,|input,cx|{
                            input.focus(w,cx);
                            EntityInputHandler::replace_and_mark_text_in_range(input,Some(0..0),"候选🙂",None,w,cx);
                        });
                        d.submit(w,cx);
                        ensure!(d.phase==Phase::Ready&&d.rows.is_empty(),"marked direct send");
                        cx.notify();Ok(())
                    }))??;
                    Timer::after(Duration::from_millis(180)).await;
                    handle.update(cx,|_,w,cx|->Result<()>{ensure!(composer_keys::is_composing(&dialog.read(cx).prompt.clone(),w,cx),"synthetic marked range lost before key dispatch");Ok(())})??;
                    handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("enter").unwrap(),cx))?;
                    Timer::after(Duration::from_millis(180)).await;
                    handle.update(cx,|_,w,cx|dialog.update(cx,|d,cx|->Result<()>{
                        ensure!(d.phase==Phase::Ready&&d.rows.is_empty(),"marked keyboard send unexpectedly changed session");
                        ensure!(composer_keys::is_composing(&d.prompt,w,cx),"marked range lost after keyboard dispatch");
                        d.prompt.update(cx,|input,cx|{EntityInputHandler::replace_text_in_range(input,None,"read source",w,cx);input.focus(w,cx);});
                        cx.notify();Ok(())
                    }))??;
                    Timer::after(Duration::from_millis(150)).await;
                    handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("enter").unwrap(),cx))?;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Busy&&d.review.is_some()).await?;
                    Timer::after(Duration::from_millis(650)).await;
                    handle.update(cx,|_,_,cx|dialog.update(cx,|d,cx|->Result<()>{
                        let r=d.review.as_ref().unwrap();
                        ensure!(r.tool=="read"&&r.path=="source.txt"&&r.content.is_none()&&r.allow,"actual linked read display mismatch");
                        ensure!(d.prompt.read(cx).value().is_empty(),"accepted prompt not cleared");
                        ensure!(d.stream_events>0&&d.rows.iter().any(|row|row.title=="OMP"&&row.text=="Fixture stream."),"synthetic real typed message stream not displayed");
                        let serial=r.serial;
                        d.answer(serial+1,true,cx);
                        ensure!(d.answered_serial.is_none(),"wrong review ID consumed");
                        d.answer(serial,true,cx);
                        Ok(())
                    }))??;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Ready&&d.review.is_none()).await?;
                    ensure!(std::fs::read_to_string(project.join("source.txt"))?=="read only fixture");
                    handle.update(cx,|_,w,cx|dialog.update(cx,|d,cx|{
                        d.prompt.update(cx,|input,cx|{input.set_value("write denied",w,cx);input.focus(w,cx);});
                        d.submit(w,cx);
                    }))?;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Busy&&d.review.is_some()).await?;
                    Timer::after(Duration::from_millis(650)).await;
                    handle.update(cx,|_,w,_|w.resize(gpui::size(gpui::px(620.),gpui::px(600.))))?;
                    Timer::after(Duration::from_millis(650)).await;
                    handle.update(cx,|_,w,cx|dialog.update(cx,|d,cx|{d.scroll.scroll_to_bottom();cx.notify();let _=w;}))?;
                    Timer::after(Duration::from_millis(600)).await;
                    handle.update(cx,|_,w,_|w.resize(gpui::size(gpui::px(860.),gpui::px(740.))))?;
                    Timer::after(Duration::from_millis(500)).await;
                    let denied=handle.update(cx,|_,_,cx|dialog.update(cx,|d,cx|->Result<u64>{
                        let r=d.review.as_ref().unwrap();
                        ensure!(r.tool=="write"&&r.path=="out.txt"&&r.content.as_deref()==Some("synthetic·edited")&&r.bytes==16&&r.allow,"actual full write display mismatch");
                        let serial=r.serial;
                        d.answer(serial,true,cx);
                        ensure!(d.answered_serial.is_none(),"unchecked write review was accepted");
                        d.answer(serial,false,cx);
                        Ok(serial)
                    }))??;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Ready&&d.review.is_none()).await?;
                    ensure!(!project.join("out.txt").exists(),"explicit denial wrote file");
                    handle.update(cx,|_,w,cx|dialog.update(cx,|d,cx|{
                        d.prompt.update(cx,|input,cx|{input.set_value("write approved",w,cx);input.focus(w,cx);});
                        d.submit(w,cx);
                    }))?;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Busy&&d.review.is_some()).await?;
                    Timer::after(Duration::from_millis(650)).await;
                    handle.update(cx,|_,_,cx|dialog.update(cx,|d,cx|->Result<()>{
                        let serial=d.review.as_ref().unwrap().serial;
                        ensure!(serial!=denied,"replayed UI approval serial");
                        d.acknowledge(denied,cx);
                        d.answer(denied,true,cx);
                        ensure!(d.reviewed_serial.is_none()&&d.answered_serial.is_none(),"stale decision accepted");
                        d.acknowledge(serial,cx);
                        ensure!(d.reviewed_serial==Some(serial),"exact write was not acknowledged");
                        d.answer(serial,true,cx);
                        Ok(())
                    }))??;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Ready&&d.review.is_none()).await?;
                    ensure!(std::fs::read_to_string(project.join("out.txt"))?=="synthetic edited","approved write absent");
                    handle.update(cx,|_,_,cx|dialog.update(cx,|d,cx|d.close(cx)))?;
                    wait_for(handle,&dialog,cx,|d|d.phase==Phase::Closed).await?;
                    drop(fixture.manager().map_err(|e|anyhow::anyhow!(e.label()))?.open_existing(&id,&project,&selection).map_err(|e|anyhow::anyhow!(e.label()))?);
                    ensure!(fixture.imported_once(),"profile not preserved or synthetic credential exposed");
                    // Reopen the same synthetic profile in a new actual window.
                    // No native resume API: a fresh session gets its own UUID.
                    let studio=project.parent().unwrap().join("studio");
                    let scenario=studio.join("strict-managed-v1").join("profiles").join(&id).join("agent").join("fixture-scenario");
                    std::fs::write(&scenario,"missing-ack")?;
                    let p=project.clone();let pid=id.clone();let selected=selection.clone();let lease=fixture.clone();
                    let route=Route{studio:studio.clone(),project:project.clone(),profile:id.clone(),selection:selection.clone(),exact_edit:false};
                    let (second,second_dialog)=cx.update(|cx|open_inner(route,true,Box::new(move||lease.manager()?.open_existing(&pid,&p,&selected)?.start_new_session()),cx))??;
                    handle.update(cx,|_,w,_|w.remove_window())?;
                    Timer::after(Duration::from_millis(350)).await;
                    second.update(cx,|_,w,cx|second_dialog.update(cx,|d,cx|d.start(w,cx)))?;
                    wait_for(second,&second_dialog,cx,|d|d.phase==Phase::Ready).await?;
                    second.update(cx,|_,w,cx|second_dialog.update(cx,|d,cx|{
                        d.prompt.update(cx,|input,cx|input.set_value("read unacknowledged",w,cx));
                        d.submit(w,cx);
                    }))?;
                    wait_for(second,&second_dialog,cx,|d|matches!(d.phase,Phase::Failed(_))).await?;
                    second.update(cx,|_,_,cx|->Result<()>{
                        let d=second_dialog.read(cx);
                        ensure!(d.prompt.read(cx).value().as_ref()=="read unacknowledged"&&d.rows.iter().any(|row|row.title=="未确认的输入（未自动重试）")&&!d.rows.iter().any(|row|row.title=="你"),"pipe-write cleared or mislabeled unacknowledged prompt");
                        Ok(())
                    })??;
                    std::fs::remove_file(&scenario)?;
                    std::fs::remove_file(project.join("out.txt"))?;
                    let p=project.clone();let pid=id.clone();let selected=selection.clone();let lease=fixture.clone();
                    let route=Route{studio,project:project.clone(),profile:id.clone(),selection:selection.clone(),exact_edit:false};
                    let (third,third_dialog)=cx.update(|cx|open_inner(route,true,Box::new(move||lease.manager()?.open_existing(&pid,&p,&selected)?.start_new_session()),cx))??;
                    second.update(cx,|_,w,_|w.remove_window())?;
                    Timer::after(Duration::from_millis(350)).await;
                    third.update(cx,|_,w,cx|third_dialog.update(cx,|d,cx|d.start(w,cx)))?;
                    wait_for(third,&third_dialog,cx,|d|d.phase==Phase::Ready).await?;
                    third.update(cx,|_,w,cx|third_dialog.update(cx,|d,cx|{
                        d.prompt.update(cx,|input,cx|input.set_value("write stop",w,cx));
                        d.submit(w,cx);
                    }))?;
                    wait_for(third,&third_dialog,cx,|d|d.phase==Phase::Busy&&d.review.is_some()).await?;
                    third.update(cx,|_,_,cx|third_dialog.update(cx,|d,cx|d.stop(cx)))?;
                    wait_for(third,&third_dialog,cx,|d|d.phase==Phase::Closed).await?;
                    ensure!(!project.join("out.txt").exists(),"stop while pending mutated file");
                    ensure!(fixture.imported_once(),"synthetic profile changed during stop or failed receipt");
                    println!("Native strict Studio window: reviewed startup, IME-safe send, linked read approval, denied write, acknowledged exact write, stale review rejection, normal close/profile lease, unacknowledged draft preserved, stop during pending approval verified.");

                    Ok::<(),anyhow::Error>(())
                }.await;
                match result{Ok(())=>finished.store(true,Ordering::Release),Err(e)=>eprintln!("{e:#}")}
                let _=cx.update(|cx|cx.quit());
            }).detach();
        });
        assert!(
            check.load(Ordering::Acquire),
            "native strict session UI proof failed"
        );
    }
}

#[cfg(all(test, windows))]
type ButtonMarker = (bool, f32, f32, Instant);
#[cfg(all(test, windows))]
static BUTTON_MARKERS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<&'static str, ButtonMarker>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
#[cfg(all(test, windows))]
fn native_button_marker(id: &'static str, enabled: bool, x: f32, y: f32) {
    if let Ok(mut markers) = BUTTON_MARKERS.lock() {
        markers.insert(id, (enabled, x, y, Instant::now()));
    }
}
#[cfg(all(test, windows))]
async fn native_click(id: &'static str) -> anyhow::Result<()> {
    use anyhow::ensure;
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn PostMessageW(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    }
    Timer::after(Duration::from_millis(300)).await;
    let (enabled, x, y, at) = BUTTON_MARKERS
        .lock()
        .map_err(|_| anyhow!("button marker lock poisoned"))?
        .get(id)
        .copied()
        .ok_or_else(|| anyhow!("native control not painted: {id}"))?;
    ensure!(
        enabled
            && at.elapsed() < Duration::from_secs(15)
            && x > 0.
            && y > 0.
            && x < 32768.
            && y < 32768.,
        "native control marker invalid: {id}"
    );
    let title: Vec<u16> = "OMP Studio · 独立严格对话"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let lparam = (u32::from(x.round() as u16) | (u32::from(y.round() as u16) << 16)) as isize;
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        ensure!(!hwnd.is_null(), "native strict session HWND missing");
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        ensure!(
            pid == std::process::id(),
            "native strict HWND not owned by probe"
        );
        ensure!(
            PostMessageW(hwnd, 0x0200, 0, lparam) != 0,
            "native move failed"
        );
        ensure!(
            PostMessageW(hwnd, 0x0201, 1, lparam) != 0,
            "native click down failed"
        );
        ensure!(
            PostMessageW(hwnd, 0x0202, 0, lparam) != 0,
            "native click up failed"
        );
    }
    Ok(())
}

/// The hosted-only integration driver uses the actual root created by the
/// onboarding receipt's test-only launch link. Credentials and native
/// Runtime construction remain in the separately guarded fixture factory.
#[cfg(all(test, windows))]
pub(crate) async fn verify_hosted_session_window(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
    project: PathBuf,
    expect_empty: bool,
    revoke: impl FnOnce() -> anyhow::Result<()> + Send + 'static,
) -> anyhow::Result<()> {
    use anyhow::{Context as _, ensure};
    let dialog = handle.update(cx, |root, _, cx| -> anyhow::Result<Entity<Dialog>> {
        let root = root
            .downcast::<Root>()
            .map_err(|_| anyhow!("strict window root mismatch"))?;
        root.read(cx)
            .view()
            .clone()
            .downcast::<Dialog>()
            .map_err(|_| anyhow!("strict native dialog mismatch"))
    })??;
    async fn wait_for(
        handle: AnyWindowHandle,
        dialog: &Entity<Dialog>,
        cx: &mut AsyncApp,
        check: impl Fn(&Dialog) -> bool,
    ) -> anyhow::Result<()> {
        wait_for_until(handle, dialog, cx, Duration::from_secs(65), check).await
    }
    async fn wait_for_until(
        handle: AnyWindowHandle,
        dialog: &Entity<Dialog>,
        cx: &mut AsyncApp,
        timeout: Duration,
        check: impl Fn(&Dialog) -> bool,
    ) -> anyhow::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            Timer::after(Duration::from_millis(120)).await;
            let (done, phase) = handle.update(cx, |_, _, cx| {
                let d = dialog.read(cx);
                (check(d), d.phase)
            })?;
            if done {
                return Ok(());
            }
            ensure!(
                !matches!(phase, Phase::Failed(_)),
                "strict hosted stage failed: {} ({phase:?})",
                phase.label()
            );
            ensure!(
                Instant::now() < deadline,
                "strict hosted stage timed out: {}",
                phase.label()
            );
        }
    }
    async fn prompt(
        handle: AnyWindowHandle,
        dialog: &Entity<Dialog>,
        cx: &mut AsyncApp,
        task: &str,
    ) -> anyhow::Result<()> {
        let task = task.to_owned();
        handle.update(cx, |_, w, cx| {
            dialog.update(cx, |d, cx| -> anyhow::Result<()> {
                ensure!(d.phase == Phase::Ready, "strict session is not idle");
                d.prompt.update(cx, |input, cx| {
                    input.set_value(task, w, cx);
                    input.focus(w, cx);
                });
                cx.notify();
                Ok(())
            })
        })??;
        Timer::after(Duration::from_millis(180)).await;
        handle.update(cx, |_, w, cx| {
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx)
        })?;
        Ok(())
    }
    Timer::after(Duration::from_millis(350)).await;
    handle.update(cx, |_, w, cx| {
        dialog.update(cx, |d, cx| -> anyhow::Result<()> {
            ensure!(
                d.synthetic && d.phase == Phase::Review && d.channel.is_none(),
                "worker ran before explicit session startup"
            );
            ensure!(d.route.project == project, "strict route project mismatch");
            let _ = w;
            let _ = cx;
            Ok(())
        })
    })??;
    native_click("strict-start").await?;
    // Two independently bounded native status calls, seven full PE hashes,
    // and the bounded RPC handshake can legitimately exceed 65s in a hosted
    // unoptimized debug binary. Do not change production deadlines.
    wait_for_until(handle, &dialog, cx, Duration::from_secs(210), |d| {
        d.phase == Phase::Ready && d.session.is_some()
    })
    .await?;
    println!("actual hosted native strict session startup attested");
    // Invalid literal command remains in the composer and must never become
    // a prompt at the synthetic local provider.
    prompt(handle, &dialog, cx, "@blocked-reference").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Ready && d.error_hint.is_some()
    })
    .await?;
    handle.update(cx, |_, _, cx| -> anyhow::Result<()> {
        let d = dialog.read(cx);
        ensure!(
            d.rows.is_empty() && d.prompt.read(cx).value().as_ref() == "@blocked-reference",
            "rejected prompt lost draft or entered history"
        );
        Ok(())
    })??;
    prompt(handle, &dialog, cx, "ADAPTER_TEXT").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Ready
            && d.rows
                .iter()
                .any(|r| r.title == "OMP" && r.text.contains("Bundled adapter text."))
    })
    .await?;
    handle.update(cx, |_, _, cx| -> anyhow::Result<()> {
        let d = dialog.read(cx);
        ensure!(
            d.stream_events > 0,
            "real strict streaming text delta absent"
        );
        ensure!(
            d.prompt.read(cx).value().is_empty(),
            "accepted prompt did not clear"
        );
        Ok(())
    })??;
    println!("actual hosted native strict text delta and final message verified");
    if expect_empty {
        prompt(handle, &dialog, cx, "ADAPTER_EMPTY").await?;
        wait_for(handle, &dialog, cx, |d| {
            d.phase == Phase::Ready && d.error_hint == Some(EMPTY_OUTPUT_HINT)
        })
        .await?;
        Timer::after(Duration::from_millis(400)).await;
        handle.update(cx, |_, _, cx| -> anyhow::Result<()> {
            let d = dialog.read(cx);
            ensure!(
                d.phase == Phase::Ready && d.error_hint == Some(EMPTY_OUTPUT_HINT),
                "empty-output warning lost or automatic retry started"
            );
            ensure!(
                d.rows
                    .iter()
                    .any(|r| r.title == "运行时" && r.text == EMPTY_OUTPUT_HINT),
                "typed empty-output warning absent"
            );
            Ok(())
        })??;
        println!(
            "actual native GUI empty-output warning persisted after settled; next prompt only explicit"
        );
        strict::record_windows_gui_session_phase("capture_empty_warning", None);
        Timer::after(Duration::from_secs(2)).await;
    }
    prompt(handle, &dialog, cx, "ADAPTER_READ").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Busy && d.review.is_some()
    })
    .await?;
    handle.update(cx, |_, _, cx| {
        dialog.update(cx, |d, cx| -> anyhow::Result<()> {
            let r = d.review.as_ref().context("missing linked read")?;
            ensure!(
                r.tool == "read" && r.path == "source.txt" && r.content.is_none() && r.allow,
                "read review mismatch"
            );
            let serial = r.serial;
            d.answer(serial + 1, true, cx);
            ensure!(d.answered_serial.is_none(), "wrong read serial accepted");
            Ok(())
        })
    })??;
    native_click("strict-approval-jump").await?;
    native_click("strict-approve").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Ready && d.review.is_none()
    })
    .await?;
    ensure!(std::fs::read_to_string(project.join("source.txt"))? == "Bundled fixture source.");
    prompt(handle, &dialog, cx, "ADAPTER_DENY").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Busy && d.review.is_some()
    })
    .await?;
    let denied = handle.update(cx, |_, _, cx| {
        dialog.update(cx, |d, cx| -> anyhow::Result<u64> {
            let r = d.review.as_ref().context("missing denied write")?;
            ensure!(
                r.tool == "write"
                    && r.path == "denied.txt"
                    && r.content.as_deref() == Some("Must·not·write·denied.")
                    && r.allow,
                "deny review mismatch"
            );
            let serial = r.serial;
            d.answer(serial, true, cx);
            ensure!(d.answered_serial.is_none(), "unchecked write accepted");
            Ok(serial)
        })
    })??;
    native_click("strict-approval-jump").await?;
    native_click("strict-deny").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Ready && d.review.is_none()
    })
    .await?;
    ensure!(
        !project.join("denied.txt").exists(),
        "denied write changed file"
    );
    prompt(handle, &dialog, cx, "ADAPTER_WRITE").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Busy && d.review.is_some()
    })
    .await?;
    handle.update(cx, |_, _, cx| {
        dialog.update(cx, |d, cx| -> anyhow::Result<()> {
            let r = d.review.as_ref().context("missing approved write")?;
            ensure!(
                r.tool == "write"
                    && r.path == "written.txt"
                    && r.content.as_deref() == Some("Bundled·adapter·write.\\n\n")
                    && r.bytes == "Bundled adapter write.\n".len()
                    && r.allow
                    && r.serial != denied,
                "exact approved write review mismatch"
            );
            let serial = r.serial;
            d.acknowledge(denied, cx);
            d.answer(denied, true, cx);
            ensure!(
                d.reviewed_serial.is_none() && d.answered_serial.is_none(),
                "stale decision accepted"
            );
            let _ = serial;
            Ok(())
        })
    })??;
    native_click("strict-approval-jump").await?;
    if expect_empty {
        strict::record_windows_gui_session_phase("capture_write_review", None);
        Timer::after(Duration::from_secs(2)).await;
    }
    native_click("strict-reviewed").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.review.is_some() && d.reviewed_serial == d.review.as_ref().map(|r| r.serial)
    })
    .await?;
    native_click("strict-approval-jump").await?;
    native_click("strict-approve").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Ready && d.review.is_none()
    })
    .await?;
    ensure!(
        std::fs::read_to_string(project.join("written.txt"))? == "Bundled adapter write.\n",
        "approved output mismatch"
    );
    println!(
        "actual hosted native strict linked read, denied write, exact acknowledged write verified"
    );
    if handle.update(cx, |_, _, cx| dialog.read(cx).route.exact_edit)? {
        const BEFORE: &str = "\u{feff}phase16 old\r\nsecond\r\n";
        const AFTER: &str = "\u{feff}phase16 new\r\nsecond\r\n";
        use sha2::{Digest, Sha256};
        let before_sha = format!("{:x}", Sha256::digest(BEFORE.as_bytes()));
        let after_sha = format!("{:x}", Sha256::digest(AFTER.as_bytes()));
        ensure!(std::fs::read(project.join("edit.txt"))? == BEFORE.as_bytes());
        // Read once per edit attempt. The verified receipt is consumed even
        // by a deny, and never re-used after an explicit edit decision.
        for (task, permit, approve) in [
            ("ADAPTER_EDIT_DENY", true, false),
            ("ADAPTER_EDIT_STALE", false, false),
            ("ADAPTER_EDIT_APPROVE", true, true),
        ] {
            prompt(handle, &dialog, cx, "ADAPTER_EDIT_READ").await?;
            wait_for(handle, &dialog, cx, |d| {
                d.phase == Phase::Busy && d.review.is_some()
            })
            .await?;
            handle.update(cx, |_, _, cx| -> anyhow::Result<()> {
                let d = dialog.read(cx);
                let r = d.review.as_ref().context("missing approved v3 read")?;
                ensure!(r.tool == "read" && r.path == "edit.txt" && r.allow);
                Ok(())
            })??;
            native_click("strict-approval-jump").await?;
            native_click("strict-approve").await?;
            wait_for(handle, &dialog, cx, |d| {
                d.phase == Phase::Ready && d.review.is_none()
            })
            .await?;
            prompt(handle, &dialog, cx, task).await?;
            wait_for(handle, &dialog, cx, |d| {
                d.phase == Phase::Busy && d.review.is_some()
            })
            .await?;
            handle.update(cx, |_, _, cx| {
                dialog.update(cx, |d, cx| -> anyhow::Result<()> {
                    let r = d.review.as_ref().context("missing exact edit review")?;
                    ensure!(r.tool == "strict_edit" && r.path == "edit.txt" && r.allow == permit);
                    let raw = r
                        .content
                        .as_ref()
                        .context("missing full immutable edit JSON")?;
                    let body: Value = serde_json::from_str(raw)?;
                    ensure!(body["old_text"] == "phase16 old" && body["new_text"] == "phase16 new");
                    ensure!(
                        body["expected_sha256"] == r.edit_expected_sha.as_deref().unwrap_or("")
                    );
                    if permit {
                        let p = r
                            .edit_preview
                            .as_ref()
                            .context("missing exact before/after SHA")?;
                        ensure!(
                            p.before_sha256 == before_sha
                                && p.after_sha256 == after_sha
                                && p.before_bytes == BEFORE.len()
                                && p.after_bytes == AFTER.len()
                        );
                    } else {
                        ensure!(r.edit_preview.is_none(), "stale SHA enabled preview");
                    }
                    let serial = r.serial;
                    d.answer(serial, true, cx);
                    ensure!(
                        d.answered_serial.is_none(),
                        "unreviewed edit approval accepted"
                    );
                    Ok(())
                })
            })??;
            native_click("strict-approval-jump").await?;
            if approve {
                strict::record_windows_gui_session_phase("capture_v3_edit_review", None);
                Timer::after(Duration::from_secs(2)).await;
                native_click("strict-reviewed").await?;
                wait_for(handle, &dialog, cx, |d| {
                    d.review.is_some() && d.reviewed_serial == d.review.as_ref().map(|r| r.serial)
                })
                .await?;
                native_click("strict-approval-jump").await?;
                native_click("strict-approve").await?;
            } else {
                native_click("strict-deny").await?;
            }
            wait_for(handle, &dialog, cx, |d| {
                d.phase == Phase::Ready && d.review.is_none()
            })
            .await?;
            if approve {
                ensure!(std::fs::read(project.join("edit.txt"))? == AFTER.as_bytes());
                handle.update(cx, |_, _, cx| -> anyhow::Result<()> {
                    let d = dialog.read(cx);
                    ensure!(
                        d.rows
                            .iter()
                            .any(|r| r.title == "精确编辑 · 已核验运行时结果"
                                && r.text.contains(&before_sha)
                                && r.text.contains(&after_sha)),
                        "verified exact-result SHA absent"
                    );
                    let receipt = d
                        .last_edit_review
                        .as_ref()
                        .context("missing successful GUI review receipt")?;
                    let preview = receipt.preview();
                    let body: Value = serde_json::from_str(receipt.json())?;
                    ensure!(
                        preview.before_sha256 == before_sha
                            && preview.after_sha256 == after_sha
                            && body["old_text"] == "phase16 old"
                            && body["new_text"] == "phase16 new"
                            && receipt.fragment_views()
                                == Some((r#""phase16\u0020old""#, r#""phase16\u0020new""#,))
                            && !d.show_edit_review,
                        "read-only receipt differs from exact approval or auto-reveals"
                    );
                    Ok(())
                })??;
                strict::record_windows_gui_session_phase("capture_v3_edit_result", None);
                Timer::after(Duration::from_secs(2)).await;
            } else {
                ensure!(
                    std::fs::read(project.join("edit.txt"))? == BEFORE.as_bytes(),
                    "denied/stale edit changed bytes"
                );
                ensure!(
                    handle.update(cx, |_, _, cx| dialog.read(cx).last_edit_review.is_none())?,
                    "denied/stale edit yielded a successful receipt"
                );
            }
        }
        println!(
            "actual hosted v3 full escaped JSON, exact approved before/after SHA, deny/stale/no replay and native edit result verified"
        );
    }
    prompt(handle, &dialog, cx, "ADAPTER_LOSS").await?;
    ensure!(
        handle.update(cx, |_, _, cx| dialog.read(cx).last_edit_review.is_none())?,
        "previous receipt retained after next task"
    );
    wait_for(handle, &dialog, cx, |d| {
        d.phase == Phase::Busy && d.review.is_some()
    })
    .await?;
    let revoke_result = cx
        .background_executor()
        .spawn(async move { revoke() })
        .await;
    revoke_result?;
    handle.update(cx, |_, _, cx| {
        dialog.update(cx, |d, cx| -> anyhow::Result<()> {
            let r = d.review.as_ref().context("missing vault loss write")?;
            ensure!(
                r.tool == "write"
                    && r.path == "lost.txt"
                    && r.content.as_deref() == Some("Never·write·after·vault·loss."),
                "loss review mismatch"
            );
            let _ = cx;
            Ok(())
        })
    })??;
    native_click("strict-approval-jump").await?;
    native_click("strict-reviewed").await?;
    wait_for(handle, &dialog, cx, |d| {
        d.review.is_some() && d.reviewed_serial == d.review.as_ref().map(|r| r.serial)
    })
    .await?;
    native_click("strict-approval-jump").await?;
    native_click("strict-approve").await?;
    wait_for(handle, &dialog, cx, |d| {
        matches!(d.phase, Phase::Ready | Phase::Closed | Phase::Failed(_))
    })
    .await?;
    ensure!(
        !project.join("lost.txt").exists(),
        "vault loss permitted file modification"
    );
    let ready = handle.update(cx, |_, _, cx| dialog.read(cx).phase == Phase::Ready)?;
    if ready {
        prompt(handle, &dialog, cx, "ADAPTER_POST_LOSS").await?;
        wait_for(handle, &dialog, cx, |d| {
            matches!(d.phase, Phase::Closed | Phase::Failed(_))
        })
        .await?;
    }
    ensure!(
        !project.join("lost.txt").exists(),
        "post-loss retry mutated file"
    );
    println!("actual hosted native strict vault loss/no fallback/no write verified");
    if expect_empty {
        strict::record_windows_gui_session_phase("capture_vault_loss", None);
        Timer::after(Duration::from_secs(2)).await;
    }
    Ok(())
}
