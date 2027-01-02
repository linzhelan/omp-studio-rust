//! Opt-in native full Studio test. Requires an explicitly created empty
//! fixture root and matching OMP_STUDIO_HOME/PI_CODING_AGENT_DIR. Never uses
//! the normal application profile, a model, or a real Runtime.
// Avoid importing gpui's procedural #[test] macro: this is a standard
// Rust test which starts a full native application, not TestAppContext.
use super::{Store, Studio, StudioAssets, composer_is_composing, composer_keys, home, popout};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, Application, Bounds, Keystroke, Timer, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use std::{path::PathBuf, time::Duration};

#[test]
#[ignore = "run only in a fresh isolated GUI test profile"]
fn native_studio_submit_marked_input_probe() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_IME_TEST_ROOT").expect("explicit isolated test root required"),
    );
    assert!(root.is_absolute() && root.is_dir());
    let studio_dir = root.join("studio");
    let agent_dir = root.join("agent");
    assert_eq!(home(), studio_dir, "do not use a regular user profile");
    assert_eq!(
        std::env::var_os("PI_CODING_AGENT_DIR").map(PathBuf::from),
        Some(agent_dir.clone())
    );
    assert!(
        !studio_dir.exists() && !agent_dir.exists(),
        "requires a fresh isolated test root"
    );
    std::fs::create_dir(&agent_dir).unwrap();
    let project = root.join("project");
    std::fs::create_dir(&project).unwrap();
    let project = project.canonicalize().unwrap();
    std::fs::write(project.join("native-ref-target.txt"), "not sent").unwrap();
    std::fs::create_dir(project.join("native folder")).unwrap();
    std::fs::write(project.join(".env"), "synthetic only").unwrap();
    let mut store = Store::default();
    store.restore_session_on_startup = true;
    store.runtime = root
        .join("missing-synthetic-runtime")
        .to_string_lossy()
        .into_owned();
    store.readonly = true;
    store.update_watch.enabled = false;
    store.visit(project.clone());
    let i = store.create(&project);
    store.sessions[i].popout_draft = "独立草稿".into();
    let id = store.sessions[i].id.clone();
    store.last_session = Some(id.clone());
    store.save(&studio_dir).unwrap();
    let success = Arc::new(AtomicBool::new(false));
    let finished = success.clone();
    Application::new().with_assets(StudioAssets).run(move|cx|{
        gpui_component::init(cx);
        composer_keys::bind(cx);
        Theme::change(ThemeMode::Light,None,cx);
        let bounds=Bounds::centered(None,size(px(1100.),px(740.)),cx);
        let slot=Rc::new(RefCell::new(None));
        let copy=slot.clone();
        let handle=cx.open_window(WindowOptions{
            window_bounds:Some(WindowBounds::Windowed(bounds)),
            titlebar:Some(TitlebarOptions{title:Some("Studio synthetic composer entry probe".into()),..Default::default()}),
            ..Default::default()
        },move|w,cx|{
            let studio=cx.new(|cx|Studio::new(w,cx));
            *copy.borrow_mut()=Some(studio.clone());
            cx.new(|cx|Root::new(studio,w,cx))
        }).unwrap();
        // Use the untyped non-owning handle. Typed Root::update leases the
        // root view and Linux synchronous key dispatch can redraw it while
        // leased, which is a test-harness re-entrancy panic.
        let handle:AnyWindowHandle=handle.into();
        let studio=slot.borrow_mut().take().unwrap();
        cx.activate(true);
        cx.spawn(async move|cx|{
            Timer::after(Duration::from_millis(600)).await;
            let result=async{
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.save_enabled&&s.session==Some(i)&&s.agents.is_empty(),"synthetic session was not restored");
                    let field=s.fields["prompt"].clone();
                    field.update(cx,|input,cx|{
                        input.focus(w,cx);
                        gpui::EntityInputHandler::replace_and_mark_text_in_range(input,Some(0..0),"候选文字🙂",None,w,cx);
                    });
                    ensure!(composer_is_composing(&field,w,cx),"actual Studio prompt has no marked range");
                    // Actual direct authoritative submit, also invoked by the send button.
                    let messages=s.store.sessions[i].messages.len();
                    s.submit(w,cx)?;
                    ensure!(s.store.sessions[i].messages.len()==messages&&s.agents.is_empty(),"direct submit changed history or created an Agent");
                    ensure!(field.read(cx).value().as_ref()=="候选文字🙂"&&composer_is_composing(&field,w,cx),"direct submit mutated marked text");
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|->Result<()>{
                    w.dispatch_keystroke(Keystroke::parse("enter")?,cx);
                    w.dispatch_keystroke(Keystroke::parse("ctrl-enter")?,cx);
                    w.dispatch_keystroke(Keystroke::parse("shift-enter")?,cx);
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    let field=s.fields["prompt"].clone();
                    ensure!(s.store.sessions[i].messages.is_empty()&&s.agents.is_empty(),"actual key action sent marked input");
                    ensure!(field.read(cx).value().as_ref()=="候选文字🙂"&&composer_is_composing(&field,w,cx),"actual key action mutated marked text");
                    Ok(())
                }))??;
                // Generic Input Enter can replace a marked range before emitting
                // its legacy event. It must never serve as a second send route.
                handle.update(cx,|_,w,cx|{
                    w.dispatch_action(Box::new(gpui_component::input::Enter{secondary:true}),cx);
                })?;
                Timer::after(Duration::from_millis(150)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.store.sessions[i].messages.is_empty()&&s.agents.is_empty(),"generic secondary Enter emitted a send");
                    let field=s.fields["prompt"].clone();
                    field.update(cx,|input,cx|input.set_value("主草稿",w,cx));
                    s.keep_draft(cx);
                    popout::open(i,cx)?;
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(350)).await;
                let first=handle.update(cx,|_,_,cx|->Result<AnyWindowHandle>{
                    ensure!(cx.windows().len()==2,"first independent window did not open");
                    studio.read(cx).popout_windows.get(&id).copied().context("first live handle missing")
                })??;
                first.update(cx,|root,w,cx|->Result<()>{
                    let field=popout::probe_input(root,cx)?;
                    field.update(cx,|input,cx|{
                        input.focus(w,cx);
                        gpui::EntityInputHandler::replace_and_mark_text_in_range(input,Some(0.."独立草稿".encode_utf16().count()),"独立候选🙂",None,w,cx);
                    });
                    ensure!(composer_is_composing(&field,w,cx),"popout prompt lacks marked range");
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(150)).await;
                first.update(cx,|_,w,cx|->Result<()>{
                    for key in ["enter","ctrl-enter","cmd-enter","shift-enter","tab"] {
                        w.dispatch_keystroke(Keystroke::parse(key)?,cx);
                    }
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(180)).await;
                first.update(cx,|root,w,cx|->Result<()>{
                    let field=popout::probe_input(root,cx)?;
                    let s=studio.read(cx);
                    ensure!(s.store.sessions[i].messages.is_empty()&&s.agents.is_empty(),"actual popout sent marked text");
                    ensure!(field.read(cx).value().as_ref()=="独立候选🙂"&&composer_is_composing(&field,w,cx),"actual popout mutated marked text");
                    field.update(cx,|input,cx|gpui::EntityInputHandler::replace_text_in_range(input,None,"独立草稿",w,cx));
                    Ok(())
                })??;
                // Actual independent composer Tab handler initiates bounded file
                // discovery (no runtime), then a second Tab inserts the safe path.
                first.update(cx,|root,w,cx|->Result<()>{
                    let field=popout::probe_input(root,cx)?;
                    field.update(cx,|input,cx|{
                        input.focus(w,cx);
                        input.set_value("",w,cx);
                        gpui::EntityInputHandler::replace_text_in_range(input,Some(0..0),"查看 @native-ref-target",w,cx);
                    });
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(180)).await;
                first.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("tab").unwrap(),cx))?;
                Timer::after(Duration::from_millis(900)).await;
                first.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("tab").unwrap(),cx))?;
                Timer::after(Duration::from_millis(180)).await;
                first.update(cx,|root,w,cx|->Result<()>{
                    let field=popout::probe_input(root,cx)?;
                    ensure!(field.read(cx).value().as_ref()=="查看 @\"./native-ref-target.txt\" ","independent file reference wrong: {}",field.read(cx).value());
                    let s=studio.read(cx);
                    ensure!(s.store.sessions[i].draft=="主草稿"&&s.agents.is_empty()&&s.store.sessions[i].messages.is_empty(),"reference altered main draft or sent anything");
                    field.update(cx,|input,cx|{
                        input.set_value("",w,cx);
                        gpui::EntityInputHandler::replace_text_in_range(input,Some(0..0),"查看 @native",w,cx);
                    });
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(180)).await;
                first.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("tab").unwrap(),cx))?;
                Timer::after(Duration::from_millis(900)).await;
                first.update(cx,|root,w,cx|->Result<()>{
                    let field=popout::probe_input(root,cx)?;
                    // A different token may not insert the old file result.
                    field.update(cx,|input,cx|{
                        input.set_value("",w,cx);
                        gpui::EntityInputHandler::replace_text_in_range(input,Some(0..0),"查看 @\"native folder",w,cx);
                    });
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(180)).await;
                first.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("tab").unwrap(),cx))?;
                Timer::after(Duration::from_millis(900)).await;
                first.update(cx,|root,_,cx|->Result<()>{
                    let field=popout::probe_input(root,cx)?;
                    ensure!(field.read(cx).value().as_ref()=="查看 @\"native folder","stale search replaced a new token");
                    Ok(())
                })??;
                first.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("tab").unwrap(),cx))?;
                Timer::after(Duration::from_millis(180)).await;
                first.update(cx,|root,w,cx|->Result<()>{
                    let field=popout::probe_input(root,cx)?;
                    ensure!(field.read(cx).value().as_ref()=="查看 @\"./native folder/\" ","independent folder reference wrong: {}",field.read(cx).value());
                    ensure!(studio.read(cx).store.sessions[i].popout_draft=="查看 @\"./native folder/\" ","popout draft not updated");
                    field.update(cx,|input,cx|input.set_value("独立草稿",w,cx));
                    Ok(())
                })??;
                handle.update(cx,|_,w,_|w.activate_window())?;
                Timer::after(Duration::from_millis(160)).await;
                let main_was_active=handle.update(cx,|_,w,_|w.is_window_active())?;
                handle.update(cx,|_,_,cx|studio.update(cx,|_,cx|popout::open(i,cx)))??;
                Timer::after(Duration::from_millis(300)).await;
                let reused_active=first.update(cx,|_,w,_|w.is_window_active())?;
                if main_was_active {
                    ensure!(reused_active,"opening same session did not activate the existing window");
                }
                println!("Existing popout activation: prior main active={main_was_active}, reused active={reused_active}");
                handle.update(cx,|_,_,cx|->Result<()>{
                    ensure!(cx.windows().len()==2&&studio.read(cx).popout_windows.get(&id)==Some(&first),"duplicate independent window opened");
                    Ok(())
                })??;
                first.update(cx,|_,w,_|w.remove_window())?;
                Timer::after(Duration::from_millis(250)).await;
                handle.update(cx,|_,_,cx|->Result<()>{
                    ensure!(cx.windows().len()==1,"independent window did not close");
                    studio.update(cx,|_,cx|popout::open(i,cx))
                })??;
                Timer::after(Duration::from_millis(350)).await;
                let second=handle.update(cx,|_,_,cx|->Result<AnyWindowHandle>{
                    let s=studio.read(cx);
                    ensure!(cx.windows().len()==2,"closed independent window did not reopen");
                    let second=s.popout_windows.get(&id).copied().context("new handle missing")?;
                    ensure!(second!=first,"stale handle reused");
                    ensure!(s.store.sessions[i].popout_draft=="独立草稿"&&s.store.sessions[i].draft=="主草稿","independent drafts were not preserved");
                    Ok(second)
                })??;
                second.update(cx,|_,w,_|w.remove_window())?;
                Ok::<(),anyhow::Error>(())
            }.await;
            match result {
                Ok(())=>{finished.store(true,Ordering::Release);println!("Actual Studio direct and keyboard marked-input rejection; file/folder Tab completion with stale query guard, duplicate window reuse, close/reopen and independent drafts passed");}
                Err(e)=>eprintln!("{e:#}"),
            }
            let _=cx.update(|cx|cx.quit());
        }).detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "native Studio input/independent window probe failed"
    );
}

