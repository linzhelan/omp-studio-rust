//! Native fixture exercises actual rendered recovery/redo buttons and worker barriers.
//! Never runs a model or opens the regular profile.
// Explicit imports avoid GPUI's procedural `test` macro; this is the
// standard Rust test starting a genuine native Application.
use super::{Current, ReviewData, RevisionDirection, Snapshot, snapshot};
use crate::{Store, Studio, StudioAssets, composer_keys, home};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, Application, AsyncApp, Bounds, Div, Entity, Stateful, Timer, TitlebarOptions,
    WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use serde_json::Value as V;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

const TITLE: &str = "Studio synthetic revision probe";
static MARKERS: Mutex<BTreeMap<String, (i32, i32)>> = Mutex::new(BTreeMap::new());

// Only test builds wrap the real button and observe its prepainted child
// bounds. No production controls/path or project contents are exposed.
pub(super) fn mark(id: String, action: Stateful<Div>) -> Div {
    div()
        .on_children_prepainted(move |bounds, w, _| {
            if std::env::var_os("OMP_STUDIO_REVISION_TEST_ROOT").is_none() {
                return;
            }
            if let Some(child) = bounds.first() {
                let p = child.center();
                let x = f32::from(p.x);
                let y = f32::from(p.y);
                let viewport = w.viewport_size();
                if x > 0.
                    && y > 0.
                    && x < f32::from(viewport.width)
                    && y < f32::from(viewport.height)
                    && let Ok(mut markers) = MARKERS.lock()
                {
                    markers.insert(
                        id.clone(),
                        (
                            (x * w.scale_factor()).round() as i32,
                            (y * w.scale_factor()).round() as i32,
                        ),
                    );
                }
            }
        })
        .child(action)
}

fn coordinates(id: &str) -> Result<(i32, i32)> {
    MARKERS
        .lock()
        .map_err(|_| anyhow::anyhow!("native marker lock"))?
        .get(id)
        .copied()
        .context(format!("native control not rendered: {id}"))
}

#[cfg(windows)]
fn native_click(id: &str) -> Result<()> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn GetForegroundWindow() -> *mut c_void;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn ClientToScreen(hwnd: *mut c_void, point: *mut Point) -> i32;
        fn SetCursorPos(x: i32, y: i32) -> i32;
        fn mouse_event(flags: u32, dx: u32, dy: u32, data: u32, extra: usize);
    }
    let title: Vec<u16> = TITLE.encode_utf16().chain(Some(0)).collect();
    let (x, y) = coordinates(id)?;
    // Actual desktop input, only inside the synthetic process-owned HWND.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        ensure!(!hwnd.is_null(), "native revision test HWND missing");
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        ensure!(pid == std::process::id(), "revision HWND not owned by test");
        if GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
            std::thread::sleep(Duration::from_millis(150));
        }
        ensure!(
            GetForegroundWindow() == hwnd,
            "revision HWND not foreground"
        );
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        ensure!(
            GetClientRect(hwnd, &mut rect) != 0
                && x > rect.left
                && x < rect.right
                && y > rect.top
                && y < rect.bottom,
            "revision control outside client"
        );
        let mut p = Point { x, y };
        ensure!(
            ClientToScreen(hwnd, &mut p) != 0 && SetCursorPos(p.x, p.y) != 0,
            "native mouse positioning failed"
        );
        ensure!(
            GetForegroundWindow() == hwnd,
            "focus changed before revision click"
        );
        mouse_event(0x0002, 0, 0, 0, 0);
        mouse_event(0x0004, 0, 0, 0, 0);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn native_click(id: &str) -> Result<()> {
    use std::process::Command;
    fn xdo(args: &[&str]) -> Result<String> {
        let out = Command::new("xdotool").args(args).output()?;
        ensure!(out.status.success(), "xdotool native input failed");
        Ok(String::from_utf8(out.stdout)?)
    }
    let (x, y) = coordinates(id)?;
    let found = xdo(&[
        "search",
        "--onlyvisible",
        "--name",
        "^Studio synthetic revision probe$",
    ])?;
    let windows: Vec<_> = found.split_whitespace().collect();
    ensure!(
        windows.len() == 1,
        "revision native window missing or ambiguous"
    );
    let window = windows[0];
    ensure!(
        xdo(&["getwindowpid", window])?.trim().parse::<u32>()? == std::process::id(),
        "revision X11 window not owned by test"
    );
    let geometry = xdo(&["getwindowgeometry", "--shell", window])?;
    let field = |key: &str| -> Result<i32> {
        geometry
            .lines()
            .find_map(|row| row.strip_prefix(key))
            .context("native geometry missing")?
            .parse::<i32>()
            .context("invalid native geometry")
    };
    ensure!(
        x > 0 && y > 0 && x < field("WIDTH=")? && y < field("HEIGHT=")?,
        "revision control outside native window"
    );
    xdo(&[
        "mousemove",
        "--window",
        window,
        &x.to_string(),
        &y.to_string(),
        "sleep",
        "0.1",
        "click",
        "1",
    ])?;
    Ok(())
}

