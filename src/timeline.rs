// Native GPUI task-change review, with explicit confirmation for verified
// single-file and batch recovery. The engine is independent of the UI.
mod snapshot;
use super::*;
pub use snapshot::Snapshot;
use snapshot::{Current, ReviewData};
use std::collections::BTreeSet;

pub struct Review {
    pub data: ReviewData,
    selected: BTreeSet<PathBuf>,
    patch_path: Option<PathBuf>,
    patch: String,
    confirm: Option<Vec<PathBuf>>,
}
impl std::ops::Deref for Review {
    type Target = ReviewData;
    fn deref(&self) -> &Self::Target {
        &self.data
    }
}
impl Review {
    fn new(data: ReviewData) -> Self {
        Self {
            data,
            selected: BTreeSet::new(),
            patch_path: None,
            patch: String::new(),
            confirm: None,
        }
    }
}

impl Studio {
    pub fn show_snapshot(&mut self, i: usize, j: usize) -> Result<()> {
        let session = self.store.sessions.get(i).context("没有会话")?;
        ensure!(session.project == self.project, "请先打开此会话的项目");
        let id = session
            .messages
            .get(j)
            .context("没有消息")?
            .snapshot
            .clone()
            .context("没有快照")?;
        self.open_snapshot(id)
    }
    fn open_snapshot(&mut self, id: String) -> Result<()> {
        let root = self.project.clone();
        self.snapshot = None;
        self.page = Timeline;
        self.job(
            move || {
                Ok(Review::new(ReviewData::load(
                    &root,
                    &home().join("snapshots"),
                    &id,
                )?))
            },
            |s, review| {
                if review.project == s.project && s.page == Timeline {
                    s.snapshot = Some(review);
                }
            },
        );
        Ok(())
    }
    fn show_change_patch(&mut self, path: &Path) -> Result<()> {
        let review = self.snapshot.as_mut().context("没有快照")?;
        if review.patch_path.as_deref() == Some(path) {
            review.patch_path = None;
            review.patch.clear();
            return Ok(());
        }
        let change = review
            .changes
            .iter()
            .find(|c| c.path == path)
            .context("没有此文件")?
            .clone();
        let id = review.id.clone();
        let path = path.to_owned();
        review.patch_path = Some(path.clone());
        review.patch.clear();
        self.job(
            move || snapshot::patch(&change),
            move |s, patch| {
                if let Some(review) = s.snapshot.as_mut() {
                    if review.id == id && review.patch_path.as_ref() == Some(&path) {
                        review.patch = patch;
                    }
                }
            },
        );
        Ok(())
    }
    fn confirm_recovery(&mut self, paths: Vec<PathBuf>) -> Result<()> {
        let review = self.snapshot.as_mut().context("没有快照")?;
        ensure!(review.completed && !paths.is_empty(), "没有可恢复的文件");
        ensure!(
            paths.iter().all(|path| review
                .changes
                .iter()
                .any(|c| &c.path == path && c.current == Current::Ready)),
            "请选择没有冲突的改动"
        );
        review.confirm = Some(paths);
        Ok(())
    }
    fn apply_recovery(&mut self, cx: &mut C) -> Result<()> {
        self.check_doc(cx)?;
        ensure!(
            !self.pending_snapshots.keys().any(|i| self
                .store
                .sessions
                .get(*i)
                .is_some_and(|s| s.project == self.project)),
            "请等待任务快照结算完成"
        );
        // An active agent could write between verification and restoration.
        ensure!(
            !self.agents.iter().any(|(i, a)| {
                a.state.busy
                    && self
                        .store
                        .sessions
                        .get(*i)
                        .is_some_and(|s| s.project == self.project)
            }),
            "请先暂停此项目的所有运行任务"
        );
        let review = self.snapshot.as_mut().context("没有快照")?;
        ensure!(review.project == self.project, "项目已切换");
        let paths = review.confirm.take().context("请先确认恢复")?;
        let backup = snapshot::recover(&review.data, &paths, &home().join("snapshot-recovery"))?;
        // The editor's cached base might be stale following a successful recovery.
        if self
            .doc
            .as_ref()
            .is_some_and(|d| d.path.starts_with(&self.project))
        {
            self.doc = None;
        }
        let completed = review.completed;
        let root = review.project.clone();
        for change in &mut review.data.changes {
            change.refresh(&root, completed);
        }
        review.selected.clear();
        self.info(format!(
            "已恢复 {} 个文件，恢复前备份：{}",
            paths.len(),
            backup.display()
        ));
        Ok(())
    }
    pub fn timeline(&self, cx: &C) -> Stateful<Div> {
        let mut d = scroll_list("timeline").child(
            row()
                .child(title("代码改动与任务快照"))
                .child(spacer())
                .child(jump(cx, "返回对话", I::ArrowLeft, Chat)),
        );
        let Some(review) = &self.snapshot else {
            return d.child(hint("在对话中点击消息旁的「代码快照」查看任务前后的差异。"));
        };
        let (files, adds, dels) = review.counts();
        let ready = review
            .changes
            .iter()
            .filter(|c| c.current == Current::Ready)
            .count();
        let unknown = review.changes.iter().filter(|c| c.counts.is_none()).count();
        d = d.child(
            card()
                .p_3()
                .child(
                    row()
                        .child(title(format!("{files} 个文件变更")))
                        .child(text(format!("+{adds}")).text_color(rgb(GREEN)))
                        .child(text(format!("-{dels}")).text_color(rgb(RED)))
                        .child(spacer())
                        .child(btn(cx, "刷新", I::Redo2, |s, _, _| {
                            let id = s.snapshot.as_ref().context("没有快照")?.id.clone();
                            s.open_snapshot(id)
                        })),
                )
                .child(hint(format!(
                    "任务前记录 {} 个文件，{} 项可恢复；{} 项没有完整行数。{}",
                    review.recorded, ready, unknown, review.notice
                )))
                .when(review.completed && ready > 0, |d| {
                    d.child(
                        row()
                            .child(btn(cx, "全选可恢复", I::Check, |s, _, _| {
                                let r = s.snapshot.as_mut().context("没有快照")?;
                                r.selected = r
                                    .changes
                                    .iter()
                                    .filter(|c| c.current == Current::Ready)
                                    .map(|c| c.path.clone())
                                    .collect();
                                Ok(())
                            }))
                            .child(btn(cx, "清除选择", I::Close, |s, _, _| {
                                s.snapshot.as_mut().context("没有快照")?.selected.clear();
                                Ok(())
                            })),
                    )
                    .child(
                        row()
                            .when(!review.selected.is_empty(), |d| {
                                d.child(primary(btn(
                                    cx,
                                    format!("恢复所选 ({})", review.selected.len()),
                                    I::Undo2,
                                    |s, _, _| {
                                        let paths = s
                                            .snapshot
                                            .as_ref()
                                            .context("没有快照")?
                                            .selected
                                            .iter()
                                            .cloned()
                                            .collect();
                                        s.confirm_recovery(paths)
                                    },
                                )))
                            })
                            .child(btn(
                                cx,
                                "恢复全部可恢复文件",
                                I::Undo2,
                                |s, _, _| {
                                    let paths = s
                                        .snapshot
                                        .as_ref()
                                        .context("没有快照")?
                                        .changes
                                        .iter()
                                        .filter(|c| c.current == Current::Ready)
                                        .map(|c| c.path.clone())
                                        .collect();
                                    s.confirm_recovery(paths)
                                },
                            )),
                    )
                }),
        );
        if let Some(paths) = &review.confirm {
            d = d.child(card().p_3().border_color(rgb(RED))
                .child(title(format!("确认恢复 {} 个文件", paths.len())))
                .child(text("修改/删除的文件会恢复到任务开始前的内容；该任务期间新增的文件会被删除。包括任务期间可能由你手动产生的改动。"))
                .child(hint("请先暂停此项目的 AI 与外部程序修改。恢复会逐个核对磁盘与任务结束快照，先创建可追溯备份，再执行写入；冲突不会覆盖。"))
                .children(paths.iter().take(12).map(|p| hint(p.display().to_string())))
                .when(paths.len() > 12, |d| d.child(hint(format!("另有 {} 项", paths.len() - 12))))
                .child(row()
                    .child(btn(cx, "取消恢复", I::Close, |s, _, _| {
                        s.snapshot.as_mut().context("没有快照")?.confirm = None;
                        Ok(())
                    }))
                    .child(primary(btn(cx, "确认恢复", I::Undo2, |s, _, cx| s.apply_recovery(cx))))));
        }
        if review.changes.is_empty() {
            return d.child(hint("当前快照范围内没有发现差异"));
        }
        for (n, change) in review.changes.iter().enumerate() {
            let mut item = card().p_3().gap_2();
            let path = &change.path;
            let selected = review.selected.contains(path);
            let (label, color) = match change.current {
                Current::Ready => ("可恢复", GREEN),
                Current::Restored => ("已是任务前内容", DIM),
                Current::Conflict => ("当前磁盘已改变，拒绝覆盖", RED),
                Current::ReadOnly => ("仅查看", DIM),
            };
            let mut header = row();
            if change.current == Current::Ready {
                let p = path.clone();
                header = header.child(
                    click(cx, format!("snapshot-select-{n}"), move |s, _, _| {
                        let r = s.snapshot.as_mut().context("没有快照")?;
                        if !r.selected.remove(&p) {
                            r.selected.insert(p.clone());
                        }
                        Ok(())
                    })
                    .p_1()
                    .border_1()
                    .border_color(rgb(LINE))
                    .when(selected, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
                    .child(icon(if selected { I::Check } else { I::Plus })),
                );
            }
            header = header
                .child(icon(I::File))
                .child(
                    text(path.display().to_string())
                        .truncate()
                        .min_w_0()
                        .flex_1(),
                )
                .child(pill(change.kind()));
            if let Some((add, del)) = change.counts {
                header = header
                    .child(text(format!("+{add}")).text_color(rgb(GREEN)))
                    .child(text(format!("-{del}")).text_color(rgb(RED)));
            }
            item = item
                .child(header)
                .child(text(label).text_size(px(12.)).text_color(rgb(color)));
            let p = path.clone();
            let expanded = review.patch_path.as_ref() == Some(path);
            let mut actions = row().child(
                click(cx, format!("snapshot-patch-{n}"), move |s, _, _| {
                    s.show_change_patch(&p)
                })
                .p_1()
                .text_color(rgb(BLUE))
                .child(if expanded {
                    "收起差异"
                } else {
                    "查看差异"
                })
                .child(icon(I::ArrowRight)),
            );
            if change.before.text().is_some() {
                let p = path.clone();
                actions = actions.child(
                    click(cx, format!("snapshot-copy-{n}"), move |s, _, cx| {
                        let old = s
                            .snapshot
                            .as_ref()
                            .context("没有快照")?
                            .changes
                            .iter()
                            .find(|c| c.path == p)
                            .context("找不到文件")?
                            .before
                            .text()
                            .context("未记录文本")?;
                        cx.write_to_clipboard(ClipboardItem::new_string(old.to_owned()));
                        s.info("已复制任务开始前的文本");
                        Ok(())
                    })
                    .p_1()
                    .text_color(rgb(BLUE))
                    .child("复制历史内容"),
                );
            }
            if change.current == Current::Ready {
                let p = path.clone();
                actions = actions.child(spacer()).child(
                    click(cx, format!("snapshot-restore-{n}"), move |s, _, _| {
                        s.confirm_recovery(vec![p.clone()])
                    })
                    .p_1()
                    .text_color(rgb(RED))
                    .child("恢复此文件")
                    .child(icon(I::Undo2)),
                );
            }
            item = item.child(actions);
            if expanded {
                if review.patch.is_empty() {
                    item = item.child(hint("正在生成差异…"));
                } else {
                    item = item.child(col().gap_0().children(review.patch.lines().map(|line| {
                        let (fg, bg) = match line.chars().next() {
                            Some('+') => (GREEN, 0xebfaf3),
                            Some('-') => (RED, 0xffeff0),
                            Some('@') => (BLUE, TINT),
                            _ => (INK, 0xffffff),
                        };
                        mono(line).px_2().bg(rgb(bg)).text_color(rgb(fg))
                    })));
                }
            }
            d = d.child(item);
        }
        d
    }
}
