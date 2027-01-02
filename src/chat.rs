use super::*;
use chrono::Local;
use gpui_component::text::TextView;
mod agent_hub;
pub(crate) use agent_hub::HubView;
mod approval;
mod attachments;
pub(crate) mod completion;
pub(crate) mod composer;
pub(crate) mod references;
pub mod transcript;
use approval::{FieldKind, Form, FormOption};
use attachments::{
    ALL_DRAFT_BYTES, ALL_DRAFT_ITEMS, ATTACHMENT_COUNT, MAX_INBOUND_FRAME, MAX_SOURCE_BYTES,
    PROMPT_WIRE_LIMIT, Source, payload_mode,
};
pub use attachments::{Attachment, ReferenceOffer};
use transcript::{Pager, Position};

#[derive(Default)]
pub struct TranscriptView {
    pub timeline: Pager,
    search: Pager,
    search_index: transcript::SearchIndex,
    search_scroll: ScrollHandle,
}

/// Plain conversation runs OMP without project tools. Do not require a Git
/// repository or invalidate another tool session's snapshot for that mode.
/// Native slash/shell actions remain conservatively treated as mutating.
fn may_mutate_project(readonly: bool, prompt: &str) -> bool {
    !readonly || prompt.trim_start().starts_with(['/', '!'])
}

pub fn transcript_position(scroll: &ScrollHandle) -> Position {
    Position {
        offset: f32::from(scroll.offset().y.abs()),
        maximum: f32::from(scroll.max_offset().height.abs()),
    }
}

#[derive(Clone, Copy)]
enum TranscriptNavigation {
    Previous,
    Next,
    Latest,
}

/// These controls only change the viewport; they do not trigger a history write.
fn transcript_button(
    cx: &C,
    id: impl Into<String>,
    label: impl Into<String>,
    action: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    row()
        .id(SharedString::from(id.into()))
        .cursor_pointer()
        .rounded(px(8.))
        .px_2()
        .py_1()
        .border_1()
        .border_color(rgb(LINE))
        .bg(white())
        .text_color(rgb(BLUE))
        .text_size(px(12.))
        .whitespace_nowrap()
        .hover(|d| d.bg(rgb(TINT)))
        .child(label.into())
        .on_click(cx.listener(move |s, _, w, cx| {
            let result = action(s, w, cx);
            s.report(result);
            cx.notify();
        }))
}

impl Studio {
    /// Only normal, live-tail views follow runtime output. Search has its own
    /// independent handle, and old transcript pages remain fixed during work.
    pub fn follow_transcript(&mut self, i: usize) -> bool {
        self.session == Some(i)
            && self.page == Chat
            && self.chat_panel != Some(ChatPanel::Search)
            && self
                .transcripts
                .entry(i)
                .or_default()
                .timeline
                .should_follow(transcript_position(&self.scroll))
    }

    pub fn correct_transcript_scroll(&mut self, cx: &App) -> bool {
        let Some(i) = self.session.filter(|_| self.page == Chat) else {
            return false;
        };
        let querying = self.chat_panel == Some(ChatPanel::Search)
            && !self.val("conversation_search", cx).trim().is_empty();
        let view = self.transcripts.entry(i).or_default();
        let (pager, scroll) = if querying {
            (&mut view.search, view.search_scroll.clone())
        } else {
            (&mut view.timeline, self.scroll.clone())
        };
        let position = transcript_position(&scroll);
        if pager.take_follow_correction(position) {
            scroll.scroll_to_bottom();
            true
        } else {
            false
        }
    }

    /// Call after changing an already-recorded message's searchable role/text.
    /// New appends are detected automatically; this updates only the suffix.
    pub fn invalidate_transcript_search(&mut self, i: usize, j: usize) {
        if let Some(view) = self.transcripts.get_mut(&i) {
            view.search_index.invalidate_from(j);
        }
    }

    fn return_to_live(&mut self, i: usize) {
        if self.session != Some(i) {
            return;
        }
        if self.chat_panel == Some(ChatPanel::Search) {
            self.chat_panel = None;
        }
        self.transcripts.entry(i).or_default().timeline.latest();
        self.scroll.scroll_to_bottom();
        if let Some(agent) = self.agents.get_mut(&i) {
            agent.state.unread = false;
        }
    }

    fn navigate_transcript(
        &mut self,
        i: usize,
        search: bool,
        action: TranscriptNavigation,
        total: usize,
    ) -> Result<()> {
        ensure!(self.session == Some(i), "会话已改变");
        let state = self.transcripts.entry(i).or_default();
        let (pager, scroll) = if search {
            (&mut state.search, state.search_scroll.clone())
        } else {
            (&mut state.timeline, self.scroll.clone())
        };
        let total = if search {
            total
        } else {
            self.store.sessions[i].messages.len()
        };
        match action {
            TranscriptNavigation::Previous => {
                pager.previous();
                scroll.set_offset(point(px(0.), px(0.)));
            }
            TranscriptNavigation::Next => {
                pager.next(total);
                scroll.set_offset(point(px(0.), px(0.)));
            }
            TranscriptNavigation::Latest => {
                pager.latest();
                scroll.scroll_to_bottom();
                if !search && let Some(agent) = self.agents.get_mut(&i) {
                    agent.state.unread = false;
                }
            }
        }
        Ok(())
    }

    fn locate_transcript_message(&mut self, i: usize, j: usize) -> Result<()> {
        ensure!(self.session == Some(i), "会话已改变");
        let total = self.store.sessions[i].messages.len();
        let offset = self
            .transcripts
            .entry(i)
            .or_default()
            .timeline
            .reveal(j, total)
            .context("找不到原消息")?;
        self.chat_panel = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.scroll.scroll_to_top_of_item(offset);
        Ok(())
    }

    fn transcript_navigation(
        &self,
        i: usize,
        searching: bool,
        range: std::ops::Range<usize>,
        total: usize,
        tail: bool,
        following: bool,
        cx: &C,
    ) -> Div {
        let first = if range.is_empty() { 0 } else { range.start + 1 };
        let label = if searching { "匹配消息" } else { "消息" };
        row()
            .gap_2()
            .flex_wrap()
            .px_1()
            .child(hint(format!(
                "显示 {first}–{} / {total} 条{label}",
                range.end
            )))
            .child(spacer())
            .when(range.start > 0, |d| {
                d.child(transcript_button(
                    cx,
                    "transcript-older",
                    "更早消息",
                    move |s, _, _| {
                        s.navigate_transcript(i, searching, TranscriptNavigation::Previous, total)
                    },
                ))
            })
            .when(range.end < total, |d| {
                d.child(transcript_button(
                    cx,
                    "transcript-newer",
                    "更新消息",
                    move |s, _, _| {
                        s.navigate_transcript(i, searching, TranscriptNavigation::Next, total)
                    },
                ))
            })
            .when(!tail || !following, |d| {
                d.child(transcript_button(
                    cx,
                    "transcript-latest",
                    if searching {
                        "最新匹配".into()
                    } else if range.end < total {
                        format!("回到最新 · {} 条新消息", total - range.end)
                    } else {
                        "回到最新".into()
                    },
                    move |s, _, _| {
                        s.navigate_transcript(i, searching, TranscriptNavigation::Latest, total)
                    },
                ))
            })
            .when(searching, |d| {
                d.child(transcript_button(
                    cx,
                    "transcript-live",
                    "返回实时对话",
                    move |s, _, _| {
                        s.return_to_live(i);
                        Ok(())
                    },
                ))
            })
    }
}

/// Panels are local UI only; they never create or switch the OMP session UUID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatPanel {
    References,
    Prompts,
    Search,
    Context,
    ConfirmClear,
}

#[derive(Default)]
pub struct ReferenceSearch {
    generation: u64,
    query: String,
    running: bool,
    ready: bool,
    loading: bool,
    result: references::SearchResult,
    error: String,
    inline_token: Option<(String, completion::Context)>,
}
impl ReferenceSearch {
    fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.query.clear();
        self.ready = false;
        self.loading = false;
        self.result = references::SearchResult::default();
        self.error.clear();
        self.inline_token = None;
        // A previous worker may still be running; its generation is invalidated.
    }
}
fn message_matches(m: &data::Message, q: &str) -> bool {
    q.is_empty()
        || m.text.contains(q)
        || m.text.to_lowercase().contains(q)
        || m.role.to_lowercase().contains(q)
        || m.time.contains(q)
        || m.original_prompt
            .as_ref()
            .is_some_and(|p| p.to_lowercase().contains(q))
}
fn message_excerpt(text: &str, q: &str) -> String {
    let lower = text.to_lowercase();
    let wanted = lower.find(q).unwrap_or(0);
    let mut lower_offset = 0usize;
    let mut source = 0usize;
    for (idx, ch) in text.char_indices() {
        source = idx;
        lower_offset += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if lower_offset > wanted {
            break;
        }
    }
    let start = text.floor_char_boundary(source.saturating_sub(36));
    let mut snippet = text[start..]
        .chars()
        .map(|ch| if matches!(ch, '\r' | '\n') { ' ' } else { ch });
    let display = snippet.by_ref().take(145).collect::<String>();
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        display,
        if snippet.next().is_some() { "…" } else { "" }
    )
}
fn prompt_history(session: &data::Session, q: &str) -> Vec<(usize, String)> {
    let mut seen = HashSet::new();
    let mut entries = vec![];
    // Restrict to recorded user prompts and failed send attempts, never system,
    // assistant, approval, tool or hidden runtime content.
    for (i, m) in session.messages.iter().enumerate().rev() {
        if !matches!(m.role.as_str(), "你" | "发送失败") {
            continue;
        }
        let value = m
            .original_prompt
            .as_ref()
            .or_else(|| (m.role == "你").then_some(&m.text));
        let Some(value) = value.filter(|v| !v.trim().is_empty()) else {
            continue;
        };
        if !value.to_lowercase().contains(q) || !seen.insert(value.as_str()) {
            continue;
        }
        entries.push((i, value.to_owned()));
        if entries.len() >= 80 {
            break;
        }
    }
    entries
}

