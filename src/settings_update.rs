//! Deliberately user-initiated checks and data-only downloads.
use super::*;
#[path = "update_release.rs"]
mod release;
use release::{Asset, Release, Target};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
enum CheckState {
    #[default]
    Idle,
    Checking,
    Ready(Option<Release>),
    Failed(String),
}
struct DownloadTask {
    name: String,
    cancel: Arc<AtomicBool>,
}
struct Downloaded {
    name: String,
    path: PathBuf,
    digest: String,
}
#[derive(Default)]
pub(super) struct Panel {
    channel: Target,
    studio: CheckState,
    runtime: CheckState,
    download: Option<DownloadTask>,
    downloaded: Option<Downloaded>,
    error: Option<String>,
}
impl Panel {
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
            !matches!(self.studio, CheckState::Checking),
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
        ensure!(!matches!(state, CheckState::Checking), "正在检查发行");
        *state = CheckState::Checking;
        self.job(
            move || {
                Ok(std::panic::catch_unwind(|| release::check(target))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("发行检查异常终止"))))
            },
            move |s, r| {
                *s.settings_panel.updates.state_mut(target) = match r {
                    Ok(release) => CheckState::Ready(release),
                    Err(e) => CheckState::Failed(format!("{e:#}")),
                };
            },
        );
        Ok(())
    }
    fn begin_update_download(&mut self, asset: Asset) -> Result<()> {
        let p = &mut self.settings_panel.updates;
        ensure!(p.download.is_none(), "请等待当前下载或取消");
        let root = home();
        let flag = Arc::new(AtomicBool::new(false));
        let name = asset.name.clone();
        let digest = asset.digest.clone();
        p.error = None;
        p.downloaded = None;
        p.download = Some(DownloadTask {
            name: name.clone(),
            cancel: flag.clone(),
        });
        self.job(
            move || {
                Ok(
                    std::panic::catch_unwind(|| release::download(&root, asset, &flag))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("下载异常终止"))),
                )
            },
            move |s, r| {
                let p = &mut s.settings_panel.updates;
                p.download = None;
                match r {
                    Ok(path) => {
                        p.downloaded = Some(Downloaded { name, path, digest });
                        s.info("下载完成，文件大小与 SHA-256 已校验；未启动安装程序");
                    }
                    Err(e) => p.error = Some(format!("{e:#}")),
                }
            },
        );
        Ok(())
    }
    fn update_release_card(&self, cx: &C, target: Target) -> Div {
        let p = &self.settings_panel.updates;
        let state = p.state(target);
        let mut d = card().child(title(target.label())).child(
            row()
                .when(!matches!(state, CheckState::Checking), |row| {
                    row.child(primary_btn(cx, "检查发行", I::Redo2, move |s, _, _| {
                        s.begin_update_check(target)
                    }))
                })
                .when(matches!(state, CheckState::Checking), |row| {
                    row.child(pill("正在后台检查…"))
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
            CheckState::Checking => d.child(hint("获取发行信息和校验清单，界面仍可使用。")),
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
                    .when(self.settings_panel.updates.download.is_none(), |d| {
                        d.child(action(
                            cx,
                            format!("download-{name}"),
                            "下载并校验",
                            move |s, _, _| s.begin_update_download(a.clone()),
                        ))
                    }),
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
        let mut d = card().child(title("下载与校验"));
        if let Some(t) = &p.download {
            d = d
                .child(text(format!("正在获取并校验 {}", t.name)))
                .child(hint(
                    "下载取消将在读取操作返回后生效；未校验的临时文件不会作为正式资产发布。",
                ))
                .child(btn(
                    cx,
                    if t.cancel.load(Ordering::Relaxed) {
                        "取消中…"
                    } else {
                        "取消下载"
                    },
                    I::Close,
                    |s, _, _| {
                        if let Some(t) = &s.settings_panel.updates.download {
                            t.cancel.store(true, Ordering::Relaxed);
                        }
                        Ok(())
                    },
                ));
        } else if let Some(f) = &p.downloaded {
            let path = f.path.display().to_string();
            d=d.child(pill(format!("已校验：{}",f.name)))
                .child(mono(f.digest.clone()))
                .child(hint(&path))
                .child(btn(cx,"复制文件路径",I::Copy,move |_,_,cx|{
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.clone()));
                    Ok(())
                }))
                .child(hint("请核对 Windows 发布者/签名，退出所有 Studio 和 OMP 进程后再手动安装或解压。Studio 不代为执行。"));
        } else if let Some(e) = &p.error {
            d = d
                .child(text(e).text_color(rgb(RED)))
                .child(hint("未保存新发行文件。可重新检查后重试。"));
        } else {
            d = d.child(hint(format!(
                "已校验下载保存于 {}。没有开始下载。",
                home().join("updates").display()
            )));
        }
        d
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
    }
    pub(super) fn runtime_update_card(&self, cx: &C) -> Div {
        let bundled = release::bundled_runtime(&self.runtime_path);
        col().gap_4()
            .child(self.update_release_card(cx,Target::RuntimeStable))
            .child(card().child(section_title("Runtime 更新方式","这里只查询 OMP 官方公开稳定发行；实际安装方式、已选渠道和包管理器由 OMP 管理。"))
                .child(hint(if bundled {
                    "当前检测的是 Studio 同目录 Runtime；建议下载已校验 Studio 包替换为新目录，不直接覆盖其 omp.exe。"
                } else {
                    "独立 Runtime 请在退出 Studio 和 OMP 后，通过原安装方式更新。使用官方 omp update 前，请核对 PATH 中 omp 与上方检测路径一致；该命令可能安装更新。"
                }))
                .child(hint("下载原生 Runtime 资产不会替换、解压或执行任何文件；可以手动配置独立 Runtime 完整路径。")))
            .child(self.update_download_card(cx))
    }
}
