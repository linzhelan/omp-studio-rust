//! Deliberately user-initiated checks and data-only downloads.
use super::*;
#[path = "update_release.rs"]
mod release;
use release::{Asset, Release, Target};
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
struct RevealTask {
    cancel: Arc<AtomicBool>,
}
impl Drop for RevealTask {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub(super) struct Panel {
    channel: Target,
    studio: CheckState,
    runtime: CheckState,
    download: Option<DownloadTask>,
    downloaded: Option<Downloaded>,
    retry: Option<Asset>,
    reveal_pending: bool,
    reveal: Option<RevealTask>,
    revealed: bool,
    error: Option<String>,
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
        false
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
impl Studio {
    fn begin_update_check(&mut self, target: Target) -> Result<()> {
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
            p.download.is_none() && p.reveal.is_none(),
            "请等待当前下载/校验或取消"
        );
        let root = home();
        let flag = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU64::new(0));
        let worker_asset = asset.clone();
        let worker_flag = flag.clone();
        let worker_progress = progress.clone();
        p.error = None;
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
            p.reveal_pending && p.reveal.is_none() && p.download.is_none(),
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
        let terminals = self.terminals.iter().filter(|t| !t.closed).count();
        if terminals > 0 {
            out.push(format!("{terminals} 个终端仍开启，请结束命令并关闭终端。"));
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
        if !self.pending_snapshots.is_empty()
            || !self.finishing_snapshots.is_empty()
            || !self.project_io.is_empty()
            || self.git_busy
        {
            out.push("项目快照、Git 或文件操作尚未完成。".into());
        }
        if self.attachments.values().any(|a| !a.is_empty()) {
            out.push("存在未发送附件，请先发送或移除。".into());
        }
        if self.pending > 0 {
            out.push("仍有后台操作等待完成。".into());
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
    fn save_for_install_handoff(&mut self, cx: &mut C) -> Result<()> {
        self.check_doc(cx)?;
        ensure!(self.save_enabled, "会话保存不可用，请先解决数据目录问题");
        self.keep_draft(cx);
        // Existing coalesced background writer, not a new blocking save or quit.
        ensure!(!self.save(), "已有会话保存失败，请先解决数据写入问题");
        self.info("已请求保存会话草稿与布局。等待后台完成后，再从窗口正常关闭 Studio。");
        Ok(())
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
                d.child(hint("尚未检查。仅在点击检查时联系公开的官方 GitHub API。"))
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
        let mut d = card().child(section_title(
            "退出准备检查",
            "Studio 不会强制退出、杀进程、自动运行 MSI 或覆盖正在运行的文件。",
        ));
        if blockers.is_empty() {
            d=d.child(hint("当前 Studio 未检测到未保存编辑、活动任务、终端或正在保存的数据。此检查不代表其他独立 OMP 进程已经退出。"));
        } else {
            for blocker in blockers {
                d = d.child(text(blocker).text_color(rgb(RED)));
            }
        }
        d.child(row().child(action(cx,"update-handoff-save","保存会话草稿与布局",|s,_,cx|s.save_for_install_handoff(cx)))
            .child(action(cx,"update-handoff-files","前往文件页",|s,_,_|{s.page=Files;Ok(())}))
            .child(action(cx,"update-handoff-terminal","前往终端",|s,_,_|{s.page=Shell;Ok(())})))
            .child(hint("打开已校验目录后，使用右上角关闭按钮正常退出所有 Studio 窗口及其他 OMP 进程，再从文件管理器双击 MSI（核对发布者/签名）或把 ZIP 解压到新目录。无需终端命令。"))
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
            .child(self.update_release_card(cx,p.channel))
            .child(card().child(section_title("Windows 安装","仅提供 Windows x64 Studio 发行资产，不自动覆盖正在运行的程序。"))
                .child(hint("ZIP：退出旧 Studio/OMP 后解压到新的目录，从新目录启动，保留旧目录用于恢复。"))
                .child(hint("MSI：退出 Studio/OMP，核对发布者后手动运行。相同 MSI 版本的预览可能需要先卸载旧 MSI 或改用 ZIP；不得强行降级。")))
            .child(self.update_download_card(cx))
            .child(self.install_handoff_card(cx))
    }
    pub(super) fn runtime_update_card(&self, cx: &C) -> Div {
        let bundled = release::bundled_runtime(&self.runtime_path);
        col().gap_4()
            .child(card().child(section_title("本地 Runtime 状态","首次启动仅检查本地 OMP，优先使用随 Studio 一起发布的运行时，不自动下载任何资产。"))
                .child(hint(if bundled {"已检测到 Studio 同目录的 bundled Runtime；无需额外安装。"}else if self.runtime_path.is_empty(){"未检测到可用路径或仍在检测。请使用完整的官方 ZIP/MSI 包或选择已安装的 OMP。"}else{"正在使用独立的本地 Runtime；可以继续使用，不需要自动下载。"})))
            .child(self.update_release_card(cx,Target::RuntimeStable))
            .child(card().child(section_title("Runtime 更新方式","这里只查询 OMP 官方公开稳定发行；实际安装方式、已选渠道和包管理器由 OMP 管理。"))
                .child(hint(if bundled {
                    "当前检测的是 Studio 同目录 Runtime；建议下载已校验 Studio 包替换为新目录，不直接覆盖其 omp.exe。"
                } else {
                    "独立 Runtime 请在退出 Studio 和 OMP 后，通过原安装方式更新。使用官方 omp update 前，请核对 PATH 中 omp 与上方检测路径一致；该命令可能安装更新。"
                }))
                .child(hint("下载原生 Runtime 资产不会替换、解压或执行任何文件；可以手动配置独立 Runtime 完整路径。")))
            .child(self.update_download_card(cx))
            .child(self.install_handoff_card(cx))
    }
}
