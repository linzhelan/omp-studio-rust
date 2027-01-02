//! Real desktop InputState/GPUI action probe (no OMP process or user profile).
//! Injects marked text through GPUI's EntityInputHandler contract. On Windows
//! additionally posts synthetic VK_RETURN to the process-owned native HWND.
//! This is NOT a physical Chinese IME or multi-DPI test.
#[path = "../src/composer_keys.rs"]
mod composer_keys;
use anyhow::{Context as _, Result, ensure};
use composer_keys::{CompleteComposer, ComposerNewline, SendPrompt};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{Input, InputState},
};
use gpui_component_assets::Assets;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

struct Probe {
    input: Entity<InputState>,
    sent: Vec<String>,
    completions: usize,
}
impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .p_4()
            .child("Synthetic composer input acceptance probe")
            .child(
                div()
                    .key_context("StudioPrompt")
                    .on_action(cx.listener(|s, _: &SendPrompt, w, cx| {
                        if !composer_keys::is_composing(&s.input, w, cx) {
                            let value = s.input.read(cx).value().to_string();
                            if !value.trim().is_empty() {
                                s.sent.push(value);
                            }
                        }
                    }))
                    .on_action(cx.listener(|s, _: &CompleteComposer, w, cx| {
                        if !composer_keys::is_composing(&s.input, w, cx) {
                            s.completions += 1;
                        }
                    }))
                    .on_action(cx.listener(|s, _: &ComposerNewline, w, cx| {
                        composer_keys::newline(&s.input, w, cx);
                    }))
                    .child(Input::new(&self.input)),
            )
    }
}
fn open_probe(title: &str, cx: &mut App) -> Result<(AnyWindowHandle, Entity<Probe>)> {
    let slot = Rc::new(RefCell::new(None));
    let copy = slot.clone();
    let bounds = Bounds::centered(None, size(px(640.), px(390.)), cx);
    let handle = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.to_owned().into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let panel = cx.new(|cx: &mut Context<Probe>| {
                let input = cx.new(|cx| {
                    InputState::new(w, cx)
                        .auto_grow(2, 8)
                        .placeholder("Synthetic preedit only")
                });
                Probe {
                    input,
                    sent: vec![],
                    completions: 0,
                }
            });
            *copy.borrow_mut() = Some(panel.clone());
            cx.new(|cx| Root::new(panel, w, cx))
        },
    )?;
    let panel = slot.borrow_mut().take().context("probe view missing")?;
    Ok((handle.into(), panel))
}

