//! Snapshot-storage review UI. Inventory is explicit and read-only; cleanup
//! is a distinct two-step user action guarded by a reviewed batch identity.
use super::*;
use crate::timeline::snapshot_storage::{self, Count, Review};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Panel {
    busy: bool,
    cleanup_running: bool,
    review: Option<(Uuid, Review)>,
    confirmation: Option<Uuid>,
    status: String,
}

impl super::Panel {
    pub(crate) fn snapshot_cleanup_running(&self) -> bool {
        self.storage.cleanup_running
    }
}

fn size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    } else {
        format!("{:.2} MiB", bytes as f64 / (1024. * 1024.))
    }
}
fn count(label: &str, value: Count) -> String {
    format!("{label}：{} 项 · {}", value.files, size(value.bytes))
}
impl Studio {
    fn check_snapshot_cleanup_idle(&self) -> Result<()> {
        ensure!(
            self.save_enabled && self._store_lock.is_some(),
            "本地数据只读，不能清理"
        );
        ensure!(
            self.pending_snapshots.is_empty()
                && self.finishing_snapshots.is_empty()
                && self.forking_sessions.is_empty()
                && self.project_io.is_empty()
                && !self.git_busy
                && self.pending <= self.quiet_pending
                && !self
                    .agents
                    .values()
                    .any(|a| a.state.busy || !a.state.requests.is_empty())
                && !self.terminals.iter().any(|t| !t.closed)
                && !self
                    .store
                    .sessions
                    .iter()
                    .any(|s| !s.deleted && s.scheduled.is_some()),
            "请先完成任务、关闭终端并清除定时发送/后台文件操作，再次确认"
        );
        Ok(())
    }

