// A secondary window shares the running agent and history, but keeps an independent saved draft.
use super::*;
struct Popout {
    studio: Entity<Studio>,
    session: usize,
    input: Field,
    scroll: ScrollHandle,
    error: String,
}
pub fn open(i: usize, cx: &mut C) -> Result<()> {
    let studio = cx.entity();
    App::defer(cx, move |cx| {
        if let Err(error) = open_window(i, studio.clone(), cx) {
            studio.update(cx, |s, cx| {
                s.report(Err(error));
                cx.notify();
            });
        }
    });
    Ok(())
}
fn open_window(i: usize, studio: Entity<Studio>, cx: &mut App) -> Result<()> {
    let initial = studio
        .read(cx)
        .store
        .sessions
        .get(i)
        .filter(|s| !s.deleted && !s.archived)
        .context("会话已关闭")?
        .popout_draft
        .clone();
    let bounds = Bounds::centered(None, size(px(640.), px(740.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("OMP Studio · 对话".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let panel = cx.new(|cx: &mut Context<Popout>| {
                cx.observe(&studio, |view, _, cx| {
                    view.scroll.scroll_to_bottom();
                    cx.notify();
                })
                .detach();
                let input = cx.new(|cx| {
                    InputState::new(w, cx)
                        .auto_grow(2, 8)
                        .placeholder("发送给此会话…")
                        .default_value(initial.clone())
                });
                cx.subscribe_in(
                    &input,
                    w,
                    |panel, _, event: &InputEvent, w, cx| match event {
                        InputEvent::Change => panel.keep_draft(cx),
                        InputEvent::PressEnter { secondary: true } => panel.send(w, cx),
                        _ => {}
                    },
                )
                .detach();
                Popout {
                    studio,
                    session: i,
                    input,
                    scroll: ScrollHandle::new(),
                    error: String::new(),
                }
            });
            cx.new(|cx| Root::new(panel, w, cx))
        },
    )?;
    Ok(())
}
impl Popout {
    fn keep_draft(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let i = self.session;
        self.studio.update(cx, |s, cx| {
            if let Some(session) = s
                .store
                .sessions
                .get_mut(i)
                .filter(|session| !session.deleted)
            {
                if session.popout_draft != text {
                    session.popout_draft = text;
                    s.dirty = true;
                    cx.notify();
                }
            }
        });
    }
    fn send(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let message = self.input.read(cx).value().trim().to_owned();
        if message.is_empty() {
            return;
        }
        let i = self.session;
        let result: Result<()> = self.studio.update(cx, |s, cx| {
            ensure!(
                s.attachments.get(&i).is_none_or(Vec::is_empty),
                "请先在主窗口处理待发送附件"
            );
            s.prompt(i, message)?;
            s.store.sessions[i].popout_draft.clear();
            s.dirty = true;
            s.save();
            cx.notify();
            Ok(())
        });
        match result {
            Ok(()) => {
                self.error.clear();
                self.input.update(cx, |f, cx| f.set_value("", w, cx));
            }
            Err(e) => self.error = format!("{e:#}"),
        }
        cx.notify();
    }
    fn answer(&mut self, id: &V, answer: V, cx: &mut Context<Self>) {
        let i = self.session;
        let result: Result<()> = self.studio.update(cx, |s, cx| {
            s.reply(i, id, answer)?;
            cx.notify();
            Ok(())
        });
        match result {
            Ok(()) => self.error.clear(),
            Err(e) => self.error = format!("{e:#}"),
        }
        cx.notify();
    }
    fn action(
        cx: &Context<Self>,
        id: impl Into<String>,
        label: impl Into<String>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        Self::action_style(cx, id, label, f, false)
    }
    fn action_style(
        cx: &Context<Self>,
        id: impl Into<String>,
        label: impl Into<String>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        primary: bool,
    ) -> Stateful<Div> {
        row()
            .id(SharedString::from(id.into()))
            .cursor_pointer()
            .p_2()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if primary { BLUE } else { LINE }))
            .when(primary, |v| v.bg(rgb(BLUE)).text_color(white()))
            .hover(move |v| {
                if primary {
                    v.bg(rgb(0x1d4ed8)).text_color(white())
                } else {
                    v.bg(rgb(GRAY)).text_color(rgb(BLUE))
                }
            })
            .child(label.into())
            .on_click(cx.listener(move |p, _, w, cx| f(p, w, cx)))
    }
    fn question(&self, q: &V, cx: &Context<Self>) -> Div {
        let id = q["id"].clone();
        let mut d = card()
            .p_3()
            .border_color(rgb(BLUE))
            .child(pill(if q["approval"] == true {
                "权限确认"
            } else {
                "等待回答"
            }))
            .child(title(string(&q["title"])))
            .child(text(string(&q["message"])));
        if let Some(path) = q["planFilePath"].as_str() {
            d = d.child(hint(format!("待批准计划：{path}")));
        }
        match string(&q["method"]) {
            "confirm" => {
                let accepted = id.clone();
                let refused = id.clone();
                d = d.child(
                    row()
                        .child(Self::action(cx, "pop-accept", "同意", move |p, _, cx| {
                            p.answer(&accepted, json!({"confirmed":true}), cx)
                        }))
                        .child(Self::action(cx, "pop-refuse", "拒绝", move |p, _, cx| {
                            p.answer(&refused, json!({"confirmed":false}), cx)
                        })),
                );
            }
            "select" => {
                for (n, opt) in q["options"].as_array().into_iter().flatten().enumerate() {
                    let Some(value) = opt.as_str().map(str::to_owned) else {
                        continue;
                    };
                    let target = id.clone();
                    let label = value.clone();
                    let desc = q["optionDetails"]
                        .get(n)
                        .and_then(|v| v["description"].as_str())
                        .unwrap_or("");
                    let label = if desc.is_empty() {
                        label
                    } else {
                        format!("{label}\n{desc}")
                    };
                    d = d.child(Self::action(
                        cx,
                        format!("pop-choice-{n}"),
                        label,
                        move |p, _, cx| p.answer(&target, json!({"value":value}), cx),
                    ));
                }
            }
            _ => {
                d = d.child(hint(
                    "请在主窗口填写完整表单或文字回答。此窗口不会自动提交默认值。",
                ))
            }
        }
        d.child(Self::action(
            cx,
            "pop-cancel",
            "取消请求",
            move |p, _, cx| p.answer(&id, json!({"cancelled":true}), cx),
        ))
    }
}
impl Render for Popout {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let i = self.session;
        // Clone the displayed transcript before constructing Markdown views, whose
        // keyed state is updated through the mutable app context.
        let (session, partial, partial_images, busy, request, steering) = {
            let studio = self.studio.read(cx);
            let Some(s) = studio
                .store
                .sessions
                .get(i)
                .filter(|s| !s.deleted && !s.archived)
            else {
                return col().size_full().p_5().child(title("此会话已关闭"));
            };
            let live = studio.agents.get(&i).map(|a| &a.state);
            (
                s.clone(),
                live.map(|l| l.partial.clone()).unwrap_or_default(),
                live.map(|l| l.partial_images.clone()).unwrap_or_default(),
                live.is_some_and(|l| l.busy),
                live.and_then(|l| l.requests.front().cloned()),
                studio.chat_mode.get(&i).copied().unwrap_or(false),
            )
        };
        let mut msgs = scroll_list("messages").track_scroll(&self.scroll);
        for (j, m) in session.messages.iter().enumerate() {
            let content = if m.role == "OMP" {
                chat::markdown(format!("pop-reply-{i}-{j}"), m.text.clone(), w, cx)
                    .into_any_element()
            } else {
                text(&m.text).line_height(px(22.)).into_any_element()
            };
            let value = m.text.clone();
            msgs = msgs.child(
                col()
                    .gap_2()
                    .p_2()
                    .when(m.role == "你", |d| d.bg(rgb(TINT)))
                    .child(
                        row()
                            .child(hint(format!("{}   {}", m.role, m.time)))
                            .child(spacer())
                            .child(Self::action(
                                cx,
                                format!("pop-copy-{j}"),
                                "复制",
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()))
                                },
                            )),
                    )
                    .child(content)
                    .when(!m.images.is_empty() || m.images_omitted>0,|d|d.child(media::strip(&format!("pop-message-{i}-{j}"),&m.images,m.images_omitted))),
            );
        }
        if busy {
            msgs = msgs.child(hint("执行中…"));
        }
        if !partial.is_empty() {
            msgs = msgs.child(col().gap_2().child(pill("流式回复")).child(chat::markdown(
                format!("pop-live-{i}"),
                partial,
                w,
                cx,
            )));
        }
        if !partial_images.is_empty() {
            msgs=msgs.child(col().gap_1().child(hint("OMP · 流式图片")).child(media::strip(&format!("pop-live-image-{i}"),partial_images.iter().map(|(_,img)|img),0)));
        }
        if let Some(q) = &request {
            msgs = msgs.child(self.question(q, cx));
        }
        let mut actions = row()
            .child(hint("Enter 发送 · Shift+Enter 换行"))
            .child(spacer());
        if busy {
            actions = actions
                .child(Self::action(
                    cx,
                    "pop-steer-mode",
                    if steering {
                        "转向模式"
                    } else {
                        "排队模式"
                    },
                    move |p, _, cx| {
                        p.studio.update(cx, |s, cx| {
                            s.chat_mode.insert(i, !steering);
                            cx.notify();
                        });
                        cx.notify();
                    },
                ))
                .child(Self::action(
                    cx,
                    "pop-stop",
                    "停止本轮",
                    move |p, _, cx| {
                        let result = p.studio.update(cx, |s, _| {
                            s.agents
                                .get_mut(&i)
                                .context("连接已关闭")?
                                .send(json!({"type":"abort"}))
                        });
                        if let Err(e) = result {
                            p.error = format!("{e:#}");
                        }
                        cx.notify();
                    },
                ));
        }
        actions = actions.child(Self::action_style(
            cx,
            "send",
            if busy && steering {
                "转向发送"
            } else if busy {
                "排队发送"
            } else {
                "发送"
            },
            |p, w, cx| p.send(w, cx),
            true,
        ));
        col()
            .size_full()
            .p_5()
            .gap_4()
            .bg(white())
            .text_color(rgb(INK))
            .text_size(px(14.))
            .child(
                row()
                    .child(badge(I::Bot))
                    .child(title(&session.title).truncate())
                    .child(spacer())
                    .child(pill(name(&session.project))),
            )
            .child(msgs)
            .child(text(&self.error).text_color(rgb(RED)))
            .child(
                div()
                    .key_context("StudioPrompt")
                    .on_action(cx.listener(|p, _: &SendPrompt, w, cx| {
                        if !composer_is_composing(&p.input, w, cx) {
                            p.send(w, cx);
                        }
                    }))
                    .child(Input::new(&self.input)),
            )
            .child(actions)
    }
}