async fn wait_state(
    cx: &mut AsyncApp,
    handle: AnyWindowHandle,
    studio: &Entity<Studio>,
    name: &str,
    ready: impl Fn(&Studio) -> bool,
) -> Result<()> {
    for _ in 0..60 {
        if handle.update(cx, |_, _, cx| ready(studio.read(cx)))? {
            // Let the actual GPUI frame publish the next button bounds.
            Timer::after(Duration::from_millis(220)).await;
            return Ok(());
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    anyhow::bail!("native review state timeout: {name}")
}

fn state(s: &Studio, current: Current) -> bool {
    !s.project_io_busy(&s.project)
        && s.snapshot.as_ref().is_some_and(|r| {
            !r.loading
                && r.load_error.is_none()
                && r.changes.len() == 1
                && r.changes[0].current == current
        })
}
fn confirmation(s: &Studio, direction: RevisionDirection) -> bool {
    s.snapshot.as_ref().is_some_and(|r| {
        r.confirm
            .as_ref()
            .is_some_and(|c| c.direction == direction && c.paths == [PathBuf::from("modified.txt")])
    })
}
fn count_backups(dir: &Path) -> Result<usize> {
    Ok(fs::read_dir(dir)?.count())
}

#[test]
#[ignore = "run only in a fresh isolated native GUI fixture profile"]
fn native_studio_review_reapply_probe() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_REVISION_TEST_ROOT")
            .expect("isolated revision fixture required"),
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
    fs::create_dir(&agent_dir).unwrap();
    let project = root.join("project");
    fs::create_dir(&project).unwrap();
    let project = project.canonicalize().unwrap();
    let file = project.join("modified.txt");
    let snapshot_dir = studio_dir.join("snapshots");
    let backup_dir = studio_dir.join("snapshot-recovery");
    fs::write(&file, "my original edit\n").unwrap();
    let id = Snapshot::capture(&project, &snapshot_dir).unwrap();
    fs::write(&file, "task result\n").unwrap();
    Snapshot::finish(&project, &snapshot_dir, &id).unwrap();
    let review = ReviewData::load(&project, &snapshot_dir, &id).unwrap();
    snapshot::recover(&review, &[PathBuf::from("modified.txt")], &backup_dir).unwrap();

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
    store.sessions[i].add("你", "synthetic task");
    store.sessions[i].messages[0].snapshot = Some(id.clone());
    store.sessions[i].messages[0].time = "2027-01-01 09:00".into();
    let missing_id = Uuid::new_v4().to_string();
    store.sessions[i].add("你", "missing synthetic reference");
    store.sessions[i].messages[1].snapshot = Some(missing_id.clone());
    store.sessions[i].messages[1].time = "2027-01-01 09:01".into();
    store.last_session = Some(store.sessions[i].id.clone());
    store.save(&studio_dir).unwrap();

    let success = Arc::new(AtomicBool::new(false));
    let finished = success.clone();
    Application::new().with_assets(StudioAssets).run(move |cx| {
        gpui_component::init(cx);
        composer_keys::bind(cx);
        Theme::change(ThemeMode::Light,None,cx);
        let bounds=Bounds::centered(None,size(px(1100.),px(740.)),cx);
        let slot = Rc::new(RefCell::new(None));
        let copy = slot.clone();
        let handle = cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {title: Some(TITLE.into()), ..Default::default()}),
            ..Default::default()
        },move|w,cx|{
            let studio = cx.new(|cx| Studio::new(w,cx));
            *copy.borrow_mut()=Some(studio.clone());
            cx.new(|cx|Root::new(studio,w,cx))
        }).unwrap();
        let handle: AnyWindowHandle = handle.into();
        let studio = slot.borrow_mut().take().unwrap();
        cx.activate(true);
        cx.spawn(async move|cx|{
            let result = async{
                Timer::after(Duration::from_millis(700)).await;
                handle.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.save_enabled && s.session==Some(i) && s.agents.is_empty(),"fixture session was not restored");
                    w.activate_window();
                    s.go(crate::Page::Timeline,w,cx)?;
                    s.start_snapshot_history()?;
                    cx.notify();
                    Ok(())
                }))??;
                wait_state(cx,handle,&studio,"snapshot history visible",|s|s.snapshot.is_none()&&s.snapshot_history.as_ref().is_some_and(|h|h.rows.len()==2)).await?;
                native_click("history-ref-0")?;
                wait_state(cx,handle,&studio,"missing snapshot error",|s|s.snapshot.as_ref().is_some_and(|r|r.id==missing_id&&!r.loading&&r.load_error.is_some())).await?;
                native_click("history-back")?;
                wait_state(cx,handle,&studio,"return to snapshot history",|s|s.snapshot.is_none()).await?;
                native_click("history-ref-1")?;
                wait_state(cx,handle,&studio,"initial restored review",|s|state(s,Current::Restored)).await?;
                native_click("reapply:modified.txt")?;
                wait_state(cx,handle,&studio,"reapply confirmation",|s|confirmation(s,RevisionDirection::Reapply)).await?;
                ensure!(fs::read_to_string(&file)?=="my original edit\n"&&count_backups(&backup_dir)?==1,"opening confirmation modified project");
                native_click("cancel")?;
                wait_state(cx,handle,&studio,"cancel",|s|s.snapshot.as_ref().is_some_and(|r|r.confirm.is_none())).await?;
                ensure!(fs::read_to_string(&file)?=="my original edit\n"&&count_backups(&backup_dir)?==1,"cancel modified project");

                native_click("reapply:modified.txt")?;
                wait_state(cx,handle,&studio,"second reapply confirmation",|s|confirmation(s,RevisionDirection::Reapply)).await?;
                native_click("confirm")?;
                wait_state(cx,handle,&studio,"background reapply result",|s|state(s,Current::Ready)).await?;
                ensure!(fs::read_to_string(&file)?=="task result\n"&&count_backups(&backup_dir)?==2,"reapply did not create backup and recorded result");
                let mut verified_backup=false;
                for entry in fs::read_dir(&backup_dir)? {
                    let value:V=serde_json::from_slice(&fs::read(entry?.path())?)?;
                    if value["direction"]=="reapply" {
                        ensure!(value["files"][0][1]["contents"]=="my original edit\n"&&value["files"][0][2]["contents"]=="task result\n","reapply backup did not retain exact states");
                        verified_backup=true;
                    }
                }
                ensure!(verified_backup,"reapply backup not found");

                native_click("restore:modified.txt")?;
                wait_state(cx,handle,&studio,"restore confirmation",|s|confirmation(s,RevisionDirection::Restore)).await?;
                native_click("confirm")?;
                wait_state(cx,handle,&studio,"background restore result",|s|state(s,Current::Restored)).await?;
                ensure!(fs::read_to_string(&file)?=="my original edit\n"&&count_backups(&backup_dir)?==3,"existing recovery changed baseline");

                handle.update(cx,|_,_,cx|studio.update(cx,|s,cx|{
                    let result=s.show_snapshot(i,0);
                    cx.notify();
                    result
                }))??;
                wait_state(cx,handle,&studio,"reopened durable snapshot",|s|state(s,Current::Restored)).await?;
                native_click("reapply:modified.txt")?;
                wait_state(cx,handle,&studio,"stale reapply confirmation",|s|confirmation(s,RevisionDirection::Reapply)).await?;
                fs::write(&file,"later manual edit\n")?;
                native_click("confirm")?;
                wait_state(cx,handle,&studio,"conflict result",|s|state(s,Current::Conflict)).await?;
                ensure!(fs::read_to_string(&file)?=="later manual edit\n"&&count_backups(&backup_dir)?==3,"external change was overwritten or unexpected backup written");
                handle.update(cx,|_,_,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.agents.is_empty()&&s.store.sessions[i].messages.len()==2,"AI was invoked or history changed");
                    ensure!(s.confirm_revision(vec![PathBuf::from("modified.txt")], RevisionDirection::Reapply,Uuid::new_v4()).is_err(),"stale request accepted");
                    cx.notify();
                    Ok(())
                }))??;
                Ok::<(),anyhow::Error>(())
            }.await;
            match result {
                Ok(()) => {finished.store(true,Ordering::Release);println!("Native revision GUI actual mouse: project history, missing reference error, return and valid review, cancel, explicit reapply+backup, restore baseline, reopen, reject later external edit, no history or Agent change");}
                Err(e)=>eprintln!("{e:#}"),
            }
            let _=cx.update(|cx|cx.quit());
        }).detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "native revision GUI probe failed"
    );
}