    fn load_snapshot_storage_review(&mut self) -> Result<()> {
        ensure!(!self.settings_panel.storage.busy, "存储核对正在进行");
        let state = &mut self.settings_panel.storage;
        state.busy = true;
        state.review = None;
        state.confirmation = None;
        state.status = "正在核对快照存储…".into();
        let home_path = home();
        self.job(
            move || {
                Ok(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    snapshot_storage::inspect(&home_path)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("存储核对异常终止"))))
            },
            |s, result| {
                let state = &mut s.settings_panel.storage;
                state.busy = false;
                match result {
                    Ok(review) => {
                        state.review = Some((Uuid::new_v4(), review));
                        state.status = "仅核对文件元数据；没有清理任何数据。".into();
                    }
                    Err(error) => state.status = format!("存储核对失败：{error:#}"),
                }
            },
        );
        Ok(())
    }

    fn show_snapshot_cleanup_confirmation(&mut self, id: Uuid) -> Result<()> {
        self.check_snapshot_cleanup_idle()?;
        let state = &mut self.settings_panel.storage;
        ensure!(!state.busy, "存储核对正在进行");
        ensure!(
            state
                .review
                .as_ref()
                .is_some_and(|(current, review)| *current == id && review.reclaimable.files > 0),
            "审核已改变，请重新核对"
        );
        state.confirmation = Some(id);
        Ok(())
    }

    fn confirm_snapshot_storage_cleanup(&mut self, id: Uuid) -> Result<()> {
        self.check_snapshot_cleanup_idle()?;
        let mut projects = self.store.projects.clone();
        projects.push(self.project.clone());
        projects.extend(self.store.sessions.iter().map(|s| s.project.clone()));
        let state = &mut self.settings_panel.storage;
        ensure!(
            !state.busy && state.confirmation == Some(id),
            "请先审核清理范围"
        );
        ensure!(
            state
                .review
                .as_ref()
                .is_some_and(|(current, review)| *current == id && review.reclaimable.files > 0),
            "审核已改变，请重新核对"
        );
        let (_, review) = state.review.take().context("缺少存储审核")?;
        state.confirmation = None;
        state.busy = true;
        state.cleanup_running = true;
        state.status = "正在再次核验审核项并清理…".into();
        let home_path = home();
        self.job(
            move || {
                Ok(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    snapshot_storage::cleanup(&home_path, review, &projects)
                }))
                .unwrap_or_else(|_| {
                    Err(anyhow::anyhow!("存储清理异常终止；结果不确定，请重新核对"))
                }))
            },
            |s, result| {
                let state = &mut s.settings_panel.storage;
                state.busy = false;
                state.cleanup_running = false;
                state.status = match result {
                    Ok(result) => {
                        let done = format!(
                            "已清理 {} 项 · {}",
                            result.removed.files,
                            size(result.removed.bytes)
                        );
                        match result.stopped {
                            Some(error) => format!("{done}；其余已停止：{error}。请重新核对。"),
                            None => format!("{done}。请重新核对。"),
                        }
                    }
                    Err(error) => format!("清理停止：{error:#}。请重新核对。"),
                };
            },
        );
        Ok(())
    }

    pub(super) fn snapshot_storage_card(&self, cx: &C) -> Div {
        let state = &self.settings_panel.storage;
        let mut panel = card()
            .child(section_title("快照存储核对", "仅统计本地快照与恢复备份的文件元数据，不读取项目内容。"))
            .child(hint("手动清理仅涉及超过 24 小时的未完成快照或无关联记录的失效标记；不删除完成快照、恢复备份或用户文件。"));
        if !state.busy {
            panel = panel.child(settings_row().child(btn(
                cx,
                "核对存储大小",
                I::Redo2,
                |s, _, _| s.load_snapshot_storage_review(),
            )));
        }
        if !state.status.is_empty() {
            panel = panel.child(hint(state.status.clone()));
        }
        if let Some((id, review)) = &state.review {
            let id = *id;
            let mut summary = col().gap_2()
                .child(text(count("完成快照", review.completed)))
                .child(text(count("未完成快照", review.incomplete)))
                .child(text(count("失效标记", review.invalidations)))
                .child(text(count("恢复备份", review.recovery)))
                .child(text(count("本次可清理", review.reclaimable)))
                .child(hint(format!(
                    "快照记录上限 {} 项，每次审核最多同样数量；快照预算 {}，恢复备份预算 {}。跳过 {} 个未识别或非普通文件条目。",
                    review.record_limit, size(review.snapshot_budget), size(review.recovery_budget), review.skipped
                )));
            if review.eligible_files > review.reclaimable.files {
                summary = summary.child(hint(format!(
                    "共有 {} 个可清理项；本次仅核对前 {} 项，其余需重新核对。",
                    review.eligible_files, review.reclaimable.files
                )));
            }
            panel = panel.child(summary);
            if !state.busy && review.reclaimable.files > 0 {
                if state.confirmation == Some(id) {
                    let mut rows = col().gap_1();
                    for name in review.candidate_names() {
                        rows = rows.child(text(name.to_owned()));
                    }
                    panel = panel.child(card().child(text("清理范围审核"))
                        .child(note("以下文件将不可撤销地移除。确认时会重新核对目录、文件身份、候选范围和任务状态；发生变化时拒绝或停止。",RED))
                        .child(div().id("snapshot-storage-review").max_h(px(220.)).overflow_y_scroll().child(rows))
                        .child(settings_row()
                            .child(btn(cx,"取消审核",I::Close,move|s,_,_|{
                                if s.settings_panel.storage.confirmation==Some(id) {
                                    s.settings_panel.storage.confirmation=None;
                                }
                                Ok(())
                            }))
                            .child(btn(cx,"确认清理已审核项",I::TriangleAlert,move|s,_,_|s.confirm_snapshot_storage_cleanup(id)))));
                } else if self.check_snapshot_cleanup_idle().is_ok() {
                    panel = panel.child(settings_row().child(btn(
                        cx,
                        "审核可清理项",
                        I::TriangleAlert,
                        move |s, _, _| s.show_snapshot_cleanup_confirmation(id),
                    )));
                } else {
                    panel = panel.child(hint(
                        "本地数据只读或后台工作尚未完成；目前只能核对，不能清理。",
                    ));
                }
            }
        }
        panel
    }
}
