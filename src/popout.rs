// A secondary window shares the same running agent and history, but owns its input and scroll state.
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
    // Opening a window renders it synchronously. Wait until the main view's
    // click handler releases its mutable borrow of Studio.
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
                });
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
impl Render for Popout {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let i = self.session;
        let studio = self.studio.read(cx);
        let s = &studio.store.sessions[i];
        let live = studio.agents.get(&i).map(|a| &a.state);
        let mut msgs = scroll_list("messages").track_scroll(&self.scroll);
        for m in &s.messages {
            msgs = msgs.child(
                col()
                    .gap_1()
                    .child(hint(format!("{}   {}", m.role, m.time)))
                    .child(text(&m.text)),
            );
        }
        if let Some(l) = live {
            msgs = msgs.child(text(&l.partial));
            if !l.requests.is_empty() {
                msgs = msgs.child(pill("请回到主窗口处理审批请求"));
            }
        }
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
                    .child(title(&s.title).truncate())
                    .child(spacer())
                    .child(pill(name(&s.project))),
            )
            .child(msgs)
            .child(text(&self.error).text_color(rgb(RED)))
            .child(Input::new(&self.input))
            .child(
                row().justify_end().child(primary(
                    row()
                        .id("send")
                        .cursor_pointer()
                        .rounded(px(8.))
                        .h_9()
                        .px_4()
                        .child(icon(I::ArrowUp))
                        .child("发送")
                        .on_click(cx.listener(|panel, _, w, cx| {
                            let message = panel.input.read(cx).value().to_string();
                            if message.trim().is_empty() {
                                return;
                            }
                            let result = panel.studio.update(cx, |s, cx| {
                                ensure!(
                                    s.attachments.get(&panel.session).is_none_or(Vec::is_empty),
                                    "请先在主窗口处理待发送附件"
                                );
                                s.prompt(panel.session, message)?;
                                cx.notify();
                                Ok(())
                            });
                            match result {
                                Ok(()) => {
                                    panel.error.clear();
                                    panel.input.update(cx, |f, cx| f.set_value("", w, cx));
                                }
                                Err(e) => panel.error = format!("{e:#}"),
                            }
                            cx.notify();
                        })),
                )),
            )
    }
}
