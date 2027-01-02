//! Optional metadata-only Studio release detection, plus explicitly user-initiated
//! release verification and data-only downloads.
use super::*;
#[path = "update_release.rs"]
mod release;
use crate::update_watch::{self, Attempt, BuildIdentity, Channel, Outcome, OutcomeKind};
use release::{Asset, InstalledRuntime, Release, Target};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Default)]
enum CheckState {
    #[default]
    Idle,
    Checking(CheckTask),
    Ready(Option<Release>),
    Cancelled,
    Failed(String),
}
struct CheckTask {
    cancel: Arc<AtomicBool>,
}
impl Drop for CheckTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
struct DownloadTask {
    asset: Asset,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
    last_progress: u64,
    fresh: bool,
}
impl Drop for DownloadTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
struct Downloaded {
    asset: Asset,
    path: PathBuf,
}
struct ExitHandoff {
    asset: Asset,
    path: PathBuf,
}
impl ExitHandoff {
    fn matches_download(&self, download: &Downloaded) -> bool {
        self.path == download.path
            && self.asset.name == download.asset.name
            && self.asset.digest == download.asset.digest
            && self.asset.size == download.asset.size
            && download.asset.is_studio_package()
    }
}
struct RevealTask {
    cancel: Arc<AtomicBool>,
}
impl Drop for RevealTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
struct WatchTask {
    attempt: Attempt,
    cancel: Arc<AtomicBool>,
}
impl Drop for WatchTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum RuntimeTaskKind {
    Install,
    Select,
}
struct RuntimeTask {
    kind: RuntimeTaskKind,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
    size: u64,
    last_progress: u64,
}
impl Drop for RuntimeTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
#[derive(Default)]
struct WatchController {
    /// A durable attempt reservation is saved before any HTTP starts.
    queued: Option<Attempt>,
    active: Option<WatchTask>,
    closing: bool,
}
#[derive(Default)]
pub(super) struct Panel {
    channel: Target,
    watch: WatchController,
    studio: CheckState,
    runtime: CheckState,
    download: Option<DownloadTask>,
    downloaded: Option<Downloaded>,
    retry: Option<Asset>,
    reveal_pending: bool,
    reveal: Option<RevealTask>,
    revealed: bool,
    error: Option<String>,
    runtime_install_pending: bool,
    runtime_select_pending: bool,
    runtime_installed: Option<InstalledRuntime>,
    runtime_task: Option<RuntimeTask>,
    runtime_status: Option<(String, bool)>,
    handoff_confirm: bool,
    handoff: Option<ExitHandoff>,
    handoff_saving: bool,
    handoff_saved: bool,
    handoff_status: Option<(String, bool)>,
}
impl Panel {
    pub(super) fn progress_changed(&mut self) -> bool {
        if let Some(task) = &mut self.download {
            let now = task.progress.load(Ordering::Relaxed);
            if now != task.last_progress {
                task.last_progress = now;
                return true;
            }
        }
        if let Some(task) = &mut self.runtime_task {
            let now = task.progress.load(Ordering::Relaxed);
            if now != task.last_progress {
                task.last_progress = now;
                return true;
            }
        }
        false
    }
    pub(super) fn runtime_busy(&self) -> bool {
        self.runtime_task.is_some()
    }
    fn watch_busy(&self) -> bool {
        self.watch.queued.is_some() || self.watch.active.is_some()
    }
    fn handoff_in_progress(&self) -> bool {
        self.handoff_confirm || self.handoff.is_some() || self.handoff_saving
    }
    fn release_busy(&self) -> bool {
        matches!(self.studio, CheckState::Checking(_))
            || matches!(self.runtime, CheckState::Checking(_))
            || self.download.is_some()
            || self.reveal.is_some()
            || self.runtime_busy()
    }
    fn state(&self, target: Target) -> &CheckState {
        if target == Target::RuntimeStable {
            &self.runtime
        } else {
            &self.studio
        }
    }
    fn state_mut(&mut self, target: Target) -> &mut CheckState {
        if target == Target::RuntimeStable {
            &mut self.runtime
        } else {
            &mut self.studio
        }
    }
    fn channel(&mut self, target: Target) -> Result<()> {
        ensure!(
            !matches!(self.studio, CheckState::Checking(_)),
            "请等待发行检查"
        );
        if self.channel != target {
            self.channel = target;
            self.studio = CheckState::Idle;
        }
        Ok(())
    }
}
fn version_status(
    current: Option<semver::Version>,
    latest: Option<semver::Version>,
) -> &'static str {
    match (current, latest) {
        (Some(c), Some(l)) if c < l => "发现较新稳定版本",
        (Some(c), Some(l)) if c == l => "版本号与最新稳定发布一致",
        (Some(_), Some(_)) => "本机版本较新，不建议降级",
        _ => "无法确定当前与最新发布的版本关系",
    }
}
fn watch_build() -> BuildIdentity {
    BuildIdentity::new(env!("CARGO_PKG_VERSION"), release::build_sha())
}
fn watch_time(timestamp: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp(timestamp, 0)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "时间无效".into())
}
impl Studio {
    pub(crate) fn open_update_settings(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        self.settings_panel.section = Section::About;
        self.go(Settings, w, cx)
    }
    pub(crate) fn has_new_update(&self) -> bool {
        self.store.update_watch.enabled && self.store.update_watch.new_version(&watch_build())
    }
    fn set_watch_enabled(&mut self, enabled: bool) -> Result<()> {
        ensure!(self.save_enabled, "本地设置只读，无法保存自动检测偏好");
        if self.store.update_watch.enabled == enabled {
            return Ok(());
        }
        self.store.update_watch.enabled = enabled;
        if !enabled {
            self.cancel_update_watch("自动检测已关闭；取消尚未完成的版本检查。");
        }
        self.dirty = true;
        self.save();
        Ok(())
    }
    fn set_watch_channel(&mut self, channel: Channel) -> Result<()> {
        ensure!(self.save_enabled, "本地设置只读，无法保存检测渠道");
        if self.store.update_watch.channel == channel {
            return Ok(());
        }
        self.cancel_update_watch("检测渠道已切换，取消原渠道尚未完成的检查。");
        self.store.update_watch.channel = channel;
        self.dirty = true;
        self.save();
        Ok(())
    }
    fn cancel_update_watch(&mut self, detail: &str) {
        let watch = &mut self.settings_panel.updates.watch;
        let attempt = if let Some(queued) = watch.queued.take() {
            Some(queued)
        } else if let Some(active) = &watch.active {
            (!active.cancel.swap(true, Ordering::AcqRel)).then(|| active.attempt.clone())
        } else {
            None
        };
        if let Some(attempt) = attempt
            && self.store.update_watch.finish(
                &attempt,
                chrono::Utc::now().timestamp(),
                Outcome::cancelled(detail),
            )
        {
            self.dirty = true;
        }
    }
    /// Called only after the window is permitted to close. Pending reservations
    /// are cancelled before flushing the store; the worker observes the flag
    /// between HTTPS reads and will not send another request.
    pub(crate) fn stop_update_watch_on_close(&mut self) {
        self.settings_panel.updates.watch.closing = true;
        self.cancel_update_watch("应用关闭，版本检查已取消。");
    }
    fn queue_update_watch(&mut self, automatic: bool, now: i64) -> Result<bool> {
        ensure!(
            self.save_enabled,
            "本地设置只读，无法保存检测记录；仍可手动校验发行"
        );
        let panel = &self.settings_panel.updates;
        ensure!(
            !panel.watch.closing
                && !panel.watch_busy()
                && !panel.release_busy()
                && !panel.handoff_in_progress(),
            "请等待当前版本检查、下载或校验结束"
        );
        let Some(attempt) = self
            .store
            .update_watch
            .reserve(now, watch_build(), automatic)
        else {
            return Ok(false);
        };
        self.settings_panel.updates.watch.queued = Some(attempt);
        self.dirty = true;
        // The worker does not begin until this coalesced write (including the
        // attempt timestamp) completes successfully.
        self.save();
        Ok(true)
    }
    fn start_watch_worker(&mut self, attempt: Attempt) {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let worker_attempt = attempt.clone();
        self.settings_panel.updates.watch.active = Some(WatchTask {
            attempt: attempt.clone(),
            cancel: cancel.clone(),
        });
        self.job_if_changed(
            move || {
                Ok(std::panic::catch_unwind(|| {
                    release::watch_metadata(&worker_attempt, &worker_cancel)
                })
                .unwrap_or_else(|_| Outcome::failed("版本元数据检查异常终止")))
            },
            move |s, outcome| {
                let watch = &mut s.settings_panel.updates.watch;
                let matches = watch.active.as_ref().is_some_and(|task| {
                    task.attempt == attempt && Arc::ptr_eq(&task.cancel, &cancel)
                });
                if !matches {
                    return false;
                }
                let was_cancelled = cancel.load(Ordering::Acquire) || watch.closing;
                watch.active.take();
                let outcome = if was_cancelled {
                    Outcome::cancelled("版本检查已取消；不会下载或执行文件。")
                } else {
                    outcome
                };
                if s.store
                    .update_watch
                    .finish(&attempt, chrono::Utc::now().timestamp(), outcome)
                {
                    s.dirty = true;
                    s.save();
                }
                true
            },
        );
    }
    /// The existing maintenance poll supplies the timestamp. No separate timer,
    /// notification service or detached application remains after Studio exits.
    pub(crate) fn poll_update_watch(&mut self, now: i64) -> bool {
        if !self.save_enabled
            || self.settings_panel.updates.watch.closing
            || self.settings_panel.updates.handoff_in_progress()
        {
            return false;
        }
        if let Some(attempt) = self.settings_panel.updates.watch.queued.as_ref() {
            if (attempt.automatic && !self.store.update_watch.enabled)
                || attempt.channel != self.store.update_watch.channel
            {
                self.cancel_update_watch("设置已改变，检查未启动。");
                return true;
            }
            // Only one small metadata worker, and only after a successful save.
            // This prevents startup loops even if Studio is closed immediately.
            if !self.dirty
                && self.save_thread.is_none()
                && !self.settings_panel.updates.release_busy()
                && let Some(reserved) = self.settings_panel.updates.watch.queued.take()
            {
                self.start_watch_worker(reserved);
                return true;
            }
            return false;
        }
        if self.settings_panel.updates.watch.active.is_some()
            || self.settings_panel.updates.release_busy()
            || !self.store.update_watch.due(now)
        {
            return false;
        }
        self.queue_update_watch(true, now).unwrap_or(false)
    }
}

