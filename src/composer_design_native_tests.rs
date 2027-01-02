//! Native composer chrome fixture. Actual process-owned GPUI buttons and
//! optional verified foreground screenshots; synthetic profile, no Runtime.
use super::{
    Store, Studio, StudioAssets, composer_chrome::Menu, composer_is_composing, composer_keys, home,
    popout,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, Application, AsyncApp, Bounds, Div, Entity, Timer, TitlebarOptions,
    WindowBounds, WindowOptions, prelude::*, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
const MAIN_TITLE: &str = "Studio synthetic composer design";
const POP_TITLE: &str = "OMP Studio · 对话";
static MARKERS: Mutex<BTreeMap<String, (i32, i32)>> = Mutex::new(BTreeMap::new());
pub(crate) fn measure(id: String, frame: Div) -> Div {
    frame.on_children_prepainted(move |bounds, w, _| {
        if std::env::var_os("OMP_STUDIO_COMPOSER_DESIGN_TEST_ROOT").is_none() {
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
                && let Ok(mut marks) = MARKERS.lock()
            {
                marks.insert(
                    id.clone(),
                    (
                        (x * w.scale_factor()).round() as i32,
                        (y * w.scale_factor()).round() as i32,
                    ),
                );
            }
        }
    })
}
fn coordinates(id: &str) -> Result<(i32, i32)> {
    MARKERS
        .lock()
        .map_err(|_| anyhow::anyhow!("composer marker lock"))?
        .get(id)
        .copied()
        .context(format!("native composer control not rendered: {id}"))
}
fn one_row(prefix: &str) -> Result<()> {
    let plus = coordinates(&format!("{prefix}-plus"))?;
    let perm = coordinates(&format!("{prefix}-permission"))?;
    let model = coordinates(&format!("{prefix}-model"))?;
    let send = coordinates(&format!("{prefix}-send"))?;
    ensure!(
        plus.0 < perm.0
            && perm.0 < model.0
            && model.0 < send.0
            && [perm.1, model.1, send.1]
                .iter()
                .all(|y| (*y - plus.1).abs() <= 10),
        "compact toolbar controls not in one visible row"
    );
    Ok(())
}
#[cfg(windows)]
fn native_click(title: &str, id: &str) -> Result<()> {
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
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let (x, y) = coordinates(id)?;
    // Actual desktop input, only inside the synthetic process-owned HWND.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        ensure!(!hwnd.is_null(), "native composer test HWND missing");
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        ensure!(pid == std::process::id(), "composer HWND not owned by test");
        if GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
            std::thread::sleep(Duration::from_millis(150));
        }
        ensure!(
            GetForegroundWindow() == hwnd,
            "composer HWND not foreground"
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
            "composer control outside client"
        );
        let mut p = Point { x, y };
        ensure!(
            ClientToScreen(hwnd, &mut p) != 0 && SetCursorPos(p.x, p.y) != 0,
            "native mouse positioning failed"
        );
        ensure!(
            GetForegroundWindow() == hwnd,
            "focus changed before composer click"
        );
        mouse_event(0x0002, 0, 0, 0, 0);
        mouse_event(0x0004, 0, 0, 0, 0);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn native_click(title: &str, id: &str) -> Result<()> {
    use std::process::Command;
    fn xdo(args: &[&str]) -> Result<String> {
        let out = Command::new("xdotool").args(args).output()?;
        ensure!(
            out.status.success(),
            "xdotool {} failed: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8(out.stdout)?)
    }
    let (x, y) = coordinates(id)?;
    println!("Native composer click on '{title}' control '{id}'");
    let process = std::process::id().to_string();
    let found = xdo(&["search", "--onlyvisible", "--pid", &process])?;
    let mut windows = vec![];
    let mut observed = vec![];
    for candidate in found.split_whitespace() {
        let candidate_title = xdo(&["getwindowname", candidate])?;
        let candidate_title = candidate_title.trim_end_matches(['\r', '\n']);
        observed.push(candidate_title.to_owned());
        if candidate_title == title {
            windows.push(candidate);
        }
    }
    ensure!(
        windows.len() == 1,
        "composer native window '{}' missing/ambiguous for '{}'; observed owned titles {:?}",
        title,
        id,
        observed
    );
    let window = windows[0];
    ensure!(
        xdo(&["getwindowpid", window])?.trim().parse::<u32>()? == std::process::id(),
        "composer X11 window not owned by test"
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
        "composer control outside native window"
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

// The actual hosted desktop may have a different work area / DPI than
// GPUI's logical centered bounds. Place only our synthetic owned window
// within the native working area before measuring controls or capturing.
#[cfg(windows)]
fn fit_capture_window(title: &str) -> Result<()> {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
        fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
        fn SetWindowPos(
            hwnd: *mut c_void,
            after: *mut c_void,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            flags: u32,
        ) -> i32;
    }
    let name: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), name.as_ptr());
        ensure!(!hwnd.is_null(), "synthetic layout HWND missing");
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        ensure!(pid == std::process::id(), "synthetic layout HWND not owned");
        let mut rect = Rect::default();
        ensure!(
            GetWindowRect(hwnd, &mut rect) != 0,
            "native window rect unavailable"
        );
        let monitor = MonitorFromWindow(hwnd, 2);
        let mut info = MonitorInfo {
            size: std::mem::size_of::<MonitorInfo>() as u32,
            monitor: Rect::default(),
            work: Rect::default(),
            flags: 0,
        };
        ensure!(
            !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0,
            "native monitor work area unavailable"
        );
        let available_w = info.work.right - info.work.left;
        let available_h = info.work.bottom - info.work.top;
        let width = (rect.right - rect.left).min(available_w - 24);
        let height = (rect.bottom - rect.top).min(available_h - 24);
        ensure!(
            width >= 480 && height >= 420,
            "hosted native working area too small for capture"
        );
        let x = info.work.left + (available_w - width) / 2;
        let y = info.work.top + (available_h - height) / 2;
        ensure!(
            SetWindowPos(hwnd, std::ptr::null_mut(), x, y, width, height, 0x14) != 0,
            "synthetic window placement failed"
        );
        ensure!(
            GetWindowRect(hwnd, &mut rect) != 0
                && rect.left >= info.work.left
                && rect.top >= info.work.top
                && rect.right <= info.work.right
                && rect.bottom <= info.work.bottom,
            "synthetic window still outside working area"
        );
        println!(
            "COMPOSER_WINDOW_LAYOUT {title}: outer {}x{} within work {}x{}, DPI {}",
            rect.right - rect.left,
            rect.bottom - rect.top,
            available_w,
            available_h,
            GetDpiForWindow(hwnd)
        );
    }
    Ok(())
}
#[cfg(not(windows))]
fn fit_capture_window(_: &str) -> Result<()> {
    Ok(())
}
#[cfg(windows)]
fn capture(title: &str, name: &str) -> Result<()> {
    use std::{ffi::c_void, os::windows::process::CommandExt, process::Command, time::Instant};
    let Some(dir) = std::env::var_os("OMP_STUDIO_COMPOSER_CAPTURE_DIR") else {
        return Ok(());
    };
    let dir = PathBuf::from(dir);
    ensure!(
        dir.is_absolute() && dir.is_dir(),
        "explicit capture directory required"
    );
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> *mut c_void;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn GetForegroundWindow() -> *mut c_void;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    }
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let handle = unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        ensure!(!hwnd.is_null(), "capture window missing");
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        ensure!(pid == std::process::id(), "capture window not owned");
        if GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
            std::thread::sleep(Duration::from_millis(150));
        }
        ensure!(
            GetForegroundWindow() == hwnd,
            "capture window not foreground"
        );
        hwnd as isize
    };
    let destination = dir.join(name);
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/windows-ui-capture.ps1");
    let mut child = Command::new("pwsh.exe")
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(script)
        .arg("-HandleValue")
        .arg(handle.to_string())
        .arg("-Destination")
        .arg(&destination)
        .creation_flags(0x08000000)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "verified composer screen capture failed ({status})"
            );
            break;
        }
        if start.elapsed() > Duration::from_secs(18) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("bounded composer capture helper timed out")
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    ensure!(
        std::fs::read(&destination)?.starts_with(b"\x89PNG\r\n\x1a\n"),
        "capture is not PNG"
    );
    println!("ACTUAL NATIVE COMPOSER SCREENSHOT {name}");
    Ok(())
}
#[cfg(not(windows))]
fn capture(_: &str, _: &str) -> Result<()> {
    Ok(())
}

