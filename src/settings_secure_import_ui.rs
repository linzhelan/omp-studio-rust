//! Unpublished GUI capability prototype. No InputState, text history,
//! clipboard read/write, IME, paste, or show-secret toggle. This module is
//! unreachable from production settings until a verified release is pinned.
use super::secure_import::{self, ConfirmedImport, ReadyImport, Secret};
use super::*;

pub(super) fn availability_card() -> Div {
    card().child(title("严格加密 API Key 录入（尚未启用）"))
        .child(hint("仅当经发布审核的固定 Windows OMP 二进制、严格加密能力与后续凭据生命周期验证均满足时，才可使用隔离秘密录入。"))
        .child(hint("当前 Studio 不采集 API Key，不调用普通 auth import，也不会回退到明文。请沿用官方登录或已有环境变量名称配置。"))
}
// A future explicit provider action may call prepare on a background worker,
// then hand the independently verified single-use permit to this window.
// Do not expose this function as a general-purpose text input or call it from
// an ordinary settings/password field.
pub(super) fn open_verified(
    ready: ReadyImport,
    cx: &mut App,
) -> std::result::Result<(), secure_import::Failure> {
    if !secure_import::production_enabled() {
        return Err(secure_import::Failure::Disabled);
    }
    let bounds = Bounds::centered(None, size(px(620.), px(500.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("OMP Studio · 严格加密录入".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let dialog = cx.new(|cx: &mut Context<Dialog>| Dialog::new(ready, cx));
            cx.new(|cx| Root::new(dialog, w, cx))
        },
    )
    .map_err(|_| secure_import::Failure::Launch)?;
    Ok(())
}
enum Stage {
    Review(ReadyImport),
    Entry(ConfirmedImport, Secret),
    Running,
    Result(&'static str),
    Cancelled,
}
struct Dialog {
    stage: Stage,
    provider: String,
    profile: PathBuf,
    runtime: PathBuf,
    focus: FocusHandle,
}
impl Dialog {
    fn new(ready: ReadyImport, cx: &mut Context<Self>) -> Self {
        let provider = ready.provider().to_owned();
        let profile = ready.profile().to_owned();
        let runtime = ready.runtime_path().to_owned();
        Self {
            stage: Stage::Review(ready),
            provider,
            profile,
            runtime,
            focus: cx.focus_handle(),
        }
    }
    fn cancel(&mut self, cx: &mut Context<Self>) {
        // Replacing Review/Entry drops the unique permit and zeroizes any
        // actual secret. An already submitted write cannot be "undone".
        if !matches!(self.stage, Stage::Running) {
            self.stage = Stage::Cancelled;
            cx.notify();
        }
    }
    fn consent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !secure_import::production_enabled() {
            self.stage = Stage::Result(secure_import::Failure::Disabled.label());
            cx.notify();
            return;
        }
        if !matches!(self.stage, Stage::Review(_)) {
            return;
        }
        let Stage::Review(ready) = std::mem::replace(&mut self.stage, Stage::Cancelled) else {
            return;
        };
        // Allocate secret storage only after the explicit review button.
        self.stage = Stage::Entry(ready.confirm(), Secret::empty());
        self.focus.focus(w);
        cx.notify();
    }
    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Stage::Entry(_, secret) = &mut self.stage else {
            return;
        };
        let key = &event.keystroke;
        // Consume editing shortcuts within the isolated focus. Never send
        // them to the app workbench, terminal, clipboard or edit history.
        if key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.platform
            || key.modifiers.function
        {
            cx.stop_propagation();
            return;
        }
        match key.key.as_str() {
            "escape" => secret.clear(),
            "backspace" => secret.erase(),
            "enter" | "tab" | "delete" => {}
            _ => {
                if let Some(ch) = key.key_char.as_deref() {
                    let _ = secret.push(ch);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        if !secure_import::production_enabled() {
            self.stage = Stage::Result(secure_import::Failure::Disabled.label());
            cx.notify();
            return;
        }
        if !matches!(self.stage,Stage::Entry(_,ref secret)if secret.len()>=8) {
            return;
        }
        let Stage::Entry(target, secret) = std::mem::replace(&mut self.stage, Stage::Running)
        else {
            return;
        };
        // No secret ever enters the global Studio job/status/store. Only the
        // fixed classified result reaches the window; no automatic retry.
        let task = cx
            .background_executor()
            .spawn(async move { target.submit(secret) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let label = match result {
                Ok(()) => {
                    "OMP 已确认此次 API Key 严格加密导入；不代表后续操作永远不会降低加密状态。"
                }
                Err(e) => e.label(),
            };
            let _ = this.update(cx, |dialog, cx| {
                dialog.stage = Stage::Result(label);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
fn dialog_action(
    cx: &Context<Dialog>,
    id: &'static str,
    label: &'static str,
    f: impl Fn(&mut Dialog, &mut Window, &mut Context<Dialog>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .cursor_pointer()
        .p_2()
        .border_1()
        .border_color(rgb(LINE))
        .rounded_md()
        .child(label)
        .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
impl Render for Dialog {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut d = col()
            .size_full()
            .gap_3()
            .p_5()
            .bg(white())
            .child(title("严格加密 API Key 导入"))
            .child(hint(format!("服务商：{}", self.provider)))
            .child(hint(format!("配置目录：{}", self.profile.display())))
            .child(hint(format!("已核验运行时：{}", self.runtime.display())));
        match &self.stage {
            Stage::Review(_) => {
                d=d.child(text("此操作可能替换该服务商唯一一个已封存的 API Key。需要现有受支持的数据库和 OS vault；不会迁移、创建库或自动降级。"))
                    .child(hint("不会把密钥写入 Studio 设置、命令行、环境或历史；已开始的写入不能通过关闭窗口撤销。"))
                    .child(row()
                        .child(dialog_action(cx,"secret-consent","确认目标与可能替换，继续录入",|s,w,cx|s.consent(w,cx)))
                        .child(dialog_action(cx,"secret-cancel","取消",|s,_,cx|s.cancel(cx))));
            }
            Stage::Entry(_, secret) => {
                let mask = if secret.len() == 0 {
                    "点击此处后键入密钥".into()
                } else {
                    "●".repeat(secret.len().min(24))
                };
                d=d.child(hint("仅支持可打印 ASCII；不会读写剪贴板、输入法、普通文本控件或撤销历史。Esc 清空；Backspace 删除。"))
                    .child(div().id("isolated-secret-editor").track_focus(&self.focus).p_3().border_1().border_color(rgb(BLUE)).rounded_md().cursor_pointer()
                        .on_mouse_down(MouseButton::Left,cx.listener(|s,_,w,cx|{s.focus.focus(w);cx.stop_propagation();}))
                        .on_key_down(cx.listener(|s,e:&KeyDownEvent,_,cx|s.key(e,cx)))
                        .child(mask))
                    .child(row()
                        .child(dialog_action(cx,"secret-once","确认导入一次",|s,_,cx|s.submit(cx)))
                        .child(dialog_action(cx,"secret-clear","清空",|s,_,cx|{if let Stage::Entry(_,key)=&mut s.stage{key.clear();cx.notify();}}))
                        .child(dialog_action(cx,"secret-cancel-2","取消",|s,_,cx|s.cancel(cx))));
            }
            Stage::Running => {
                d = d.child(pill("正在执行一次严格加密导入")).child(hint(
                    "不会自动重试、回退或再次发出请求。关闭窗口不能撤销已执行的写入。",
                ));
            }
            Stage::Result(label) => {
                d = d.child(text(*label));
            }
            Stage::Cancelled => {
                d = d.child(hint("已取消；没有发送密钥。"));
            }
        }
        d
    }
}
