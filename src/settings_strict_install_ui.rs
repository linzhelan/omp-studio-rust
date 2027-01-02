//! Independent, data-only preparation of the exact reviewed Windows strict
//! runtime asset. This screen never accepts credentials, runs a program, or
//! changes ordinary Studio runtime settings.
use super::*;
use crate::rpc::strict_runtime::{
    self as strict, Failure, Manager, RuntimeInstallOutcome, RuntimeInstallState, RuntimeMode,
    RuntimeRelease,
};
use crate::strict_download::{self, VerifiedDownload};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

enum Stage {
    Initial,
    Checking,
    State(RuntimeInstallState),
    Picking,
    PickerUnavailable,
    Review(PathBuf),
    Downloading {
        cancel: Arc<AtomicBool>,
        progress: Arc<AtomicU64>,
    },
    DownloadReady(VerifiedDownload),
    DownloadError {
        cancelled: bool,
    },
    Installing,
    Complete(RuntimeInstallOutcome),
    Error(Failure),
}
impl Stage {
    fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Picking | Self::Downloading { .. } | Self::Installing
        )
    }
    fn can_pick(&self) -> bool {
        matches!(self, Self::State(RuntimeInstallState::Missing))
    }
    fn verified(&self) -> bool {
        matches!(
            self,
            Self::State(RuntimeInstallState::Verified) | Self::Complete(_)
        )
    }
}

struct InstallDialog {
    release: RuntimeRelease,
    studio: PathBuf,
    project: PathBuf,
    stage: Stage,
    #[cfg(all(test, windows))]
    fixture: Option<std::sync::Arc<strict::WindowsGuiFixture>>,
}

impl Drop for InstallDialog {
    fn drop(&mut self) {
        if let Stage::Downloading { cancel, .. } = &self.stage {
            cancel.store(true, Ordering::Release);
        }
    }
}

