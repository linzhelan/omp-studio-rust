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
                Ok(())=>{finished.store(true,Ordering::Release);println!("Actual Studio direct and keyboard marked-input rejection; duplicate window reuse, close/reopen and independent drafts passed");}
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
