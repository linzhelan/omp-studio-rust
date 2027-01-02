//! Actual native click fixture for export from both archive history and Chat.
//! The standard Rust test macro, not GPUI's test attribute, starts the app.
use super::{Dialog, Stage, TITLE};
use crate::{Store, Studio, StudioAssets, composer_keys, home, media};
use anyhow::{Context as _, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{
    AnyView, AnyWindowHandle, Application, AsyncApp, Bounds, Div, Entity, Stateful, Timer,
    TitlebarOptions, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use serde_json::json;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MAIN_TITLE: &str = "Studio synthetic export probe";
static MARKERS: Mutex<BTreeMap<String, (i32, i32)>> = Mutex::new(BTreeMap::new());

// Only test builds wrap the real button and observe its prepainted child
// bounds. No production controls/path or project contents are exposed.
pub(super) fn mark(id: String, action: Stateful<Div>) -> Div {
    div()
        .on_children_prepainted(move |bounds, w, _| {
            if std::env::var_os("OMP_STUDIO_EXPORT_TEST_ROOT").is_none() {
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
        .context(format!("native export control not rendered: {id}"))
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
        ensure!(!hwnd.is_null(), "native export test HWND missing");
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        ensure!(pid == std::process::id(), "export HWND not owned by test");
        if GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
            std::thread::sleep(Duration::from_millis(150));
        }
        ensure!(GetForegroundWindow() == hwnd, "export HWND not foreground");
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
            "export control outside client"
        );
        let mut p = Point { x, y };
        ensure!(
            ClientToScreen(hwnd, &mut p) != 0 && SetCursorPos(p.x, p.y) != 0,
            "native mouse positioning failed"
        );
        ensure!(
            GetForegroundWindow() == hwnd,
            "focus changed before export click"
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
    println!("Native export click on '{title}' control '{id}'");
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
        "export native window '{}' missing/ambiguous for '{}'; observed owned titles {:?}",
        title,
        id,
        observed
    );
    let window = windows[0];
    ensure!(
        xdo(&["getwindowpid", window])?.trim().parse::<u32>()? == std::process::id(),
        "export X11 window not owned by test"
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
        "export control outside native window"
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

fn dialog(root: AnyView, cx: &gpui::App) -> Result<Entity<Dialog>> {
    let root = root
        .downcast::<Root>()
        .map_err(|_| anyhow::anyhow!("export root mismatch"))?;
    root.read(cx)
        .view()
        .clone()
        .downcast::<Dialog>()
        .map_err(|_| anyhow::anyhow!("export view mismatch"))
}
async fn wait_window(
    cx: &mut AsyncApp,
    root: AnyWindowHandle,
    studio: &Entity<Studio>,
    id: &str,
) -> Result<AnyWindowHandle> {
    for _ in 0..80 {
        let found = root.update(cx, |_, _, cx| {
            studio
                .read(cx)
                .export_windows
                .get(id)
                .copied()
                .filter(|h| cx.windows().contains(h))
        })?;
        if let Some(handle) = found {
            Timer::after(Duration::from_millis(260)).await;
            return Ok(handle);
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    anyhow::bail!("export dialog did not open")
}
async fn wait_closed(
    cx: &mut AsyncApp,
    root: AnyWindowHandle,
    handle: AnyWindowHandle,
) -> Result<()> {
    for _ in 0..60 {
        if root.update(cx, |_, _, cx| !cx.windows().contains(&handle))? {
            Timer::after(Duration::from_millis(220)).await;
            return Ok(());
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    anyhow::bail!("export dialog did not close")
}
async fn wait_stage(
    cx: &mut AsyncApp,
    handle: AnyWindowHandle,
    name: &str,
    ready: impl Fn(&Dialog) -> bool,
) -> Result<()> {
    for _ in 0..80 {
        if handle.update(cx, |root, _, cx| -> Result<bool> {
            Ok(ready(dialog(root, cx)?.read(cx)))
        })?? {
            Timer::after(Duration::from_millis(250)).await;
            return Ok(());
        }
        Timer::after(Duration::from_millis(100)).await;
    }
    anyhow::bail!("export stage timeout: {name}")
}
fn enter_path(cx: &mut AsyncApp, handle: AnyWindowHandle, path: &Path) -> Result<()> {
    let value = path.to_str().context("synthetic path encoding")?;
    handle.update(cx, |root, w, cx| -> Result<()> {
        let field = dialog(root, cx)?.read(cx).field.clone();
        field.update(cx, |input, cx| {
            input.set_value("", w, cx);
            input.focus(w, cx);
            gpui::EntityInputHandler::replace_text_in_range(input, Some(0..0), value, w, cx);
        });
        ensure!(
            field.read(cx).value().as_ref() == value,
            "native export path input disagrees"
        );
        Ok(())
    })??;
    Ok(())
}
async fn inspect(cx: &mut AsyncApp, handle: AnyWindowHandle, path: &Path) -> Result<()> {
    enter_path(cx, handle, path)?;
    Timer::after(Duration::from_millis(180)).await;
    native_click(TITLE, "check")?;
    wait_stage(cx, handle, "reviewed destination", |p| {
        matches!(&p.stage, Stage::Reviewed(_))
    })
    .await
}

#[test]
#[ignore = "run only in a fresh isolated native GUI fixture profile"]
fn native_studio_session_export_probe() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_EXPORT_TEST_ROOT").expect("isolated export fixture required"),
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
    let export_dir = root.join("exports");
    fs::create_dir(&export_dir).unwrap();
    let mut store = Store::default();
    store.restore_session_on_startup = true;
    store.runtime = root
        .join("missing-synthetic-runtime")
        .to_string_lossy()
        .into_owned();
    store.readonly = true;
    store.update_watch.enabled = false;
    store.visit(project.clone());
    let active = store.create(&project);
    let archived = store.create(&project);
    let active_id = store.sessions[active].id.clone();
    let archived_id = store.sessions[archived].id.clone();
    store.sessions[active].title = "当前会话".into();
    store.sessions[active].add("你", "ACTIVE_RECORDED_TEXT");
    store.sessions[active].draft = "ACTIVE_UNEXPORTED_DRAFT".into();
    store.sessions[archived].title = "归档示例".into();
    store.sessions[archived].archived = true;
    store.sessions[archived].draft = "ARCHIVE_UNEXPORTED_DRAFT".into();
    store.sessions[archived].popout_draft = "ARCHIVE_UNEXPORTED_POPOUT".into();
    store.sessions[archived].add(
        "你",
        "归档消息 ARCHIVED_RECORDED_TEXT\n\n```rust\nlet x = 1;\n```",
    );
    store.sessions[archived].messages[0].original_prompt =
        Some("UNEXPORTED_ORIGINAL_PROMPT".into());
    store.sessions[archived].messages[0].snapshot = Some("UNEXPORTED_SNAPSHOT".into());
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(9, 7)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let encoded = STANDARD.encode(png.into_inner());
    let block = json!({"type":"image","mimeType":"image/png","data":encoded});
    store.sessions[archived].messages[0]
        .images
        .push(media::InlineImage::from_block(&block, &mut media::Budget::default()).unwrap());
    store.sessions[archived].messages[0].images_omitted = 2;
    store.last_session = Some(active_id.clone());
    store.save(&studio_dir).unwrap();

    let done = Arc::new(AtomicBool::new(false));
    let finished = done.clone();
    Application::new().with_assets(StudioAssets).run(move|cx|{
        gpui_component::init(cx);
        composer_keys::bind(cx);
        Theme::change(ThemeMode::Light,None,cx);
        let bounds=Bounds::centered(None,size(px(1160.),px(750.)),cx);
        let slot=Rc::new(RefCell::new(None));let copy=slot.clone();
        let root_handle=cx.open_window(WindowOptions{
            window_bounds:Some(WindowBounds::Windowed(bounds)),
            titlebar:Some(TitlebarOptions{title:Some(MAIN_TITLE.into()),..Default::default()}),
            ..Default::default()
        },move|w,cx|{
            let studio=cx.new(|cx|Studio::new(w,cx));
            *copy.borrow_mut()=Some(studio.clone());
            cx.new(|cx|Root::new(studio,w,cx))
        }).unwrap();
        let main:AnyWindowHandle=root_handle.into();
        let studio=slot.borrow_mut().take().unwrap();
        cx.activate(true);
        cx.spawn(async move|cx|{
            let result=async{
                Timer::after(Duration::from_millis(700)).await;
                main.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    ensure!(s.session==Some(active)&&s.agents.is_empty()&&s.store.sessions[archived].archived,"fresh fixture history was not restored");
                    w.activate_window();
                    s.go(crate::History,w,cx)?;
                    s.archive=true;
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(400)).await;
                let archive_button=format!("session-export-history-{archived}");
                native_click(MAIN_TITLE,&archive_button)?;
                let first=wait_window(cx,main,&studio,&archived_id).await?;
                wait_stage(cx,first,"archived review",|p|matches!(p.stage,Stage::Draft)&&p.stamp.archived&&p.stamp.id==archived_id&&p.stamp.count==1).await?;
                native_click(TITLE,"cancel")?;
                wait_closed(cx,main,first).await?;
                ensure!(fs::read_dir(&export_dir)?.count()==0,"cancel wrote a file");

                native_click(MAIN_TITLE,&archive_button)?;
                let handle=wait_window(cx,main,&studio,&archived_id).await?;
                ensure!(handle!=first,"stale export handle reused");
                let existing=export_dir.join("existing.md");
                fs::write(&existing,"existing owner content")?;
                enter_path(cx,handle,&existing)?;
                Timer::after(Duration::from_millis(180)).await;
                native_click(TITLE,"check")?;
                wait_stage(cx,handle,"existing destination refused",|p|matches!(p.stage,Stage::Draft)&&p.error.contains("已存在")).await?;
                ensure!(fs::read_to_string(&existing)?=="existing owner content","preexisting destination overwritten");

                let late=export_dir.join("late.md");
                inspect(cx,handle,&late).await?;
                ensure!(!late.exists(),"path review wrote a file without confirmation");
                fs::write(&late,"later owner content")?;
                native_click(TITLE,"save")?;
                wait_stage(cx,handle,"late destination refused",|p|matches!(p.stage,Stage::Draft)&&!p.error.is_empty()).await?;
                ensure!(fs::read_to_string(&late)?=="later owner content","late destination overwritten");

                let archived_path=export_dir.join("archived.md");
                inspect(cx,handle,&archived_path).await?;
                native_click(TITLE,"save")?;
                wait_stage(cx,handle,"archive saved",|p|matches!(&p.stage,Stage::Done(receipt) if receipt.messages==1)).await?;
                let content=fs::read_to_string(&archived_path)?;
                ensure!(content.contains("归档示例")&&content.contains("归档消息 ARCHIVED_RECORDED_TEXT\n\n```rust\nlet x = 1;\n```"),"archive text not preserved");
                ensure!(content.contains("1 张本地图片，2 张未显示"),"image omission note missing");
                let image_data=block["data"].as_str().unwrap();
                ensure!(!content.contains(image_data)&&!content.contains("UNEXPORTED_")&&!content.contains("ACTIVE_RECORDED_TEXT"),"export included excluded media, draft or different session");
                ensure!(fs::read_dir(&export_dir)?.count()==3,"unexpected temporary files");
                native_click(TITLE,"done")?;
                wait_closed(cx,main,handle).await?;

                main.update(cx,|_,w,cx|studio.update(cx,|s,cx|->Result<()>{
                    s.select(active,w,cx)?;
                    s.show_options=true;
                    cx.notify();
                    Ok(())
                }))??;
                Timer::after(Duration::from_millis(400)).await;
                native_click(MAIN_TITLE,&format!("session-export-chat-{active}"))?;
                let handle=wait_window(cx,main,&studio,&active_id).await?;
                wait_stage(cx,handle,"chat dialog exact binding",|p|matches!(p.stage,Stage::Draft)&&!p.stamp.archived&&p.stamp.id==active_id).await?;
                let active_path=export_dir.join("chat.md");
                inspect(cx,handle,&active_path).await?;
                native_click(TITLE,"save")?;
                wait_stage(cx,handle,"chat saved",|p|matches!(&p.stage,Stage::Done(receipt) if receipt.messages==1)).await?;
                let text=fs::read_to_string(&active_path)?;
                ensure!(text.contains("ACTIVE_RECORDED_TEXT")&&!text.contains("ARCHIVED_RECORDED_TEXT")&&!text.contains("UNEXPORTED_DRAFT"),"chat export included wrong record");
                native_click(TITLE,"done")?;
                wait_closed(cx,main,handle).await?;
                main.update(cx,|_,_,cx|{
                    let s=studio.read(cx);
                    ensure!(s.agents.is_empty()&&s.store.sessions[archived].archived&&s.store.sessions.iter().all(|r|r.messages.len()==1),"export changed archive/history or connected OMP");
                    ensure!(s.store.sessions[active].draft=="ACTIVE_UNEXPORTED_DRAFT"&&s.store.sessions[archived].draft=="ARCHIVE_UNEXPORTED_DRAFT","export changed drafts");
                    Ok::<(),anyhow::Error>(())
                })??;
                ensure!(fs::read_dir(&export_dir)?.count()==4,"unexpected temporary or output files");
                Ok::<(),anyhow::Error>(())
            }.await;
            match result {
                Ok(())=>{finished.store(true,Ordering::Release);println!("Native session export: archive history and Chat actual mouse entry, cancel, no-clobber existing/late collision, explicit reviewed Markdown files, media/draft exclusion, no Agent/history mutation");}
                Err(e)=>eprintln!("{e:#}"),
            }
            let _=cx.update(|cx|cx.quit());
        }).detach();
    });
    assert!(
        done.load(Ordering::Acquire),
        "native session export fixture failed"
    );
}