#[derive(Clone, Debug)]
struct AskQuestion {
    id: String,
    title: String,
    options: Vec<FormOption>,
    multi: bool,
}
enum ApprovalSpec {
    Value,
    Html(Form),
    Ask(Vec<AskQuestion>),
    Unsupported(String),
}
pub struct ApprovalDraft {
    binding: rpc::UiRequestBinding,
    spec: ApprovalSpec,
    inputs: HashMap<String, Field>,
    choices: HashMap<String, Vec<String>>,
    other: HashMap<String, Field>,
}
fn native_input<T: 'static>(
    w: &mut Window,
    cx: &mut Context<T>,
    initial: String,
    placeholder: String,
    multi: bool,
) -> Field {
    cx.new(|cx| {
        let field = InputState::new(w, cx)
            .default_value(initial)
            .placeholder(placeholder);
        if multi { field.auto_grow(3, 8) } else { field }
    })
}
fn parse_ask(q: &V) -> Result<Vec<AskQuestion>> {
    let questions = q["questions"].as_array().context("缺少问题列表")?;
    ensure!(
        !questions.is_empty() && questions.len() <= 32,
        "问题数量无效"
    );
    let mut ids = HashSet::new();
    questions
        .iter()
        .map(|q| {
            let id = q["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .context("问题编号无效")?;
            ensure!(ids.insert(id), "问题编号重复");
            let title = q["question"].as_str().context("问题内容无效")?;
            let options = q["options"].as_array().context("缺少选项")?;
            ensure!(options.len() <= 100, "选项过多");
            let mut labels = HashSet::new();
            let recommended = q["recommended"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok());
            let options = options
                .iter()
                .enumerate()
                .map(|(index, o)| {
                    let value = o["label"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .context("选项标签无效")?;
                    ensure!(labels.insert(value), "选项标签重复");
                    let desc = string(&o["description"]);
                    let preview = string(&o["preview"]);
                    let suggested = if recommended == Some(index) {
                        "OMP 建议（未自动选择）"
                    } else {
                        ""
                    };
                    let label = [value, desc, preview, suggested]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    Ok(FormOption {
                        value: value.into(),
                        label,
                        selected: false,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(AskQuestion {
                id: id.into(),
                title: q["header"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .map_or_else(|| title.to_owned(), |h| format!("{h} · {title}")),
                options,
                multi: q["multi"] == true,
            })
        })
        .collect()
}
impl ApprovalDraft {
    pub(crate) fn binding(&self) -> &rpc::UiRequestBinding {
        &self.binding
    }
    pub(crate) fn new<T: 'static>(
        q: &V,
        binding: rpc::UiRequestBinding,
        w: &mut Window,
        cx: &mut Context<T>,
    ) -> Self {
        let spec = match string(&q["method"]) {
            "input" | "editor" if q["secret"] != true => ApprovalSpec::Value,
            "form" => match approval::parse_form(string(&q["html"])) {
                Ok(form) => ApprovalSpec::Html(form),
                Err(e) => ApprovalSpec::Unsupported(format!("{e:#}")),
            },
            "ask" => match parse_ask(q) {
                Ok(questions) => ApprovalSpec::Ask(questions),
                Err(e) => ApprovalSpec::Unsupported(format!("{e:#}")),
            },
            _ => ApprovalSpec::Unsupported(
                "此请求含安全输入或未支持的交互，请取消后在 OMP 终端处理。".into(),
            ),
        };
        let mut draft = Self {
            binding,
            spec,
            inputs: HashMap::new(),
            choices: HashMap::new(),
            other: HashMap::new(),
        };
        match &draft.spec {
            ApprovalSpec::Value => {
                draft.inputs.insert(
                    "value".into(),
                    native_input(
                        w,
                        cx,
                        string(&q["prefill"]).into(),
                        string(&q["placeholder"]).into(),
                        q["method"] == "editor",
                    ),
                );
            }
            ApprovalSpec::Html(form) => {
                for f in &form.fields {
                    match &f.kind {
                        FieldKind::Text(t) => {
                            draft.inputs.insert(
                                f.name.clone(),
                                native_input(
                                    w,
                                    cx,
                                    t.initial.clone(),
                                    t.placeholder.clone(),
                                    t.multiline(),
                                ),
                            );
                        }
                        FieldKind::Choice(c) => {
                            draft.choices.insert(f.name.clone(), c.initial());
                            if c.allow_other() {
                                draft.other.insert(
                                    f.name.clone(),
                                    native_input(
                                        w,
                                        cx,
                                        String::new(),
                                        "其他回答（可选）".into(),
                                        false,
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            ApprovalSpec::Ask(questions) => {
                for q in questions {
                    draft.choices.insert(q.id.clone(), vec![]);
                    draft.other.insert(
                        q.id.clone(),
                        native_input(w, cx, String::new(), "其他回答（可选）".into(), false),
                    );
                }
            }
            ApprovalSpec::Unsupported(_) => {}
        }
        draft
    }
    pub(crate) fn toggle(&mut self, field: &str, value: &str) -> Result<()> {
        let (options, multi) = match &self.spec {
            ApprovalSpec::Html(form) => {
                let f = form
                    .fields
                    .iter()
                    .find(|f| f.name == field)
                    .context("回答字段已失效")?;
                let FieldKind::Choice(c) = &f.kind else {
                    anyhow::bail!("此字段不是选择项")
                };
                (&c.options, c.is_multiple())
            }
            ApprovalSpec::Ask(questions) => {
                let q = questions
                    .iter()
                    .find(|q| q.id == field)
                    .context("回答字段已失效")?;
                (&q.options, q.multi)
            }
            _ => anyhow::bail!("当前请求没有选择项"),
        };
        ensure!(
            options.iter().any(|o| o.value == value),
            "选项不属于当前字段"
        );
        let selected = self.choices.get_mut(field).context("回答字段已失效")?;
        if let Some(i) = selected.iter().position(|v| v == value) {
            selected.remove(i);
        } else {
            if !multi {
                selected.clear();
            }
            selected.push(value.to_owned());
        }
        Ok(())
    }
    fn chosen(&self, field: &str) -> &[String] {
        self.choices
            .get(field)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    fn entered(fields: &HashMap<String, Field>, field: &str, cx: &App) -> String {
        fields
            .get(field)
            .map(|f| f.read(cx).value().to_string())
            .unwrap_or_default()
    }
    #[cfg(all(test, unix))]
    pub(crate) fn probe_field(&self, name: &str, other: bool) -> Option<Field> {
        if other {
            self.other.get(name).cloned()
        } else {
            self.inputs.get(name).cloned()
        }
    }
    pub(crate) fn ensure_committed(&self, w: &mut Window, cx: &mut App) -> Result<()> {
        for field in self.inputs.values().chain(self.other.values()) {
            ensure!(
                !composer_is_composing(field, w, cx),
                "请先完成回答输入法组合"
            );
        }
        Ok(())
    }
    pub(crate) fn answer(&self, cx: &App) -> Result<V> {
        match &self.spec {
            ApprovalSpec::Value => {
                let value = Self::entered(&self.inputs, "value", cx);
                ensure!(value.len() < 64_000, "回答过长");
                Ok(json!({"value":value}))
            }
            ApprovalSpec::Html(form) => {
                let mut data = form.hidden.clone();
                for f in &form.fields {
                    let answer = match &f.kind {
                        FieldKind::Text(t) => approval::validate_text(
                            t,
                            f.required,
                            &Self::entered(&self.inputs, &f.name, cx),
                        ),
                        FieldKind::Choice(c) => approval::validate_choice(
                            c,
                            f.required,
                            self.chosen(&f.name),
                            &Self::entered(&self.other, &f.name, cx),
                        ),
                    }
                    .with_context(|| f.label.clone())?;
                    if let Some(value) = answer {
                        data.insert(f.name.clone(), value);
                    }
                }
                Ok(json!({"data":data}))
            }
            ApprovalSpec::Ask(questions) => {
                let mut answers = vec![];
                for q in questions {
                    let custom = Self::entered(&self.other, &q.id, cx).trim().to_owned();
                    ensure!(custom.len() < 64_000, "回答过长");
                    let mut selected = self.chosen(&q.id).to_vec();
                    if !q.multi && !custom.is_empty() {
                        selected.clear();
                    }
                    ensure!(q.multi || selected.len() <= 1, "只能选择一项");
                    let mut answer = json!({"id":q.id,"selectedOptions":selected});
                    if !custom.is_empty() {
                        answer["customInput"] = json!(custom);
                    }
                    answers.push(answer);
                }
                Ok(json!({"answers":answers}))
            }
            ApprovalSpec::Unsupported(reason) => anyhow::bail!("{reason}"),
        }
    }
    /// Render inert native controls in either GPUI window.
    pub(crate) fn render_body<T: 'static>(
        &self,
        prefix: &str,
        cx: &Context<T>,
        toggle: impl Fn(&mut T, &str, &str, &mut Context<T>) + Clone + 'static,
    ) -> (Div, bool) {
        let mut body = col().gap_2();
        match &self.spec {
            ApprovalSpec::Value => {
                if let Some(field) = self.inputs.get("value") {
                    body = body.child(Input::new(field));
                }
            }
            ApprovalSpec::Html(form) => {
                body = body.child(text(&form.description));
                for f in &form.fields {
                    match &f.kind {
                        FieldKind::Text(_) => {
                            if let Some(input) = self.inputs.get(&f.name) {
                                body = body.child(
                                    col()
                                        .gap_1()
                                        .child(text(format!(
                                            "{}{}",
                                            f.label,
                                            if f.required { " *" } else { "" }
                                        )))
                                        .child(Input::new(input)),
                                );
                            }
                        }
                        FieldKind::Choice(c) => {
                            body = body.child(self.render_choices(
                                prefix,
                                &f.name,
                                &f.label,
                                f.required,
                                &c.options,
                                c.is_multiple(),
                                cx,
                                toggle.clone(),
                            ));
                        }
                    }
                }
            }
            ApprovalSpec::Ask(questions) => {
                for q in questions {
                    body = body.child(self.render_choices(
                        prefix,
                        &q.id,
                        &q.title,
                        false,
                        &q.options,
                        q.multi,
                        cx,
                        toggle.clone(),
                    ));
                }
            }
            ApprovalSpec::Unsupported(message) => {
                return (
                    body.child(text(message).text_color(rgb(RED)))
                        .child(hint("请取消请求；不会代为填写或提交默认值。")),
                    false,
                );
            }
        }
        (body, true)
    }
    fn render_choices<T: 'static>(
        &self,
        prefix: &str,
        field: &str,
        label: &str,
        required: bool,
        options: &[FormOption],
        multi: bool,
        cx: &Context<T>,
        toggle: impl Fn(&mut T, &str, &str, &mut Context<T>) + Clone + 'static,
    ) -> Div {
        let mut view = col()
            .gap_2()
            .child(text(format!("{label}{}", if required { " *" } else { "" })));
        for (n, opt) in options.iter().enumerate() {
            let active = self.chosen(field).contains(&opt.value);
            let control_id = format!("{prefix}-{field}-{n}");
            let (field, value) = (field.to_owned(), opt.value.clone());
            let toggle = toggle.clone();
            view = view.child(
                row()
                    .id(SharedString::from(control_id))
                    .cursor_pointer()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(if active { BLUE } else { LINE }))
                    .p_2()
                    .hover(|d| d.bg(rgb(TINT)))
                    .when(active, |d| d.bg(rgb(TINT)))
                    .child(text(if active {
                        "✓"
                    } else if multi {
                        "□"
                    } else {
                        "○"
                    }))
                    .child(text(&opt.label).flex_1().min_w_0())
                    .on_click(cx.listener(move |owner, _, _, cx| {
                        toggle(owner, &field, &value, cx);
                        cx.notify();
                    })),
            );
        }
        if let Some(other) = self.other.get(field) {
            view = view
                .child(hint(if multi {
                    "还可填写其他回答"
                } else {
                    "填入其他回答后将使用该答案代替选项"
                }))
                .child(Input::new(other));
        }
        view
    }
}
/// Markers represent the runtime's own checked state, not a new wire method.
pub(crate) fn select_caption(q: &V, index: usize, label: &str) -> String {
    let count = q["markableCount"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or_else(|| q["options"].as_array().map_or(0, Vec::len));
    if index >= count {
        return label.to_owned();
    }
    match string(&q["selectionMarker"]) {
        "checkbox" => {
            let checked = q["checkedIndices"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v.as_u64() == Some(index as u64)));
            format!("{} {label}", if checked { "☑" } else { "☐" })
        }
        "radio" => format!("○ {label}"),
        _ => label.to_owned(),
    }
}
impl Studio {
    pub(crate) fn agent(&mut self, i: usize) -> Result<&mut Agent> {
        ensure!(
            !self.forking_sessions.contains(&i),
            "原生会话分支正在核验，请等待"
        );
        ensure!(self.save_enabled, "历史记录目前只读，不能发送或更改会话");
        ensure!(
            self.store
                .sessions
                .get(i)
                .is_some_and(|s| !s.deleted && !s.archived),
            "会话不存在或已经归档"
        );
        let id = &self.store.sessions[i].id;
        ensure!(
            !self
                .agents
                .keys()
                .chain(self.forking_sessions.iter())
                .any(|j| *j != i && self.store.sessions.get(*j).is_some_and(|s| &s.id == id)),
            "该原生会话已由其他连接占用"
        );
        ensure!(
            self.agents.contains_key(&i) || !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成，再连接新会话"
        );
        if let std::collections::hash_map::Entry::Vacant(e) = self.agents.entry(i) {
            e.insert(Agent::start(&self.store.runtime, &self.store.sessions[i])?);
        }
        Ok(self.agents.get_mut(&i).unwrap())
    }
    pub fn prompt(&mut self, i: usize, text: String) -> Result<()> {
        self.dispatch(i, text, true)
    }
    pub fn dispatch(&mut self, i: usize, text: String, include_files: bool) -> Result<()> {
        ensure!(
            !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成；草稿保留"
        );
        ensure!(self.save_enabled, "历史记录目前只读，不能发送或更改会话");
        ensure!(
            self.store
                .sessions
                .get(i)
                .is_some_and(|s| !s.deleted && !s.archived),
            "会话不存在或已经归档"
        );
        let project = self.store.sessions[i].project.clone();
        ensure!(
            !self.project_io_busy(&project),
            "项目正在进行快照或文件操作，请等待后重试；草稿保留"
        );
        let command = text.trim_start().split_whitespace().next().unwrap_or("");
        ensure!(
            !command.starts_with('/')
                || !completion::blocked_command(
                    command,
                    self.agents
                        .get(&i)
                        .map_or(&[], |a| a.state.commands.as_slice())
                ),
            "为保护原生会话，请通过工作台切换或清理上下文；完整分支和消息节点分支请使用会话菜单。原生删除及交接暂不支持"
        );
        if include_files {
            self.ensure_attachment_decisions(i)?;
        }
        let paths = if include_files {
            self.attachments.get(&i).cloned().unwrap_or_default()
        } else {
            vec![]
        };
        if !paths.is_empty() {
            // Wait for the negotiated inbound cap and selected model metadata
            // before accepting a potentially large attachment-bearing prompt.
            let agent = self.agent(i)?;
            ensure!(
                agent.state.ready,
                "已请求连接 OMP；请等待连接后再次发送，附件和草稿均保留"
            );
            ensure!(
                !paths.iter().any(|f| f.mime_type().is_some())
                    || agent.image_input_capability() != Some(false),
                "当前模型明确不支持原生图片，请选择支持图像输入的模型，或移除图片"
            );
        }
        let running = self.agents.get(&i).is_some_and(|a| a.state.busy);
        let steering = running && self.chat_mode.get(&i).copied().unwrap_or(false);
        let v = payload_mode(
            &text,
            &paths,
            if steering { "steer" } else { "followUp" },
            self.attachment_frame_limit(i),
        )?;
        references::validate_prompt_mentions(&project, string(&v["message"]))?;
        // Copy only the exact in-band image blocks that will go in this RPC prompt.
        // Persist them only after the corresponding dispatch succeeds.
        let image_blocks = v["images"].clone();
        let may_mutate = may_mutate_project(self.store.sessions[i].readonly, &text);
        if self.store.checkpoints && !running && may_mutate {
            let ticket = self.begin_project_io(&project, "任务前快照")?;
            let session_id = self.store.sessions[i].id.clone();
            let mut display = text.clone();
            for p in &paths {
                display.push_str(&format!("\n附件 · {}", p.caption()));
            }
            let session = &mut self.store.sessions[i];
            session.add("准备发送", display);
            let message_idx = session.messages.len() - 1;
            session.messages[message_idx].original_prompt = Some(text.clone());
            // Keep the draft attachments until snapshot + dispatch succeed.
            // Project I/O locks block edits while the accepted payload is pending.
            self.dirty = true;
            let root = project.clone();
            let prompt = text.clone();
            self.job(
                move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        timeline::Snapshot::capture(&root, &home().join("snapshots"))
                    }))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("快照工作线程异常终止")));
                    Ok(result)
                },
                move |s, capture| {
                    let owns = s
                        .project_io
                        .get(&project)
                        .is_some_and(|(active, _)| *active == ticket);
                    s.end_project_io(&project, ticket);
                    let valid_session = s.store.sessions.get(i).is_some_and(|session| {
                        session.id == session_id
                            && !session.deleted
                            && !session.archived
                            && session
                                .messages
                                .get(message_idx)
                                .is_some_and(|m| m.role == "准备发送")
                    });
                    let snapshot = match capture {
                        Ok(id) => id,
                        Err(error) => {
                            if valid_session {
                                s.store.sessions[i].messages[message_idx].role = "发送失败".into();
                                s.store.sessions[i].messages[message_idx]
                                    .text
                                    .push_str(&format!("\n快照失败：{error:#}。任务未发送。请检查项目路径与权限（Git 仓库还需 Git 程序），或在设置中明确关闭任务前快照后重试。"));
                                s.invalidate_transcript_search(i, message_idx);
                            }
                            s.report(Err(error.context("任务未发送：代码快照需要可用的 Git 确认目录类型并比较文本；请检查 Git 与路径权限，或明确关闭任务前快照")));
                            s.dirty = true;
                            return;
                        }
                    };
                    let result =
                        if owns && valid_session && !s.agents.get(&i).is_some_and(|a| a.state.busy)
                        {
                            references::validate_prompt_mentions(&project, string(&v["message"]))
                                .and_then(|_| s.agent(i))
                                .and_then(|a| {
                                    ensure!(v["images"].as_array().is_none_or(Vec::is_empty)||a.image_input_capability()!=Some(false),"模型已切换为不支持图像输入的模型");
                                    a.send(v)
                                })
                        } else {
                            Err(anyhow::anyhow!("会话已改变或任务正在运行，请检查后重试"))
                        };
                    match result {
                        Ok(()) => {
                            if include_files {
                                s.attachments.remove(&i);
                            }
                            s.track_snapshot(i, &snapshot);
                            let session = &mut s.store.sessions[i];
                            if session.title == "新对话" {
                                session.title = prompt
                                    .lines()
                                    .next()
                                    .unwrap_or("")
                                    .chars()
                                    .take(32)
                                    .collect();
                            }
                            let msg = &mut session.messages[message_idx];
                            msg.role = "你".into();
                            msg.snapshot = Some(snapshot);
                            s.record_user_images(i, message_idx, &image_blocks);
                            s.invalidate_transcript_search(i, message_idx);
                            if s.follow_transcript(i) {
                                s.scroll.scroll_to_bottom();
                            }
                        }
                        Err(error) => {
                            let _ = timeline::Snapshot::invalidate(
                                &project,
                                &home().join("snapshots"),
                                &snapshot,
                                "任务未发送成功",
                            );
                            if valid_session {
                                let msg = &mut s.store.sessions[i].messages[message_idx];
                                msg.role = "发送失败".into();
                                msg.text.push_str(&format!("\n{error:#}"));
                                s.invalidate_transcript_search(i, message_idx);
                            }
                            s.report(Err(error));
                        }
                    }
                    s.dirty = true;
                },
            );
            return Ok(());
        }
        let snapshot = None;
        self.agent(i)?.send(v)?;
        if may_mutate {
            self.invalidate_project_snapshots(&project, "并发或排队任务，无法安全归因文件修改");
        }
        let s = &mut self.store.sessions[i];
        if s.title == "新对话" {
            s.title = text.lines().next().unwrap_or("").chars().take(32).collect();
        }
        let original = text.clone();
        let mut msg = text;
        for p in paths {
            msg.push_str(&format!("\n附件 · {}", p.caption()));
        }
        if include_files {
            self.attachments.remove(&i);
        }
        s.add("你", msg);
        let m = s.messages.last_mut().unwrap();
        m.snapshot = snapshot;
        m.original_prompt = Some(original);
        let message_idx = s.messages.len() - 1;
        self.record_user_images(i, message_idx, &image_blocks);
        self.dirty = true;
        if self.follow_transcript(i) {
            self.scroll.scroll_to_bottom();
        }
        Ok(())
    }
    pub fn submit(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        // Every entry point (keyboard, secondary Enter event, send button)
        // reaches this boundary. Never read or clear temporary IME text.
        if composer_is_composing(&self.fields["prompt"], w, cx) {
            return Ok(());
        }
        ensure!(self.save_enabled, "历史记录目前只读，不能发送");
        let i = self.session.context("请选择会话")?;
        ensure!(
            self.store
                .sessions
                .get(i)
                .is_some_and(|s| !s.deleted && !s.archived),
            "会话已经关闭"
        );
        self.ensure_attachment_decisions(i)?;
        let msg = self.val("prompt", cx).trim().to_string();
        ensure!(
            !msg.is_empty() || self.attachments.get(&i).is_some_and(|a| !a.is_empty()),
            "请先输入任务或添加附件"
        );
        let msg = if msg.is_empty() {
            "请查看这些附件".to_owned()
        } else {
            msg
        };
        let command = msg.trim_start().split_whitespace().next().unwrap_or("");
        ensure!(
            !command.starts_with('/')
                || !completion::blocked_command(
                    command,
                    self.agents
                        .get(&i)
                        .map_or(&[], |a| a.state.commands.as_slice())
                ),
            "请通过工作台切换、迁移或清理会话"
        );
        let delay = self.val("minutes", cx);
        if !delay.trim().is_empty() {
            let n: i64 = delay.trim().parse()?;
            ensure!((1..=43200).contains(&n), "延时范围为 1 至 43200 分钟");
            ensure!(
                self.attachments.get(&i).is_none_or(Vec::is_empty),
                "定时任务不支持附件"
            );
            ensure!(
                self.store.sessions[i].scheduled.is_none(),
                "请先取消已有的定时任务"
            );
            references::validate_prompt_mentions(&self.store.sessions[i].project, &msg)?;
            self.store.sessions[i].scheduled = Some((Local::now().timestamp() + n * 60, msg));
            self.set("minutes", "", w, cx);
        } else {
            self.prompt(i, msg)?;
            self.return_to_live(i);
        }
        self.set("prompt", "", w, cx);
        self.store.sessions[i].draft.clear();
        self.composer_menu = None;
        self.show_picker = false;
        self.save();
        Ok(())
    }
    fn attach(&mut self, i: usize, w: &mut Window, cx: &mut C) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("添加文本或图片".into()),
        });
        cx.spawn_in(w, async move |weak, cx| {
            let paths = paths.await;
            let _ = weak.update(cx, |s, cx| {
                match paths {
                    Ok(Ok(Some(paths))) => {
                        if let Err(e) = s.add_attachments(i, paths) {
                            s.report(Err(e));
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => s.info("选择失败，可从文件页添加文本"),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn attachment_frame_limit(&self, i: usize) -> usize {
        self.agents
            .get(&i)
            .map_or(MAX_INBOUND_FRAME, Agent::inbound_frame_limit)
    }
    fn ensure_attachment_decisions(&self, i: usize) -> Result<()> {
        ensure!(
            self.attachment_import != Some(i),
            "正在后台准备附件，请稍候；草稿保留"
        );
        ensure!(
            self.attachment_compression
                .get(&i)
                .is_none_or(Vec::is_empty)
                && self.attachment_references.get(&i).is_none_or(Vec::is_empty),
            "请先确认或移除待处理的附件建议；草稿保留"
        );
        Ok(())
    }
    fn can_edit_attachments(&self, i: usize) -> Result<()> {
        ensure!(self.save_enabled, "历史记录目前只读");
        let session = self
            .store
            .sessions
            .get(i)
            .filter(|s| !s.deleted && !s.archived)
            .context("会话已关闭")?;
        ensure!(
            !self.project_io_busy(&session.project),
            "项目正在准备或发送任务，请稍候"
        );
        ensure!(
            self.attachment_import != Some(i),
            "正在后台准备附件，请稍候"
        );
        Ok(())
    }
    fn check_attachment_memory(
        &self,
        i: usize,
        next: &[Attachment],
        offers: &[Attachment],
        reference_count: usize,
    ) -> Result<()> {
        let others = self
            .attachments
            .iter()
            .filter(|(key, _)| **key != i)
            .flat_map(|(_, files)| files)
            .chain(
                self.attachment_compression
                    .iter()
                    .filter(|(key, _)| **key != i)
                    .flat_map(|(_, files)| files),
            );
        let other_refs = self
            .attachment_references
            .iter()
            .filter(|(key, _)| **key != i)
            .map(|(_, refs)| refs.len())
            .sum::<usize>();
        let count =
            others.clone().count() + next.len() + offers.len() + other_refs + reference_count;
        let size = others
            .chain(next.iter())
            .chain(offers)
            .map(Attachment::memory)
            .sum::<usize>();
        ensure!(
            count <= ALL_DRAFT_ITEMS && size <= ALL_DRAFT_BYTES,
            "待发送附件和压缩建议的总内存已满，请先处理其他会话"
        );
        ensure!(
            attachments::frame_usage("", next, "followUp") <= self.attachment_frame_limit(i),
            "附件已超过协商的 OMP 单帧上限，请拆分"
        );
        Ok(())
    }
    fn set_attachments(&mut self, i: usize, next: Vec<Attachment>) -> Result<()> {
        self.check_attachment_memory(
            i,
            &next,
            self.attachment_compression
                .get(&i)
                .map_or(&[], Vec::as_slice),
            self.attachment_references.get(&i).map_or(0, Vec::len),
        )?;
        self.attachments.insert(i, next);
        Ok(())
    }
    fn start_attachment_import(&mut self, i: usize, sources: Vec<Source>) -> Result<()> {
        self.can_edit_attachments(i)?;
        self.ensure_attachment_decisions(i)?;
        ensure!(
            self.attachment_import.is_none(),
            "另一个附件正在后台准备，请稍候"
        );
        ensure!(
            !sources.is_empty() && sources.len() <= ATTACHMENT_COUNT,
            "一次最多添加 {ATTACHMENT_COUNT} 个附件"
        );
        let session = &self.store.sessions[i];
        let sid = session.id.clone();
        let project = session.project.clone();
        let draft = session.draft.clone();
        let existing = self.attachments.get(&i).cloned().unwrap_or_default();
        let limit = self.attachment_frame_limit(i);
        self.attachment_import = Some(i);
        self.job(
            move||{
                let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
                    let mut batch=attachments::prepare_batch(sources,existing,&draft,limit);
                    let refs=std::mem::take(&mut batch.references);
                    for mut offer in refs{
                        match references::project_reference(&project,&offer.path){
                            Ok(reference) if !reference.directory=>{
                                offer.path=reference.relative;
                                if !batch.references.iter().any(|r|r.path==offer.path){batch.references.push(offer);}
                            },
                            _=>batch.errors.push("大文件无法内嵌；只能引用经过安全检查的项目内文件，外部文件请拆分或手动压缩".into()),
                        }
                    }
                    batch
                })).map_err(|_|anyhow::anyhow!("附件后台处理异常终止"));
                Ok(result)
            },
            move|s,result|{
                s.attachment_import=None;
                if !s.store.sessions.get(i).is_some_and(|session|session.id==sid&&!session.deleted&&!session.archived){return;}
                match result.and_then(|batch|{
                    s.can_edit_attachments(i)?;
                    s.check_attachment_memory(i,&batch.files,&batch.compression,batch.references.len())?;
                    s.attachments.insert(i,batch.files);
                    s.attachment_compression.insert(i,batch.compression);
                    s.attachment_references.insert(i,batch.references);
                    if batch.errors.is_empty(){s.info("附件准备完成；压缩图或路径引用须明确确认，未发送任何内容");}
                    else{s.report(Err(anyhow::anyhow!("{}",batch.errors.join("；"))));}
                    Ok(())
                }){
                    Ok(())=>{},
                    Err(e)=>s.report(Err(e)),
                }
            },
        );
        Ok(())
    }
    pub fn add_attachments(&mut self, i: usize, paths: Vec<PathBuf>) -> Result<()> {
        self.start_attachment_import(i, paths.into_iter().map(Source::File).collect())
    }
    fn paste_attachment(&mut self, i: usize, item: ClipboardItem) -> Result<()> {
        let mut sources = Vec::new();
        let mut bytes = 0usize;
        for entry in item.into_entries() {
            if let ClipboardEntry::Image(image) = entry {
                bytes = bytes.saturating_add(image.bytes.len());
                ensure!(
                    bytes <= MAX_SOURCE_BYTES,
                    "剪贴板原始图片合计大于12MB，请逐个选择文件"
                );
                sources.push(Source::Clipboard(image));
            }
        }
        ensure!(!sources.is_empty(), "剪贴板没有可用图片；请先复制图片");
        self.start_attachment_import(i, sources)
    }
    fn accept_attachment_compression(&mut self, i: usize, id: &str) -> Result<()> {
        self.can_edit_attachments(i)?;
        let proposals = self
            .attachment_compression
            .get_mut(&i)
            .context("压缩建议已取消")?;
        let pos = proposals
            .iter()
            .position(|a| a.id == id)
            .context("压缩建议已取消")?;
        let prepared = proposals.remove(pos);
        let mut next = self.attachments.get(&i).cloned().unwrap_or_default();
        let result = attachments::push(&mut next, prepared.clone(), self.attachment_frame_limit(i))
            .and_then(|_| self.set_attachments(i, next));
        if result.is_err() {
            self.attachment_compression
                .entry(i)
                .or_default()
                .insert(pos, prepared);
        }
        result
    }
    fn dismiss_attachment_compression(&mut self, i: usize, id: &str) -> Result<()> {
        self.can_edit_attachments(i)?;
        if let Some(proposals) = self.attachment_compression.get_mut(&i) {
            proposals.retain(|p| p.id != id);
        }
        Ok(())
    }
    fn dismiss_attachment_reference(&mut self, i: usize, path: &Path) -> Result<()> {
        self.can_edit_attachments(i)?;
        if let Some(refs) = self.attachment_references.get_mut(&i) {
            refs.retain(|r| r.path != path);
        }
        Ok(())
    }
    fn accept_attachment_reference(
        &mut self,
        i: usize,
        path: &Path,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        self.can_edit_attachments(i)?;
        ensure!(
            self.attachment_references
                .get(&i)
                .is_some_and(|refs| refs.iter().any(|r| r.path == path)),
            "引用建议已取消"
        );
        // Revalidate the relative path at insertion and again at prompt dispatch.
        self.insert_reference_path(i, path, w, cx)?;
        self.dismiss_attachment_reference(i, path)
    }
    fn remove_attachment(&mut self, i: usize, id: &str) -> Result<()> {
        self.can_edit_attachments(i)?;
        let files = self.attachments.get_mut(&i).context("附件已移除")?;
        files.retain(|file| file.id != id);
        Ok(())
    }
    pub fn reset_chat_panel(&mut self, w: &mut Window, cx: &mut C) {
        self.chat_panel = None;
        self.composer_menu = None;
        self.reference_search.reset();
        for field in [
            "attached",
            "prompt_history_search",
            "conversation_search",
            "compact_notes",
        ] {
            self.set(field, "", w, cx);
        }
    }
    fn toggle_chat_panel(&mut self, panel: ChatPanel, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.session.is_some(), "请先选择会话");
        self.composer_menu = None;
        let old = self.chat_panel;
        let same = old == Some(panel)
            || (panel == ChatPanel::Context && old == Some(ChatPanel::ConfirmClear));
        self.chat_panel = if same { None } else { Some(panel) };
        if old == Some(ChatPanel::References) && self.chat_panel != old {
            self.reference_search.reset();
        }
        if same {
            return Ok(());
        }
        self.show_picker = false;
        let field = match panel {
            ChatPanel::References => {
                self.schedule_reference_search(cx);
                Some("attached")
            }
            ChatPanel::Prompts => Some("prompt_history_search"),
            ChatPanel::Search => Some("conversation_search"),
            _ => None,
        };
        if let Some(field) = field {
            self.fields[field].update(cx, |f, cx| f.focus(w, cx));
        }
        Ok(())
    }
    pub fn schedule_reference_search(&mut self, cx: &mut C) {
        if self.chat_panel != Some(ChatPanel::References) || self.session.is_none() {
            return;
        }
        self.reference_search.generation = self.reference_search.generation.wrapping_add(1);
        let generation = self.reference_search.generation;
        self.reference_search.query = self.val("attached", cx);
        self.reference_search.loading = true;
        self.reference_search.ready = false;
        self.reference_search.error.clear();
        self.reference_search.result = references::SearchResult::default();
        // Debounce typing; only one bounded discovery worker runs at a time.
        cx.spawn(async move |this, cx| {
            Timer::after(Duration::from_millis(180)).await;
            let _ = this.update(cx, |s, cx| {
                if s.reference_search.generation == generation
                    && s.chat_panel == Some(ChatPanel::References)
                {
                    s.reference_search.ready = true;
                    s.launch_reference_search();
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn launch_reference_search(&mut self) {
        if !self.reference_search.ready
            || self.reference_search.running
            || self.chat_panel != Some(ChatPanel::References)
        {
            return;
        }
        let Some(i) = self.session else { return };
        let project = self.store.sessions[i].project.clone();
        let query = self.reference_search.query.clone();
        let generation = self.reference_search.generation;
        self.reference_search.ready = false;
        self.reference_search.running = true;
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    references::search(&project, &query)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("文件引用搜索线程异常终止")));
                Ok((project, i, generation, result))
            },
            |s, (project, i, generation, result)| {
                s.reference_search.running = false;
                if s.chat_panel == Some(ChatPanel::References)
                    && s.reference_search.generation == generation
                    && s.session == Some(i)
                    && s.project == project
                {
                    s.reference_search.loading = false;
                    match result {
                        Ok(result) => s.reference_search.result = result,
                        Err(e) => s.reference_search.error = format!("{e:#}"),
                    }
                }
                s.launch_reference_search();
            },
        );
    }
    fn insert_file_reference(&mut self, i: usize, w: &mut Window, cx: &mut C) -> Result<()> {
        let value = self.val("attached", cx);
        ensure!(!value.trim().is_empty(), "请输入文件或文件夹路径");
        self.insert_reference_path(i, Path::new(value.trim()), w, cx)
    }
    fn insert_reference_path(
        &mut self,
        i: usize,
        path: &Path,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(self.save_enabled, "历史记录目前只读");
        ensure!(self.session == Some(i), "当前会话已改变");
        let session = &self.store.sessions[i];
        ensure!(!session.deleted && !session.archived, "该会话已关闭");
        let reference = references::project_reference(&session.project, path)?;
        self.insert_validated_reference(i, reference, w, cx)
    }
    fn insert_validated_reference(
        &mut self,
        i: usize,
        reference: references::Reference,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(
            self.save_enabled
                && self.session == Some(i)
                && self
                    .store
                    .sessions
                    .get(i)
                    .is_some_and(|s| !s.deleted && !s.archived),
            "会话已改变或关闭"
        );
        if !self.apply_inline_file_reference(&reference, w, cx)? {
            let mut next = self.val("prompt", cx);
            if !next.trim().is_empty() {
                next.push(' ');
            }
            next.push_str(&reference.token);
            if !next.ends_with(' ') {
                next.push(' ');
            }
            ensure!(next.len() < PROMPT_WIRE_LIMIT, "输入过长，请先拆分");
            self.set("prompt", next, w, cx);
            self.keep_draft(cx);
        }
        self.chat_panel = None;
        self.reference_search.reset();
        self.fields["prompt"].update(cx, |f, cx| f.focus(w, cx));
        self.info(format!(
            "已引用{} {}；RPC 仅发送路径，OMP 可自动展开有限预览（不会传送完整大文件）",
            if reference.directory {
                "文件夹"
            } else {
                "文件"
            },
            reference.relative.display()
        ));
        Ok(())
    }
    /// Explicit file-tree action; add a path to this draft only, never send.
    pub(crate) fn add_tree_reference(
        &mut self,
        i: usize,
        target: &crate::file_actions::Target,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        let session = self.store.sessions.get(i).context("会话已关闭")?;
        ensure!(
            self.session == Some(i)
                && session.project == self.project
                && !session.archived
                && !session.deleted,
            "当前会话已改变"
        );
        target.validate(&self.project)?;
        let reference = references::project_reference(&session.project, target.relative())?;
        ensure!(
            reference.relative == target.relative() && reference.directory == target.directory(),
            "引用目标已改变，请重新选择"
        );
        target.validate(&self.project)?;
        self.go(Chat, w, cx)?;
        // This explicit tree action appends; it must not replace a stale
        // inline @ token from an earlier reference-search panel.
        self.reference_search.reset();
        self.insert_validated_reference(i, reference, w, cx)
    }
    /// Keep the existing attachment budget/proposals and session identity.
    /// ProjectFile opens a revalidated handle inside the preparation worker.
    pub(crate) fn add_tree_attachment(
        &mut self,
        i: usize,
        target: &crate::file_actions::Target,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        let session = self.store.sessions.get(i).context("会话已关闭")?;
        ensure!(
            self.session == Some(i)
                && session.project == self.project
                && !session.archived
                && !session.deleted,
            "当前会话已改变"
        );
        ensure!(!target.directory(), "文件夹请使用 @ 引用");
        let reference = references::project_reference(&session.project, target.relative())?;
        ensure!(
            !reference.directory && reference.relative == target.relative(),
            "附件目标已改变，请重新选择"
        );
        target.validate(&self.project)?;
        self.start_attachment_import(i, vec![Source::ProjectFile(target.clone())])?;
        self.go(Chat, w, cx)
    }
    fn recall_prompt(
        &mut self,
        i: usize,
        value: String,
        append: bool,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(
            self.save_enabled && self.session == Some(i),
            "当前会话不可编辑"
        );
        let previous = self.val("prompt", cx);
        if !append {
            ensure!(
                previous.trim().is_empty(),
                "输入框已有草稿，请选择追加或复制"
            );
        }
        let next = if append && !previous.trim().is_empty() {
            format!("{previous}\n\n{value}")
        } else {
            value
        };
        ensure!(next.len() < PROMPT_WIRE_LIMIT, "输入过长，请先拆分");
        self.set("prompt", next, w, cx);
        self.keep_draft(cx);
        self.chat_panel = None;
        self.fields["prompt"].update(cx, |f, cx| f.focus(w, cx));
        self.info("已恢复文字，发送前请检查；附件不会自动重发");
        Ok(())
    }
    fn sync_approval_drafts(&mut self, i: usize, w: &mut Window, cx: &mut C) {
        let agents = &self.agents;
        self.chat_approvals.retain(|(session, id), draft| {
            draft.binding().id() == id
                && agents
                    .get(session)
                    .is_some_and(|a| a.state.matches_request(draft.binding()))
        });
        let Some((q, binding)) = self.agents.get(&i).and_then(|a| {
            let q = a.state.requests.front()?;
            let binding = a.state.request_binding(q["id"].as_str()?)?;
            Some((q.clone(), binding))
        }) else {
            return;
        };
        if matches!(string(&q["method"]), "confirm" | "select") {
            return;
        }
        let key = (i, binding.id().to_owned());
        self.chat_approvals
            .entry(key)
            .or_insert_with(|| ApprovalDraft::new(&q, binding, w, cx));
    }
    pub(crate) fn reply(
        &mut self,
        i: usize,
        binding: &rpc::UiRequestBinding,
        value: V,
    ) -> Result<()> {
        let session = self.store.sessions.get(i).context("会话已关闭")?;
        ensure!(
            !self.project_io_busy(&session.project),
            "等待项目快照操作完成"
        );
        let a = self.agents.get_mut(&i).context("连接已关闭")?;
        a.respond_bound(binding, value)?;
        self.chat_approvals.remove(&(i, binding.id().to_owned()));
        Ok(())
    }
    fn approval_draft_mut(
        &mut self,
        i: usize,
        binding: &rpc::UiRequestBinding,
    ) -> Result<&mut ApprovalDraft> {
        ensure!(
            self.agents
                .get(&i)
                .is_some_and(|a| a.state.matches_request(binding)),
            "请求已取消、替换或处理"
        );
        let draft = self
            .chat_approvals
            .get_mut(&(i, binding.id().to_owned()))
            .context("请求已取消")?;
        ensure!(draft.binding() == binding, "交互草稿已失效");
        Ok(draft)
    }
    fn submit_form(
        &mut self,
        i: usize,
        binding: &rpc::UiRequestBinding,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        let draft = self.approval_draft_mut(i, binding)?;
        draft.ensure_committed(w, cx)?;
        let answer = draft.answer(cx)?;
        self.reply(i, binding, answer)
    }
    fn question(&self, i: usize, q: &V, cx: &C) -> Div {
        let Some(binding) = self
            .agents
            .get(&i)
            .and_then(|a| a.state.request_binding(q["id"].as_str()?))
        else {
            return card().child(hint("交互请求已取消或身份未核验；未提交回答。"));
        };
        let mut d = card()
            .border_color(rgb(BLUE))
            .child(pill(if q["approval"] == true {
                "权限确认"
            } else {
                "等待你的回答"
            }))
            .child(title(string(&q["title"])))
            .child(text(string(&q["message"])));
        if let Some(path) = q["planFilePath"].as_str() {
            d = d.child(hint(format!("待批准的计划：{path}")));
        }
        if q["timeout"].as_u64().is_some() {
            d = d.child(hint(
                "超时由 OMP 管理（可能采用原生默认值）；Studio 不代为提交。",
            ));
        }
        match string(&q["method"]) {
            "confirm" => {
                let approve = binding.clone();
                let refuse = binding.clone();
                d = d.child(
                    row()
                        .child(btn(cx, "同意", I::Check, move |s, _, _| {
                            s.reply(i, &approve, json!({"confirmed":true}))
                        }))
                        .child(btn(cx, "拒绝", I::Close, move |s, _, _| {
                            s.reply(i, &refuse, json!({"confirmed":false}))
                        })),
                );
            }
            "select" => {
                for (n, opt) in q["options"].as_array().into_iter().flatten().enumerate() {
                    let Some(label) = opt.as_str() else { continue };
                    let value = label.to_owned();
                    let request = binding.clone();
                    let desc = q["optionDetails"]
                        .get(n)
                        .and_then(|v| v["description"].as_str())
                        .unwrap_or("");
                    let caption = select_caption(q, n, label);
                    d = d.child(
                        click(
                            cx,
                            format!("select-{i}-{}-{n}", request.id()),
                            move |s, _, _| s.reply(i, &request, json!({"value":value})),
                        )
                        .border_1()
                        .border_color(rgb(LINE))
                        .p_2()
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(text(caption))
                                .when(!desc.is_empty(), |v| v.child(hint(desc))),
                        )
                        .child(icon(I::ChevronRight)),
                    );
                }
            }
            _ => {
                let key = (i, binding.id().to_owned());
                if let Some(draft) = self
                    .chat_approvals
                    .get(&key)
                    .filter(|d| d.binding() == &binding)
                {
                    let request = binding.clone();
                    let (body, supported) = draft.render_body(
                        &format!("main-approval-{i}-{}", binding.id()),
                        cx,
                        move |s, field, value, cx| {
                            let result = s
                                .approval_draft_mut(i, &request)
                                .and_then(|d| d.toggle(field, value));
                            s.report(result);
                            cx.notify();
                        },
                    );
                    d = d.child(body);
                    if supported {
                        let request = binding.clone();
                        d = d.child(primary_btn(
                            cx,
                            "提交回答",
                            I::ArrowUp,
                            move |s, w, cx| s.submit_form(i, &request, w, cx),
                        ));
                    }
                } else {
                    d = d.child(hint("等待交互面板初始化"));
                }
            }
        }
        d.child(btn(cx, "取消请求", I::Close, move |s, _, _| {
            s.reply(i, &binding, json!({"cancelled":true}))
        }))
    }
    pub(crate) fn toggle_composer_readonly(&mut self, i: usize) -> Result<()> {
        self.composer_session_available(i)?;
        ensure!(
            !self.agents.get(&i).is_some_and(|a| a.state.busy
                || !a.state.requests.is_empty()
                || a.state.queued_count > 0),
            "请先结束当前运行、队列和确认请求"
        );
        self.drop_agent(i);
        self.store.sessions[i].readonly = !self.store.sessions[i].readonly;
        self.dirty = true;
        self.info("模式将在下次连接 OMP 时生效");
        Ok(())
    }
    pub(crate) fn toggle_composer_approval(&mut self, i: usize) -> Result<()> {
        self.composer_session_available(i)?;
        ensure!(!self.store.sessions[i].readonly, "仅对话模式不启用工具审批");
        ensure!(
            !self.agents.get(&i).is_some_and(|a| a.state.busy
                || !a.state.requests.is_empty()
                || a.state.queued_count > 0),
            "请先结束当前任务、队列和审批"
        );
        self.drop_agent(i);
        self.store.sessions[i].follow_runtime_approval =
            !self.store.sessions[i].follow_runtime_approval;
        self.dirty = true;
        self.info("工具审批策略将在下次连接 OMP 时生效");
        Ok(())
    }
    fn composer_session_available(&self, i: usize) -> Result<()> {
        ensure!(
            self.save_enabled
                && self
                    .store
                    .sessions
                    .get(i)
                    .is_some_and(|s| !s.deleted && !s.archived),
            "会话已关闭或历史记录目前只读"
        );
        Ok(())
    }
    pub(crate) fn request_composer_models(&mut self, i: usize) -> Result<()> {
        self.composer_session_available(i)?;
        ensure!(
            !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成"
        );
        self.agent(i)?.send(json!({"type":"get_available_models"}))
    }
    pub(crate) fn choose_composer_model(&mut self, i: usize, id: &str) -> Result<()> {
        self.composer_session_available(i)?;
        ensure!(
            !self.settings_panel.provider_write_active(),
            "请等待当前服务商配置写入完成"
        );
        let (provider, model) = id.split_once('/').context("模型名无效")?;
        let agent = self
            .agents
            .get_mut(&i)
            .context("模型目录已关闭，请重新连接")?;
        ensure!(
            agent.state.models.iter().any(|m| m == id),
            "模型目录已改变，请重新选择"
        );
        agent.send(json!({"type":"set_model","provider":provider,"modelId":model}))
    }
    pub(crate) fn choose_composer_thinking(&mut self, i: usize, level: &str) -> Result<()> {
        self.composer_session_available(i)?;
        ensure!(
            composer_chrome::levels(self.agents.get(&i).map(|a| &a.state))
                .iter()
                .any(|l| l == level),
            "思考强度已改变，请重新选择"
        );
        if let Some(agent) = self.agents.get_mut(&i) {
            agent.send(json!({"type":"set_thinking_level","level":level}))?;
        } else {
            self.store.sessions[i].thinking = level.to_owned();
            self.dirty = true;
        }
        Ok(())
    }
    fn toggle_composer_menu(&mut self, menu: composer_chrome::Menu) {
        if menu == composer_chrome::Menu::Model {
            self.show_picker = !self.show_picker;
            self.composer_menu = None;
            if self.show_picker {
                self.chat_panel = None;
                self.reference_search.reset();
            }
        } else {
            self.show_picker = false;
            self.composer_menu = if self.composer_menu == Some(menu) {
                None
            } else {
                Some(menu)
            };
        }
    }
    fn picker(&self, i: usize, cx: &C) -> Div {
        use composer_chrome as chrome;
        let live = self.agents.get(&i).map(|a| &a.state);
        let mut d = chrome::menu_card()
            .child(
                row()
                    .child(title("模型与思考强度").text_size(px(13.)))
                    .child(spacer())
                    .child(chrome::action(
                        cx,
                        chrome::option("models-close", "关闭", false, cx),
                        |s, _, _| {
                            s.show_picker = false;
                            Ok(())
                        },
                    )),
            )
            .child(
                row()
                    .child(div().flex_1().min_w_0().child(self.input("model_search")))
                    .child(chrome::action(
                        cx,
                        chrome::option(
                            "models-refresh",
                            if live.is_some() {
                                "获取模型"
                            } else {
                                "连接并获取模型"
                            },
                            false,
                            cx,
                        ),
                        move |s, _, _| s.request_composer_models(i),
                    )),
            );
        let q = self.val("model_search", cx).to_lowercase();
        let mut choices = col()
            .gap_1()
            .max_h(px(122.))
            .id("composer-models-scroll")
            .overflow_y_scroll();
        if let Some(a) = self.agents.get(&i) {
            let mut models = a
                .state
                .models
                .iter()
                .filter(|m| m.to_lowercase().contains(&q))
                .collect::<Vec<_>>();
            models.sort_by_key(|m| !self.store.model_favorites.contains(*m));
            if models.is_empty() {
                choices = choices.child(hint("暂无匹配模型"));
            }
            for id in models.into_iter().take(80) {
                let target = id.to_owned();
                let label = if self.store.model_favorites.contains(id) {
                    format!("★ {id}")
                } else {
                    id.to_owned()
                };
                let display = label.chars().take(52).collect::<String>();
                choices = choices.child(chrome::action(
                    cx,
                    chrome::option(format!("model-{id}"), display, a.state.current == *id, cx)
                        .tooltip(label)
                        .w_full()
                        .justify_start(),
                    move |s, _, _| {
                        s.choose_composer_model(i, &target)?;
                        s.show_picker = false;
                        Ok(())
                    },
                ));
            }
        } else {
            choices = choices.child(hint("点击获取模型会连接 OMP；不会发送对话。"));
        }
        d = d.child(choices);
        let selected = live
            .map(|l| l.thinking_level.as_str())
            .filter(|x| !x.is_empty())
            .unwrap_or(&self.store.sessions[i].thinking);
        let mut levels = row().flex_wrap().gap_1().child(hint("思考强度"));
        for level in chrome::levels(live) {
            let active = selected == level;
            let label = chrome::thinking_name(&level);
            let target = level.clone();
            levels = levels.child(chrome::measured(
                format!("main-thinking-{level}"),
                chrome::action(
                    cx,
                    chrome::option(format!("thinking-{level}"), label, active, cx),
                    move |s, _, _| s.choose_composer_thinking(i, &target),
                ),
            ));
        }
        d.child(levels)
    }
    fn composer_permission_menu(&self, i: usize, cx: &C) -> Div {
        use composer_chrome as chrome;
        let session = &self.store.sessions[i];
        let mut d = chrome::menu_card()
            .child(title("会话权限").text_size(px(13.)))
            .child(hint(chrome::permission_tip(
                session.readonly,
                session.follow_runtime_approval,
            )))
            .child(
                row()
                    .flex_wrap()
                    .child(chrome::measured(
                        "main-permission-mode",
                        chrome::action(
                            cx,
                            chrome::option(
                                "composer-permission-mode",
                                if session.readonly {
                                    "启用项目工具"
                                } else {
                                    "切换仅对话"
                                },
                                false,
                                cx,
                            ),
                            move |s, _, _| s.toggle_composer_readonly(i),
                        ),
                    ))
                    .when(!session.readonly, |d| {
                        d.child(chrome::measured(
                            "main-approval-mode",
                            chrome::action(
                                cx,
                                chrome::option(
                                    "composer-approval-mode",
                                    if session.follow_runtime_approval {
                                        "切换每次询问"
                                    } else {
                                        "切换遵循 OMP 审批"
                                    },
                                    false,
                                    cx,
                                ),
                                move |s, _, _| s.toggle_composer_approval(i),
                            ),
                        ))
                    }),
            );
        d = d.child(hint(
            "仅在信任项目时启用工具。切换模式将在下次连接生效；运行、排队或待审批时不能切换。",
        ));
        d
    }
    fn composer_more_menu(&self, i: usize, cx: &C) -> Div {
        use composer_chrome as chrome;
        let live = self.agents.get(&i).map(|a| &a.state);
        let mut options = row()
            .flex_wrap()
            .gap_1()
            .child(chrome::action(
                cx,
                chrome::option("composer-add-attachment", "添加附件", false, cx),
                move |s, w, cx| {
                    s.composer_menu = None;
                    s.attach(i, w, cx);
                    Ok(())
                },
            ))
            .child(chrome::action(
                cx,
                chrome::option("composer-paste-image", "粘贴图片", false, cx),
                move |s, _, cx| {
                    let item = cx.read_from_clipboard().context("剪贴板为空")?;
                    s.composer_menu = None;
                    s.paste_attachment(i, item)
                },
            ));
        for (id, label, panel) in [
            (
                "composer-reference",
                "@ 文件 / 文件夹",
                ChatPanel::References,
            ),
            ("composer-history", "输入历史", ChatPanel::Prompts),
            ("composer-search", "查找对话", ChatPanel::Search),
            ("composer-context", "上下文", ChatPanel::Context),
        ] {
            let active = self.chat_panel == Some(panel)
                || (panel == ChatPanel::Context
                    && self.chat_panel == Some(ChatPanel::ConfirmClear));
            options = options.child(chrome::action(
                cx,
                chrome::option(id, label, active, cx),
                move |s, w, cx| s.toggle_chat_panel(panel, w, cx),
            ));
        }
        chrome::menu_card().child(title("添加与更多").text_size(px(13.))).child(options)
            .child(hint("可拖入文本或图片、粘贴图片；压缩建议需确认，发送前不上传。Enter 发送 · Shift+Enter 换行 · @ 引用 · / 指令 · Tab 补全。"))
            .child(hint(format!("入站单帧 ≤ {:.0} KiB（{}；RPC v2 仅输出可分块）· 图像：{}",
                self.attachment_frame_limit(i) as f64/1024.,
                if live.is_some_and(|l|l.ready){"运行时已就绪"}else{"启动前保守上限"},
                match self.agents.get(&i).and_then(Agent::image_input_capability) {
                    Some(true)=>"模型报告支持原生图片",Some(false)=>"模型仅文本；请切换模型",
                    None=>"模型能力未确认，OMP 最终校验",
                })))
    }
    fn reference_panel(&self, i: usize, cx: &C) -> Div {
        let search = &self.reference_search;
        let mut rows = col()
            .gap_1()
            .max_h(px(198.))
            .id(SharedString::from(format!("reference-results-{i}")))
            .overflow_y_scroll();
        for (index, candidate) in search.result.entries.iter().enumerate() {
            let path = candidate.path.clone();
            let label = if candidate.directory {
                format!("{}/", path.display())
            } else {
                path.display().to_string()
            };
            rows = rows.child(
                click(
                    cx,
                    format!("reference-result-{i}-{index}"),
                    move |s, w, cx| s.insert_reference_path(i, &path, w, cx),
                )
                .p_2()
                .child(icon(if candidate.directory {
                    I::FolderClosed
                } else {
                    I::File
                }))
                .child(text(label).flex_1().min_w_0().truncate())
                .when(candidate.directory, |d| d.child(hint("文件夹")))
                .when_some(candidate.bytes, |d, n| {
                    d.child(hint(if n < 1024 {
                        format!("{n} B")
                    } else if n < 1024 * 1024 {
                        format!("{:.1} KB", n as f64 / 1024.)
                    } else {
                        format!("{:.1} MB", n as f64 / (1024. * 1024.))
                    }))
                }),
            );
        }
        if search.loading {
            rows = rows.child(hint("正在搜索项目路径…"));
        } else if !search.error.is_empty() {
            rows = rows.child(text(&search.error).text_color(rgb(RED)));
        } else if search.result.entries.is_empty() {
            rows = rows.child(hint("没有匹配路径；可以直接输入项目内的完整路径"));
        }
        card().p_3().gap_2().child(row().child(title("引用项目路径")).child(spacer())
            .child(btn(cx,"关闭",I::Close,|s,_,_|{s.chat_panel=None;s.reference_search.reset();Ok(())})))
            .child(row().child(self.input("attached")).child(btn(cx,"引用所填路径",I::File,move|s,w,cx|s.insert_file_reference(i,w,cx))))
            .child(hint("选择后仅插入 @ 路径；由 OMP 读取文件或目录列表，过大的文件由运行时决定是否跳过。不会把大文件塞进 RPC 帧。"))
            .child(rows)
            .when(search.result.truncated,|d|d.child(hint("仅展示部分匹配项，请进一步输入文件名或目录")))
            .child(hint("不跟随项目外的链接；仓库内部数据及常见凭证文件不会自动引用。"))
    }
    fn prompts_panel(&self, i: usize, cx: &C) -> Div {
        let query = self.val("prompt_history_search", cx).to_lowercase();
        let entries = prompt_history(&self.store.sessions[i], query.trim());
        let mut rows = col()
            .gap_1()
            .max_h(px(210.))
            .id(SharedString::from(format!("prompt-history-{i}")))
            .overflow_y_scroll();
        let empty = entries.is_empty();
        for (j, value) in entries {
            let to_restore = value.clone();
            let to_copy = value.clone();
            let to_add = value.clone();
            rows = rows.child(
                row()
                    .p_2()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .child(text(message_excerpt(&value, query.trim())).truncate())
                            .child(hint(&self.store.sessions[i].messages[j].time)),
                    )
                    .child(
                        click(cx, format!("prompt-recall-{i}-{j}"), move |s, w, cx| {
                            s.recall_prompt(i, to_restore.clone(), false, w, cx)
                        })
                        .child(hint("复用")),
                    )
                    .child(
                        click(cx, format!("prompt-append-{i}-{j}"), move |s, w, cx| {
                            s.recall_prompt(i, to_add.clone(), true, w, cx)
                        })
                        .child(hint("追加")),
                    )
                    .child(
                        click(cx, format!("prompt-copy-{i}-{j}"), move |s, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(to_copy.clone()));
                            s.info("已复制原始输入");
                            Ok(())
                        })
                        .child(icon(I::Copy)),
                    ),
            );
        }
        if empty {
            rows = rows.child(hint("没有匹配的历史输入"));
        }
        card()
            .p_3()
            .gap_2()
            .child(row().child(title("输入历史")).child(spacer()).child(btn(
                cx,
                "关闭",
                I::Close,
                |s, _, _| {
                    s.chat_panel = None;
                    Ok(())
                },
            )))
            .child(self.input("prompt_history_search"))
            .child(rows)
            .child(hint(
                "同一会话内最近的 80 条不同输入；复用不自动发送，有草稿时可选择追加或复制。",
            ))
    }
    fn context_command(&mut self, i: usize, command: V, mutates: bool) -> Result<()> {
        ensure!(
            self.save_enabled && self.session == Some(i),
            "会话已变化或不可编辑"
        );
        ensure!(
            !self.store.sessions[i].deleted && !self.store.sessions[i].archived,
            "会话已关闭"
        );
        let project = self.store.sessions[i].project.clone();
        ensure!(!self.project_io_busy(&project), "等待项目快照操作完成");
        if mutates {
            self.ensure_idle_session(i)?;
            self.invalidate_project_snapshots(&project, "上下文管理操作可能改变任务边界");
        }
        let a = self.agents.get_mut(&i).context("请先连接 OMP")?;
        ensure!(a.state.ready, "正在连接 OMP，请稍候");
        if mutates {
            ensure!(
                !a.state.busy && a.state.queued_count == 0,
                "请先完成运行与队列"
            );
        }
        a.send(command)
    }
    fn context_panel(&self, i: usize, cx: &C) -> Div {
        let live = self.agents.get(&i).map(|a| &a.state);
        let ready = live.is_some_and(|l| l.ready);
        let idle = ready
            && live.is_some_and(|l| !l.busy && l.queued_count == 0 && l.requests.is_empty())
            && !self.project_io_busy(&self.store.sessions[i].project)
            && self.store.sessions[i].scheduled.is_none()
            && self.save_enabled;
        let mut d =
            card()
                .p_3()
                .gap_2()
                .child(row().child(title("上下文管理")).child(spacer()).child(btn(
                    cx,
                    "关闭",
                    I::Close,
                    |s, _, _| {
                        s.chat_panel = None;
                        Ok(())
                    },
                )));
        if !ready {
            return d
                .child(hint("连接后才能读取 OMP 的真实上下文。"))
                .child(btn(cx, "连接 OMP", I::Redo2, move |s, _, _| {
                    s.agent(i)?.send(json!({"type":"get_state"}))
                }));
        }
        if let Some(l) = live {
            let context = &l.state_data["contextUsage"];
            if let (Some(used), Some(window)) = (
                context["tokens"].as_u64(),
                context["contextWindow"].as_u64().filter(|n| *n > 0),
            ) {
                let ratio = (used as f64 / window as f64).min(1.);
                d = d
                    .child(
                        row()
                            .child(text(format!("上下文 {used} / {window} Tokens")))
                            .child(spacer())
                            .child(pill(format!("{:.1}%", ratio * 100.))),
                    )
                    .child(
                        div().h(px(7.)).rounded_full().bg(rgb(LINE)).child(
                            div()
                                .h_full()
                                .w(relative(ratio as f32))
                                .rounded_full()
                                .bg(rgb(BLUE)),
                        ),
                    );
            } else {
                d = d.child(hint("运行时暂未提供已占用 Token 或上下文窗口"));
            }
            let auto = l.state_data["autoCompactionEnabled"].as_bool();
            let threshold = l.state_data["compactionBoundaries"]["thresholdPercent"].as_f64();
            d = d.child(
                row()
                    .child(pill(match auto {
                        Some(true) => "自动压缩已启用",
                        Some(false) => "自动压缩已关闭",
                        None => "自动压缩状态未知",
                    }))
                    .when_some(threshold, |d, t| d.child(hint(format!("压缩阈值 {t:.0}%"))))
                    .child(spacer())
                    .when(idle && auto.is_some(), |d| {
                        d.child(btn(
                            cx,
                            if auto == Some(true) {
                                "关闭自动压缩"
                            } else {
                                "开启自动压缩"
                            },
                            I::Settings2,
                            move |s, _, _| {
                                let enabled = !auto.unwrap_or(false);
                                s.context_command(
                                    i,
                                    json!({"type":"set_auto_compaction","enabled":enabled}),
                                    true,
                                )
                            },
                        ))
                    }),
            );
            if l.context_breakdown.is_object() {
                let mut categories = col()
                    .gap_1()
                    .max_h(px(112.))
                    .id(SharedString::from(format!("context-categories-{i}")))
                    .overflow_y_scroll();
                for category in l.context_breakdown["categories"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(25)
                {
                    if let Some(n) = category["tokens"].as_u64() {
                        categories = categories.child(
                            row()
                                .child(hint(string(&category["label"])))
                                .child(spacer())
                                .child(text(format!("{n} Tokens"))),
                        );
                    }
                }
                d = d.child(categories);
            }
            d = d.child(hint(&l.last_status));
        }
        if idle {
            d = d.child(
                row()
                    .child(btn(cx, "读取分类用量", I::Redo2, move |s, _, _| {
                        s.context_command(i, json!({"type":"get_state"}), false)?;
                        s.context_command(i, json!({"type":"get_context_breakdown"}), false)
                    }))
                    .child(self.input("compact_notes")),
            );
            d = d.child(
                row()
                    .child(btn(cx, "压缩上下文", I::Check, move |s, _, cx| {
                        let notes = s.val("compact_notes", cx).trim().to_owned();
                        ensure!(notes.len() <= 5000, "压缩说明过长");
                        let command = if notes.is_empty() {
                            json!({"type":"compact"})
                        } else {
                            json!({"type":"compact","customInstructions":notes})
                        };
                        s.context_command(i, command, true)?;
                        s.info("已请求 OMP 压缩上下文，等待运行时结果");
                        Ok(())
                    }))
                    .child(btn(cx, "清理上下文…", I::Close, |s, _, _| {
                        s.chat_panel = Some(ChatPanel::ConfirmClear);
                        Ok(())
                    })),
            );
            if self.chat_panel == Some(ChatPanel::ConfirmClear) {
                d=d.child(card().p_2().border_color(rgb(RED))
                    .child(text("清理当前 OMP 上下文？之后的任务不再使用之前的对话上下文。本地历史与原生会话文件保留，运行时会追加重置边界。"))
                    .child(row().child(btn(cx,"取消",I::Close,|s,_,_|{s.chat_panel=Some(ChatPanel::Context);Ok(())}))
                        .child(btn(cx,"确认清理",I::Check,move|s,_,_|{
                            s.context_command(i,json!({"type":"clear_context"}),true)?;
                            s.chat_panel=Some(ChatPanel::Context);
                            s.info("已请求 OMP 清理上下文，等待真实结果");Ok(())
                        }))));
            }
        } else {
            d = d.child(hint(
                "需要会话空闲、队列为空、没有定时任务或项目后台操作时才能修改上下文。",
            ));
        }
        d.child(hint("压缩由 OMP 生成摘要，可能消耗模型额度；原始历史保留。完整分支和原生消息节点分支请使用会话菜单，经核验后以独立会话保留原历史。"))
    }
    pub fn chat(&mut self, w: &mut Window, cx: &mut C) -> Div {
        let Some(i) = self.session else { return col() };
        self.sync_approval_drafts(i, w, cx);
        let session = &self.store.sessions[i];
        if session.deleted {
            return col().child(hint("该会话已删除"));
        }
        let live = self.agents.get(&i).map(|a| &a.state);
        let busy = live.is_some_and(|l| l.busy);
        let model = live
            .map(|a| a.current.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&session.model);
        let head = row()
            .child(badge(I::Bot))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(title(&session.title).truncate())
                    .child(hint(format!(
                        "{}   ·   {} Tokens",
                        if session.readonly {
                            "仅对话"
                        } else {
                            "允许 OMP 使用工具"
                        },
                        session.tokens
                    ))),
            )
            .child(
                click(cx, "detach", move |_, _, cx| popout::open(i, cx))
                    .p_2()
                    .child(icon(I::ExternalLink)),
            )
            .child(btn(cx, "选项", I::Settings2, |s, _, _| {
                s.show_options = !s.show_options;
                Ok(())
            }))
            .child(btn(
                cx,
                if self.split {
                    "收起终端"
                } else {
                    "分屏终端"
                },
                I::PanelRight,
                |s, w, _| {
                    if !s.split {
                        if let Some(n) = s.terminals.iter().rposition(|t| t.project == s.project) {
                            s.term = n;
                        } else {
                            s.terminal("", w)?;
                        }
                    }
                    s.split = !s.split;
                    s.page = Chat;
                    Ok(())
                },
            ));
        let mut body = col().flex_1().min_w_0().min_h_0().gap_3().child(head);
        if self.show_options {
            body = body.child(
                card()
                    .p_3()
                    .child(
                        row()
                            .child(self.input("title"))
                            .child(btn(cx, "重命名", I::Check, move |s, _, cx| {
                                let t = s.val("title", cx);
                                ensure!(!t.trim().is_empty(), "名称不能为空");
                                s.rename_session(i, t)
                            }))
                            .child(btn(cx, "复制记录", I::Copy, move |s, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    s.store.sessions[i].export(),
                                ));
                                s.info("已复制 Markdown");
                                Ok(())
                            })),
                    )
                    .child(
                        row().flex_wrap()
                            .child(hint("保存本地 Markdown 记录"))
                            .child(spacer())
                            .child(session_export::entry_button(cx, i, session.id.clone(), false))
                    )
                    .child(
                        row()
                            .child(hint("延时发送"))
                            .child(div().w(px(100.)).child(self.input("minutes")))
                            .child(hint("分钟后 · 需保持应用运行"))
                            .child(spacer())
                            .child(btn(cx, "断开会话", I::Close, move |s, _, _| {
                                ensure!(
                                    !s.agents.get(&i).is_some_and(
                                        |a| a.state.busy || !a.state.requests.is_empty()
                                    ),
                                    "请先结束运行和待确认请求"
                                );
                                s.drop_agent(i);
                                Ok(())
                            })),
                    )
                    .child(
                        row()
                            .child(hint(if session.readonly {
                                "只对话 · 不加载项目扩展与工具"
                            } else {
                                "工具模式 · 由 OMP 执行和审批工具"
                            }))
                            .child(spacer())
                            .child(btn(
                                cx,
                                if session.readonly {
                                    "启用项目工具"
                                } else {
                                    "切换只对话"
                                },
                                I::Settings2,
                                move |s, _, _| {
                                    s.toggle_composer_readonly(i)
                                },
                            )),
                    )
                    .when(!session.readonly, |d| d.child(row().child(hint("工具审批")).child(spacer()).child(
                        btn(cx, if session.follow_runtime_approval {"切换每次询问"} else {"当前：每次询问（切换遵循 OMP）"}, I::Check, move |s,_,_| {
                            s.toggle_composer_approval(i)
                        })
                    )))
                    .child(hint(
                        "仅在信任该项目时启用工具；默认每次询问，工具审批由 OMP 处理，工作台不会绕过确认。",
                    ))
                    .when(
                        live.is_some_and(|l| l.ready && !l.busy && l.requests.is_empty()),
                        |d| {
                            d.child(btn(
                                cx,
                                "继续上次任务",
                                I::ArrowRight,
                                move |s, _, _| {
                                    ensure!(
                                        !s.project_io_busy(&s.store.sessions[i].project),
                                        "等待项目快照操作完成"
                                    );
                                    let agent = s.agents.get_mut(&i).context("连接已关闭")?;
                                    ensure!(
                                        !agent.state.busy && agent.state.requests.is_empty(),
                                        "请先完成当前任务"
                                    );
                                    agent.send(json!({"type":"resume"}))
                                },
                            ))
                        },
                    ),
            );
        }
        let search_query = if self.chat_panel == Some(ChatPanel::Search) {
            self.val("conversation_search", cx).trim().to_lowercase()
        } else {
            String::new()
        };
        // Normal rendering touches at most one page. Search indexes the full
        // history once per query, then scans only new records or an edited suffix.
        let searching = !search_query.is_empty();
        let (range, view_scroll, tail, following, matching, shown) = {
            let view = self.transcripts.entry(i).or_default();
            if searching {
                if view.search_index.query() != search_query {
                    view.search.latest();
                    view.search_scroll = ScrollHandle::new();
                    view.search_scroll.scroll_to_bottom();
                }
                let matches =
                    view.search_index
                        .refresh(&search_query, session.messages.len(), |j| {
                            message_matches(&session.messages[j], &search_query)
                        });
                let matching = matches.len();
                let handle = view.search_scroll.clone();
                let range = view.search.range(matching, transcript_position(&handle));
                let following = view.search.following();
                if view
                    .search
                    .take_follow_correction(transcript_position(&handle))
                {
                    handle.scroll_to_bottom();
                }
                let shown = matches[range.clone()].to_vec();
                (
                    range,
                    handle,
                    view.search.is_tail(),
                    following,
                    matching,
                    shown,
                )
            } else {
                let matching = session.messages.len();
                let handle = self.scroll.clone();
                let range = view.timeline.range(matching, transcript_position(&handle));
                let following = view.timeline.following();
                if view
                    .timeline
                    .take_follow_correction(transcript_position(&handle))
                {
                    handle.scroll_to_bottom();
                }
                let shown = range.clone().collect::<Vec<_>>();
                (
                    range,
                    handle,
                    view.timeline.is_tail(),
                    following,
                    matching,
                    shown,
                )
            }
        };
        let show_live = !searching && tail;
        if self.chat_panel == Some(ChatPanel::Search) {
            body = body.child(
                card()
                    .p_3()
                    .gap_2()
                    .child(
                        row()
                            .child(title("查找当前对话"))
                            .child(spacer())
                            .child(btn(cx, "关闭", I::Close, |s, _, _| {
                                s.chat_panel = None;
                                Ok(())
                            })),
                    )
                    .child(self.input("conversation_search"))
                    .child(hint(format!(
                        "匹配 {matching} / {} 条消息；关闭搜索会恢复之前的阅读位置",
                        session.messages.len()
                    ))),
            );
        }
        if matching > 0 || searching || !session.messages.is_empty() {
            body = body.child(self.transcript_navigation(
                i,
                searching,
                range.clone(),
                matching,
                tail,
                following,
                cx,
            ));
        }
        if !show_live && live.is_some_and(|state| state.busy || !state.requests.is_empty()) {
            body = body.child(
                row()
                    .gap_2()
                    .rounded(px(8.))
                    .bg(rgb(GRAY))
                    .p_2()
                    .child(hint(
                        if live.is_some_and(|state| !state.requests.is_empty()) {
                            "有待处理审批或回答，实时任务仍在等待。"
                        } else {
                            "AI 仍在运行；此页保持在你的阅读位置。"
                        },
                    ))
                    .child(spacer())
                    .child(transcript_button(
                        cx,
                        "transcript-live-task",
                        "查看实时任务",
                        move |s, _, _| {
                            s.return_to_live(i);
                            Ok(())
                        },
                    )),
            );
        }
        let mut messages = scroll_list(if searching {
            "conversation-search-results"
        } else {
            "conversation"
        })
        .track_scroll(&view_scroll)
        .gap_4();
        if session.messages.is_empty() {
            messages = messages.child(
                col()
                    .mt_8()
                    .items_center()
                    .gap_3()
                    .child(badge(I::Bot).size(px(52.)))
                    .child(title("今天想完成什么？").text_size(px(22.)))
                    .child(hint("填写任务或选择一个起点，发送前可以继续修改。"))
                    .children(
                        [
                            "梳理项目结构，介绍主要模块和运行方法",
                            "检查当前的 Git 变更，指出可能的问题",
                            "为核心功能补充测试，并告诉我测试结果",
                        ]
                        .into_iter()
                        .map(|t| {
                            click(cx, t, move |s, w, cx| {
                                s.set("prompt", t, w, cx);
                                s.fields["prompt"].update(cx, |f, cx| f.focus(w, cx));
                                Ok(())
                            })
                            .border_1()
                            .border_color(rgb(LINE))
                            .p_3()
                            .w_full()
                            .max_w(px(464.))
                            .child(icon(I::ArrowRight).text_color(rgb(BLUE)))
                            .child(t)
                        }),
                    ),
            );
        }
        if !search_query.is_empty() && matching == 0 {
            messages = messages.child(hint("当前对话没有匹配的消息"));
        }
        for j in shown {
            let m = &session.messages[j];
            let fold = matches!(m.role.as_str(), "思考" | "工具结果" | "调用工具");
            let open = !fold || self.expanded.contains(&(i, j));
            let full = self.long_messages.contains(&(i, j));
            let (display, shortened) = transcript::preview(&m.text, full);
            let mut msg = col()
                .gap_2()
                .p_3()
                .rounded(px(8.))
                .when(m.role == "你", |d| d.bg(rgb(0xf0f6ff)))
                .when(fold, |d| d.bg(rgb(GRAY)))
                .child(
                    row()
                        .child(
                            text(&m.role)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if m.role == "错误" { RED } else { BLUE })),
                        )
                        .child(hint(&m.time))
                        .when(m.snapshot.is_some(), |d| {
                            d.child(
                                click(cx, format!("checkpoint-{j}"), move |s, _, _| {
                                    s.show_snapshot(i, j)
                                })
                                .child(icon(I::Undo2))
                                .child(hint("代码快照")),
                            )
                        })
                        .when(fold, |d| {
                            d.child(
                                click(cx, format!("expand{j}"), move |s, _, _| {
                                    if !s.expanded.insert((i, j)) {
                                        s.expanded.remove(&(i, j));
                                    }
                                    Ok(())
                                })
                                .child(icon(if open { I::ChevronUp } else { I::ChevronDown }))
                                .child(
                                    hint(m.text.chars().take(50).collect::<String>()).truncate(),
                                ),
                            )
                        })
                        .child(spacer())
                        .when(searching, |d| {
                            d.child(transcript_button(
                                cx,
                                format!("locate-message-{j}"),
                                "原文位置",
                                move |s, _, _| s.locate_transcript_message(i, j),
                            ))
                        })
                        .when(
                            m.role == "你" || (m.role == "发送失败" && m.original_prompt.is_some()),
                            |d| {
                                d.child(
                                    click(cx, format!("edit-message-{i}-{j}"), move |s, w, cx| {
                                        let m = &s.store.sessions[i].messages[j];
                                        let value = m
                                            .original_prompt
                                            .clone()
                                            .unwrap_or_else(|| m.text.clone());
                                        ensure!(s.session == Some(i), "会话已改变");
                                        let previous = s.val("prompt", cx);
                                        ensure!(
                                            previous.trim().is_empty(),
                                            "输入框已有草稿，请先保留或清空"
                                        );
                                        s.set("prompt", value, w, cx);
                                        s.keep_draft(cx);
                                        s.fields["prompt"].update(cx, |f, cx| f.focus(w, cx));
                                        s.info("已将文字放回当前会话输入框。再次发送会追加消息，不会修改原历史；附件需重新选择。");
                                        Ok(())
                                    })
                                    .child(hint("复制重发（追加）")),
                                )
                            },
                        )
                        .when(m.role == "你", |d| {
                            d.child(
                                click(cx, format!("edit-branch-{i}-{j}"), move |s, w, cx| {
                                    s.open_entry_fork(i, w, cx)?;
                                    s.info("请选择对应的原生用户消息，再确认新分支修改 / 重答。Studio 显示序号与原生节点不是同一身份。");
                                    Ok(())
                                })
                                .child(hint("分支修改 / 重答")),
                            )
                        })
                        .child(
                            click(cx, format!("copy{j}"), move |s, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    s.store.sessions[i].messages[j].text.clone(),
                                ));
                                s.info("已复制");
                                Ok(())
                            })
                            .child(icon(I::Copy).text_color(rgb(DIM))),
                        ),
                );
            if searching {
                let source = m
                    .original_prompt
                    .as_deref()
                    .filter(|prompt| prompt.to_lowercase().contains(&search_query))
                    .unwrap_or(&m.text);
                msg = msg.child(hint(format!(
                    "匹配：{}",
                    message_excerpt(source, &search_query)
                )));
            }
            if open {
                if m.role == "OMP" {
                    msg = msg.child(markdown(
                        format!("reply-{i}-{j}"),
                        display.to_owned(),
                        w,
                        cx,
                    ));
                } else {
                    msg = msg.child(text(display).line_height(px(23.)));
                }
                if shortened || (full && transcript::needs_preview(&m.text)) {
                    msg = msg.child(
                        row()
                            .gap_2()
                            .when(shortened, |d| {
                                d.child(hint("仅显示长消息开头，复制和导出为完整记录。"))
                            })
                            .child(transcript_button(
                                cx,
                                format!("long-message-{i}-{j}"),
                                if full {
                                    "收起长消息"
                                } else {
                                    "展开完整消息"
                                },
                                move |s, _, _| {
                                    if !s.long_messages.insert((i, j)) {
                                        s.long_messages.remove(&(i, j));
                                    }
                                    Ok(())
                                },
                            )),
                    );
                }
            }
            if !m.images.is_empty() || m.images_omitted > 0 {
                msg = msg.child(media::strip(
                    &format!("message-{i}-{j}"),
                    &m.images,
                    m.images_omitted,
                ));
            }
            messages = messages.child(msg);
        }
        if let Some(l) = live.filter(|_| show_live) {
            if busy {
                messages = messages.child(hint(if !l.ready {
                    "正在启动 OMP…"
                } else if !l.thinking.is_empty() {
                    "思考中…"
                } else {
                    "执行中…"
                }));
            }
            if !l.thinking.is_empty() {
                let key = (i, usize::MAX);
                let opened = self.expanded.contains(&key);
                let full_key = (i, usize::MAX - 1);
                let full = self.long_messages.contains(&full_key);
                let (display, shortened) = transcript::live_preview(&l.thinking, full);
                messages = messages.child(
                    card()
                        .p_3()
                        .bg(rgb(GRAY))
                        .child(
                            click(cx, format!("live-thought-{i}"), move |s, _, _| {
                                if !s.expanded.insert(key) {
                                    s.expanded.remove(&key);
                                }
                                Ok(())
                            })
                            .child(icon(if opened { I::ChevronUp } else { I::ChevronDown }))
                            .child(hint("实时思考")),
                        )
                        .when(opened, |d| {
                            d.child(text(display)).when(
                                shortened || (full && transcript::needs_preview(&l.thinking)),
                                |d| {
                                    d.child(
                                        row()
                                            .gap_2()
                                            .when(shortened, |d| {
                                                d.child(hint("长思考过程 · 正在显示最新部分"))
                                            })
                                            .child(transcript_button(
                                                cx,
                                                "live-thought-long",
                                                if full {
                                                    "收起长思考"
                                                } else {
                                                    "展开完整思考"
                                                },
                                                move |s, _, _| {
                                                    if !s.long_messages.insert(full_key) {
                                                        s.long_messages.remove(&full_key);
                                                    }
                                                    Ok(())
                                                },
                                            )),
                                    )
                                },
                            )
                        }),
                );
            }
            for tool in &l.active_tools {
                let tool_name = string(&tool["toolName"]);
                let call_id = string(&tool["toolCallId"]);
                messages = messages.child(
                    card().p_3().bg(rgb(GRAY)).child(
                        row()
                            .child(pill("工具运行中"))
                            .child(title(tool_name))
                            .child(hint(call_id)),
                    ),
                );
            }
            if !l.partial.is_empty() {
                let key = (i, usize::MAX);
                let full = self.long_messages.contains(&key);
                let (display, shortened) = transcript::live_preview(&l.partial, full);
                messages = messages.child(
                    col()
                        .gap_2()
                        .p_3()
                        .child(
                            row()
                                .child(text("OMP").font_weight(FontWeight::SEMIBOLD))
                                .child(pill("流式回复")),
                        )
                        .child(markdown(
                            format!("live-reply-{i}"),
                            display.to_owned(),
                            w,
                            cx,
                        ))
                        .when(
                            shortened || (full && transcript::needs_preview(&l.partial)),
                            |d| {
                                d.child(
                                    row()
                                        .gap_2()
                                        .when(shortened, |d| {
                                            d.child(hint("长回复 · 正在展示最新部分"))
                                        })
                                        .child(transcript_button(
                                            cx,
                                            "live-long",
                                            if full {
                                                "收起长回复"
                                            } else {
                                                "显示完整实时回复"
                                            },
                                            move |s, _, _| {
                                                if !s.long_messages.insert(key) {
                                                    s.long_messages.remove(&key);
                                                }
                                                Ok(())
                                            },
                                        )),
                                )
                            },
                        ),
                );
            }
            if !l.partial_images.is_empty() {
                messages = messages.child(col().gap_1().child(hint("OMP · 流式图片")).child(
                    media::strip(
                        &format!("live-image-{i}"),
                        l.partial_images.iter().map(|(_, img)| img),
                        0,
                    ),
                ));
            }
            if let Some(q) = l.requests.front() {
                messages = messages
                    .child(hint(format!("待处理请求：{}", l.requests.len())))
                    .child(self.question(i, q, cx));
            }
        }
        body = body.child(messages);
        match self.chat_panel {
            Some(ChatPanel::References) => body = body.child(self.reference_panel(i, cx)),
            Some(ChatPanel::Prompts) => body = body.child(self.prompts_panel(i, cx)),
            Some(ChatPanel::Context | ChatPanel::ConfirmClear) => {
                body = body.child(self.context_panel(i, cx))
            }
            _ => {}
        }
        if let Some(l) = live {
            if !l.steering_messages.is_empty() || !l.follow_up_messages.is_empty() {
                body = body.child(self.queue_view(i, l, cx));
            }
        }
        if let Some((time, msg)) = &session.scheduled {
            body = body.child(
                row()
                    .child(
                        hint(format!(
                            "{} · {msg}",
                            chrono::DateTime::from_timestamp(*time, 0)
                                .unwrap_or_default()
                                .with_timezone(&Local)
                                .format("%m-%d %H:%M")
                        ))
                        .truncate(),
                    )
                    .child(btn(cx, "取消定时", I::Close, move |s, _, _| {
                        s.store.sessions[i].scheduled = None;
                        Ok(())
                    })),
            );
        }
        if self.show_picker {
            body = body.child(self.picker(i, cx));
        } else if self.composer_menu == Some(composer_chrome::Menu::More) {
            body = body.child(self.composer_more_menu(i, cx));
        } else if self.composer_menu == Some(composer_chrome::Menu::Permission) {
            body = body.child(self.composer_permission_menu(i, cx));
        }
        let mut composer = composer_chrome::shell()
            .id("composer-drop")
            .drag_over::<ExternalPaths>(|style, _, _, _| {
                style.bg(rgb(0xe9f2ff)).border_color(rgb(0x4f7fc9))
            })
            .on_drop(cx.listener(move |s, paths: &ExternalPaths, _, cx| {
                let result = s.add_attachments(i, paths.paths().to_vec());
                s.report(result);
                cx.notify();
            }))
            .child(
                div()
                    .key_context("StudioPrompt")
                    .on_action(cx.listener(|s, _: &SendPrompt, w, cx| {
                        if composer_is_composing(&s.fields["prompt"], w, cx) {
                            return;
                        }
                        if s.session.is_some() {
                            let result = s.submit(w, cx);
                            s.report(result);
                            cx.notify();
                        }
                    }))
                    .on_action(cx.listener(|s, _: &ComposerNewline, w, cx| {
                        composer_keys::newline(&s.fields["prompt"], w, cx);
                    }))
                    .on_action(cx.listener(|s, _: &CompleteComposer, w, cx| {
                        if composer_is_composing(&s.fields["prompt"], w, cx) {
                            return;
                        }
                        match s.complete_composer_first(w, cx) {
                            Ok(true) => cx.notify(),
                            Ok(false) => cx.propagate(),
                            Err(e) => {
                                s.report(Err(e));
                                cx.notify();
                            }
                        }
                    }))
                    .capture_action(cx.listener(
                        move |s, _: &gpui_component::input::Paste, w, cx| {
                            // Do not change normal text or mixed clipboard input semantics.
                            // This is scoped to the focused prompt input, never approval fields.
                            let Some(item) = cx.read_from_clipboard() else {
                                cx.propagate();
                                return;
                            };
                            if item.text().is_some_and(|text| !text.is_empty())
                                || !attachments::contains_image(&item)
                            {
                                cx.propagate();
                                return;
                            }
                            cx.stop_propagation();
                            if composer_is_composing(&s.fields["prompt"], w, cx) {
                                return;
                            }
                            let result = s.paste_attachment(i, item);
                            s.report(result);
                            cx.notify();
                        },
                    ))
                    .child(self.input("prompt").appearance(false)),
            );
        if self.attachment_import == Some(i) {
            composer = composer.child(hint(
                "正在后台读取或压缩预览附件… 仍可编辑草稿，处理完成后再发送。",
            ));
        }
        if let Some(offers) = self
            .attachment_compression
            .get(&i)
            .filter(|v| !v.is_empty())
        {
            let mut review = col()
                .gap_2()
                .p_2()
                .border_1()
                .border_color(rgb(0xe1c68e))
                .rounded_md()
                .child(title("图片超过单帧空间 · 请确认压缩建议").text_size(px(13.)));
            for offer in offers {
                let Some(info) = offer.compressed.as_ref() else {
                    continue;
                };
                let id = offer.id.clone();
                let reject = id.clone();
                let (w, h) = offer.dimensions.unwrap_or_default();
                let (a, b) = info.original_dimensions;
                let before = col()
                    .gap_1()
                    .child(
                        img(info.original_preview.clone())
                            .w(px(96.))
                            .h(px(96.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(hint(format!(
                        "原图 {}×{} · {:.1} KB",
                        a,
                        b,
                        info.original_bytes as f64 / 1000.
                    )))
                    .child(hint(info.original_format));
                let mut after = col().gap_1();
                if let Some(preview) = &offer.preview {
                    after = after.child(
                        img(preview.clone())
                            .w(px(96.))
                            .h(px(96.))
                            .object_fit(ObjectFit::Contain),
                    );
                }
                after = after
                    .child(hint(format!(
                        "拟发送 {}×{} · {:.1} KB",
                        w,
                        h,
                        offer.len() as f64 / 1000.
                    )))
                    .child(hint(offer.mime_type().unwrap_or("图片")));
                review = review.child(
                    col()
                        .gap_1()
                        .child(text(&offer.label).w_full().min_w_0().truncate())
                        .child(
                            row()
                                .flex_wrap()
                                .gap_4()
                                .child(before)
                                .child(icon(I::ArrowRight))
                                .child(after),
                        )
                        .when(info.white_background, |d| {
                            d.child(hint("透明区域拟合成为白色；JPEG 可能损失细节"))
                        })
                        .when(
                            !info.white_background && offer.mime_type() == Some("image/jpeg"),
                            |d| d.child(hint("JPEG 有损编码，细节可能减少")),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .child(btn(cx, "使用此压缩图", I::Check, move |s, _, _| {
                                    s.accept_attachment_compression(i, &id)
                                }))
                                .child(btn(cx, "不要此图", I::Close, move |s, _, _| {
                                    s.dismiss_attachment_compression(i, &reject)
                                })),
                        ),
                );
            }
            composer = composer.child(review);
        }
        if let Some(refs) = self.attachment_references.get(&i).filter(|r| !r.is_empty()) {
            let mut review=col().gap_2().p_2().border_1().border_color(rgb(0xb9ccef)).rounded_md()
                .child(hint("大文件无法内嵌；可改用安全项目内 @ 路径。OMP 会尝试展开有限预览，可能截断大文件；工具模式可进一步读取（仍受 OMP 权限限制）。仅对话也支持预览。"));
            for reference in refs {
                let path = reference.path.clone();
                let reject = path.clone();
                review = review.child(
                    row()
                        .flex_wrap()
                        .child(
                            hint(format!(
                                "{} · {} · {:.1} KiB",
                                reference.label,
                                reference.path.display(),
                                reference.bytes as f64 / 1024.
                            ))
                            .truncate(),
                        )
                        .child(btn(cx, "改用 @ 引用", I::File, move |s, w, cx| {
                            s.accept_attachment_reference(i, &path, w, cx)
                        }))
                        .child(btn(cx, "忽略", I::Close, move |s, _, _| {
                            s.dismiss_attachment_reference(i, &reject)
                        })),
                );
            }
            composer = composer.child(review);
        }
        if let Some(panel) = self.composer_completion_panel(i, w, cx) {
            composer = composer.child(panel);
        }
        if let Some(files) = self.attachments.get(&i).filter(|files| !files.is_empty()) {
            let bytes = files.iter().map(Attachment::len).sum::<usize>();
            let wire = attachments::frame_usage(&self.val("prompt", cx), files, "followUp");
            let limit = self.attachment_frame_limit(i);
            composer = composer.child(
                hint(format!(
                    "附件 {} 项 · 原始/确认后 {:.1} KiB · 消息+JSON/base64 {:.1}/{:.1} KiB",
                    files.len(),
                    bytes as f64 / 1024.,
                    wire as f64 / 1024.,
                    limit as f64 / 1024.
                ))
                .text_color(rgb(if wire > limit { RED } else { DIM })),
            );
            let mut list = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .max_h(px(156.))
                .id("attachment-previews")
                .overflow_y_scroll();
            for file in files {
                let id = file.id.clone();
                let mut item = row()
                    .max_w(px(348.))
                    .min_w(px(210.))
                    .p_2()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0xd8e3f2));
                if let Some(preview) = &file.preview {
                    item = item.child(
                        img(preview.clone())
                            .w(px(52.))
                            .h(px(52.))
                            .object_fit(ObjectFit::Contain)
                            .rounded_sm(),
                    );
                } else {
                    item = item.child(icon(I::File));
                }
                let details = match file.dimensions {
                    Some((w, h)) => format!(
                        "{} · {}×{} · {:.1} KB",
                        file.source,
                        w,
                        h,
                        file.len() as f64 / 1000.
                    ),
                    None => format!(
                        "{} · UTF-8 · {:.1} KB",
                        file.source,
                        file.len() as f64 / 1000.
                    ),
                };
                let mut description = col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_1()
                    .child(text(&file.label).truncate())
                    .child(hint(details))
                    .when(file.compressed.is_some(), |d| {
                        d.child(hint("已确认压缩；发送使用该预览的数据"))
                    });
                if let Some(snippet) = file.text_preview() {
                    description = description.child(hint(snippet).truncate());
                }
                item = item.child(description).child(
                    click(cx, format!("remove-{}", file.id), move |s, _, _| {
                        s.remove_attachment(i, &id)
                    })
                    .child(icon(I::Close)),
                );
                list = list.child(item);
            }
            composer = composer.child(list);
        }
        use composer_chrome as chrome;
        let thinking = live
            .map(|l| l.thinking_level.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or(&session.thinking);
        let steering = self.chat_mode.get(&i).copied().unwrap_or(false);
        let delayed = !self.val("minutes", cx).trim().is_empty();
        let can_send = self.save_enabled
            && !session.archived
            && (!self.val("prompt", cx).trim().is_empty()
                || self.attachments.get(&i).is_some_and(|a| !a.is_empty()));
        if delayed {
            composer = composer.child(hint(format!(
                "定时发送 · {} 分钟后",
                self.val("minutes", cx).trim()
            )));
        }
        let toolbar = chrome::toolbar()
            .child(chrome::measured(
                "main-plus",
                chrome::action(
                    cx,
                    chrome::plus(
                        "composer-plus",
                        "添加与更多",
                        self.composer_menu == Some(chrome::Menu::More),
                        cx,
                    ),
                    |s, _, _| {
                        s.toggle_composer_menu(chrome::Menu::More);
                        Ok(())
                    },
                ),
            ))
            .child(chrome::measured(
                "main-permission",
                chrome::action(
                    cx,
                    chrome::chip(
                        "composer-permission",
                        chrome::permission_label(session.readonly, session.follow_runtime_approval),
                        chrome::permission_tip(session.readonly, session.follow_runtime_approval),
                        self.composer_menu == Some(chrome::Menu::Permission),
                        cx,
                    ),
                    |s, _, _| {
                        s.toggle_composer_menu(chrome::Menu::Permission);
                        Ok(())
                    },
                ),
            ))
            .child(spacer())
            .child(chrome::measured(
                "main-model",
                chrome::action(
                    cx,
                    chrome::chip(
                        "composer-model",
                        chrome::model_label(model, thinking),
                        chrome::model_tip(model, thinking),
                        self.show_picker,
                        cx,
                    ),
                    |s, _, _| {
                        s.toggle_composer_menu(chrome::Menu::Model);
                        Ok(())
                    },
                ),
            ))
            .when(busy, |d| {
                d.child(chrome::action(
                    cx,
                    chrome::chip(
                        "composer-queue",
                        if steering { "转向" } else { "排队" },
                        if steering {
                            "当前转向；点击切换排队"
                        } else {
                            "当前排队；点击切换转向"
                        },
                        false,
                        cx,
                    ),
                    move |s, _, _| {
                        s.chat_mode.insert(i, !steering);
                        Ok(())
                    },
                ))
                .child(chrome::action(
                    cx,
                    chrome::stop("composer-stop", cx),
                    move |s, _, _| {
                        s.agents
                            .get_mut(&i)
                            .context("连接已关闭")?
                            .send(json!({"type":"abort"}))
                    },
                ))
            })
            .child(chrome::measured(
                "main-send",
                chrome::action(
                    cx,
                    chrome::send(
                        "composer-send",
                        if delayed {
                            "定时发送"
                        } else if busy && steering {
                            "转向发送"
                        } else if busy {
                            "排队发送"
                        } else {
                            "发送 · Enter"
                        },
                        can_send,
                        cx,
                    ),
                    |s, w, cx| s.submit(w, cx),
                ),
            ));
        body.child(composer.child(toolbar))
    }
    fn queue_view(&self, i: usize, l: &rpc::Live, cx: &C) -> Div {
        let mut list = col()
            .gap_1()
            .max_h(px(170.))
            .id(SharedString::from(format!("queue-scroll-{i}")))
            .overflow_y_scroll();
        for (queue, messages) in [
            ("steering", &l.steering_messages),
            ("followUp", &l.follow_up_messages),
        ] {
            for (n, message) in messages.iter().enumerate() {
                let held = queue == "steering" && n < l.live_steered;
                let first = !messages[..n].contains(message);
                let target = message.clone();
                let promote = target.clone();
                let row=row().child(pill(if queue=="steering" {"转向"} else {"后续"}))
                    .child(text(message).flex_1().min_w_0().truncate())
                    .when(held,|d|d.child(hint("已交付")))
                    .when(!held && !first,|d|d.child(hint("同名消息")))
                    .when(!held && first,|d|d.child(click(cx,format!("queue-remove-{i}-{queue}-{n}"),move|s,_,_|{
                        s.agents.get_mut(&i).context("连接已关闭")?.send(json!({"type":"remove_queued_message","queue":queue,"message":target}))
                    }).child(hint("移除"))))
                    .when(queue=="followUp" && first,|d|d.child(click(cx,format!("queue-promote-{i}-{n}"),move|s,_,_|{
                        ensure!(!s.project_io_busy(&s.store.sessions[i].project), "等待项目快照操作完成");
                        s.agents.get_mut(&i).context("连接已关闭")?.send(json!({"type":"promote_queued_message","message":promote}))
                    }).child(hint("转向"))));
                list = list.child(row);
            }
        }
        card()
            .p_3()
            .gap_2()
            .child(
                row()
                    .child(title("运行队列"))
                    .child(pill(l.queued_count.to_string()))
                    .child(spacer())
                    .child(hint("移除不会自动恢复附件")),
            )
            .child(list)
    }
    pub fn history(&self, cx: &C) -> Div {
        let q = self.val("search", cx).trim().to_lowercase();
        let mut list = scroll_list("history");
        let mut total = 0;
        for i in self.store.session_order(None, self.archive) {
            let t = &self.store.sessions[i];
            let matched = if q.is_empty() {
                None
            } else {
                t.messages.iter().rev().find(|m| message_matches(m, &q))
            };
            if !t.title.to_lowercase().contains(&q) && matched.is_none() {
                continue;
            }
            let excerpt = matched.map(|m| {
                let source = m
                    .original_prompt
                    .as_deref()
                    .filter(|p| p.to_lowercase().contains(&q))
                    .unwrap_or(&m.text);
                format!("{} · {}", m.role, message_excerpt(source, &q))
            });
            let selected_query = matched.map(|_| q.clone());
            total += 1;
            list = list.child(
                row()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .py_2()
                    .child(
                        click(cx, format!("load{i}"), move |s, w, cx| {
                            s.select(i, w, cx)?;
                            if let Some(query) = selected_query.as_ref() {
                                s.chat_panel = Some(ChatPanel::Search);
                                s.set("conversation_search", query.clone(), w, cx);
                            }
                            Ok(())
                        })
                        .flex_1()
                        .min_w_0()
                        .p_2()
                        .gap_3()
                        .child(badge(I::Bot))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(text(&t.title).truncate())
                                .child(hint(format!(
                                    "{}  ·  {}  ·  {} 条消息",
                                    name(&t.project),
                                    t.last_activity(),
                                    t.messages.len()
                                )))
                                .when_some(excerpt, |d, value| d.child(hint(value).truncate())),
                        ),
                    )
                    .child(session_export::entry_button(cx, i, t.id.clone(), true))
                    .child(
                        click(cx, format!("favorite-history-{i}"), move |s, _, _| {
                            s.toggle_favorite(i)
                        })
                        .p_2()
                        .child(icon(if t.favorite { I::Star } else { I::StarOff }))
                        .child(hint(if t.favorite {
                            "已收藏"
                        } else {
                            "收藏"
                        })),
                    )
                    .child(
                        click(cx, format!("archive{i}"), move |s, _, _| {
                            s.archive_session(i)
                        })
                        .p_2()
                        .child(icon(I::Inbox))
                        .child(if t.archived {
                            "移出归档"
                        } else {
                            "归档"
                        }),
                    )
                    .when(t.archived, |d| {
                        d.child(
                            click(cx, format!("delete-history-{i}"), move |s, w, cx| {
                                s.delete_session(i, w, cx)
                            })
                            .p_2()
                            .child(icon(I::Close))
                            .child(hint("删除")),
                        )
                    }),
            );
        }
        col()
            .flex_1()
            .min_h_0()
            .gap_4()
            .child(
                row().child(self.input("search")).child(
                    group()
                        .child(tab(cx, "全部对话", !self.archive, |s, _, _| {
                            s.archive = false;
                            Ok(())
                        }))
                        .child(tab(cx, "已归档", self.archive, |s, _, _| {
                            s.archive = true;
                            Ok(())
                        })),
                ),
            )
            .child(hint(format!("共 {total} 条记录")))
            .child(list)
    }
}