#[cfg(windows)]
fn native_divider_drag(x: f32, y: f32, scale: f32) -> Result<()> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn PostMessageW(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    }
    let title: Vec<u16> = "Studio native shortcut/layout probe"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let lparam = |logical_x: f32| {
        let physical_x = (logical_x * scale).round() as u16;
        let physical_y = (y * scale).round() as u16;
        (u32::from(physical_x) | (u32::from(physical_y) << 16)) as isize
    };
    // Native Win32 messages must target only the test's own window.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        ensure!(!hwnd.is_null(), "own divider probe HWND not found");
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        ensure!(pid == std::process::id(), "divider HWND not owned by test");
        ensure!(
            PostMessageW(hwnd, 0x0200, 0, lparam(x)) != 0,
            "WM_MOUSEMOVE"
        );
        ensure!(
            PostMessageW(hwnd, 0x0201, 1, lparam(x)) != 0,
            "WM_LBUTTONDOWN"
        );
        for delta in [8., 20., 58.] {
            ensure!(
                PostMessageW(hwnd, 0x0200, 1, lparam(x + delta)) != 0,
                "WM_MOUSEMOVE pressed"
            );
        }
        ensure!(
            PostMessageW(hwnd, 0x0202, 0, lparam(x + 58.)) != 0,
            "WM_LBUTTONUP"
        );
    }
    Ok(())
}