pub(super) fn open_install(
    studio: PathBuf,
    project: PathBuf,
    cx: &mut App,
) -> std::result::Result<(), Failure> {
    open_install_for(RuntimeMode::ReadWrite, studio, project, cx)
}
pub(super) fn open_install_for(
    mode: RuntimeMode,
    studio: PathBuf,
    project: PathBuf,
    cx: &mut App,
) -> std::result::Result<(), Failure> {
    let release = strict::reviewed_runtime_release_for(mode).ok_or(Failure::Disabled)?;
    let bounds = Bounds::centered(None, size(px(760.), px(640.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(560.), px(480.))),
            titlebar: Some(TitlebarOptions {
                title: Some("OMP Studio · 专用实验运行时".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let view = cx.new(|_| InstallDialog {
                release,
                studio,
                project,
                stage: Stage::Initial,
                #[cfg(all(test, windows))]
                fixture: None,
            });
            cx.new(|cx| Root::new(view, w, cx))
        },
    )
    .map_err(|_| Failure::Launch)?;
    Ok(())
}
#[cfg(all(test, windows))]
pub(super) fn open_install_fixture(
    fixture: std::sync::Arc<strict::WindowsGuiFixture>,
    cx: &mut App,
) -> std::result::Result<(), Failure> {
    let release = fixture.release();
    let studio = fixture.studio().to_path_buf();
    let project = fixture.project().to_path_buf();
    let bounds = Bounds::centered(None, size(px(760.), px(640.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(560.), px(480.))),
            titlebar: Some(TitlebarOptions {
                title: Some("OMP Studio · 专用实验运行时".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let view = cx.new(|_| InstallDialog {
                release,
                studio,
                project,
                stage: Stage::Initial,
                fixture: Some(fixture),
            });
            cx.new(|cx| Root::new(view, w, cx))
        },
    )
    .map_err(|_| Failure::Launch)?;
    Ok(())
}
impl InstallDialog {
    fn hosted_fixture(&self) -> bool {
        #[cfg(all(test, windows))]
        if self.fixture.is_some() {
            return true;
        }
        false
    }
    fn report_stage(&self) {
        #[cfg(all(test, windows))]
        if let Some(fixture) = &self.fixture {
            let stage = match &self.stage {
                Stage::Initial => "install_initial",
                Stage::Checking => "install_checking",
                Stage::State(RuntimeInstallState::Missing) => "install_missing",
                Stage::State(RuntimeInstallState::Verified) | Stage::Complete(_) => {
                    "install_verified"
                }
                Stage::State(RuntimeInstallState::Rejected) => "install_rejected",
                Stage::Picking => "install_picking",
                Stage::PickerUnavailable => "install_picker_failed",
                Stage::Review(_) => "install_review",
                Stage::Downloading { .. } => "install_downloading",
                Stage::DownloadReady(_) => "install_download_ready",
                Stage::DownloadError { .. } => "install_download_error",
                Stage::Installing => "install_copying",
                Stage::Error(_) => "install_failed",
            };
            fixture.record(stage, 0);
        }
    }
    fn selected_release(&self) -> Option<RuntimeRelease> {
        #[cfg(all(test, windows))]
        if let Some(fixture) = &self.fixture {
            return Some(fixture.release());
        }
        strict::reviewed_runtime_release_for(self.release.mode())
    }
    fn can_download(&self) -> bool {
        // Only the selected fixed pin is eligible. Hosted v3 gets a separate
        // compile-time test authority at the explicit action, not at render.
        self.same_release()
    }
    fn same_release(&self) -> bool {
        self.selected_release().is_some_and(|r| {
            r.mode() == self.release.mode()
                && r.tag() == self.release.tag()
                && r.file_name() == self.release.file_name()
                && r.size() == self.release.size()
                && r.sha256() == self.release.sha256()
                && r.source_commit() == self.release.source_commit()
                && r.release_url() == self.release.release_url()
                && r.managed_destination_label() == self.release.managed_destination_label()
        })
    }
    fn check(&mut self, cx: &mut Context<Self>) {
        if self.stage.busy() || !self.same_release() {
            return;
        }
        self.stage = Stage::Checking;
        let studio = self.studio.clone();
        let mode = self.release.mode();
        #[cfg(all(test, windows))]
        let fixture = self.fixture.clone();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(all(test, windows))]
                if let Some(fixture) = fixture {
                    return fixture.installed_state();
                }
                Manager::installed_state_for(&studio, mode)
            }))
            .unwrap_or(RuntimeInstallState::Rejected)
        });
        cx.spawn(async move |this, cx| {
            let state = task.await;
            let _ = this.update(cx, |s, cx| {
                s.stage = if s.same_release() {
                    Stage::State(state)
                } else {
                    Stage::Error(Failure::Identity)
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.stage.can_pick() || !self.same_release() {
            return;
        }
        self.stage = Stage::Picking;
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择已从固定实验发行下载的 OMP EXE".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            let selected = paths.await;
            let _ = this.update_in(cx, |s, _, cx| {
                if !matches!(s.stage, Stage::Picking) {
                    return;
                }
                s.stage = match selected {
                    Ok(Ok(Some(paths))) if paths.len() == 1 && s.same_release() => {
                        // Path is not trusted as proof of content: the adapter
                        // will verify regular file, fixed size and SHA before
                        // copying and re-verify the destination.
                        Stage::Review(paths[0].clone())
                    }
                    Ok(Ok(None)) => Stage::State(RuntimeInstallState::Missing),
                    _ => Stage::PickerUnavailable,
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn cancel_review(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Review(_)) {
            self.stage = Stage::State(RuntimeInstallState::Missing);
            cx.notify();
        }
    }
    fn install(&mut self, cx: &mut Context<Self>) {
        if !self.same_release() || !matches!(self.stage, Stage::Review(_)) {
            return;
        }
        let Stage::Review(source) = std::mem::replace(&mut self.stage, Stage::Installing) else {
            return;
        };
        let studio = self.studio.clone();
        let mode = self.release.mode();
        #[cfg(all(test, windows))]
        let fixture = self.fixture.clone();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(all(test, windows))]
                if let Some(fixture) = fixture {
                    let outcome = fixture.install_selected(&source)?;
                    if fixture.installed_state() != RuntimeInstallState::Verified {
                        return Err(Failure::Identity);
                    }
                    return Ok(outcome);
                }
                let outcome = Manager::install_verified_for(&studio, &source, mode)?;
                if Manager::installed_state_for(&studio, mode) != RuntimeInstallState::Verified {
                    return Err(Failure::Identity);
                }
                Ok(outcome)
            }))
            .unwrap_or(Err(Failure::Unconfirmed))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.stage = if s.same_release() {
                    match result {
                        Ok(o) => Stage::Complete(o),
                        Err(e) => Stage::Error(e),
                    }
                } else {
                    Stage::Error(Failure::Identity)
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn download(&mut self, cx: &mut Context<Self>) {
        if !self.stage.can_pick() || !self.can_download() {
            return;
        }
        // Explicit UI action only. The helper accepts the reviewed release,
        // never user-supplied URLs, credentials or moving latest releases.
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU64::new(0));
        self.stage = Stage::Downloading {
            cancel: cancel.clone(),
            progress: progress.clone(),
        };
        let studio = self.studio.clone();
        let release = self.release;
        #[cfg(all(test, windows))]
        let fixture = self.fixture.clone();
        let task_cancel = cancel.clone();
        let task = cx.background_executor().spawn(async move {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(all(test, windows))]
                if let Some(fixture) = fixture.filter(|f| f.edit_flow()) {
                    return strict_download::download_v3_fixture(fixture, &task_cancel, &progress);
                }
                strict_download::download(&studio, release, &task_cancel, &progress)
            }))
            .ok()
            .and_then(|r| r.ok());
            if task_cancel.load(Ordering::Acquire) {
                drop(result);
                None
            } else {
                result
            }
        });
        cx.spawn(async move |this, cx| {
            let mut result = task.await;
            let _ = this.update(cx, |s, cx| {
                let cancelled = cancel.load(Ordering::Acquire);
                if s.same_release() && !cancelled {
                    if let Some(a) = result.take() {
                        s.stage = Stage::DownloadReady(a);
                    } else {
                        s.stage = Stage::DownloadError { cancelled: false };
                    }
                } else if cancelled {
                    s.stage = Stage::DownloadError { cancelled: true };
                } else {
                    s.stage = Stage::Error(Failure::Identity);
                }
                cx.notify();
            });
            if let Some(artifact) = result {
                // Window closed or cancellation raced the final digest result.
                // Drop the owned staging lease on the background executor.
                cx.background_executor()
                    .spawn(async move {
                        drop(artifact);
                    })
                    .detach();
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_millis(250)).await;
                let active = this
                    .update(cx, |s, cx| {
                        let running = matches!(s.stage, Stage::Downloading { .. });
                        if running {
                            cx.notify();
                        }
                        running
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if let Stage::Downloading { cancel, .. } = &self.stage {
            cancel.store(true, Ordering::Release);
            cx.notify();
        }
    }
    fn discard_download(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::DownloadReady(_)) {
            return;
        }
        if let Stage::DownloadReady(artifact) =
            std::mem::replace(&mut self.stage, Stage::State(RuntimeInstallState::Missing))
        {
            cx.background_executor()
                .spawn(async move {
                    drop(artifact);
                })
                .detach();
        }
        cx.notify();
    }
    fn install_download(&mut self, cx: &mut Context<Self>) {
        if !self.same_release() || !matches!(self.stage, Stage::DownloadReady(_)) {
            return;
        }
        let Stage::DownloadReady(artifact) = std::mem::replace(&mut self.stage, Stage::Installing)
        else {
            return;
        };
        let studio = self.studio.clone();
        let mode = self.release.mode();
        #[cfg(all(test, windows))]
        let fixture = self.fixture.clone();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let outcome = artifact
                    .install_after_confirmation()
                    .map_err(|_| Failure::Unconfirmed)?;
                #[cfg(all(test, windows))]
                if let Some(fixture) = fixture.filter(|f| f.edit_flow()) {
                    if fixture.installed_state() != RuntimeInstallState::Verified {
                        return Err(Failure::Identity);
                    }
                    return Ok(outcome);
                }
                if Manager::installed_state_for(&studio, mode) != RuntimeInstallState::Verified {
                    return Err(Failure::Identity);
                }
                Ok(outcome)
            }))
            .unwrap_or(Err(Failure::Unconfirmed))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.stage = if s.same_release() {
                    match result {
                        Ok(o) => Stage::Complete(o),
                        Err(e) => Stage::Error(e),
                    }
                } else {
                    Stage::Error(Failure::Identity)
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn configure(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.stage.verified() || !self.same_release() || self.project.as_os_str().is_empty() {
            return;
        }
        #[cfg(all(test, windows))]
        if let Some(fixture) = self.fixture.clone() {
            match strict_gui::open_windows_fixture(fixture, cx) {
                Ok(()) => w.remove_window(),
                Err(e) => {
                    self.stage = Stage::Error(e);
                    cx.notify();
                }
            }
            return;
        }
        if !strict_gui::release_available_for(self.release.mode()) {
            return;
        }
        match strict_gui::open_production_for(
            self.release.mode(),
            self.studio.clone(),
            self.project.clone(),
            cx,
        ) {
            Ok(()) => w.remove_window(),
            Err(e) => {
                self.stage = Stage::Error(e);
                cx.notify();
            }
        }
    }
}
fn action(
    cx: &Context<InstallDialog>,
    id: &'static str,
    label: &'static str,
    primary: bool,
    f: impl Fn(&mut InstallDialog, &mut Window, &mut Context<InstallDialog>) + 'static,
) -> Stateful<Div> {
    let button = row();
    #[cfg(all(test, windows))]
    let button = button.on_children_prepainted(move |bounds, w, _| {
        if let Some(label) = bounds.first() {
            let p = label.center();
            strict::record_windows_gui_control(
                id,
                f32::from(p.x) * w.scale_factor(),
                f32::from(p.y) * w.scale_factor(),
            );
        }
    });
    button
        .id(id)
        .rounded(px(8.))
        .cursor_pointer()
        .border_1()
        .border_color(rgb(if primary { BLUE } else { LINE }))
        .bg(rgb(if primary { BLUE } else { 0xFFFFFF }))
        .text_color(if primary { white() } else { rgb(INK).into() })
        .px_3()
        .py_2()
        .text_size(px(13.))
        .hover(move |d| d.bg(rgb(if primary { 0x1D4ED8 } else { TINT })))
        .child(label)
        .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
impl Render for InstallDialog {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.report_stage();
        let mut root=col().size_full().min_h_0().p_5().gap_3().bg(white())
            .child(title("独立实验运行时 · 验证安装"))
            .when(self.release.mode()==RuntimeMode::ExactEditV3, |d|d.child(pill("v3 精确编辑 · 独立安装与配置，不替换 v2")))
            .child(hint("这是独立的固定实验 OMP 资产，不是正式主程序更新。未签名；精确摘要核验不等于代码签名。不要求自行安装开发工具。"));
        if self.hosted_fixture() {
            root = root.child(pill("真实发布 Windows 实验 OMP · hosted 专用合成测试"));
        }
        let mut content=col().gap_3().min_w_0().child(card()
            .child(title("仅允许这一已审核实验发行"))
            .child(hint(format!("发行：{}",self.release.tag())))
            .child(hint(format!("文件：{} · {:.1} MiB（{} 字节）",self.release.file_name(),self.release.size() as f64/1048576.,self.release.size())))
            .child(hint(format!("SHA-256：{}",self.release.sha256())).whitespace_normal())
            .child(hint(format!("源提交：{}",self.release.source_commit())).whitespace_normal())
            .child(hint(format!("仅复制到 Studio 专用目录：{}。不执行文件，不读取凭据或系统 vault，不改动普通 OMP、工作台 Runtime 或历史数据库。",self.release.managed_destination_label()))));
        if !self.same_release() {
            return root.child(text("已审核发布不再匹配，不能安装。").text_color(rgb(RED)));
        }
        match &self.stage {
            Stage::Initial=>content=content.child(hint("开始前先检查专用目录的固定文件身份，不联网、不启动程序。"))
                .child(action(cx,"strict-check-installed","检查已安装的专用运行时",true,|s,_,cx|s.check(cx))),
            Stage::Checking=>content=content.child(pill("正在后台核验固定文件")),
            Stage::State(RuntimeInstallState::Missing)=>content=content
                .child(text("尚未安装该专用运行时").text_color(rgb(DIM)))
                .child(hint(format!("可明确点击下载约 {:.0} MiB 的固定文件，只下载数据并校验；稍后仍须单独确认安装。不会自动联网或启动，不改动普通 OMP。也可从发行页手动下载。系统安全警告不能被摘要核验替代。",self.release.size() as f64/1048576.)))
                .child(row().flex_wrap().gap_2()
                    .when(self.can_download(),|d|d.child(action(cx,"strict-download","下载固定文件（联网）",true,|s,_,cx|s.download(cx)))
                        .child(action(cx,"strict-open-release","打开官方实验发行页",false,|s,_,cx|{
                            if s.can_download(){cx.open_url(s.release.release_url());}
                        })))
                    .child(action(cx,"strict-select-local","选择已下载的 EXE",false,|s,w,cx|s.choose(w,cx)))),
            Stage::State(RuntimeInstallState::Rejected)=>content=content
                .child(text("现有路径或文件身份未通过核验，不能使用或覆盖。").text_color(rgb(RED)))
                .child(hint("不会删除或替换不匹配的文件，不会改用普通运行时。请先核对专用安装目录；之后可重新检查。"))
                .child(action(cx,"strict-recheck-rejected","重新检查",false,|s,_,cx|s.check(cx))),
            Stage::State(RuntimeInstallState::Verified)=>content=content
                .child(text("已找到且通过固定摘要核验（未执行）").text_color(rgb(GREEN))),
            Stage::Picking=>content=content.child(hint("等待选择本地文件；取消不会写入任何文件。")),
            Stage::PickerUnavailable=>content=content.child(text("系统文件选择器未能打开；未选择或安装任何文件。").text_color(rgb(RED)))
                .child(action(cx,"strict-picker-recheck","返回检查后重试",false,|s,_,cx|s.check(cx))),
            Stage::Review(source)=>content=content.child(card()
                .child(title("确认仅复制并校验？"))
                .child(hint(format!("选中文件：{}",source.display())).whitespace_normal())
                .child(hint(format!("独立目标：{}",self.release.managed_destination_label())).whitespace_normal())
                .child(hint("只有固定大小与 SHA-256 完全匹配才可安装；不覆盖其他文件、不启动程序、不登录、不新建普通账号配置。已开始的复制完成后关闭窗口不会撤销。"))
                .child(row().flex_wrap().gap_2()
                    .child(action(cx,"strict-install-confirm","确认仅复制并校验",true,|s,_,cx|s.install(cx)))
                    .child(action(cx,"strict-install-cancel","取消",false,|s,_,cx|s.cancel_review(cx))))),
            Stage::Downloading { cancel, progress } => {
                let received = progress.load(Ordering::Acquire).min(self.release.size());
                let stopping = cancel.load(Ordering::Acquire);
                let heading = if stopping { "正在取消并清理临时文件" } else if received == self.release.size() { "已接收全部数据，正在最终摘要核验" } else { "正在下载固定文件" };
                content = content.child(pill(heading))
                    .child(hint(format!("{:.1} / {:.1} MiB · {:.0}%", received as f64/1048576.,self.release.size() as f64/1048576.,100.*received as f64/self.release.size() as f64)))
                    .child(hint("仅后台下载原始数据，失败的传输可能安全续接或从头开始；不会启动或安装。取消可能需等待当前有界网络读取结束；强制退出时可能保留独立未执行临时文件。"))
                    .when(!stopping, |d| d.child(action(cx,"strict-download-cancel","取消下载",false,|s,_,cx|s.cancel_download(cx))));
            }
            Stage::DownloadReady(artifact) => content = content.child(card()
                .child(title("下载完整并通过固定 SHA-256 核验（尚未安装）"))
                .child(hint(format!("{} · {} · {} 字节",artifact.tag(),artifact.file_name(),artifact.size())))
                .child(hint(format!("SHA-256：{}",artifact.sha256())).whitespace_normal())
                .child(hint(format!("独立目标：{}",self.release.managed_destination_label())).whitespace_normal())
                .child(hint("只有单独确认才将已核验数据复制到专用目录并再次校验；不执行，不覆盖普通 OMP，不创建账号。"))
                .child(row().flex_wrap().gap_2()
                    .child(action(cx,"strict-download-install","确认安装已核验文件",true,|s,_,cx|s.install_download(cx)))
                    .child(action(cx,"strict-download-discard","丢弃下载",false,|s,_,cx|s.discard_download(cx))))),
            Stage::DownloadError { cancelled } => content = content
                .child(text(if *cancelled { "下载已取消；未安装。" } else { "下载或校验未完成；未安装。" }).text_color(rgb(DIM)))
                .child(hint("没有自动重试安装或改用其他源；如需再次尝试，先重新检查专用目录，也可使用原手动下载入口。"))
                .child(action(cx,"strict-download-recheck","重新检查",true,|s,_,cx|s.check(cx))),
            Stage::Installing=>content=content.child(pill("正在后台复制并核验"))
                .child(hint("已开始的复制不因关闭窗口撤销；不执行或启用运行时，不会自动重试。")),
            Stage::Complete(outcome)=>content=content.child(text(match outcome {
                RuntimeInstallOutcome::Installed=>"复制完成且独立文件通过固定摘要核验（未执行）",
                RuntimeInstallOutcome::AlreadyVerified=>"独立文件已存在且通过固定摘要核验；未覆盖",
            }).text_color(rgb(GREEN))),
            Stage::Error(failure)=>content=content.child(text(failure.label()).text_color(rgb(RED)))
                .child(hint("未确认/失败时不自动尝试其他文件或删除现有文件。重新检查专用目录后再决定。"))
                .child(action(cx,"strict-install-recheck","重新检查",false,|s,_,cx|s.check(cx))),
        }
        if self.stage.verified() {
            content=content.child(hint("文件已验证不代表 OS vault、密钥录入或模型连接已经可用。现阶段只支持专用 adapter 实际核验的凭据状态；未完成的首次系统凭据库初始化不自动修改普通 OMP 凭据槽。"));
            if self.hosted_fixture() || strict_gui::release_available_for(self.release.mode()) {
                if self.project.as_os_str().is_empty() {
                    content = content.child(hint(
                        "先在主工作台选择本地项目，再回来明确配置独立严格凭据。",
                    ));
                } else {
                    content = content.child(action(
                        cx,
                        "strict-configure-after-install",
                        "继续审核专用模型与凭据配置",
                        true,
                        |s, w, cx| s.configure(w, cx),
                    ));
                }
            } else {
                content = content.child(hint(
                    "此版本只允许验证安装实验运行时；图形密钥录入与严格会话仍未启用。",
                ));
            }
            content = content.child(action(
                cx,
                "strict-recheck-verified",
                "重新核验文件",
                false,
                |s, _, cx| s.check(cx),
            ));
        }
        root.child(
            div()
                .id("strict-install-scroll")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .child(content),
        )
    }
}

#[cfg(test)]
mod tests {
    #[cfg(all(test, windows))]
    use super::{open_install_fixture, strict};
    #[cfg(all(test, windows))]
    use crate::{Application, StudioAssets, Theme, ThemeMode};
    #[cfg(all(test, windows))]
    #[test]
    #[ignore = "actual reviewed Windows bundle with guarded disposable hosted synthetic OS vault only"]
    fn native_windows_strict_install_and_import_fixture() {
        // Fully qualified #[test] below is imported without gpui's macro.
        let fixture = std::sync::Arc::new(strict::WindowsGuiFixture::new());
        let verify = fixture.clone();
        Application::new().with_assets(StudioAssets).run(move |cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Light, None, cx);
            open_install_fixture(fixture, cx).unwrap();
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
        assert!(
            verify.import_and_denial_verified(),
            "actual installed fixture import/refusal proof missing"
        );
    }

    #[cfg(all(test, windows))]
    #[test]
    #[ignore = "actual reviewed released Windows bundle and synthetic hosted vault: native combined install+key+strict session UI"]
    fn native_windows_strict_install_import_session_fixture() {
        let fixture = std::sync::Arc::new(strict::WindowsGuiFixture::new_for_session());
        let verify = fixture.clone();
        Application::new().with_assets(StudioAssets).run(move |cx| {
            gpui_component::init(cx);
            crate::composer_keys::bind(cx);
            Theme::change(ThemeMode::Light, None, cx);
            open_install_fixture(fixture, cx).unwrap();
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
        assert!(
            verify.import_and_session_verified(),
            "actual installed synthetic import and restricted session proof missing"
        );
    }

    use super::{RuntimeInstallOutcome, RuntimeInstallState, Stage};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64},
    };
    #[test]
    fn install_selection_only_for_missing_and_never_rejected_or_verified() {
        assert!(Stage::State(RuntimeInstallState::Missing).can_pick());
        for state in [
            Stage::Initial,
            Stage::State(RuntimeInstallState::Rejected),
            Stage::State(RuntimeInstallState::Verified),
            Stage::Checking,
            Stage::Installing,
            Stage::Complete(RuntimeInstallOutcome::Installed),
        ] {
            assert!(!state.can_pick());
        }
        assert!(Stage::State(RuntimeInstallState::Verified).verified());
        assert!(Stage::Complete(RuntimeInstallOutcome::AlreadyVerified).verified());
        assert!(!Stage::State(RuntimeInstallState::Missing).verified());
        assert!(!Stage::Installing.verified());
        let downloading = Stage::Downloading {
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicU64::new(0)),
        };
        assert!(downloading.busy());
        assert!(!downloading.can_pick());
        assert!(!downloading.verified());
    }
}
