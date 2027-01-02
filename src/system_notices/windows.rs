//! Windows local notification-area banner. This intentionally uses the
//! documented native Shell_NotifyIcon API rather than invoking a shell tool,
//! external service, app registration, or an unverified desktop toast route.
use crate::background_notices::Kind;
use std::{
    io,
    mem::size_of,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Shell::{
            NIF_ICON, NIF_INFO, NIF_REALTIME, NIF_TIP, NIIF_INFO, NIIF_NOSOUND,
            NIIF_RESPECT_QUIET_TIME, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
            NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId, IDI_APPLICATION, IsWindow, LoadIconW,
        },
    },
};

const ICON_IDLE: Duration = Duration::from_secs(30);
static NEXT_ICON_ID: AtomicU32 = AtomicU32::new(0x4f4d);

pub(super) fn owner_is_current_process(owner: isize) -> bool {
    let hwnd = owner as HWND;
    if hwnd.is_null() {
        return false;
    }
    let mut pid = 0;
    // SAFETY: HWND is an opaque value from the actual GPUI main window;
    // these query-only APIs validate the handle before any shell operation.
    unsafe {
        IsWindow(hwnd) != 0
            && GetWindowThreadProcessId(hwnd, &mut pid) != 0
            && pid == std::process::id()
    }
}
pub(super) fn application_foreground() -> bool {
    // SAFETY: query the current global foreground HWND; ownership is
    // independently checked and no data is read from another application.
    let hwnd = unsafe { GetForegroundWindow() };
    owner_is_current_process(hwnd as isize)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Accepted,
    Rejected,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SubmitError {
    Busy,
    Closed,
}

fn wide<const N: usize>(value: &str) -> [u16; N] {
    let mut out = [0; N];
    // All inputs are short fixed messages; leave the trailing NUL. Never
    // allow title/session/prompt content to enter the OS notification.
    for (target, unit) in out
        .iter_mut()
        .take(N.saturating_sub(1))
        .zip(value.encode_utf16())
    {
        *target = unit;
    }
    out
}
fn message(kind: Kind) -> (&'static str, u32) {
    match kind {
        Kind::Completed => ("后台任务已完成。请返回 OMP Studio 查看。", NIIF_INFO),
        Kind::NeedsInput => (
            "后台会话等待您的操作。请返回 OMP Studio 查看。",
            NIIF_WARNING,
        ),
        Kind::Interrupted => (
            "后台会话中止或连接中断。请返回 OMP Studio 查看。",
            NIIF_WARNING,
        ),
    }
}

struct Tray {
    owner: isize,
    id: u32,
    present: bool,
}
impl Tray {
    fn new(owner: isize) -> Self {
        // Every lifetime has an independent icon identity, so an old worker
        // shutting down cannot delete a replacement worker's icon.
        Self {
            owner,
            id: NEXT_ICON_ID.fetch_add(1, Ordering::Relaxed),
            present: false,
        }
    }
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.owner as HWND,
            uID: self.id,
            ..Default::default()
        }
    }
    fn add(&mut self, stop: &AtomicBool) -> bool {
        if stop.load(Ordering::Acquire) || !owner_is_current_process(self.owner) {
            return false;
        }
        let mut data = self.data();
        // SAFETY: IDI_APPLICATION is Microsoft's fixed shared icon resource;
        // no user-supplied path or resource is loaded and we don't destroy it.
        data.hIcon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
        if data.hIcon.is_null() {
            return false;
        }
        data.uFlags = NIF_ICON | NIF_TIP;
        data.szTip = wide("OMP Studio · 后台提醒");
        // SAFETY: initialized NOTIFYICONDATAW has full cbSize and a verified
        // owned HWND; the structure lives through the synchronous shell call.
        self.present = unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 };
        if !self.present {
            return false;
        }
        if stop.load(Ordering::Acquire) || !owner_is_current_process(self.owner) {
            let _ = self.remove();
            return false;
        }
        let mut version = self.data();
        version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: same verified HWND and icon identity created above.
        if unsafe { Shell_NotifyIconW(NIM_SETVERSION, &version) == 0 } {
            let _ = self.remove();
            return false;
        }
        true
    }
    fn notify(&mut self, kind: Kind, stop: &AtomicBool) -> Outcome {
        if stop.load(Ordering::Acquire) || !owner_is_current_process(self.owner) {
            return Outcome::Rejected;
        }
        if !self.present && !self.add(stop) {
            return Outcome::Rejected;
        }
        if stop.load(Ordering::Acquire) || !owner_is_current_process(self.owner) {
            let _ = self.remove();
            return Outcome::Rejected;
        }
        let mut data = self.data();
        let (body, icon) = message(kind);
        // NIF_REALTIME and QUIET_TIME respect stale/quiet Windows notices;
        // success confirms API acceptance only, not a displayed banner.
        data.uFlags = NIF_INFO | NIF_REALTIME;
        data.szInfoTitle = wide("OMP Studio");
        data.szInfo = wide(body);
        data.dwInfoFlags = icon | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        // SAFETY: verified process-owned HWND; static, NUL-terminated
        // buffers and a local icon identity. No network/service invocation.
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 } {
            Outcome::Accepted
        } else {
            // Explorer may have restarted. Do not retry a possibly stale
            // event; a later genuine event can create a new icon.
            let _ = self.remove();
            Outcome::Rejected
        }
    }
    fn remove(&mut self) -> Option<bool> {
        if !self.present {
            return None;
        }
        self.present = false;
        if !owner_is_current_process(self.owner) {
            return Some(false);
        }
        let data = self.data();
        // SAFETY: delete only our previously created identifier and verified
        // owned HWND; never address an icon belonging to another process.
        Some(unsafe { Shell_NotifyIconW(NIM_DELETE, &data) != 0 })
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

pub(super) struct Worker {
    sender: Option<SyncSender<Kind>>,
    result: Receiver<Outcome>,
    stop: Arc<AtomicBool>,
}
impl Worker {
    pub fn spawn(owner: isize) -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let (reply, result) = mpsc::sync_channel(2);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        // Native shell calls can wait on Explorer. Keep all such calls off
        // the GPUI thread. Once the temporary icon is removed, block without
        // polling until the next genuine event or channel shutdown.
        let _worker = thread::Builder::new()
            .name("studio-system-notice".into())
            .spawn(move || {
                let mut tray = Tray::new(owner);
                loop {
                    let received = if tray.present {
                        receiver.recv_timeout(ICON_IDLE)
                    } else {
                        receiver.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    };
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    match received {
                        Ok(kind) => {
                            let outcome = tray.notify(kind, &worker_stop);
                            if !worker_stop.load(Ordering::Acquire) {
                                let _ = reply.try_send(outcome);
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            let _ = tray.remove();
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                // Drop removes the temporary notification-area icon, including
                // after disabling; never wait on a hung Explorer on the UI thread.
            })?;
        Ok(Self {
            sender: Some(sender),
            result,
            stop,
        })
    }
    pub fn submit(&self, kind: Kind) -> Result<(), SubmitError> {
        let sender = self.sender.as_ref().ok_or(SubmitError::Closed)?;
        sender.try_send(kind).map_err(|error| match error {
            TrySendError::Full(_) => SubmitError::Busy,
            TrySendError::Disconnected(_) => SubmitError::Closed,
        })
    }
    pub fn poll(&self) -> Option<Outcome> {
        let mut last = None;
        loop {
            match self.result.try_recv() {
                Ok(outcome) => last = Some(outcome),
                Err(TryRecvError::Empty) => return last,
                Err(TryRecvError::Disconnected) => return Some(Outcome::Rejected),
            }
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.sender.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Native acceptance fixture, intentionally an ordinary ignored Rust test
    // (not GPUI's procedural test attribute). Requires an interactive Windows
    // desktop/shell. It tests BOOL API results, not actual on-screen delivery.
    #[test]
    #[ignore = "requires an interactive Windows desktop and notification area"]
    fn native_windows_notification_api_accepts_neutral_banner_and_removes_icon() {
        use gpui::{
            Application, Bounds, Context, Div, Render, TitlebarOptions, Window, WindowBounds,
            WindowOptions, div, prelude::*, px, size,
        };
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        struct Probe;
        impl Render for Probe {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().child("Synthetic local OMP Studio notification probe")
            }
        }
        let passed = Arc::new(AtomicBool::new(false));
        let done = passed.clone();
        Application::new().run(move |cx| {
            let bounds = Bounds::centered(None, size(px(480.), px(260.)), cx);
            let window = cx
                .open_window(
                    WindowOptions {
                        titlebar: Some(TitlebarOptions {
                            title: Some("OMP synthetic notification probe".into()),
                            ..Default::default()
                        }),
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| Probe),
                )
                .unwrap();
            let handle: gpui::AnyWindowHandle = window.into();
            let owner = handle
                .update(cx, |_, w, _| {
                    match HasWindowHandle::window_handle(w).unwrap().as_raw() {
                        RawWindowHandle::Win32(h) => h.hwnd.get(),
                        _ => panic!("expected actual Win32 HWND"),
                    }
                })
                .unwrap();
            assert!(owner_is_current_process(owner));
            let task = cx.background_executor().spawn(async move {
                let stop = AtomicBool::new(false);
                let mut tray = Tray::new(owner);
                let result = tray.notify(Kind::Completed, &stop);
                let removed = tray.remove();
                (result, removed)
            });
            let timeout = cx.background_executor().timer(Duration::from_secs(20));
            cx.spawn(async move |cx| {
                timeout.await;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
            cx.spawn(async move |cx| {
                let (result, removed) = task.await;
                eprintln!(
                    "Windows Shell_NotifyIcon NIM_MODIFY acceptance={result:?}, NIM_DELETE={removed:?}; no banner visibility asserted"
                );
                done.store(
                    result == Outcome::Accepted && removed == Some(true),
                    Ordering::Release,
                );
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
        assert!(
            passed.load(Ordering::Acquire),
            "native Windows shell did not accept/remove the synthetic notification"
        );
    }
}