async fn settle() {
    Timer::after(Duration::from_millis(420)).await;
}
async fn verify_main(
    handle: AnyWindowHandle,
    studio: &Entity<Studio>,
    i: usize,
    cx: &mut AsyncApp,
) -> Result<()> {
    handle.update(cx, |_, w, _| w.activate_window())?;
    settle().await;
    fit_capture_window(MAIN_TITLE)?;
    settle().await;
    one_row("main")?;
    capture(MAIN_TITLE, "main-composer.png")?;
    native_click(MAIN_TITLE, "main-model")?;
    settle().await;
    handle.update(cx, |_, _, cx| -> Result<()> {
        let s = studio.read(cx);
        ensure!(
            s.show_picker && s.composer_menu.is_none() && s.agents.is_empty(),
            "model menu missing or launched runtime"
        );
        Ok(())
    })??;
    capture(MAIN_TITLE, "main-model-menu.png")?;
    native_click(MAIN_TITLE, "main-thinking-high")?;
    settle().await;
    handle.update(cx, |_, _, cx| -> Result<()> {
        ensure!(
            studio.read(cx).store.sessions[i].thinking == "high",
            "actual thinking control failed"
        );
        Ok(())
    })??;
    native_click(MAIN_TITLE, "main-permission")?;
    settle().await;
    handle.update(cx, |_, _, cx| -> Result<()> {
        let s = studio.read(cx);
        ensure!(
            s.composer_menu == Some(Menu::Permission)
                && !s.show_picker
                && s.store.sessions[i].readonly
                && !s.store.sessions[i].follow_runtime_approval,
            "opening permission changed default"
        );
        Ok(())
    })??;
    native_click(MAIN_TITLE, "main-permission-mode")?;
    settle().await;
    handle.update(cx, |_, _, cx| -> Result<()> {
        let s = studio.read(cx);
        ensure!(
            !s.store.sessions[i].readonly
                && !s.store.sessions[i].follow_runtime_approval
                && s.agents.is_empty(),
            "explicit permission control failed"
        );
        Ok(())
    })??;
    native_click(MAIN_TITLE, "main-permission-mode")?;
    settle().await;
    handle.update(cx, |_, _, cx| -> Result<()> {
        ensure!(
            studio.read(cx).store.sessions[i].readonly,
            "explicit restore of permission failed"
        );
        Ok(())
    })??;
    native_click(MAIN_TITLE, "main-plus")?;
    settle().await;
    handle.update(cx, |_, _, cx| -> Result<()> {
        let s = studio.read(cx);
        ensure!(
            s.composer_menu == Some(Menu::More) && !s.show_picker && s.agents.is_empty(),
            "more menu not exclusive"
        );
        Ok(())
    })??;
    capture(MAIN_TITLE, "main-more-menu.png")?;
    native_click(MAIN_TITLE, "main-plus")?;
    settle().await;
    handle.update(cx, |_, w, cx| {
        studio.update(cx, |s, cx| -> Result<()> {
            ensure!(s.composer_menu.is_none(), "more menu failed to close");
            let field = s.fields["prompt"].clone();
            field.update(cx, |f, cx| {
                f.focus(w, cx);
                let len = f.value().encode_utf16().count();
                gpui::EntityInputHandler::replace_and_mark_text_in_range(
                    f,
                    Some(0..len),
                    "合成候选文字",
                    None,
                    w,
                    cx,
                );
            });
            ensure!(
                composer_is_composing(&field, w, cx),
                "missing synthetic marked text"
            );
            Ok(())
        })
    })??;
    settle().await;
    native_click(MAIN_TITLE, "main-send")?;
    settle().await;
    handle.update(cx, |_, w, cx| {
        studio.update(cx, |s, cx| -> Result<()> {
            let field = s.fields["prompt"].clone();
            ensure!(
                composer_is_composing(&field, w, cx)
                    && field.read(cx).value().as_ref() == "合成候选文字"
                    && s.store.sessions[i].messages.is_empty()
                    && s.agents.is_empty(),
                "icon send mutated marked input"
            );
            field.update(cx, |f, cx| f.set_value("请帮我整理这个项目的结构。", w, cx));
            s.keep_draft(cx);
            popout::open(i, cx)?;
            Ok(())
        })
    })??;
    Ok(())
}
#[cfg(any(windows, target_os = "linux"))]
#[test]
#[ignore = "run only on a fresh isolated native GUI test profile"]
fn actual_native_compact_composer_design() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_COMPOSER_DESIGN_TEST_ROOT")
            .expect("explicit isolated test root required"),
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
    std::fs::write(project.join("README.md"), "Synthetic GUI fixture").unwrap();
    let mut store = Store::default();
    store.runtime = root.join("missing-runtime").to_string_lossy().into_owned();
    store.update_watch.enabled = false;
    store.readonly = true;
    store.model = "fixture/local-model".into();
    store.restore_session_on_startup = true;
    store.visit(project.clone());
    let i = store.create(&project);
    let id = store.sessions[i].id.clone();
    store.sessions[i].model = "fixture/local-model".into();
    store.sessions[i].thinking = "medium".into();
    store.sessions[i].draft = "请帮我整理这个项目的结构。".into();
    store.sessions[i].popout_draft = "独立窗口草稿".into();
    store.last_session = Some(id.clone());
    store.save(&studio_dir).unwrap();
    let success = Arc::new(AtomicBool::new(false));
    let finished = success.clone();
    Application::new().with_assets(StudioAssets).run(move|cx|{
        gpui_component::init(cx);composer_keys::bind(cx);Theme::change(ThemeMode::Light,None,cx);
        let bounds=Bounds::centered(None,size(px(920.),px(650.)),cx);
        let slot=Rc::new(RefCell::new(None));let copy=slot.clone();
        let handle=cx.open_window(WindowOptions{
            window_bounds:Some(WindowBounds::Windowed(bounds)),
            titlebar:Some(TitlebarOptions{title:Some(MAIN_TITLE.into()),..Default::default()}),
            ..Default::default()
        },move|w,cx|{
            let studio=cx.new(|cx|Studio::new(w,cx));*copy.borrow_mut()=Some(studio.clone());
            cx.new(|cx|Root::new(studio,w,cx))
        }).unwrap();
        let handle:AnyWindowHandle=handle.into();let studio=slot.borrow_mut().take().unwrap();
        cx.activate(true);
        cx.spawn(async move|cx|{
            let result=async{
                settle().await;
                verify_main(handle,&studio,i,cx).await?;
                settle().await;
                let pop=handle.update(cx,|_,_,cx|studio.read(cx).popout_windows.get(&id).copied().context("independent window missing"))??;
                pop.update(cx,|_,w,_|w.activate_window())?;
                settle().await;
                fit_capture_window(POP_TITLE)?;
                settle().await;
                one_row("pop")?;
                capture(POP_TITLE,"popout-composer.png")?;
                native_click(POP_TITLE,"pop-model")?;
                settle().await;
                pop.update(cx,|root,_,cx|->Result<()>{
                    ensure!(popout::probe_menu(root,cx)?==Some(Menu::Model),"detached model menu missing");Ok(())
                })??;
                capture(POP_TITLE,"popout-model-menu.png")?;
                native_click(POP_TITLE,"pop-thinking-medium")?;
                settle().await;
                handle.update(cx,|_,_,cx|->Result<()>{
                    ensure!(studio.read(cx).store.sessions[i].thinking=="medium","detached native thinking did not affect shared session");Ok(())
                })??;
                native_click(POP_TITLE,"pop-permission")?;
                settle().await;
                pop.update(cx,|root,_,cx|->Result<()>{
                    ensure!(popout::probe_menu(root,cx)?==Some(Menu::Permission),"detached permission menu missing");Ok(())
                })??;
                native_click(POP_TITLE,"pop-plus")?;
                settle().await;
                pop.update(cx,|root,_,cx|->Result<()>{
                    ensure!(popout::probe_menu(root,cx)?==Some(Menu::More),"detached more menu missing");Ok(())
                })??;
                capture(POP_TITLE,"popout-more-menu.png")?;
                native_click(POP_TITLE,"pop-reference")?;
                settle().await;
                pop.update(cx,|root,_,cx|->Result<()>{
                    ensure!(popout::probe_input(root,cx)?.read(cx).value().as_ref()=="独立窗口草稿 @","detached plus failed to append reference only");Ok(())
                })??;
                native_click(POP_TITLE,"pop-plus")?;
                settle().await;
                native_click(POP_TITLE,"pop-handoff")?;
                settle().await;
                handle.update(cx,|_,_,cx|->Result<()>{
                    let s=studio.read(cx);
                    ensure!(s.composer_menu==Some(Menu::More)&&s.session==Some(i)
                        &&s.store.sessions[i].draft=="请帮我整理这个项目的结构。"
                        &&s.store.sessions[i].popout_draft=="独立窗口草稿 @"
                        &&s.store.sessions[i].readonly&&!s.store.sessions[i].follow_runtime_approval
                        &&s.agents.is_empty()&&s.attachments.get(&i).is_none_or(Vec::is_empty),
                        "main attachment handoff changed independent draft, permissions, or launched runtime");Ok(())
                })??;
                let _=pop.update(cx,|_,w,_|w.remove_window());
                Ok::<(),anyhow::Error>(())
            }.await;
            match result {Ok(())=>{finished.store(true,Ordering::Release);println!("ACTUAL NATIVE COMPACT COMPOSER CONTROLS VERIFIED");},Err(e)=>eprintln!("isolated composer design fixture failed: {e:#}")}
            let _=handle.update(cx,|_,w,_|w.remove_window());let _=cx.update(|cx|cx.quit());
        }).detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "actual native composer design fixture failed"
    );
}
