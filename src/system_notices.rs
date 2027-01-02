//! Optional, local background system notifications. The app's own bounded
//! in-app notices remain authoritative on every platform; native acceptance
//! is never represented as proof that a banner appeared on the desktop.
mod policy;
#[cfg(windows)]
mod windows;

use crate::background_notices::{Kind, Notice};
use gpui::Window;
use policy::Policy;
pub(crate) use policy::is_background_view;
#[cfg(windows)]
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Unsupported,
    Off,
    Ready,
    #[cfg(windows)]
    Submitting,
    #[cfg(windows)]
    Accepted,
    #[cfg(windows)]
    Rejected,
    #[cfg(windows)]
    Busy,
}

pub(crate) struct SystemNotices {
    enabled: bool,
    policy: Policy,
    status: Status,
    #[cfg(windows)]
    owner: Option<isize>,
    #[cfg(windows)]
    worker: Option<windows::Worker>,
}
impl SystemNotices {
    pub fn new(window: &Window, enabled: bool) -> Self {
        #[cfg(windows)]
        let owner = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            HasWindowHandle::window_handle(window)
                .ok()
                .and_then(|handle| {
                    if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                        Some(handle.hwnd.get())
                    } else {
                        None
                    }
                })
                .filter(|hwnd| windows::owner_is_current_process(*hwnd))
        };
        #[cfg(not(windows))]
        let _ = window;
        let mut notices = Self {
            enabled: false,
            policy: Policy::default(),
            status: Status::Off,
            #[cfg(windows)]
            owner,
            #[cfg(windows)]
            worker: None,
        };
        notices.set_enabled(enabled);
        notices
    }
    pub fn supported(&self) -> bool {
        #[cfg(windows)]
        {
            self.owner.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled && self.supported()
    }
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled && self.supported();
        // Never replay stale events when toggling a preference. Track
        // existing unresolved approval identity separately until resolution.
        self.policy.clear_pending();
        #[cfg(windows)]
        if !self.enabled {
            let _ = self.worker.take();
        }
        self.status = if !self.supported() {
            Status::Unsupported
        } else if self.enabled {
            Status::Ready
        } else {
            Status::Off
        };
    }
    pub fn shutdown(&mut self) {
        // Preserve the persisted preference; only stop this window's worker.
        self.set_enabled(false);
    }
    pub fn status_label(&self) -> &'static str {
        match self.status {
            Status::Unsupported => "当前平台或主窗口不支持系统通知；仍有应用内提醒。",
            Status::Off => "系统通知已关闭，仅使用应用内提醒。",
            Status::Ready => "已开启，等待下一次真实后台会话状态。",
            #[cfg(windows)]
            Status::Submitting => "正在向 Windows 本机通知接口提交。",
            #[cfg(windows)]
            Status::Accepted => "Windows 已接受通知；系统设置可能抑制横幅显示。",
            #[cfg(windows)]
            Status::Rejected => "Windows 未接受通知；应用内提醒仍可用。",
            #[cfg(windows)]
            Status::Busy => "系统通知提交繁忙；本次仍可查看应用内提醒。",
        }
    }
    pub fn application_foreground(&self) -> bool {
        #[cfg(windows)]
        {
            self.enabled() && windows::application_foreground()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    pub fn observe(&mut self, index: usize, id: &str, kind: Kind, background: bool) {
        if self.supported() {
            let eligible = self.enabled() && background;
            self.policy.observe(index, id, kind, eligible);
        }
    }
    pub fn resolved_input(&mut self, index: usize, id: &str) {
        self.policy.resolved_input(index, id);
    }
    pub fn prune_waiting(&mut self, valid: impl FnMut(usize, &str) -> bool) {
        if self.supported() {
            self.policy.prune_waiting(valid);
        }
    }
    pub fn poll(&mut self, rows: &[Notice], background: impl FnMut(usize, &str) -> bool) -> bool {
        if !self.enabled() {
            return false;
        }
        #[cfg(windows)]
        {
            let old = self.status;
            if let Some(outcome) = self.worker.as_ref().and_then(windows::Worker::poll) {
                self.status = match outcome {
                    windows::Outcome::Accepted => Status::Accepted,
                    windows::Outcome::Rejected => Status::Rejected,
                };
            }
            // Keep only one unacknowledged native submission. If Explorer
            // hangs, later events remain in the bounded GUI admission queue
            // (where they are revalidated) rather than a stale OS-work queue.
            if self.status != Status::Submitting
                && let Some(kind) = self.policy.next(Instant::now(), rows, background)
            {
                if self.worker.is_none() {
                    self.worker = self
                        .owner
                        .and_then(|owner| windows::Worker::spawn(owner).ok());
                }
                if let Some(worker) = self.worker.as_ref() {
                    match worker.submit(kind) {
                        Ok(()) => self.status = Status::Submitting,
                        Err(windows::SubmitError::Busy) => self.status = Status::Busy,
                        Err(windows::SubmitError::Closed) => {
                            let _ = self.worker.take();
                            self.status = Status::Rejected;
                        }
                    }
                } else {
                    self.status = Status::Rejected;
                }
            }
            self.status != old
        }
        #[cfg(not(windows))]
        {
            let _ = (rows, background);
            false
        }
    }
}
