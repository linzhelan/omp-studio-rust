//! Explicit local export from chat or archived/unarchived history.
//! The native save dialog only chooses a path; no bytes are written before
//! a separate reviewed confirmation in this GPUI dialog.
mod engine;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod native_probe;

use super::*;
use engine::{Destination, MAX_MESSAGES, Payload, Receipt, Stamp};

const TITLE: &str = "OMP Studio · 导出对话";

pub(crate) fn entry_button(cx: &C, index: usize, id: String, history: bool) -> Div {
    let control = format!(
        "session-export-{}-{index}",
        if history { "history" } else { "chat" }
    );
    let action = row()
        .id(SharedString::from(control.clone()))
        .cursor_pointer()
        .rounded(px(8.))
        .hover(|d| d.bg(rgb(TINT)))
        .on_click(cx.listener(move |s, _, _, cx| {
            if s.store
                .sessions
                .get(index)
                .is_some_and(|r| r.id == id && !r.deleted)
            {
                open(index, id.clone(), cx);
            } else {
                s.report(Err(anyhow::anyhow!("会话已改变或删除")));
            }
            // Opening an export dialog is read-only, not a history edit.
            cx.notify();
        }))
        .p_2()
        .text_color(rgb(BLUE))
        .child(icon(I::File))
        .child(if history { "导出" } else { "导出 Markdown" });
    #[cfg(all(test, any(windows, target_os = "linux")))]
    let action = native_probe::mark(control, action);
    div().child(action)
}

fn open(index: usize, id: String, cx: &mut C) {
    let studio = cx.entity();
    App::defer(cx, move |cx| {
        if let Err(error) = open_window(index, id, studio.clone(), cx) {
            studio.update(cx, |s, cx| {
                s.report(Err(error));
                cx.notify();
            });
        }
    });
}
fn open_window(index: usize, id: String, studio: Entity<Studio>, cx: &mut App) -> Result<()> {
    let stamp = {
        let s = studio.read(cx);
        let session = s
            .store
            .sessions
            .get(index)
            .filter(|r| r.id == id && !r.deleted)
            .context("会话已改变或删除")?;
        Stamp::of(session)?
    };
    let live = cx.windows();
    let existing = studio.update(cx, |s, _| {
        s.export_windows.retain(|_, handle| live.contains(handle));
        s.export_windows.get(&id).copied()
    });
    if let Some(existing) = existing {
        if existing.update(cx, |_, w, _| w.activate_window()).is_ok() {
            return Ok(());
        }
        studio.update(cx, |s, _| {
            s.export_windows.remove(&id);
        });
    }
    let owner = studio.clone();
    let bounds = Bounds::centered(None, size(px(625.), px(570.)), cx);
    let handle = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(TITLE.into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let field = cx
                .new(|cx| InputState::new(w, cx).placeholder("现有文件夹内的新 .md 文件完整路径"));
            let panel = cx.new(|_| Dialog {
                studio,
                index,
                stamp,
                field,
                stage: Stage::Draft,
                error: String::new(),
                notice: String::new(),
            });
            let weak = panel.downgrade();
            w.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |p, cx| {
                    if matches!(p.stage, Stage::Writing) {
                        p.notice = "正在完成已确认的新文件写入，请等待结果。".into();
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
            });
            cx.new(|cx| Root::new(panel, w, cx))
        },
    )?;
    owner.update(cx, |s, _| {
        s.export_windows.insert(id, handle.into());
    });
    Ok(())
}

enum Stage {
    Draft,
    Choosing,
    Checking,
    Reviewed(Destination),
    Capturing(usize),
    Writing,
    Done(Receipt),
}
struct Dialog {
    studio: Entity<Studio>,
    index: usize,
    stamp: Stamp,
    field: Field,
    stage: Stage,
    error: String,
    notice: String,
}
fn selected_session<'a>(studio: &'a Studio, index: usize, id: &str) -> Result<&'a data::Session> {
    studio
        .store
        .sessions
        .get(index)
        .filter(|r| r.id == id && !r.deleted)
        .context("会话已改变或删除")
}
fn stable_session<'a>(
    studio: &'a Studio,
    index: usize,
    stamp: &Stamp,
) -> Result<&'a data::Session> {
    let session = selected_session(studio, index, &stamp.id)?;
    ensure!(
        stamp.matches(session),
        "记录已变化，请刷新记录并重新确认导出"
    );
    ensure!(
        session.scheduled.is_none()
            && !studio.forking_sessions.contains(&index)
            && !studio.pending_snapshots.contains_key(&index)
            && !studio.finishing_snapshots.contains_key(&index)
            && !studio.project_io_busy(&session.project)
            && !studio.agents.get(&index).is_some_and(|a| a.state.busy
                || a.state.queued_count > 0
                || !a.state.requests.is_empty()),
        "请等待当前会话结束运行、队列、审批、定时任务或快照处理后再导出"
    );
    Ok(session)
}