/// Run only with a disposable project/profile; drives the real Studio window
/// instead of invoking Studio::shortcut directly, so GPUI key propagation,
/// editor-specific actions and terminal focus are exercised.
#[cfg(windows)]
#[test]
#[ignore = "run only in a fresh isolated native GUI test profile"]
fn native_studio_shortcuts_layout_probe() {
    use super::{Chat, Files, History, Settings};

    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_SHORTCUT_TEST_ROOT")
            .expect("explicit isolated shortcut test root required"),
    );
    assert!(root.is_absolute() && root.is_dir());
    let studio_dir = root.join("studio");
    let agent_dir = root.join("agent");
    assert_eq!(home(), studio_dir);
    assert_eq!(
        std::env::var_os("PI_CODING_AGENT_DIR").map(PathBuf::from),
        Some(agent_dir.clone())
    );
    assert!(!studio_dir.exists() && !agent_dir.exists());
    std::fs::create_dir(&agent_dir).unwrap();
    let project = root.join("project");
    std::fs::create_dir(&project).unwrap();
    let project = project.canonicalize().unwrap();
    let fixture = project.join("fixture.txt");
    std::fs::write(&fixture, "initial\n").unwrap();
    let mut store = Store::default();
    store.restore_session_on_startup = true;
    store.runtime = root.join("missing-runtime").to_string_lossy().into_owned();
    store.readonly = true;
    store.update_watch.enabled = false;
    store.visit(project.clone());
    let i = store.create(&project);
    store.last_session = Some(store.sessions[i].id.clone());
    store.save(&studio_dir).unwrap();

    let success = Arc::new(AtomicBool::new(false));
    let finished = success.clone();
    Application::new().with_assets(StudioAssets).run(move|cx|{
        gpui_component::init(cx);
        composer_keys::bind(cx);
        // Match the actual production editor-specific shortcut bindings.
        cx.bind_keys([
            gpui::KeyBinding::new("ctrl-f", super::FindEditor, Some("StudioFileEditor > Input")),
            gpui::KeyBinding::new("cmd-f", super::FindEditor, Some("StudioFileEditor > Input")),
            gpui::KeyBinding::new("escape", super::CloseFind, Some("StudioFindQuery > Input")),
        ]);
        Theme::change(ThemeMode::Light,None,cx);
        let bounds=Bounds::centered(None,size(px(1180.),px(740.)),cx);
        let slot=Rc::new(RefCell::new(None));
        let copy=slot.clone();
        let handle=cx.open_window(WindowOptions{
            window_bounds:Some(WindowBounds::Windowed(bounds)),
            window_min_size:Some(size(px(900.),px(620.))),
            titlebar:Some(TitlebarOptions{title:Some("Studio native shortcut/layout probe".into()),..Default::default()}),
            ..Default::default()
        },move|w,cx|{
            let studio=cx.new(|cx|Studio::new(w,cx));
            *copy.borrow_mut()=Some(studio.clone());
            cx.new(|cx|Root::new(studio,w,cx))
        }).unwrap();
        let handle:AnyWindowHandle=handle.into();
        let studio=slot.borrow_mut().take().unwrap();
        cx.activate(true);
        cx.spawn(async move|cx|{
            Timer::after(Duration::from_millis(650)).await;
            let result=async{
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.save_enabled&&s.session==Some(i)&&s.page==Chat&&!s.collapsed&&!s.split,"initial isolated chat/layout was not restored");
                    w.focus(&s.workbench_focus);
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-b").unwrap(),cx))?;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,_|->Result<()>{ensure!(s.collapsed,"Ctrl+B did not collapse navigation");w.focus(&s.workbench_focus);Ok(())}))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-b").unwrap(),cx))?;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(!s.collapsed,"second Ctrl+B did not expand navigation");
                    let v=w.viewport_size();
                    let fit=s.store.layout.fit(v.width.into(),v.height.into(),s.collapsed,s.split,true);
                    ensure!(fit.right.is_some(),"expected right panel at initial size: {:?}",v);
                    w.focus(&s.workbench_focus);
                    cx.notify();
                    Ok(())
                }))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-shift-b").unwrap(),cx))?;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,_|->Result<()>{ensure!(!s.store.layout.right_visible,"Ctrl+Shift+B did not hide right panel");w.focus(&s.workbench_focus);Ok(())}))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-shift-b").unwrap(),cx))?;
                Timer::after(Duration::from_millis(250)).await;
                handle.update(cx,|_,w,cx|->Result<()>{
                    let s=studio.read(cx);
                    ensure!(s.store.layout.right_visible,"right panel did not reappear");
                    let v=w.viewport_size();
                    let fit=s.store.layout.fit(v.width.into(),v.height.into(),s.collapsed,s.split,true);
                    ensure!(fit.right.is_some(),"right panel did not fit");
                    let x=fit.left+2.;
                    let y=f32::from(v.height)/2.;
                    native_divider_drag(x, y, w.scale_factor())?;
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(250)).await;
                let preferred=handle.update(cx,|_,w,cx|->Result<f32>{
                    let s=studio.read(cx);
                    ensure!(s.store.layout.left_width>250.,"actual divider did not update preferred width: {}",s.store.layout.left_width);
                    let width=s.store.layout.left_width;
                    w.resize(size(px(900.),px(640.)));
                    Ok(width)
                })??;
                Timer::after(Duration::from_millis(400)).await;
                handle.update(cx,|_,w,cx|->Result<()>{
                    let v=w.viewport_size();
                    let s=studio.read(cx);
                    let fit=s.store.layout.fit(v.width.into(),v.height.into(),s.collapsed,s.split,true);
                    ensure!(f32::from(v.width)<1000.&&fit.center>=480.&&fit.right.is_none(),"narrow native viewport failed responsive allocation: {:?} {:?}",v,fit);
                    ensure!(s.store.layout.left_width==preferred&&s.store.layout.right_visible,"resize overwrote saved preference");
                    w.resize(size(px(1180.),px(740.)));
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(350)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    let v=w.viewport_size();
                    let fit=s.store.layout.fit(v.width.into(),v.height.into(),s.collapsed,s.split,true);
                    ensure!(fit.right.is_some()&&s.store.layout.left_width==preferred,"widening did not restore right panel/preference");
                    let field=s.fields["prompt"].clone();
                    field.update(cx,|input,cx|{
                        input.focus(w,cx);
                        gpui::EntityInputHandler::replace_and_mark_text_in_range(input,Some(0..0),"快捷键候选🙂",None,w,cx);
                    });
                    ensure!(composer_is_composing(&field,w,cx),"synthetic prompt marked input missing");
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(150)).await;
                handle.update(cx,|_,w,cx|->Result<()>{
                    for key in ["ctrl-n","ctrl-b","ctrl-j","ctrl-k","ctrl-p","ctrl-f","ctrl-shift-f","ctrl-,"] {w.dispatch_keystroke(Keystroke::parse(key)?,cx);}
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    let field=s.fields["prompt"].clone();
                    ensure!(s.page==Chat&&!s.collapsed&&!s.split&&s.store.sessions.len()==1&&s.agents.is_empty(),"global shortcut escaped marked-input guard");
                    ensure!(composer_is_composing(&field,w,cx)&&field.read(cx).value().as_ref()=="快捷键候选🙂","a global shortcut changed marked input");
                    field.update(cx,|input,cx|gpui::EntityInputHandler::replace_text_in_range(input,None,"主草稿",w,cx));
                    w.focus(&s.workbench_focus);
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-n").unwrap(),cx))?;
                Timer::after(Duration::from_millis(200)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,_|->Result<()>{
                    ensure!(s.page==Chat&&s.session!=Some(i)&&s.store.sessions.len()==2,"Ctrl+N did not create actual new session");
                    w.focus(&s.workbench_focus);
                    Ok(())
                }))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-j").unwrap(),cx))?;
                Timer::after(Duration::from_millis(700)).await;
                handle.update(cx,|_,w,cx|->Result<()>{
                    let s=studio.read(cx);
                    ensure!(s.page==Chat&&s.split&&s.focus.is_focused(w)&&!s.terminals.is_empty(),"Ctrl+J did not open actual split terminal/focus");
                    Ok(())
                })??;
                handle.update(cx,|_,w,cx|->Result<()>{
                    for key in ["ctrl-b","ctrl-j","ctrl-n"] {w.dispatch_keystroke(Keystroke::parse(key)?,cx);}
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(200)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.page==Chat&&s.split&&!s.collapsed&&s.store.sessions.len()==2&&s.focus.is_focused(w),"terminal grid control keys intercepted by workbench");
                    let field=s.fields["terminal_input"].clone();
                    field.update(cx,|input,cx|{
                        input.focus(w,cx);
                        gpui::EntityInputHandler::replace_and_mark_text_in_range(input,Some(0..0),"终端候选🙂",None,w,cx);
                    });
                    ensure!(composer_is_composing(&field,w,cx),"terminal marked input missing");
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(150)).await;
                handle.update(cx,|_,w,cx|->Result<()>{
                    for key in ["ctrl-b","ctrl-j","ctrl-n","ctrl-k"] {w.dispatch_keystroke(Keystroke::parse(key)?,cx);}
                    Ok(())
                })??;
                Timer::after(Duration::from_millis(200)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    let field=s.fields["terminal_input"].clone();
                    ensure!(s.page==Chat&&s.split&&!s.collapsed&&s.store.sessions.len()==2,"global shortcut escaped terminal marked-input guard");
                    ensure!(composer_is_composing(&field,w,cx)&&field.read(cx).value().as_ref()=="终端候选🙂","terminal marked text changed");
                    field.update(cx,|input,cx|gpui::EntityInputHandler::replace_text_in_range(input,None,"",w,cx));
                    w.focus(&s.workbench_focus);
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(150)).await;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-j").unwrap(),cx))?;
                Timer::after(Duration::from_millis(150)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,_|->Result<()>{ensure!(!s.split,"Ctrl+J did not close split from workbench");w.focus(&s.workbench_focus);Ok(())}))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-k").unwrap(),cx))?;
                Timer::after(Duration::from_millis(150)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,_|->Result<()>{ensure!(s.page==History,"Ctrl+K did not navigate actual history");w.focus(&s.workbench_focus);Ok(())}))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-p").unwrap(),cx))?;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,_|->Result<()>{ensure!(s.page==Files&&!s.content_search,"Ctrl+P did not open filename search");w.focus(&s.workbench_focus);Ok(())}))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-shift-f").unwrap(),cx))?;
                Timer::after(Duration::from_millis(180)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.page==Files&&s.content_search,"Ctrl+Shift+F did not open content search");
                    s.open_file(&fixture,0,w,cx)?;
                    s.set("editor","saved by shortcut\n",w,cx);
                    s.focus_field("editor",w,cx);
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(220)).await;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-s").unwrap(),cx))?;
                Timer::after(Duration::from_millis(200)).await;
                ensure!(std::fs::read_to_string(&fixture)?=="saved by shortcut\n","Ctrl+S did not persist edited file");
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-f").unwrap(),cx))?;
                Timer::after(Duration::from_millis(200)).await;
                handle.update(cx,|_,_,cx|->Result<()>{ensure!(studio.read(cx).editor_find.open,"editor Ctrl+F did not open actual find pane");Ok(())})??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("escape").unwrap(),cx))?;
                Timer::after(Duration::from_millis(150)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(!s.editor_find.open,"Escape did not close find pane");
                    w.focus(&s.workbench_focus);
                    cx.notify();
                    Ok(())
                }))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-,").unwrap(),cx))?;
                Timer::after(Duration::from_millis(250)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.page==Settings&&s.agents.is_empty(),"Ctrl+, did not open actual Settings");
                    w.focus(&s.workbench_focus);
                    cx.notify();
                    Ok(())
                }))??;
                handle.update(cx,|_,w,cx|w.dispatch_keystroke(Keystroke::parse("ctrl-b").unwrap(),cx))?;
                Timer::after(Duration::from_millis(250)).await;
                handle.update(cx,|_,_,cx|studio.update(cx,|s,_|->Result<()>{
                    ensure!(s.collapsed,"final Ctrl+B did not collapse");
                    s.flush_save();
                    ensure!(!s.dirty,"layout save failed");
                    let persisted=Store::load(&studio_dir)?;
                    ensure!(persisted.layout.left_collapsed&&!persisted.layout.terminal_visible&&persisted.layout.right_visible&&persisted.layout.left_width==preferred&&persisted.sessions.len()==2,"saved preferences/session state did not match actual shortcuts");
                    println!("Actual Studio Ctrl+N/K/P/B/Shift+B/J/S/F/Shift+F/, Esc; terminal raw focus and marked input; native resize + divider drag; persisted layout passed. Preferred left width={preferred}");
                    Ok(())
                }))??;
                Ok::<(),anyhow::Error>(())
            }.await;
            match result {
                Ok(())=>finished.store(true,Ordering::Release),
                Err(e)=>eprintln!("{e:#}"),
            }
            let _=cx.update(|cx|cx.quit());
        }).detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "native Studio shortcuts/layout probe failed"
    );
}
