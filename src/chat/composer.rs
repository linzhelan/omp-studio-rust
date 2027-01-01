//! Completion adapter over GPUI InputState, preserving IME, caret, undo, and drafts.
use super::completion::{self, Choice, Context as Token, Trigger};
use super::*;

pub(crate) fn current(field: &Field, cx: &App) -> Option<Token> {
    let input = field.read(cx);
    completion::at(&input.value().to_string(), input.cursor())
}
pub(crate) fn options(token: &Token, live: Option<&rpc::Live>) -> Vec<Choice> {
    completion::choices(
        &token.trigger,
        live.map_or(&[], |l| l.commands.as_slice()),
        live.map_or(&[], |l| l.workers.as_slice()),
    )
}
pub(crate) fn valid(
    token: &Token,
    expected: &Token,
    choice: &Choice,
    live: Option<&rpc::Live>,
) -> bool {
    completion::validate_choice(
        token,
        expected,
        choice,
        live.map_or(&[], |l| l.commands.as_slice()),
        live.map_or(&[], |l| l.workers.as_slice()),
    )
}
/// The only edit path: GPUI takes UTF-16 ranges, honors undo, and emits Change.
/// Do not call set_value, which resets multiline caret and discards selection.
pub(crate) fn replace(
    field: &Field,
    expected: &Token,
    insert: &str,
    w: &mut Window,
    cx: &mut App,
) -> Result<()> {
    ensure!(!composer_is_composing(field, w, cx), "请先完成输入法组合");
    let token = current(field, cx).context("补全位置已改变")?;
    ensure!(&token == expected, "输入已改变，请重新选择补全");
    let text = field.read(cx).value().to_string();
    let (range, replacement) =
        completion::replacement(&text, &token, insert).context("补全范围无效")?;
    ensure!(
        text.len()
            .saturating_sub(token.range.len())
            .saturating_add(replacement.len())
            < PROMPT_WIRE_LIMIT,
        "输入过长，请先拆分"
    );
    field.update(cx, |input, icx| {
        let selected = gpui::EntityInputHandler::selected_text_range(input, false, w, icx)
            .context("无法确认光标位置")?;
        ensure!(selected.range.is_empty(), "请先取消文本选区，再补全");
        gpui::EntityInputHandler::replace_text_in_range(input, Some(range), &replacement, w, icx);
        input.focus(w, icx);
        Ok(())
    })
}
impl Studio {
    pub(crate) fn connect_composer_catalog(&mut self, i: usize, id: &str) -> Result<()> {
        ensure!(
            self.save_enabled
                && self
                    .store
                    .sessions
                    .get(i)
                    .is_some_and(|s| s.id == id && !s.deleted && !s.archived),
            "会话已关闭或只读"
        );
        self.agent(i)?;
        Ok(())
    }
    fn composer_session(&self, i: usize, id: &str) -> Result<()> {
        ensure!(
            self.save_enabled && self.session == Some(i),
            "当前会话已改变或只读"
        );
        ensure!(
            self.store
                .sessions
                .get(i)
                .is_some_and(|s| s.id == id && !s.deleted && !s.archived),
            "会话已关闭或改变"
        );
        Ok(())
    }
    fn choose_completion(
        &mut self,
        i: usize,
        id: &str,
        expect: &Token,
        choice: &Choice,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        self.composer_session(i, id)?;
        let field = self.fields["prompt"].clone();
        let now = current(&field, cx).context("补全位置已改变")?;
        ensure!(
            valid(&now, expect, choice, self.agents.get(&i).map(|a| &a.state)),
            "运行时目录、目标 Agent 或输入已变化，请重新选择"
        );
        replace(&field, expect, &choice.insertion, w, cx)?;
        self.keep_draft(cx);
        Ok(())
    }
    pub(super) fn complete_composer_first(&mut self, w: &mut Window, cx: &mut C) -> Result<bool> {
        if self.chat_panel == Some(ChatPanel::References)
            || composer_is_composing(&self.fields["prompt"], w, cx)
        {
            return Ok(false);
        }
        let Some(i) = self.session else {
            return Ok(false);
        };
        let Some(token) = current(&self.fields["prompt"], cx) else {
            return Ok(false);
        };
        let Some(choice) = options(&token, self.agents.get(&i).map(|a| &a.state))
            .into_iter()
            .next()
        else {
            return Ok(false);
        };
        let id = self.store.sessions[i].id.clone();
        self.choose_completion(i, &id, &token, &choice, w, cx)?;
        Ok(true)
    }
    fn open_completion_files(
        &mut self,
        i: usize,
        id: &str,
        expected: &Token,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        self.composer_session(i, id)?;
        ensure!(
            !composer_is_composing(&self.fields["prompt"], w, cx),
            "请先完成输入法组合"
        );
        let now = current(&self.fields["prompt"], cx).context("引用位置已改变")?;
        ensure!(&now == expected, "输入已改变，请重新选择");
        let Trigger::Mention { query, .. } = &now.trigger else {
            anyhow::bail!("当前不是文件引用");
        };
        self.chat_panel = Some(ChatPanel::References);
        self.show_picker = false;
        self.reference_search.reset();
        self.reference_search.inline_token = Some((id.to_owned(), expected.clone()));
        self.set("attached", query.clone(), w, cx);
        self.schedule_reference_search(cx);
        self.focus_field("attached", w, cx);
        Ok(())
    }
    pub(super) fn composer_completion_panel(
        &self,
        i: usize,
        w: &mut Window,
        cx: &mut C,
    ) -> Option<Div> {
        if self.chat_panel == Some(ChatPanel::References)
            || !self.save_enabled
            || composer_is_composing(&self.fields["prompt"], w, cx)
        {
            return None;
        }
        let session = self
            .store
            .sessions
            .get(i)
            .filter(|s| !s.deleted && !s.archived)?;
        let token = current(&self.fields["prompt"], cx)?;
        let live = self.agents.get(&i).map(|a| &a.state);
        let picks = options(&token, live);
        let mention = matches!(token.trigger, Trigger::Mention { .. });
        if !mention && picks.is_empty() && matches!(token.trigger, Trigger::Subcommand { .. }) {
            return None;
        }
        let mut panel = card().gap_2().child(
            row()
                .child(title(if mention {
                    "@ 引用补全"
                } else {
                    "OMP 原生指令补全"
                }))
                .child(spacer())
                .when(!picks.is_empty(), |r| {
                    r.child(hint("Tab 补全首项 · 点击即可填入"))
                }),
        );
        if mention {
            let id = session.id.clone();
            let expected = token.clone();
            panel=panel.child(btn(cx,"查找项目文件 / 文件夹",I::File,move|s,w,cx|s.open_completion_files(i,&id,&expected,w,cx)))
                .child(hint("Agent 引用使用本会话真实 ID 对应的 agent:// URI；引用不等于向 Agent 发送消息。跨会话 Agent 未由此 RPC 列出。"));
            if picks.is_empty() {
                panel = panel.child(hint("没有匹配的原生子 Agent；仍可引用项目文件。"));
            }
        } else if live.is_none() {
            let id = session.id.clone();
            panel = panel
                .child(hint("此会话尚未连接；只有 OMP 返回的实际指令才提供补全。"))
                .child(btn(
                    cx,
                    "连接 OMP 获取原生指令",
                    I::Redo2,
                    move |s, _, _| {
                        s.composer_session(i, &id)?;
                        s.connect_composer_catalog(i, &id)
                    },
                ));
        } else if let Some(live) = live {
            if !live.ready {
                panel = panel.child(hint("正在连接 OMP，等待原生指令目录。"));
            } else if picks.is_empty() {
                let id = session.id.clone();
                panel = panel
                    .child(hint("未找到已公布且能保持当前会话绑定的指令。"))
                    .child(btn(
                        cx,
                        "刷新原生指令目录",
                        I::Redo2,
                        move |s, _, _| {
                            s.composer_session(i, &id)?;
                            s.agents
                                .get_mut(&i)
                                .context("连接已关闭")?
                                .send(json!({"type":"get_available_commands"}))
                        },
                    ));
            }
            panel = panel.child(hint(
                "补全只填入草稿；需主动发送才执行。切换会话、迁移目录和清理等操作请使用工作台。",
            ));
        }
        if !picks.is_empty() {
            let mut list = col()
                .gap_1()
                .max_h(px(210.))
                .id(SharedString::from(format!("composer-completion-{i}")))
                .overflow_y_scroll();
            for (n, choice) in picks.into_iter().enumerate() {
                let id = session.id.clone();
                let expect = token.clone();
                let label = choice.label.clone();
                let desc = choice.detail.clone();
                list = list.child(
                    click(cx, format!("composer-pick-{i}-{n}"), move |s, w, cx| {
                        s.choose_completion(i, &id, &expect, &choice, w, cx)
                    })
                    .p_2()
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(text(label))
                            .child(hint(desc)),
                    ),
                );
            }
            panel = panel.child(list);
        }
        Some(panel)
    }
    /// Preserve manual file picker behavior unless actively replacing a typed @ token.
    pub(super) fn apply_inline_file_reference(
        &mut self,
        reference: &references::Reference,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<bool> {
        let Some((id, token)) = self.reference_search.inline_token.clone() else {
            return Ok(false);
        };
        let i = self.session.context("当前会话已改变")?;
        self.composer_session(i, &id)?;
        let field = self.fields["prompt"].clone();
        // If the draft or caret moved while the async search was open, do not
        // silently replace whichever @ token happens to be at the new caret.
        replace(&field, &token, &reference.token, w, cx)?;
        self.keep_draft(cx);
        Ok(true)
    }
}