impl Studio {
    fn begin_update_check(&mut self, target: Target) -> Result<()> {
        ensure!(
            !self.settings_panel.updates.runtime_busy()
                && !self.settings_panel.updates.handoff_in_progress(),
            "请等待独立 Runtime 操作或先取消安装退出准备"
        );
        ensure!(
            !self.settings_panel.updates.watch_busy(),
            "正在检查 Studio 版本元数据；请在关于与更新中等待或取消"
        );
        let state = self.settings_panel.updates.state_mut(target);
        ensure!(!matches!(state, CheckState::Checking(_)), "正在检查发行");
        let flag = Arc::new(AtomicBool::new(false));
        let worker = flag.clone();
        *state = CheckState::Checking(CheckTask {
            cancel: flag.clone(),
        });
        self.job(
            move || {
                Ok(std::panic::catch_unwind(|| release::check(target, &worker))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("发行检查异常终止"))))
            },
            move |s, result| {
                let next = if flag.load(Ordering::Relaxed) {
                    CheckState::Cancelled
                } else {
                    match result {
                        Ok(r) => CheckState::Ready(r),
                        Err(e) => CheckState::Failed(format!("{e:#}")),
                    }
                };
                *s.settings_panel.updates.state_mut(target) = next;
            },
        );
        Ok(())
    }
    fn begin_update_download(&mut self, asset: Asset, fresh: bool) -> Result<()> {
        let p = &mut self.settings_panel.updates;
        ensure!(
            p.download.is_none() && p.reveal.is_none() && !p.runtime_busy() && !p.handoff_saving,
            "请等待当前下载/校验/Runtime 安装或取消"
        );
        let root = home();
        let flag = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU64::new(0));
        let worker_asset = asset.clone();
        let worker_flag = flag.clone();
        let worker_progress = progress.clone();
        p.error = None;
        p.handoff_confirm = false;
        p.handoff = None;
        p.handoff_saved = false;
        p.handoff_status = None;
        p.runtime_install_pending = false;
        p.runtime_select_pending = false;
        p.downloaded = None;
        p.reveal_pending = false;
        p.revealed = false;
        p.retry = Some(asset.clone());
        p.download = Some(DownloadTask {
            asset: asset.clone(),
            cancel: flag.clone(),
            progress,
            last_progress: 0,
            fresh,
        });
        self.job(
            move || {
                Ok(std::panic::catch_unwind(|| {
                    release::download(&root, worker_asset, &worker_flag, &worker_progress, fresh)
                })
                .unwrap_or_else(|_| Err(anyhow::anyhow!("下载异常终止"))))
            },
            move |s, result| {
                let p = &mut s.settings_panel.updates;
                let canceled = flag.load(Ordering::Relaxed);
                p.download = None;
                match result {
                    Ok(path) => {
                        p.downloaded = Some(Downloaded { asset, path });
                        p.retry = None;
                        s.info("下载完成，文件大小与 SHA-256 已校验；未启动安装程序");
                    }
                    Err(e) => {
                        p.error = Some(if canceled {
                            format!("已取消：{e:#}")
                        } else {
                            format!("{e:#}")
                        })
                    }
                }
            },
        );
        Ok(())
    }
    fn begin_update_reveal(&mut self) -> Result<()> {
        let p = &mut self.settings_panel.updates;
        ensure!(
            p.reveal_pending && p.reveal.is_none() && p.download.is_none() && !p.runtime_busy(),
            "请先确认打开校验文件位置"
        );
        let file = p.downloaded.as_ref().context("没有此次已校验的下载")?;
        let asset = file.asset.clone();
        let path = file.path.clone();
        let root = home();
        let flag = Arc::new(AtomicBool::new(false));
        let worker_flag = flag.clone();
        let reopen = asset.clone();
        p.reveal_pending = false;
        p.error = None;
        p.revealed = false;
        p.reveal = Some(RevealTask {
            cancel: flag.clone(),
        });
        self.job(
            move || {
                Ok(std::panic::catch_unwind(|| {
                    release::reveal_download(&root, &asset, &path, &worker_flag)
                })
                .unwrap_or_else(|_| Err(anyhow::anyhow!("本地重新校验异常终止"))))
            },
            move |s, result| {
                let p = &mut s.settings_panel.updates;
                let canceled = flag.load(Ordering::Relaxed);
                p.reveal = None;
                match result {
                    Ok(Ok(())) => {
                        p.revealed = true;
                        s.info("已重新核验并请求系统文件管理器打开目录；未执行安装文件");
                    }
                    Ok(Err(e)) => {
                        p.error = Some(format!(
                            "文件已重新校验，但无法打开目录：{e:#}。请复制路径到系统文件管理器。"
                        ))
                    }
                    Err(e) if canceled => {
                        p.error = Some(format!("已取消重新校验，未打开目录：{e:#}"))
                    }
                    Err(e) => {
                        p.downloaded = None;
                        p.retry = Some(reopen);
                        p.error = Some(format!("本地文件未通过重新校验，未打开：{e:#}"));
                    }
                }
            },
        );
        Ok(())
    }
    fn begin_runtime_install(&mut self) -> Result<()> {
        ensure!(
            self.save_enabled,
            "本地 Studio 数据为只读，不能安装独立 Runtime"
        );
        let p = &mut self.settings_panel.updates;
        ensure!(
            p.runtime_install_pending
                && !p.runtime_busy()
                && p.download.is_none()
                && p.reveal.is_none(),
            "请先确认安装且等待其他更新操作完成"
        );
        let file = p
            .downloaded
            .as_ref()
            .context("没有此次已校验的 Runtime 下载")?;
        ensure!(
            file.asset.is_native_runtime(),
            "只能安装已验证的本机 OMP 官方 Runtime 资产"
        );
        let asset = file.asset.clone();
        let path = file.path.clone();
        let root = home();
        let flag = Arc::new(AtomicBool::new(false));
        let worker_flag = flag.clone();
        let progress = Arc::new(AtomicU64::new(0));
        let worker_progress = progress.clone();
        p.runtime_install_pending = false;
        p.runtime_select_pending = false;
        p.runtime_status = None;
        p.runtime_task = Some(RuntimeTask {
            kind: RuntimeTaskKind::Install,
            cancel: flag.clone(),
            size: asset.size,
            progress,
            last_progress: 0,
        });
        self.job(
            move||Ok(std::panic::catch_unwind(||release::install_runtime(&root,&asset,&path,&worker_flag,&worker_progress))
                .unwrap_or_else(|_|Err(anyhow::anyhow!("Runtime 安装后台操作异常终止")))),
            move|s,result|{
                let p=&mut s.settings_panel.updates;
                let cancelled=flag.load(Ordering::Acquire);
                p.runtime_task=None;
                match result {
                    Ok(installed)=>{
                        p.runtime_installed=Some(installed);
                        p.runtime_status=Some((if cancelled {
                            "安装复制已完成；取消请求到达时校验已结束。未执行、未切换现有 Runtime。".into()
                        }else{"独立 Runtime 已复制并重新校验；未执行、未切换现有 Runtime。".into()},true));
                    }
                    Err(error)=>p.runtime_status=Some((format!("{}独立 Runtime 安装失败，原设置未改变：{error:#}",if cancelled{"已取消；"}else{""}),false)),
                }
            },
        );
        Ok(())
    }
    fn begin_runtime_select(&mut self) -> Result<()> {
        self.ensure_runtime_change_ready()?;
        let old = self.store.runtime.clone();
        let p = &mut self.settings_panel.updates;
        ensure!(
            p.runtime_select_pending
                && !p.runtime_busy()
                && p.download.is_none()
                && p.reveal.is_none(),
            "请先确认选用已验证 Runtime"
        );
        let installed = p
            .runtime_installed
            .clone()
            .context("没有此次已安装的独立 Runtime")?;
        let expected = installed.path().to_owned();
        ensure!(
            expected.to_str().is_some(),
            "安装路径无法表示为 Studio Runtime 设置"
        );
        let root = home();
        let flag = Arc::new(AtomicBool::new(false));
        let worker_flag = flag.clone();
        p.runtime_select_pending = false;
        p.runtime_status = None;
        p.runtime_task = Some(RuntimeTask {
            kind: RuntimeTaskKind::Select,
            cancel: flag.clone(),
            size: 0,
            progress: Arc::new(AtomicU64::new(0)),
            last_progress: 0,
        });
        self.job(
            move||Ok(std::panic::catch_unwind(||release::diagnose_installed_runtime(&root,&installed,&worker_flag))
                .unwrap_or_else(|_|Err(anyhow::anyhow!("独立 Runtime 版本检测异常终止")))),
            move|s,result|{
                let cancelled=flag.load(Ordering::Acquire);
                s.settings_panel.updates.runtime_task=None;
                if cancelled {
                    s.settings_panel.updates.runtime_status=Some(("已取消选用独立 Runtime；原路径保持不变。".into(),false));
                    return;
                }
                match result {
                    Ok(info)=>{
                        if s.store.runtime!=old || info.path!=expected {
                            s.settings_panel.updates.runtime_status=Some(("校验期间 Runtime 设置或目标路径已改变；未切换。".into(),false));
                            return;
                        }
                        if let Err(error)=s.ensure_runtime_change_ready(){
                            s.settings_panel.updates.runtime_status=Some((format!("版本检测完成，但当前不允许切换；原路径保留。{error:#}"),false));
                            return;
                        }
                        let setting=release::user_path(&info.path);
                        let version=info.version.clone();
                        s.commit_runtime_setting(setting,Some(info));
                        s.settings_panel.updates.runtime_status=Some((format!("已验证并选用 {version}；已请求保存新路径，旧 Runtime 保留，可恢复上一个设置。"),true));
                    }
                    Err(error)=>s.settings_panel.updates.runtime_status=Some((format!("独立 Runtime 未通过重新核验或版本检测，原路径保留：{error:#}"),false)),
                }
            },
        );
        Ok(())
    }

    fn install_handoff_blockers(&self, cx: &App) -> Vec<String> {
        let mut out = Vec::new();
        let dirty = self.dirty_documents(cx).len();
        if dirty > 0 {
            out.push(format!("{dirty} 个文件仍未保存，请在文件页处理。"));
        }
        let active = self
            .agents
            .values()
            .filter(|a| {
                a.state.busy
                    || a.state.pending_prompts > 0
                    || a.state.queued_count > 0
                    || !a.state.requests.is_empty()
                    || !a.state.active_tools.is_empty()
            })
            .count();
        if active > 0 {
            out.push(format!(
                "{active} 个会话仍有运行任务、排队消息或待审批，请正常完成或停止。"
            ));
        }
        let idle = self.agents.len().saturating_sub(active);
        if idle > 0 {
            out.push(format!(
                "还有 {idle} 个空闲但仍连接的 OMP 会话；请断开并等待所属进程退出。"
            ));
        }
        let terminals = self.terminals.len();
        if terminals > 0 {
            out.push(format!(
                "还有 {terminals} 个终端标签；请先在各终端正常结束命令，再关闭标签。"
            ));
        }
        let scheduled = self
            .store
            .sessions
            .iter()
            .filter(|s| !s.deleted && s.scheduled.is_some())
            .count();
        if scheduled > 0 {
            out.push(format!(
                "{scheduled} 个定时发送尚未完成；关闭 Studio 会取消这些等待。"
            ));
        }
        if !self.forking_sessions.is_empty()
            || !self.pending_snapshots.is_empty()
            || !self.finishing_snapshots.is_empty()
            || !self.project_io.is_empty()
            || self.git_busy
        {
            out.push("项目快照、Git 或文件操作尚未完成。".into());
        }
        if self.attachments.values().any(|a| !a.is_empty()) {
            out.push("存在未发送附件，请先发送或移除。".into());
        }
        if self.pending > 0
            || self.settings_panel.updates.watch_busy()
            || self.settings_panel.updates.release_busy()
        {
            out.push("仍有后台操作或更新校验等待完成。".into());
        }
        if !self.save_enabled {
            out.push("当前历史记录写入不可用；不能确认会话已安全保存。".into());
        } else if self.dirty || self.save_thread.is_some() {
            out.push("会话或布局仍有待保存数据。".into());
        }
        if cx.windows().len() > 1 {
            out.push("还有其他 Studio 窗口，请先关闭这些窗口。".into());
        }
        out
    }
    // Guarded handoff is separate from the ordinary window-close workflow.
    // The app never invokes MSI, ShellExecute or direct process installation.
    fn begin_guarded_handoff(&mut self, cx: &mut C) -> Result<()> {
        ensure!(cfg!(windows), "仅 Windows 可使用安装包定位与安全退出");
        self.check_doc(cx)?;
        self.keep_draft(cx);
        let blockers = self.install_handoff_blockers(cx);
        ensure!(blockers.is_empty(), "请先处理：{}", blockers.join("\\n"));
        let p = &mut self.settings_panel.updates;
        ensure!(
            p.handoff_confirm && !p.release_busy(),
            "请先确认安装交接并等待当前操作结束"
        );
        let file = p
            .downloaded
            .as_ref()
            .context("没有此次已校验的 Studio 安装包")?;
        ensure!(
            file.asset.is_studio_package(),
            "只能交接本次已校验的 Studio MSI 或 ZIP"
        );
        let asset = file.asset.clone();
        let path = file.path.clone();
        let root = home();
        let flag = Arc::new(AtomicBool::new(false));
        let worker_flag = flag.clone();
        let worker_asset = asset.clone();
        let worker_path = path.clone();
        p.handoff_confirm = false;
        p.handoff = None;
        p.handoff_saved = false;
        p.handoff_status = Some((
            "正在重新核对安装文件并请求 Windows 文件管理器定位…".into(),
            true,
        ));
        p.reveal = Some(RevealTask {
            cancel: flag.clone(),
        });
        self.job(
            move||Ok(std::panic::catch_unwind(||release::select_verified_handoff(&root,&worker_asset,&worker_path,&worker_flag))
                    .unwrap_or_else(|_|Err(anyhow::anyhow!("安装文件定位异常终止")))),
            move|s,result|{
                let p=&mut s.settings_panel.updates;
                let cancelled=flag.load(Ordering::Acquire);
                p.reveal=None;
                if cancelled {
                    p.handoff_status=Some(("已取消退出准备，没有运行安装包。".into(),false));
                    return;
                }
                match result {
                    Ok(())=>{
                        let handoff=ExitHandoff{asset,path};
                        if p.downloaded.as_ref().is_some_and(|file|handoff.matches_download(file)) {
                            p.handoff=Some(handoff);
                            p.handoff_status=Some(("安装文件已重新校验并请求 Windows 文件管理器选中。下一步保存并核对工作台数据；请勿现在启动安装。".into(),true));
                        }
                    }
                    Err(error)=>p.handoff_status=Some((format!("无法安全准备安装交接：{error:#}；仍可手动打开已校验目录。"),false)),
                }
            },
        );
        Ok(())
    }
    fn begin_guarded_handoff_save(&mut self, cx: &mut C) -> Result<()> {
        self.check_doc(cx)?;
        self.keep_draft(cx);
        let blockers = self.install_handoff_blockers(cx);
        ensure!(blockers.is_empty(), "请先处理：{}", blockers.join("\\n"));
        ensure!(
            self.save_enabled && self.save_thread.is_none() && self.save_retry_after.is_none(),
            "请先解决工作台保存问题"
        );
        let p = &mut self.settings_panel.updates;
        let handoff = p.handoff.as_ref().context("请先重新核验并定位安装文件")?;
        ensure!(
            p.downloaded
                .as_ref()
                .is_some_and(|file| handoff.matches_download(file)),
            "安装包已变更，请重新准备"
        );
        let asset = handoff.asset.clone();
        let path = handoff.path.clone();
        p.handoff_saving = true;
        p.handoff_saved = false;
        p.handoff_status = Some((
            "正在重新核验安装文件、原子保存工作台数据并读回验证；请勿退出或修改任务。".into(),
            true,
        ));
        self.sync_layout();
        let store = self.store.clone();
        let dir = home();
        self.dirty = false;
        // Reuse the only coalesced save worker slot so autosave cannot race
        // with this dedicated, verified snapshot of exactly the current Store.
        self.save_thread = Some(thread::spawn(move || {
            release::verify_install_handoff(&dir, &asset, &path, &AtomicBool::new(false))?;
            store.save_verified_handoff(&dir)
        }));
        Ok(())
    }
    pub(crate) fn handoff_save_in_progress(&self) -> bool {
        self.settings_panel.updates.handoff_saving
    }
    pub(crate) fn handoff_save_completed(&mut self, failed: bool) {
        let p = &mut self.settings_panel.updates;
        if !p.handoff_saving {
            return;
        }
        p.handoff_saving = false;
        let current = p
            .handoff
            .as_ref()
            .is_some_and(|h| p.downloaded.as_ref().is_some_and(|d| h.matches_download(d)));
        p.handoff_saved = !failed && !self.dirty && current;
        p.handoff_status = Some((
            if p.handoff_saved {
                "工作台数据已原子保存并逐字节读回验证。最后检查通过才能正常退出；安装包仍未执行。"
                    .into()
            } else {
                "保存或重新校验失败，或保存期间工作台数据发生变化；不能确认安全退出，请重新准备。"
                    .into()
            },
            p.handoff_saved,
        ));
    }
    pub(crate) fn invalidate_handoff_save_proof(&mut self) {
        let p = &mut self.settings_panel.updates;
        if p.handoff_saved {
            p.handoff_saved = false;
            p.handoff_status = Some((
                "工作台数据已有新的保存操作。为防止旧状态证明误用，请重新完成安装交接保存。".into(),
                false,
            ));
        }
    }
    fn finish_guarded_handoff(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        self.check_doc(cx)?;
        self.keep_draft(cx);
        let p = &self.settings_panel.updates;
        ensure!(
            p.handoff_saved
                && p.handoff
                    .as_ref()
                    .is_some_and(|h| p.downloaded.as_ref().is_some_and(|d| h.matches_download(d))),
            "请先重新校验并验证本地数据保存"
        );
        let blockers = self.install_handoff_blockers(cx);
        ensure!(
            blockers.is_empty() && !self.dirty && self.save_thread.is_none(),
            "安全退出条件发生变化：{}",
            blockers.join("\\n")
        );
        ensure!(
            self.save_enabled && self.save_retry_after.is_none(),
            "工作台未确认安全保存"
        );
        self.stop_update_watch_on_close();
        self.cancel_runtime_operation_on_close();
        ensure!(
            !self.dirty && self.save_thread.is_none(),
            "退出前数据发生变化，请重新保存"
        );
        // There is exactly one Studio window, no attached agents/terminals,
        // no pending jobs or unsaved documents, and read-back verified data.
        // GPUI removes this window normally; on_window_closed handles quit.
        self.settings_panel.updates.handoff_saved = false;
        w.remove_window();
        Ok(())
    }

    fn save_for_install_handoff(&mut self, cx: &mut C) -> Result<()> {
        self.check_doc(cx)?;
        ensure!(self.save_enabled, "会话保存不可用，请先解决数据目录问题");
        self.keep_draft(cx);
        // Existing coalesced background writer, not a new blocking save or quit.
        ensure!(!self.save(), "已有会话保存失败，请先解决数据写入问题");
        self.info("已请求保存会话草稿与布局。等待后台完成后，再从窗口正常关闭 Studio。");
        Ok(())
    }
    fn update_watch_card(&self, cx: &C) -> Div {
        let settings = &self.store.update_watch;
        let controller = &self.settings_panel.updates.watch;
        let busy = controller.queued.is_some() || controller.active.is_some();
        let enabled = settings.enabled;
        let now = chrono::Utc::now().timestamp();
        let mut card=card().child(settings_row().child(title("自动检测软件新版本（可选）")).child(spacer())
            .when(self.has_new_update(),|d|d.child(pill("发现较新发布"))))
            .child(hint("默认关闭。开启后，仅在 Studio 运行期间，每 24 小时最多执行一次后台检测，查询官方 GitHub 应用发行元数据、预览标签及必要的提交祖先比较。不联系模型、OMP、Skills 或 MCP，不上传会话，不下载发行资产或校验文件，不自动安装或执行。"))
            .child(settings_row().child(choice(cx,"watch-enabled",if enabled{"后台检测：已开启（点击关闭）"}else{"开启后台版本检测"},enabled,move|s,_,_|s.set_watch_enabled(!enabled))))
            .child(hint("检测渠道（与下方手动发行校验独立）"))
            .child(settings_row()
                .child(choice(cx,"watch-preview","Windows 预览版",settings.channel==Channel::Preview,|s,_,_|s.set_watch_channel(Channel::Preview)))
                .child(choice(cx,"watch-stable","稳定版",settings.channel==Channel::Stable,|s,_,_|s.set_watch_channel(Channel::Stable))))
            .child(hint("预览版仅在官方 GitHub 确认发布提交为本机构建后代时提示更新；哈希不同、历史分叉或缺少可比版本均不视为升级。稳定版依据 SemVer 版本号比较。非 Windows 设备可查看元数据，但不代表提供适用的安装包。"));
        if !self.save_enabled {
            card = card.child(
                hint("本地设置不可写，后台检测已暂停；解决数据目录问题后才能保存检测状态。")
                    .text_color(rgb(RED)),
            );
        }
        if let Some(attempt) = &settings.last_attempt {
            card = card.child(hint(format!(
                "上次检查尝试：{} · {} · {}",
                watch_time(attempt.at),
                attempt.channel.label(),
                if attempt.automatic {
                    "自动"
                } else {
                    "手动"
                }
            )));
        } else {
            card = card.child(hint("尚无版本检测记录。"));
        }
        if enabled {
            let next = match settings.last_attempt.as_ref() {
                Some(attempt) if now < attempt.at => {
                    "检测到系统时间早于上次尝试；自动检测暂停，可以手动检查。".into()
                }
                Some(attempt) if !settings.due(now) => format!(
                    "下次自动检测不早于：{}（应用需保持打开）",
                    watch_time(attempt.at.saturating_add(update_watch::INTERVAL_SECONDS))
                ),
                _ => "已到下次检测时间；等待保存完成及更新操作空闲。".into(),
            };
            card = card.child(hint(next));
        } else {
            card = card.child(hint(
                "自动检测关闭；以下手动检查可明确发起一次独立的元数据查询。",
            ));
        }
        if controller.queued.is_some() {
            card = card.child(pill("等待本地检测记录保存成功后发起 HTTPS 请求"));
        }
        if let Some(task) = &controller.active {
            card = card
                .child(pill(if task.cancel.load(Ordering::Acquire) {
                    "正在取消版本检测…"
                } else {
                    "正在后台读取官方 GitHub 发行元数据…"
                }))
                .child(hint(
                    "取消会阻止后续请求；当前 HTTPS 请求设有 20 秒超时。关闭应用即发送取消信号。",
                ));
        }
        if let Some(record) = &settings.last_result {
            let current = settings.current_result(&watch_build()).is_some();
            let color = if !current {
                DIM
            } else {
                match record.outcome.kind {
                    OutcomeKind::Newer => BLUE,
                    OutcomeKind::Same => GREEN,
                    OutcomeKind::Failed => RED,
                    _ => DIM,
                }
            };
            let mut result = col()
                .gap_2()
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(LINE))
                .p_3()
                .child(
                    text(if current {
                        record.outcome.kind.label()
                    } else {
                        "历史检测结果（已失效）"
                    })
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(color)),
                )
                .child(hint(format!(
                    "{} · {}",
                    watch_time(record.completed_at),
                    record.attempt.channel.label()
                )));
            if !current {
                result = result.child(hint(format!(
                    "上次结果：{}。此记录对应另一检测渠道或本机构建，不作为当前升级判断。",
                    record.outcome.kind.label(),
                )));
            }
            if let Some(tag) = record.outcome.tag.as_ref() {
                result = result.child(text(tag).text_size(px(13.)));
            }
            if let Some(published) = record.outcome.published.as_ref().filter(|p| !p.is_empty()) {
                result = result.child(hint(format!("发行时间：{published}")));
            }
            result = result.child(hint(&record.outcome.detail));
            card = card.child(result);
        }
        card.child(
            settings_row()
                .when(!busy, |d| {
                    d.child(btn(
                        cx,
                        "立即检查版本（仅元数据）",
                        I::Redo2,
                        |s, _, _| {
                            s.queue_update_watch(false, chrono::Utc::now().timestamp())
                                .map(|_| ())
                        },
                    ))
                })
                .when(busy, |d| {
                    d.child(action(
                        cx,
                        "watch-cancel",
                        "取消版本检测",
                        |s, _, _| {
                            s.cancel_update_watch("用户取消版本检查。");
                            s.save();
                            Ok(())
                        },
                    ))
                })
                .child(hint("如需安装，仍须在下方手动检查发行、校验并明确下载。")),
        )
    }
    fn update_release_card(&self, cx: &C, target: Target) -> Div {
        let p = &self.settings_panel.updates;
        let state = p.state(target);
        let mut d = card().child(title(target.label())).child(
            row()
                .when(!matches!(state, CheckState::Checking(_)), |row| {
                    row.child(primary_btn(cx, "检查发行", I::Redo2, move |s, _, _| {
                        s.begin_update_check(target)
                    }))
                })
                .when(matches!(state, CheckState::Checking(_)), |row| {
                    row.child(pill("正在后台检查…")).child(action(
                        cx,
                        "cancel-release-check",
                        "取消检查",
                        move |s, _, _| {
                            if let CheckState::Checking(task) =
                                s.settings_panel.updates.state_mut(target)
                            {
                                task.cancel.store(true, Ordering::Relaxed);
                            }
                            Ok(())
                        },
                    ))
                })
                .child(btn(
                    cx,
                    "官方发布页",
                    I::ExternalLink,
                    move |_, _, cx| {
                        cx.open_url(&target.page());
                        Ok(())
                    },
                )),
        );
        d = match state {
            CheckState::Idle => {
                d.child(hint(if target==Target::RuntimeStable{
                    "尚未手动检查 OMP 发行。仅在点击检查时联系官方公开 GitHub API。"
                }else{
                    "尚未手动校验应用发行。点击检查后获取发行信息和校验清单；后台检测不会下载任何发行文件。"
                }))
            }
            CheckState::Checking(task) => d.child(hint(if task.cancel.load(Ordering::Relaxed) {
                "正在取消；等待当前网络读取返回，之后不再查询。"
            } else {
                "获取发行信息和校验清单，界面仍可使用。"
            })),
            CheckState::Cancelled => d.child(hint("发行检查已取消；不会继续下载。")),
            CheckState::Ready(None) => {
                d.child(hint("此渠道暂未发现公开发行，并不表示已是最新版本。"))
            }
            CheckState::Failed(e) => d
                .child(text(e).text_color(rgb(RED)))
                .child(hint("无法确认最新版本，请稍后重试或查看官方发布页。")),
            CheckState::Ready(Some(r)) => self.render_release(cx, d, target, r),
        };
        d
    }
    fn render_release(&self, cx: &C, mut d: Div, target: Target, r: &Release) -> Div {
        let status = if target == Target::StudioPreview {
            match (release::build_sha(), r.commit.as_deref()) {
                (Some(a), Some(b)) if a == b => "本机构建与最新发布提交相同",
                (Some(_), Some(_)) => "最新发布与本机提交不同；不能只凭哈希判断升级或降级",
                _ => "构建提交无法比较，版本关系未知",
            }
        } else {
            let current = if target == Target::RuntimeStable {
                release::runtime_version(&self.version)
            } else {
                semver::Version::parse(env!("CARGO_PKG_VERSION")).ok()
            };
            version_status(current, r.version())
        };
        let url = r.url();
        d = d
            .child(text(status))
            .child(hint(format!("{} · {}", r.tag, r.published)))
            .child(btn(cx, "发行详情", I::ExternalLink, move |_, _, cx| {
                cx.open_url(&url);
                Ok(())
            }));
        if let Some(sha) = &r.commit {
            d = d.child(hint(format!("发布提交：{sha}")));
        }
        for issue in &r.issues {
            d = d.child(text(issue).text_color(rgb(RED)));
        }
        for asset in &r.assets {
            let a = asset.clone();
            let name = asset.name.clone();
            d = d.child(
                col()
                    .gap_1()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .py_2()
                    .child(text(&asset.name))
                    .child(hint(format!(
                        "{:.1} MiB · SHA-256",
                        asset.size as f64 / 1_048_576.0
                    )))
                    .child(mono(asset.digest.clone()))
                    .when(
                        self.settings_panel.updates.download.is_none()
                            && self.settings_panel.updates.reveal.is_none(),
                        |d| {
                            d.child(action(
                                cx,
                                format!("download-{name}"),
                                "下载 / 继续并校验",
                                move |s, _, _| s.begin_update_download(a.clone(), false),
                            ))
                        },
                    ),
            );
        }
        if r.assets.is_empty() {
            d = d.child(hint(
                "未找到同时满足官方资产路径、GitHub 摘要与发布清单的文件；禁止在 Studio 中下载。",
            ));
        }
        d.child(hint("SHA-256 用于完整性校验，不等于 Authenticode 签名或发布者身份认证。不会自动安装或执行文件。"))
    }
    fn update_download_card(&self, cx: &C) -> Div {
        let p = &self.settings_panel.updates;
        let mut d = card().child(title("下载、校验与安装交接"));
        if let Some(t) = &p.download {
            let bytes = t.progress.load(Ordering::Relaxed).min(t.asset.size);
            let percent = if t.asset.size == 0 {
                0
            } else {
                bytes.saturating_mul(100) / t.asset.size
            };
            d=d.child(text(format!("正在获取或校验 {}",t.asset.name)))
                .child(pill(format!("{percent}% · {:.1} / {:.1} MiB",bytes as f64/1048576.0,t.asset.size as f64/1048576.0)))
                .child(hint(if t.fresh{"本次从头下载，不复用旧部分。"}else{"已验证的同名文件直接重新校验；可复用同发行摘要的未完成部分，服务器不支持范围时从头重试。"}))
                .child(hint("取消在当前读取返回后生效；部分文件仅用于继续下载，不可执行。"))
                .child(btn(cx,if t.cancel.load(Ordering::Relaxed){"取消中…"}else{"取消下载"},I::Close,|s,_,_|{if let Some(t)=&s.settings_panel.updates.download{t.cancel.store(true,Ordering::Relaxed);}Ok(())}));
        } else if let Some(f) = &p.downloaded {
            let path = release::user_path(&f.path);
            d=d.child(pill(format!("上次校验通过：{}",f.asset.name)))
                .child(mono(f.asset.digest.clone())).child(hint(&path))
                .child(row().child(btn(cx,"复制文件路径",I::Copy,move|_,_,cx|{cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.clone()));Ok(())}))
                    .when(p.reveal.is_none(),|d|d.child(action(cx,"reveal-verified-start","打开已校验文件位置",|s,_,_|{s.settings_panel.updates.reveal_pending=true;Ok(())}))))
                .child(hint("打开目录前重新核对大小和 SHA-256；不会打开或执行 MSI/ZIP/EXE 本身。完整性不等同于发布者数字签名。"));
            if p.reveal_pending {
                d=d.child(card().child(title("确认重新校验并打开下载目录？"))
                    .child(hint("系统文件管理器只打开文件所在目录。请先正常退出全部 Studio 和 OMP，再手动运行 MSI 或解压 ZIP。"))
                    .child(row().child(action(cx,"reveal-verified-cancel","取消",|s,_,_|{s.settings_panel.updates.reveal_pending=false;Ok(())}))
                        .child(action(cx,"reveal-verified-confirm","确认只打开目录",|s,_,_|s.begin_update_reveal()))));
            }
            if let Some(task) = &p.reveal {
                d = d.child(row().child(pill("正在重新校验本地文件…")).child(action(
                    cx,
                    "reveal-progress-cancel",
                    if task.cancel.load(Ordering::Relaxed) {
                        "取消中"
                    } else {
                        "取消打开"
                    },
                    |s, _, _| {
                        if let Some(t) = &s.settings_panel.updates.reveal {
                            t.cancel.store(true, Ordering::Relaxed);
                        }
                        Ok(())
                    },
                )));
            }
            if p.revealed {
                d=d.child(hint("已请求系统文件管理器打开目录。未启动安装；您仍可先保存工作、正常关闭 Studio/OMP。"));
            }
        } else {
            d=d.child(hint(format!("下载保存于 {}。重新检查发行后选择“下载 / 继续并校验”，可重新校验同名完整文件或继续与摘要匹配的部分。",home().join("updates").display())));
        }
        if let Some(error) = &p.error {
            d = d.child(text(error.clone()).text_color(rgb(RED)));
        }
        if p.download.is_none() && p.reveal.is_none() {
            if let Some(asset) = &p.retry {
                let resume = asset.clone();
                let fresh = asset.clone();
                let target = release::user_path(&asset.expected_path(&home()));
                d = d
                    .child(hint(format!("下载目标（尚未验证）：{target}")))
                    .child(action(
                        cx,
                        "retry-copy-path",
                        "复制下载目标路径",
                        move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(target.clone()));
                            Ok(())
                        },
                    ))
                    .child(
                        row()
                            .child(action(
                                cx,
                                "download-resume",
                                "继续 / 重试同一资产",
                                move |s, _, _| s.begin_update_download(resume.clone(), false),
                            ))
                            .child(action(
                                cx,
                                "download-fresh",
                                "从头重试（不复用部分）",
                                move |s, _, _| s.begin_update_download(fresh.clone(), true),
                            )),
                    );
            }
        }
        d
    }
    fn install_handoff_card(&self, cx: &C) -> Div {
        let blockers = self.install_handoff_blockers(cx);
        let p = &self.settings_panel.updates;
        let mut d = card().child(section_title(
            "退出准备检查",
            "Studio 不会强制退出、杀进程、自动运行 MSI 或覆盖正在运行的文件。",
        ));
        if blockers.is_empty() {
            d=d.child(hint("当前 Studio 未检测到未保存编辑、运行或连接的会话、终端或正在保存的数据。此检查不代表其他独立 OMP / Studio 进程已经退出。"));
        } else {
            for blocker in &blockers {
                d = d.child(text(blocker.clone()).text_color(rgb(RED)));
            }
        }
        d = d
            .child(
                row()
                    .child(action(
                        cx,
                        "update-handoff-save",
                        "保存会话草稿与布局",
                        |s, _, cx| s.save_for_install_handoff(cx),
                    ))
                    .child(action(
                        cx,
                        "update-handoff-files",
                        "前往文件页",
                        |s, _, _| {
                            s.page = Files;
                            Ok(())
                        },
                    ))
                    .child(action(
                        cx,
                        "update-handoff-terminal",
                        "前往终端",
                        |s, _, _| {
                            s.page = Shell;
                            Ok(())
                        },
                    )),
            )
            .when(!self.agents.is_empty(), |d| {
                d.child(action(
                    cx,
                    "update-handoff-disconnect",
                    "断开全部明确空闲的 OMP 会话",
                    |s, _, _| s.disconnect_idle_runtime_agents(),
                ))
            });
        if cfg!(windows)
            && let Some(file) = p
                .downloaded
                .as_ref()
                .filter(|f| f.asset.is_studio_package())
        {
            let ready = blockers.is_empty() && !p.handoff_saving;
            d=d.child(card().child(section_title("已验证安装文件的安全退出交接","先定位并保存，再由你单独确认正常退出，关闭后手动启动安装；Studio 不会执行安装包。"))
                .child(pill(file.asset.name.clone()))
                .child(hint(release::user_path(&file.path)))
                .child(mono(file.asset.digest.clone()))
                .when(ready && p.handoff.is_none() && !p.handoff_confirm,|d|d.child(action(cx,"guarded-handoff-prepare","准备已校验安装文件并安全退出",|s,_,_|{
                    s.settings_panel.updates.handoff_confirm=true;Ok(())
                })))
                .when(p.handoff_confirm,|d|d.child(card().child(title("确认准备安装交接？"))
                    .child(hint("请先结束其他独立 Studio 和 OMP 进程（Studio 无法识别全部外部进程）。下一步只重新校验并在 Windows 文件管理器选中文件，不执行 MSI、不解压 ZIP；请勿在退出前启动安装。"))
                    .child(row().child(action(cx,"guarded-handoff-prepare-cancel","取消",|s,_,_|{s.settings_panel.updates.handoff_confirm=false;Ok(())}))
                        .when(ready,|d|d.child(action(cx,"guarded-handoff-prepare-confirm","确认校验并定位文件",|s,_,cx|s.begin_guarded_handoff(cx)))))))
                .when(p.handoff.is_some() && !p.handoff_saved && !p.handoff_saving && ready,|d|d.child(action(cx,"guarded-handoff-verified-save","保存工作台并读回验证",|s,_,cx|s.begin_guarded_handoff_save(cx))))
                .when(p.handoff_saving,|d|d.child(pill("正在核验安装文件并保存工作台…")))
                .when(p.handoff_saved && ready,|d|d.child(card().child(title("已完成保存验证，准备正常退出？"))
                    .child(hint("确认最后一次退出后，Studio 正常关闭。等待所有相关进程退出后，在文件管理器手动打开 MSI（核对发布者和签名）或把 ZIP 解压到新目录。若文件之后被改动，请重新核验。"))
                    .child(action(cx,"guarded-handoff-exit-confirm","正常退出 Studio（不执行安装包）",|s,w,cx|s.finish_guarded_handoff(w,cx)))))
                .when(p.handoff.is_some() && !p.handoff_saving,|d|d.child(action(cx,"guarded-handoff-abandon","取消退出准备（保留下载文件）",|s,_,_|{
                    let p=&mut s.settings_panel.updates;p.handoff=None;p.handoff_saved=false;p.handoff_status=None;Ok(())
                })))
                .when(p.handoff_status.is_some(),|d|{
                    let (status,ok)=p.handoff_status.as_ref().unwrap();
                    d.child(text(status.clone()).text_color(rgb(if *ok{GREEN}else{RED})))
                }));
        }
        d.child(hint("若不使用安全退出交接，仍可打开已校验目录，使用窗口关闭按钮正常退出所有 Studio 窗口及其他 OMP 进程，再从文件管理器双击 MSI（核对发布者/签名）或把 ZIP 解压到新目录。无需终端命令。"))
    }
    pub(super) fn studio_update_view(&self, cx: &C) -> Div {
        let p = &self.settings_panel.updates;
        col().gap_4()
            .child(card()
                .child(title(format!("OMP Studio · {}",env!("CARGO_PKG_VERSION"))))
                .child(hint(format!("构建提交：{}",release::build_sha().unwrap_or("本地构建未记录"))))
                .child(hint(format!("Studio 会话和编辑备份位于 {}；账号凭据由 OMP 管理。",home().display())))
                .child(btn(cx,"项目主页",I::GitHub,|_,_,cx|{cx.open_url("https://github.com/linzhelan/omp-studio-rust");Ok(())}))
                .child(row()
                    .child(tab(cx,"Windows 预览版",p.channel==Target::StudioPreview,|s,_,_|s.settings_panel.updates.channel(Target::StudioPreview)))
                    .child(tab(cx,"稳定版",p.channel==Target::StudioStable,|s,_,_|s.settings_panel.updates.channel(Target::StudioStable)))))
            .child(self.update_watch_card(cx))
            .child(self.update_release_card(cx,p.channel))
            .child(card().child(section_title("Windows 安装","仅提供 Windows x64 Studio 发行资产，不自动覆盖正在运行的程序。"))
                .child(hint("ZIP：退出旧 Studio/OMP 后解压到新的目录，从新目录启动，保留旧目录用于恢复。"))
                .child(hint("MSI：退出 Studio/OMP，核对发布者后手动运行。相同 MSI 版本的预览可能需要先卸载旧 MSI 或改用 ZIP；不得强行降级。")))
            .child(self.update_download_card(cx))
            .child(self.install_handoff_card(cx))
    }
    pub(crate) fn cancel_runtime_operation_on_close(&mut self) {
        let p = &mut self.settings_panel.updates;
        if let Some(task) = &p.runtime_task {
            task.cancel.store(true, Ordering::Release);
        }
        p.runtime_install_pending = false;
        p.runtime_select_pending = false;
    }

    fn runtime_install_card(&self, cx: &C) -> Div {
        let p = &self.settings_panel.updates;
        let mut d = card().child(section_title(
            "独立 Runtime 安装与选用",
            "下载、独立安装和选用是三项不同操作，每一步需要明确确认。已有 Runtime 不会被覆盖。",
        ));
        if let Some(file) = p
            .downloaded
            .as_ref()
            .filter(|file| file.asset.is_native_runtime())
        {
            let available = !p.runtime_busy() && p.download.is_none() && p.reveal.is_none();
            d = d.child(hint(format!(
                "已校验本机资产：{} · {:.1} MiB",
                file.asset.name,
                file.asset.size as f64 / 1048576.0
            )));
            if available {
                d = d.child(action(
                    cx,
                    "runtime-install-prepare",
                    "安装为独立 Runtime（仅复制）",
                    |s, _, _| {
                        s.settings_panel.updates.runtime_install_pending = true;
                        Ok(())
                    },
                ));
            }
            if p.runtime_install_pending && available {
                d=d.child(card().child(title("确认安装独立 Runtime？"))
                    .child(hint("重新核对官方文件位置、大小与 SHA-256，再复制到独立、全新版本目录；不执行、不修改下载原件、不切换或覆盖现有 Runtime。"))
                    .child(mono(file.asset.digest.clone()))
                    .child(row().child(action(cx,"runtime-install-cancel","取消",|s,_,_|{s.settings_panel.updates.runtime_install_pending=false;Ok(())}))
                        .child(action(cx,"runtime-install-confirm","确认复制并校验",|s,_,_|s.begin_runtime_install()))));
            }
        } else {
            d = d.child(hint(
                "先在上方检查 OMP 官方稳定发行，或主动获取固定校验版，再完成本机 Runtime 资产下载与校验。",
            ));
        }
        if let Some(installed) = &p.runtime_installed {
            d = d
                .child(pill("独立安装完成 · 尚不代表已选用"))
                .child(hint(release::user_path(installed.path())))
                .child(hint(format!(
                    "官方版本：{} · {:.1} MiB",
                    installed.tag(),
                    installed.size() as f64 / 1048576.0
                )))
                .child(mono(installed.digest().to_owned()));
            if !p.runtime_busy() {
                d = d.child(action(
                    cx,
                    "runtime-select-prepare",
                    "选用已安装版本",
                    |s, _, _| {
                        s.settings_panel.updates.runtime_select_pending = true;
                        Ok(())
                    },
                ));
            }
            if p.runtime_select_pending && !p.runtime_busy() {
                let blockers = self.runtime_change_blockers();
                let mut confirm=card().child(title("确认选用独立 Runtime？"))
                    .child(hint("再次验证该安装文件，并在临时隔离配置、清理环境变量的情况下运行 --version。不会启动模型会话或迁移账号凭据；失败保留旧路径。请同时退出其他独立 OMP 进程。"));
                for blocker in &blockers {
                    confirm = confirm.child(text(blocker.clone()).text_color(rgb(RED)));
                }
                confirm = confirm.child(
                    row()
                        .child(action(cx, "runtime-select-cancel", "取消", |s, _, _| {
                            s.settings_panel.updates.runtime_select_pending = false;
                            Ok(())
                        }))
                        .when(blockers.is_empty(), |d| {
                            d.child(action(
                                cx,
                                "runtime-select-confirm",
                                "确认检测并选用",
                                |s, _, _| s.begin_runtime_select(),
                            ))
                        }),
                );
                d = d.child(confirm);
            }
        }
        if let Some(task) = &p.runtime_task {
            let bytes = task.progress.load(Ordering::Relaxed).min(task.size);
            d = d
                .child(pill(match task.kind {
                    RuntimeTaskKind::Install => format!(
                        "正在重新校验和复制 · {:.1} / {:.1} MiB",
                        bytes as f64 / 1048576.0,
                        task.size as f64 / 1048576.0
                    ),
                    RuntimeTaskKind::Select => "正在重新校验并检测版本…".into(),
                }))
                .child(action(
                    cx,
                    "runtime-operation-cancel",
                    if task.cancel.load(Ordering::Acquire) {
                        "取消中…"
                    } else {
                        "取消当前操作"
                    },
                    |s, _, _| {
                        s.cancel_runtime_operation_on_close();
                        Ok(())
                    },
                ));
        }
        if let Some((status, ok)) = &p.runtime_status {
            d = d.child(text(status.clone()).text_color(rgb(if *ok { 0x16A34A } else { RED })));
        }
        d
    }
    fn pinned_runtime_card(&self, cx: &C) -> Div {
        let mut d=card().child(section_title(
            "固定校验版 Runtime（可选）",
            "随 Studio 版本固定的独立官方资产。GitHub 发行 API 不可用时仍可显式核验本地同名缓存，或通过官方资产地址获取；不是最新发行查询。",
        ));
        if let Some(asset) = release::pinned_runtime_asset() {
            let p = &self.settings_panel.updates;
            d=d.child(pill("OMP v19.9.2 · 已知校验值"))
                .child(hint(format!("{} · {:.1} MiB",asset.name,asset.size as f64/1048576.0)))
                .child(mono(asset.digest.clone()))
                .child(hint("固定版本可能比当前 Runtime 旧；不会宣称最新，也不会自动安装、切换或执行。大小和 SHA-256 不符则拒绝。请仅在需要这个已知版本时使用。"));
            if !p.release_busy() {
                d = d.child(action(
                    cx,
                    "download-pinned-runtime",
                    "获取 / 重新校验固定 Runtime 19.9.2",
                    |s, _, _| {
                        let asset = release::pinned_runtime_asset()
                            .context("本机没有已核验的固定 Runtime 资产")?;
                        s.begin_update_download(asset, false)
                    },
                ));
            }
        } else {
            d=d.child(hint("目前只提供已分别核验的 Windows x64 和 Linux glibc x64 固定资产。其他平台请使用正常官方发行查询或手动配置本地路径。"));
        }
        d
    }
    pub(super) fn runtime_update_card(&self, cx: &C) -> Div {
        let bundled = release::bundled_runtime(&self.runtime_path);
        col().gap_4()
            .child(card().child(section_title("本地 Runtime 状态","首次启动仅检查本地 OMP，优先使用随 Studio 一起发布的运行时，不自动下载任何资产。"))
                .child(hint(if bundled {"已检测到 Studio 同目录的 bundled Runtime；无需额外安装。"}else if self.runtime_path.is_empty(){"未检测到可用路径或仍在检测。可以在下方显式下载、安装并选用官方 Runtime，或使用完整的官方 ZIP/MSI 包。"}else{"正在使用独立的本地 Runtime；可以继续使用，不需要自动下载。"})))
            .child(self.update_release_card(cx,Target::RuntimeStable))
            .child(self.pinned_runtime_card(cx))
            .child(card().child(section_title("Runtime 更新方式","这里只查询 OMP 官方公开稳定发行；实际安装方式、已选渠道和包管理器由 OMP 管理。"))
                .child(hint(if bundled {
                    "当前检测的是 Studio 同目录 Runtime；建议下载已校验 Studio 包替换为新目录，不直接覆盖其 omp.exe。"
                } else {
                    "独立 Runtime 请在退出 Studio 和 OMP 后，通过原安装方式更新。使用官方 omp update 前，请核对 PATH 中 omp 与上方检测路径一致；该命令可能安装更新。"
                }))
                .child(hint("仅下载不会执行或更改任何 Runtime；下方可明确确认独立安装、另行确认选用。也可以手动配置完整路径。")))
            .child(self.update_download_card(cx))
            .child(self.runtime_install_card(cx))
            .child(self.install_handoff_card(cx))
    }
}