/// TextView retains its parsed state by identity as the stream grows; code can
/// be copied explicitly, never run as a command.
pub fn markdown(id: String, content: String, w: &mut Window, cx: &mut App) -> TextView {
    TextView::markdown(
        SharedString::from(id),
        media::safe_markdown(&content),
        w,
        cx,
    )
    .selectable(true)
    .code_block_actions(|block, _, _| {
        let code = block.code().to_string();
        row()
            .id("copy-code")
            .cursor_pointer()
            .px_2()
            .py_1()
            .child(icon(I::Copy))
            .child(hint("复制代码"))
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(code.clone()))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::{may_mutate_project, message_matches, prompt_history};

    #[test]
    fn native_select_markers_are_presentation_and_ask_recommendation_is_not_selected() {
        let q = serde_json::json!({"options":["One","Two","Done"],"selectionMarker":"checkbox","checkedIndices":[0,2],"markableCount":2});
        assert_eq!(super::select_caption(&q, 0, "One"), "☑ One");
        assert_eq!(super::select_caption(&q, 1, "Two"), "☐ Two");
        assert_eq!(super::select_caption(&q, 2, "Done"), "Done");
        let q = serde_json::json!({"options":["One"],"selectionMarker":"radio","initialIndex":0});
        assert_eq!(super::select_caption(&q, 0, "One"), "○ One");
        let q = serde_json::json!({"questions":[{"id":"q","question":"Choose","header":"Group","multi":true,"recommended":1,"options":[{"label":"A"},{"label":"B"}]}]});
        let parsed = super::parse_ask(&q).unwrap();
        assert_eq!(parsed[0].title, "Group · Choose");
        assert!(parsed[0].multi);
        assert!(parsed[0].options.iter().all(|o| !o.selected));
        assert!(parsed[0].options[1].label.contains("建议（未自动选择）"));
        assert_eq!(parsed[0].options[1].value, "B");
    }
    #[test]
    fn plain_readonly_chat_needs_no_git_snapshot() {
        assert!(!may_mutate_project(true, "hello @src/main.rs"));
        assert!(may_mutate_project(true, "  /native-command"));
        assert!(may_mutate_project(true, "!command"));
        assert!(may_mutate_project(false, "hello"));
    }

    #[test]
    fn prompt_history_is_local_unique_and_never_uses_tool_output() {
        let mut session = crate::data::Session::default();
        session.add("你", "original display\n附件 · readme.txt");
        session.messages.last_mut().unwrap().original_prompt = Some("first input".into());
        session.add("工具结果", "first input should not be recalled");
        session.add("你", "first input");
        session.messages.last_mut().unwrap().original_prompt = Some("first input".into());
        session.add("发送失败", "failure diagnostic");
        session.messages.last_mut().unwrap().original_prompt = Some("retry input".into());
        assert_eq!(
            prompt_history(&session, "")
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>(),
            vec!["retry input", "first input"]
        );
        assert_eq!(prompt_history(&session, "first")[0].1, "first input");
        assert!(message_matches(&session.messages[0], "first"));
        assert!(message_matches(&session.messages[1], "工具结果"));
    }
}