impl Dialog {
    fn report(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => self.error.clear(),
            Err(e) => self.error = format!("{e:#}"),
        }
        cx.notify();
    }
    fn refresh(&mut self, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            matches!(self.stage, Stage::Draft | Stage::Reviewed(_)),
            "正在处理导出"
        );
        let session = selected_session(self.studio.read(cx), self.index, &self.stamp.id)?;
        self.stamp = Stamp::of(session)?;
        self.notice = "已更新选中会话的记录数量。请确认后导出。".into();
        Ok(())
    }
    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        ensure!(matches!(self.stage, Stage::Draft), "正在处理导出");
        let initial = dirs::document_dir()
            .or_else(dirs::home_dir)
            .context("无法找到初始目录，请填写完整路径")?;
        let suffix = self
            .stamp
            .id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect::<String>();
        let suggested = format!(
            "OMP-Studio-{}.md",
            if suffix.is_empty() {
                "conversation"
            } else {
                &suffix
            }
        );
        self.stage = Stage::Choosing;
        self.notice.clear();
        let paths = cx.prompt_for_new_path(&initial, Some(&suggested));
        cx.spawn_in(w, async move |this, cx| {
            let selected = paths.await;
            let _ = this.update_in(cx, |p, w, cx| {
                p.stage = Stage::Draft;
                match selected {
                    Ok(Ok(Some(path))) => match path.to_str() {
                        Some(s) => {
                            p.field.update(cx, |i, cx| i.set_value(s.to_owned(), w, cx));
                            p.notice = "已选择路径，尚未写入文件。请核对保存位置。".into();
                        }
                        None => p.error = "文件路径不是 UTF-8，请选择其他位置。".into(),
                    },
                    Ok(Ok(None)) => p.notice = "已取消选择，未创建文件。".into(),
                    _ => p.error = "系统文件选择器无法打开，请直接填写完整路径。".into(),
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
    fn check(&mut self, cx: &mut Context<Self>) -> Result<()> {
        ensure!(matches!(self.stage, Stage::Draft), "正在处理导出");
        let text = self.field.read(cx).value().to_string();
        ensure!(!text.trim().is_empty(), "请选择保存位置或输入完整路径");
        let chosen = PathBuf::from(text);
        self.stage = Stage::Checking;
        self.notice.clear();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Destination::inspect(chosen)
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("保存位置核对任务异常结束")))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |p, cx| {
                match result {
                    Ok(destination) => {
                        p.stage = Stage::Reviewed(destination);
                        p.error.clear();
                    }
                    Err(e) => {
                        p.stage = Stage::Draft;
                        p.error = format!("{e:#}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
    fn save(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let Stage::Reviewed(destination) = &self.stage else {
            anyhow::bail!("请先核对保存位置")
        };
        let destination = destination.clone();
        stable_session(self.studio.read(cx), self.index, &self.stamp)?;
        let mut payload = Payload::new(self.stamp.clone())?;
        self.stage = Stage::Capturing(0);
        self.notice.clear();
        cx.spawn(async move |this, cx| {
            loop {
                // Clone only bounded message text chunks while briefly
                // borrowing the actual selected session on the UI thread.
                // Never copy an entire Session or its encoded image buffers.
                let next = this.update(cx, |p, cx| -> Result<bool> {
                    ensure!(matches!(p.stage, Stage::Capturing(_)), "导出已取消");
                    let done =
                        payload.pull(stable_session(p.studio.read(cx), p.index, &p.stamp)?)?;
                    p.stage = Stage::Capturing(payload.count());
                    cx.notify();
                    Ok(done)
                });
                match next {
                    Ok(Ok(true)) => break,
                    Ok(Ok(false)) => {
                        Timer::after(Duration::from_millis(1)).await;
                    }
                    Ok(Err(error)) => {
                        let _ = this.update(cx, |p, cx| {
                            p.stage = Stage::Reviewed(destination.clone());
                            p.error = format!("{error:#}");
                            cx.notify();
                        });
                        return;
                    }
                    Err(_) => return, // Window closed before any file write.
                }
            }
            let target = destination.clone();
            // Recheck the exact recorded session one final time before the
            // local filesystem worker receives the immutable text snapshot.
            let task = this.update(cx, move |p, cx| -> Result<Task<Result<Receipt>>> {
                ensure!(matches!(p.stage, Stage::Capturing(_)), "导出已取消");
                stable_session(p.studio.read(cx), p.index, &p.stamp)?;
                p.stage = Stage::Writing;
                cx.notify();
                Ok(cx.background_executor().spawn(async move {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        engine::write_new(target, payload)
                    }))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("导出异常结束，请检查所选路径")))
                }))
            });
            let task = match task {
                Ok(Ok(task)) => task,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |p, cx| {
                        p.stage = Stage::Reviewed(destination.clone());
                        p.error = format!("{error:#}");
                        cx.notify();
                    });
                    return;
                }
                Err(_) => return,
            };
            let result = task.await;
            let _ = this.update(cx, |p, cx| {
                match result {
                    Ok(receipt) => {
                        p.stage = Stage::Done(receipt);
                        p.error.clear();
                    }
                    Err(error) => {
                        p.stage = Stage::Draft;
                        p.error = format!("{error:#}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
}

fn action(
    cx: &Context<Dialog>,
    id: &'static str,
    label: &'static str,
    primary: bool,
    f: impl Fn(&mut Dialog, &mut Window, &mut Context<Dialog>) -> Result<()> + 'static,
) -> Div {
    let base = row()
        .id(id)
        .cursor_pointer()
        .px_3()
        .py_2()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if primary { BLUE } else { LINE }))
        .bg(rgb(if primary { BLUE } else { 0xffffff }))
        .text_color(rgb(if primary { 0xffffff } else { INK }))
        .hover(move |b| {
            if primary {
                b.bg(rgb(0x1d4ed8))
            } else {
                b.bg(rgb(TINT))
            }
        })
        .child(label)
        .on_click(cx.listener(move |p, _, w, cx| {
            let result = f(p, w, cx);
            p.report(result, cx);
        }));
    #[cfg(all(test, any(windows, target_os = "linux")))]
    let base = native_probe::mark(id.into(), base);
    div().child(base)
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content=col().w_full().p_5().gap_4().bg(white()).text_color(rgb(INK))
            .child(row().child(badge(I::File)).child(title("导出对话 · Markdown")))
            .child(card().p_3().gap_1()
                .child(title(&self.stamp.title))
                .child(hint(format!("{} · {} · {} 条已记录消息 · {}",name(&self.stamp.project),if self.stamp.archived{"已归档"}else{"本地会话"},self.stamp.count,self.stamp.activity())))
                .child(hint("仅导出本地已记录的消息文字及图片数量，不附加图片数据、附件文件、未发送草稿、模型凭据或原生会话文件。记录文字本身可能包含敏感内容，请勿保存到不可信的共享或同步位置。")));
        if !self.error.is_empty() {
            content = content.child(text(&self.error).text_color(rgb(RED)).whitespace_normal());
        }
        if !self.notice.is_empty() {
            content = content.child(hint(&self.notice));
        }
        content=match &self.stage {
            Stage::Draft=>content.child(card().p_3().gap_2()
                .child(title("保存到新的本地 Markdown 文件"))
                .child(Input::new(&self.field))
                .child(row().flex_wrap()
                    .child(action(cx,"choose","选择保存位置",false,|p,w,cx|p.choose(w,cx)))
                    .child(action(cx,"check","核对保存位置",true,|p,_,cx|p.check(cx))))
                .child(hint("支持填写绝对路径；目标文件必须不存在。选择路径不会自动写入。")))
                .child(row().flex_wrap()
                    .child(action(cx,"refresh","刷新记录",false,|p,_,cx|p.refresh(cx)))
                    .child(action(cx,"cancel","取消",false,|_,w,_|{w.remove_window();Ok(())}))),
            Stage::Choosing=>content.child(hint("等待系统文件选择器…")),
            Stage::Checking=>content.child(hint("正在后台核对文件名与保存目录…")),
            Stage::Reviewed(destination)=>content.child(card().p_3().gap_2()
                .child(title("确认创建新文件"))
                .child(text(destination.path.display().to_string()).whitespace_normal())
                .child(hint(format!("{} 条消息 · 文本导出上限 32 MiB / {MAX_MESSAGES} 条记录。现有文件绝不会被替换。",self.stamp.count)))
                .child(row().flex_wrap()
                    .child(action(cx,"back","更改位置",false,|p,_,_|{p.stage=Stage::Draft;Ok(())}))
                    .child(action(cx,"refresh","刷新记录",false,|p,_,cx|p.refresh(cx)))
                    .child(action(cx,"save","确认导出",true,|p,_,cx|p.save(cx)))
                    .child(action(cx,"cancel","取消",false,|_,w,_|{w.remove_window();Ok(())})))),
            Stage::Capturing(n)=>content.child(hint(format!("正在分批读取本会话记录 {n} / {}。关闭窗口可取消，尚未写入文件。",self.stamp.count))),
            Stage::Writing=>content.child(hint("正在后台写入已确认的新文件，完成前请勿关闭窗口…")),
            Stage::Done(receipt)=>content.child(card().p_3().gap_2()
                .child(title("Markdown 文件已保存"))
                .child(text(receipt.path.display().to_string()).whitespace_normal())
                .child(hint(format!("{} 条消息 · {} 字节",receipt.messages,receipt.bytes)))
                .child(row().flex_wrap()
                    .child(action(cx,"copy-path","复制文件路径",false,|p,_,cx|{
                        let Stage::Done(receipt)=&p.stage else{anyhow::bail!("没有导出结果")};
                        cx.write_to_clipboard(ClipboardItem::new_string(receipt.path.display().to_string()));
                        p.notice="已复制保存路径。".into();Ok(())
                    }))
                    .child(action(cx,"done","完成",true,|_,w,_|{w.remove_window();Ok(())})))),
        };
        scroll_list("session-export-scroll")
            .size_full()
            .child(content)
    }
}