#[cfg(windows)]
fn native_enter(title: &str) -> Result<()> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn PostMessageW(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    }
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // Only the uniquely named window owned by this synthetic probe process;
    // do not dispatch any message to another application or user window.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        ensure!(!hwnd.is_null(), "native probe HWND not found");
        let mut pid = 0;
        ensure!(
            GetWindowThreadProcessId(hwnd, &mut pid) != 0 && pid == std::process::id(),
            "native HWND not owned by probe"
        );
        ensure!(
            PostMessageW(hwnd, 0x0100, 0x0d, 0x001c0001) != 0,
            "WM_KEYDOWN posting failed"
        );
        ensure!(
            PostMessageW(hwnd, 0x0101, 0x0d, 0xc01c0001u32 as i32 as isize) != 0,
            "WM_KEYUP posting failed"
        );
    }
    Ok(())
}
async fn exercise(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    view: Entity<Probe>,
    title: &str,
) -> Result<()> {
    window.update(cx, |_, w, cx| {
        w.activate_window();
        let field = view.read(cx).input.clone();
        field.update(cx, |state, cx| {
            state.focus(w, cx);
            EntityInputHandler::replace_and_mark_text_in_range(
                state,
                Some(0..0),
                "未提交🙂",
                None,
                w,
                cx,
            );
        });
    })?;
    Timer::after(Duration::from_millis(300)).await;
    window.update(cx, |_, w, cx| -> Result<()> {
        let field = view.read(cx).input.clone();
        ensure!(
            composer_keys::is_composing(&field, w, cx),
            "marked range absent"
        );
        ensure!(
            field.read(cx).value().as_ref() == "未提交🙂",
            "preedit mismatch"
        );
        // Direct synthetic dispatch bypasses the platform's own IME guard,
        // exercising the exact action bindings and application-level defense.
        for key in ["enter", "ctrl-enter", "shift-enter", "tab"] {
            w.dispatch_keystroke(Keystroke::parse(key)?, cx);
        }
        Ok(())
    })??;
    Timer::after(Duration::from_millis(150)).await;
    window.update(cx, |_, w, cx| -> Result<()> {
        let field = view.read(cx).input.clone();
        ensure!(
            view.read(cx).sent.is_empty() && view.read(cx).completions == 0,
            "marked input sent or completed"
        );
        ensure!(
            composer_keys::is_composing(&field, w, cx),
            "key cleared marked range"
        );
        ensure!(
            field.read(cx).value().as_ref() == "未提交🙂",
            "key mutated preedit"
        );
        Ok(())
    })??;
    #[cfg(windows)]
    {
        native_enter(title)?;
        Timer::after(Duration::from_millis(250)).await;
        window.update(cx, |_, w, cx| -> Result<()> {
            let field = view.read(cx).input.clone();
            ensure!(
                view.read(cx).sent.is_empty(),
                "native WM_KEYDOWN sent marked input"
            );
            ensure!(
                composer_keys::is_composing(&field, w, cx),
                "native Enter cleared preedit"
            );
            ensure!(
                field.read(cx).value().as_ref() == "未提交🙂",
                "native Enter mutated marked text"
            );
            Ok(())
        })??;
        println!("{title}: process-owned native WM_KEYDOWN/VK_RETURN while marked suppressed");
    }
    window.update(cx, |_, w, cx| -> Result<()> {
        let field = view.read(cx).input.clone();
        field.update(cx, |input, cx| {
            EntityInputHandler::replace_text_in_range(input, None, "中文🙂", w, cx);
        });
        ensure!(
            !composer_keys::is_composing(&field, w, cx),
            "committed text remains marked"
        );
        w.dispatch_keystroke(Keystroke::parse("shift-enter")?, cx);
        Ok(())
    })??;
    Timer::after(Duration::from_millis(180)).await;
    window.update(cx,|_,w,cx|->Result<()>{
        let field=view.read(cx).input.clone();
        ensure!(field.read(cx).value().as_ref()=="中文🙂\n","ordinary Shift+Enter did not insert newline");
        ensure!(view.read(cx).sent.is_empty(),"newline sent message");
        w.dispatch_keystroke(Keystroke::parse("tab")?,cx);
        ensure!(view.read(cx).completions==1,"ordinary Tab completion did not dispatch");
        w.dispatch_keystroke(Keystroke::parse("enter")?,cx);
        ensure!(view.read(cx).sent==["中文🙂\n"],"ordinary Enter did not send committed text once");
        field.update(cx,|input,cx|input.set_value("再次发送",w,cx));
        w.dispatch_keystroke(Keystroke::parse("ctrl-enter")?,cx);
        ensure!(view.read(cx).sent==["中文🙂\n","再次发送"],"ordinary Ctrl+Enter did not send committed text once");
        field.update(cx,|input,cx|input.set_value("平台修饰键发送",w,cx));
        w.dispatch_keystroke(Keystroke::parse("cmd-enter")?,cx);
        ensure!(view.read(cx).sent==["中文🙂\n","再次发送","平台修饰键发送"],"ordinary Cmd+Enter did not send committed text once");
        println!("{title}: marked Enter/Ctrl+Enter/Shift+Enter/Tab unchanged; committed newline/completion/send passed");
        Ok(())
    })??;
    Ok(())
}
fn main() {
    let success = Arc::new(AtomicBool::new(false));
    let completed = success.clone();
    Application::new().with_assets(Assets).run(move |cx| {
        gpui_component::init(cx);
        composer_keys::bind(cx);
        Theme::change(ThemeMode::Light, None, cx);
        let title1 = format!("OMP Composer Probe Main {}", std::process::id());
        let title2 = format!("OMP Composer Probe Popout {}", std::process::id());
        let (main, main_view) = open_probe(&title1, cx).expect("open main probe");
        let (second, second_view) = open_probe(&title2, cx).expect("open popout probe");
        cx.activate(true);
        cx.spawn(async move |cx| {
            Timer::after(Duration::from_millis(450)).await;
            let result = async {
                exercise(cx, main, main_view.clone(), &title1).await?;
                exercise(cx, second, second_view.clone(), &title2).await?;
                main.update(cx, |_, _, cx| {
                    ensure!(
                        main_view.read(cx).sent.len() == 3,
                        "other window altered main send count"
                    );
                    Ok(())
                })??;
                Ok::<(), anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => {
                    completed.store(true, Ordering::Release);
                    println!("Two real GPUI composer windows: synthetic input gate passed");
                }
                Err(error) => eprintln!("{error:#}"),
            }
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
    if !success.load(Ordering::Acquire) {
        std::process::exit(1);
    }
}
