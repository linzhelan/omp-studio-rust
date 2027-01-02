//! Real GPUI windows and self-owned fake local stdio child, never a model.
use super::{Popout, open};
use crate::{Store, Studio, StudioAssets, composer_keys, home, rpc::UiRequestBinding};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyView, AnyWindowHandle, Application, AsyncApp, Bounds, Context, Entity, Timer,
    TitlebarOptions, Window, WindowBounds, WindowOptions, prelude::*, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

fn panel(root: AnyView, cx: &gpui::App) -> Result<Entity<Popout>> {
    let root = root
        .downcast::<Root>()
        .map_err(|_| anyhow::anyhow!("popout root mismatch"))?;
    root.read(cx)
        .view()
        .clone()
        .downcast::<Popout>()
        .map_err(|_| anyhow::anyhow!("popout view mismatch"))
}
async fn wait_request(
    main: AnyWindowHandle,
    studio: &Entity<Studio>,
    i: usize,
    id: &str,
    old: Option<&UiRequestBinding>,
    cx: &mut AsyncApp,
) -> Result<UiRequestBinding> {
    for _ in 0..100 {
        let found = main.update(cx, |_, _, cx| {
            let s = studio.read(cx);
            let a = s.agents.get(&i)?;
            let head = a.state.requests.front()?;
            if head["id"].as_str() != Some(id) {
                return None;
            }
            let binding = a.state.request_binding(id)?;
            if old == Some(&binding) {
                None
            } else {
                Some(binding)
            }
        })?;
        if let Some(binding) = found {
            println!("approval fixture: runtime request {}", binding.id());
            return Ok(binding);
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    anyhow::bail!("local fixture request did not arrive: {id}")
}
async fn prepare_main_draft(
    main: AnyWindowHandle,
    studio: &Entity<Studio>,
    i: usize,
    binding: &UiRequestBinding,
    cx: &mut AsyncApp,
) -> Result<()> {
    let key = (i, binding.id().to_owned());
    for _ in 0..80 {
        let prepared = main.update(cx, |_, w, cx| -> Result<bool> {
            let field = {
                let s = studio.read(cx);
                ensure!(
                    s.agents
                        .get(&i)
                        .is_some_and(|a| a.state.matches_request(binding)),
                    "main request cancelled or replaced"
                );
                s.chat_approvals
                    .get(&key)
                    .filter(|d| d.binding() == binding)
                    .and_then(|d| d.probe_field("value", false))
            };
            let Some(field) = field else {
                return Ok(false);
            };
            // A user edit of the actual main-window field, not a seeded draft.
            // The identical runtime request must have a distinct popout field.
            field.update(cx, |f, cx| {
                f.set_value("main-window-only unsent draft", w, cx)
            });
            Ok(true)
        })??;
        if prepared {
            println!("approval fixture: main native draft {}", binding.id());
            return Ok(());
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    anyhow::bail!(
        "actual main native form was not initialized for request {}",
        binding.id()
    )
}
async fn wait_draft(
    pop: AnyWindowHandle,
    binding: &UiRequestBinding,
    cx: &mut AsyncApp,
) -> Result<()> {
    for _ in 0..80 {
        let ready = pop.update(cx, |root, _, cx| -> Result<bool> {
            Ok(panel(root, cx)?
                .read(cx)
                .approval_draft
                .as_ref()
                .is_some_and(|d| d.binding() == binding))
        })??;
        if ready {
            println!("approval fixture: detached native draft {}", binding.id());
            return Ok(());
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    let (active, draft_id) = pop.update(cx, |root, w, cx| -> Result<_> {
        Ok((
            w.is_window_active(),
            panel(root, cx)?
                .read(cx)
                .approval_draft
                .as_ref()
                .map(|d| d.binding().id().to_owned()),
        ))
    })??;
    anyhow::bail!(
        "actual detached native form was not initialized for request {} (active={active}, draft={draft_id:?})",
        binding.id()
    )
}
fn edit_pop<F>(pop: AnyWindowHandle, cx: &mut AsyncApp, f: F) -> Result<()>
where
    F: FnOnce(&mut Popout, &mut Window, &mut Context<Popout>) -> Result<()>,
{
    pop.update(cx, |root, w, cx| {
        panel(root, cx)?.update(cx, |p, cx| f(p, w, cx))
    })?
}
fn set_field(
    p: &mut Popout,
    binding: &UiRequestBinding,
    name: &str,
    other: bool,
    value: &str,
    w: &mut Window,
    cx: &mut Context<Popout>,
) -> Result<()> {
    let field = p
        .approval_draft_mut(binding, cx)?
        .probe_field(name, other)
        .context("native answer field missing")?;
    field.update(cx, |f, cx| f.set_value(value.to_owned(), w, cx));
    Ok(())
}
async fn exercise(
    main: AnyWindowHandle,
    studio: &Entity<Studio>,
    i: usize,
    id: &str,
    project: &Path,
    cx: &mut AsyncApp,
) -> Result<()> {
    main.update(cx, |_, _, cx| {
        studio.update(cx, |s, cx| -> Result<()> {
            ensure!(
                s.save_enabled && s.session == Some(i),
                "synthetic session did not restore"
            );
            s.agent(i)?;
            open(i, cx)?;
            Ok(())
        })
    })??;
    let mut pop = None;
    for _ in 0..80 {
        pop = main.update(cx, |_, _, cx| {
            studio.read(cx).popout_windows.get(id).copied()
        })?;
        if pop.is_some() {
            break;
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    let pop = pop.context("independent native window did not open")?;
    main.update(cx, |_, w, _| w.activate_window())?;
    Timer::after(Duration::from_millis(500)).await;
    let binding = wait_request(main, studio, i, "input", None, cx).await?;
    prepare_main_draft(main, studio, i, &binding, cx).await?;
    pop.update(cx, |_, w, _| w.activate_window())?;
    Timer::after(Duration::from_millis(500)).await;
    wait_draft(pop, &binding, cx).await?;
    edit_pop(pop, cx, |p, w, cx| {
        let field = p
            .approval_draft_mut(&binding, cx)?
            .probe_field("value", false)
            .context("detached native input field missing")?;
        ensure!(
            field.read(cx).value().to_string().is_empty(),
            "main approval draft leaked into detached window"
        );
        set_field(p, &binding, "value", false, "local answer", w, cx)?;
        p.submit_approval(&binding, w, cx);
        ensure!(p.error.is_empty(), "native input submit failed");
        Ok(())
    })?;
    let binding = wait_request(main, studio, i, "editor", None, cx).await?;
    wait_draft(pop, &binding, cx).await?;
    edit_pop(pop, cx, |p, w, cx| {
        set_field(p, &binding, "value", false, "new\ntext", w, cx)?;
        p.submit_approval(&binding, w, cx);
        ensure!(p.error.is_empty(), "native editor submit failed");
        Ok(())
    })?;
    let binding = wait_request(main, studio, i, "form", None, cx).await?;
    wait_draft(pop, &binding, cx).await?;
    edit_pop(pop, cx, |p, w, cx| {
        set_field(p, &binding, "count", false, "9", w, cx)?;
        p.submit_approval(&binding, w, cx);
        ensure!(
            !p.error.is_empty() && p.approval_draft.is_some(),
            "invalid constraint submitted"
        );
        set_field(p, &binding, "count", false, "2", w, cx)?;
        let draft = p.approval_draft_mut(&binding, cx)?;
        ensure!(
            draft.toggle("features", "invented").is_err(),
            "unknown choice accepted"
        );
        draft.toggle("features", "a")?;
        draft.toggle("features", "c")?;
        p.submit_approval(&binding, w, cx);
        ensure!(p.error.is_empty(), "native form submit failed");
        Ok(())
    })?;
    let binding = wait_request(main, studio, i, "ask", None, cx).await?;
    wait_draft(pop, &binding, cx).await?;
    edit_pop(pop, cx, |p, w, cx| {
        let draft = p.approval_draft_mut(&binding, cx)?;
        draft.toggle("multi", "A")?;
        draft.toggle("multi", "B")?;
        set_field(p, &binding, "other", true, "Custom DB", w, cx)?;
        p.submit_approval(&binding, w, cx);
        ensure!(p.error.is_empty(), "native multi-ask submit failed");
        Ok(())
    })?;
    let old = wait_request(main, studio, i, "reuse", None, cx).await?;
    main.update(cx, |_, _, cx| {
        studio.update(cx, |s, _| {
            s.agents
                .get_mut(&i)
                .context("fixture disconnected")?
                .send(json!({"type":"get_state","id":"fixture-reuse-trigger"}))
        })
    })??;
    let replacement = wait_request(main, studio, i, "reuse", Some(&old), cx).await?;
    edit_pop(pop, cx, |p, _, cx| {
        p.answer(&old, json!({"confirmed":true}), cx);
        ensure!(!p.error.is_empty(), "cancelled stale approval was sent");
        p.answer(&replacement, json!({"confirmed":false}), cx);
        ensure!(p.error.is_empty(), "explicit refusal failed");
        Ok(())
    })?;
    let binding = wait_request(main, studio, i, "secret", None, cx).await?;
    wait_draft(pop, &binding, cx).await?;
    edit_pop(pop, cx, |p, w, cx| {
        ensure!(
            p.approval_draft_mut(&binding, cx)?
                .probe_field("value", false)
                .is_none(),
            "secret input captured"
        );
        p.submit_approval(&binding, w, cx);
        ensure!(
            !p.error.is_empty(),
            "unsupported secret request was submitted"
        );
        p.answer(&binding, json!({"cancelled":true}), cx);
        ensure!(p.error.is_empty(), "explicit cancellation failed");
        Ok(())
    })?;
    let trace = project.join("approval-fixture-trace.jsonl");
    let mut records = vec![];
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(&trace)
            && text.ends_with('\n')
            && let Ok(parsed) = text
                .lines()
                .map(serde_json::from_str)
                .collect::<std::result::Result<Vec<Value>, _>>()
        {
            records = parsed;
            if records.last() == Some(&json!({"complete":true})) {
                break;
            }
        }
        Timer::after(Duration::from_millis(80)).await;
    }
    ensure!(
        records.len() == 8
            && records[0] == json!({"ask_opt_in":true})
            && records.last() == Some(&json!({"complete":true})),
        "fixture wire trace was incomplete"
    );
    main.update(cx, |_, _, cx| -> Result<()> {
        let s = studio.read(cx);
        let a = s.agents.get(&i).context("fixture disconnected")?;
        ensure!(
            a.state.structured_ask
                && a.state.requests.is_empty()
                && s.store.sessions[i].tokens == 0,
            "native response state was not cleared or model used"
        );
        Ok(())
    })??;
    pop.update(cx, |_, w, _| w.remove_window())?;
    main.update(cx, |_, _, cx| {
        studio.update(cx, |s, cx| {
            s.drop_agent(i);
            cx.notify();
        })
    })?;
    Ok(())
}
#[test]
#[ignore = "run only on a fresh isolated Linux native GUI fixture"]
fn local_native_detached_approval_dialogs() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_APPROVAL_TEST_ROOT").expect("explicit fixture root required"),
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
    let runtime = root.join("self-owned-dialog-fixture");
    std::fs::write(
        &runtime,
        include_str!("../scripts/approval-dialog-fixture.py"),
    )
    .unwrap();
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut store = Store::default();
    store.runtime = runtime.to_string_lossy().into_owned();
    store.update_watch.enabled = false;
    store.readonly = true;
    store.restore_session_on_startup = true;
    store.visit(project.clone());
    let i = store.create(&project);
    let id = store.sessions[i].id.clone();
    store.last_session = Some(id.clone());
    store.save(&studio_dir).unwrap();
    let success = Arc::new(AtomicBool::new(false));
    let finished = success.clone();
    Application::new().with_assets(StudioAssets).run(move |cx| {
        gpui_component::init(cx); composer_keys::bind(cx); Theme::change(ThemeMode::Light,None,cx);
        let bounds = Bounds::centered(None,size(px(1100.),px(740.)),cx);
        let slot = Rc::new(RefCell::new(None)); let copy = slot.clone();
        let handle = cx.open_window(WindowOptions{
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions{title: Some("Studio isolated approval fixture".into()),..Default::default()}),
            ..Default::default()
        }, move |w,cx| {
            let studio = cx.new(|cx|Studio::new(w,cx));
            *copy.borrow_mut() = Some(studio.clone()); cx.new(|cx| Root::new(studio,w,cx))
        }).unwrap();
        let handle: AnyWindowHandle = handle.into(); let studio = slot.borrow_mut().take().unwrap();
        cx.activate(true);
        cx.spawn(async move |cx| {
            Timer::after(Duration::from_millis(500)).await;
            match exercise(handle,&studio,i,&id,&project,cx).await {
                Ok(()) => { finished.store(true,Ordering::Release); println!("ACTUAL DETACHED NATIVE DIALOG CONTROLS AND EXACT LOCAL STDIO REPLIES VERIFIED"); }
                Err(e) => eprintln!("local detached approval fixture failed: {e:#}")
            }
            for pop in handle.update(cx,|_,_,cx|studio.read(cx).popout_windows.values().copied().collect::<Vec<_>>()).unwrap_or_default() {
                let _ = pop.update(cx,|_,w,_|w.remove_window());
            }
            let _ = handle.update(cx,|_,w,_|w.remove_window()); let _ = cx.update(|cx|cx.quit());
        }).detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "local native detached dialogue fixture failed"
    );
}
