// Native GPUI task-change review, with explicit confirmation for verified
// single-file and batch recovery. The engine is independent of the UI.
mod diff;
mod history;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod native_revision_test;
mod navigation;
mod snapshot;
use super::*;
use diff::{CodeLine, DiffPreview, DiffRow, Mark, visible_cell};
pub use history::HistoryView;
pub(super) use navigation::{verified_document, verify_editor};
pub use snapshot::Snapshot;
pub(crate) use snapshot::storage as snapshot_storage;
use snapshot::{Change, Current, ReviewData, RevisionDirection, State};
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use uuid::Uuid;

const FILE_PAGE_SIZE: usize = 80;
const DIFF_PAGE_SIZE: usize = 220;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChangeFilter {
    All,
    Added,
    Modified,
    Removed,
    Other,
}
impl ChangeFilter {
    fn matches(self, change: &Change) -> bool {
        match self {
            Self::All => true,
            Self::Added => matches!(
                (&change.before, &change.after),
                (State::Missing, State::Text { .. })
            ),
            Self::Modified => matches!(
                (&change.before, &change.after),
                (State::Text { .. }, State::Text { .. })
            ),
            Self::Removed => matches!(
                (&change.before, &change.after),
                (State::Text { .. }, State::Missing)
            ),
            Self::Other => !change.before.restorable() || !change.after.restorable(),
        }
    }
}

#[derive(Clone)]
struct DiffSource {
    review: Uuid,
    patch: Uuid,
    path: PathBuf,
}
#[derive(Clone, Copy)]
enum DiffLocation {
    Row { split: bool, index: usize },
    FirstNearby,
}
impl DiffLocation {
    fn line(self, preview: &DiffPreview) -> Option<usize> {
        match self {
            Self::Row { split, index } => preview.new_line_at(split, index),
            Self::FirstNearby => preview.first_new_line,
        }
    }
}
#[derive(Clone)]
struct DiffJump {
    source: DiffSource,
    location: DiffLocation,
    line: usize,
}
impl DiffSource {
    fn jump(&self, preview: &DiffPreview, location: DiffLocation) -> Option<DiffJump> {
        Some(DiffJump {
            source: self.clone(),
            location,
            line: location.line(preview)?,
        })
    }
}
impl DiffJump {
    fn id(&self) -> String {
        let index = match self.location {
            DiffLocation::Row { split, index } => format!("{split}-{index}"),
            DiffLocation::FirstNearby => "first".into(),
        };
        format!("diff-jump-{}-{index}", self.source.patch)
    }
}
fn line_gutter(number: String, gutter: u32, jump: Option<DiffJump>, cx: &C) -> AnyElement {
    let cell = mono(number)
        .text_size(px(11.))
        .text_right()
        .w(px(45.))
        .h_full()
        .flex_shrink_0()
        .pr_2()
        .bg(rgb(gutter));
    if let Some(jump) = jump {
        click(cx, jump.id(), move |s, w, cx| {
            s.open_diff_jump(&jump, w, cx)
        })
        .flex_shrink_0()
        .child(cell.text_color(rgb(BLUE)).underline())
        .into_any_element()
    } else {
        cell.text_color(rgb(DIM)).into_any_element()
    }
}
fn diff_cell(
    line: Option<&CodeLine>,
    left: bool,
    wrap: bool,
    jump: Option<DiffJump>,
    cx: &C,
) -> Div {
    let (number, sign, content, no_newline, fg, bg, gutter) = match line {
        Some(line) => {
            let (sign, fg, bg, gutter) = match line.mark {
                Mark::Removed => ("-", RED, 0xffeff0, 0xffdfe2),
                Mark::Added => ("+", GREEN, 0xeaf8ee, 0xd3f4df),
                Mark::Context => (" ", INK, 0xffffff, GRAY),
            };
            (
                line.number.to_string(),
                sign,
                visible_cell(&line.text),
                line.no_newline,
                fg,
                bg,
                gutter,
            )
        }
        None => (
            String::new(),
            " ",
            String::new(),
            false,
            DIM,
            0xf7f8fa,
            0xf0f2f5,
        ),
    };
    row()
        .gap_0()
        .items_start()
        .flex_1()
        .min_w_0()
        .min_h(px(23.))
        .bg(rgb(bg))
        .when(left, |d| d.border_r_1().border_color(rgb(LINE)))
        .child(line_gutter(number, gutter, jump, cx))
        .child(
            mono(sign)
                .w(px(16.))
                .flex_shrink_0()
                .text_center()
                .text_color(rgb(fg)),
        )
        .child(
            mono(content)
                .min_w_0()
                .flex_1()
                .pr_2()
                .text_color(rgb(fg))
                .when(wrap, |d| d.whitespace_normal().line_clamp(8))
                .when(!wrap, |d| d.truncate()),
        )
        .when(no_newline, |d| {
            d.child(hint("无换行").text_size(px(10.)).pr_1().flex_shrink_0())
        })
}

fn split_diff(
    preview: &DiffPreview,
    page: usize,
    wrap: bool,
    source: Option<&DiffSource>,
    cx: &C,
) -> Div {
    let mut panel = col().gap_0().min_w_0().border_1().border_color(rgb(LINE));
    panel = panel.child(
        row()
            .gap_0()
            .bg(rgb(GRAY))
            .child(
                title("旧 · 任务开始前")
                    .text_size(px(13.))
                    .flex_1()
                    .min_w_0()
                    .px_3()
                    .py_2()
                    .border_r_1()
                    .border_color(rgb(LINE)),
            )
            .child(
                title("新 · 对照版本")
                    .text_size(px(13.))
                    .flex_1()
                    .min_w_0()
                    .px_3()
                    .py_2(),
            ),
    );
    let start = page * DIFF_PAGE_SIZE;
    if start > 0 && !matches!(preview.rows.get(start), Some(DiffRow::Hunk(_))) {
        if let Some(DiffRow::Hunk(header)) = preview.rows[..start]
            .iter()
            .rev()
            .find(|r| matches!(r, DiffRow::Hunk(_)))
        {
            panel = panel.child(
                mono(format!("续 {header}"))
                    .px_2()
                    .py_1()
                    .bg(rgb(TINT))
                    .text_color(rgb(BLUE))
                    .truncate(),
            );
        }
    }
    for (index, line) in preview
        .rows
        .iter()
        .enumerate()
        .skip(start)
        .take(DIFF_PAGE_SIZE)
    {
        panel = panel.child(match line {
            DiffRow::Hunk(header) => mono(header)
                .px_2()
                .py_1()
                .bg(rgb(TINT))
                .text_color(rgb(BLUE))
                .truncate(),
            DiffRow::Notice(note) => hint(note).px_2().py_2().bg(rgb(GRAY)),
            DiffRow::Pair { old, new } => row()
                .gap_0()
                .min_w_0()
                .map(|mut d| {
                    d.style().align_items = Some(AlignItems::Stretch);
                    d
                })
                .child(diff_cell(old.as_ref(), true, wrap, None, cx))
                .child(diff_cell(
                    new.as_ref(),
                    false,
                    wrap,
                    source.and_then(|s| s.jump(preview, DiffLocation::Row { split: true, index })),
                    cx,
                )),
        });
    }
    panel
}

fn unified_diff(
    preview: &DiffPreview,
    page: usize,
    wrap: bool,
    source: Option<&DiffSource>,
    cx: &C,
) -> Div {
    col()
        .gap_0()
        .min_w_0()
        .border_1()
        .border_color(rgb(LINE))
        .children(
            preview
                .unified
                .split_terminator('\n')
                .enumerate()
                .skip(page * DIFF_PAGE_SIZE)
                .take(DIFF_PAGE_SIZE)
                .map(|(index, line)| {
                    let (fg, bg) = match line.chars().next() {
                        Some('+') => (GREEN, 0xeaf8ee),
                        Some('-') => (RED, 0xffeff0),
                        Some('@') => (BLUE, TINT),
                        _ => (INK, 0xffffff),
                    };
                    let number = preview
                        .new_line_at(false, index)
                        .map(|n| n.to_string())
                        .unwrap_or_default();
                    let jump = source.and_then(|s| {
                        s.jump(
                            preview,
                            DiffLocation::Row {
                                split: false,
                                index,
                            },
                        )
                    });
                    row()
                        .gap_0()
                        .items_start()
                        .min_w_0()
                        .bg(rgb(bg))
                        .child(line_gutter(number, GRAY, jump, cx))
                        .child(
                            mono(visible_cell(line))
                                .px_2()
                                .min_w_0()
                                .flex_1()
                                .text_color(rgb(fg))
                                .when(wrap, |d| d.whitespace_normal().line_clamp(8))
                                .when(!wrap, |d| d.truncate()),
                        )
                }),
        )
}

#[derive(Clone)]
struct RevisionConfirm {
    paths: Vec<PathBuf>,
    direction: RevisionDirection,
}

pub struct Review {
    pub data: ReviewData,
    request: Uuid,
    loading: bool,
    load_error: Option<String>,
    selected: BTreeSet<PathBuf>,
    patch_path: Option<PathBuf>,
    patch_request: Option<Uuid>,
    patch: Option<DiffPreview>,
    patch_error: Option<String>,
    split: bool,
    wrap_lines: bool,
    diff_page: usize,
    filter: ChangeFilter,
    file_page: usize,
    confirm: Option<RevisionConfirm>,
}
impl std::ops::Deref for Review {
    type Target = ReviewData;
    fn deref(&self) -> &Self::Target {
        &self.data
    }
}
impl Review {
    fn new(data: ReviewData, request: Uuid) -> Self {
        Self {
            data,
            request,
            loading: false,
            load_error: None,
            selected: BTreeSet::new(),
            patch_path: None,
            patch_request: None,
            patch: None,
            patch_error: None,
            split: true,
            wrap_lines: false,
            diff_page: 0,
            filter: ChangeFilter::All,
            file_page: 0,
            confirm: None,
        }
    }
    fn loading(root: PathBuf, id: String, request: Uuid, message: &str) -> Self {
        let mut review = Self::new(
            ReviewData::loading(root, id, home().join("snapshots"), message.into()),
            request,
        );
        review.loading = true;
        review
    }
}

impl Studio {
    pub fn show_snapshot(&mut self, i: usize, j: usize) -> Result<()> {
        let session = self.store.sessions.get(i).context("没有会话")?;
        ensure!(
            !session.deleted && session.project == self.project,
            "请先打开此会话的项目"
        );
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
        ensure!(
            !self.project_io_busy(&self.project),
            "项目正在处理快照，请等待"
        );
        ensure!(
            self.snapshot_origin(&id).is_some(),
            "此快照不再关联当前项目的会话"
        );
        ensure!(Uuid::parse_str(&id).is_ok(), "无效的快照引用");
        let root = self.project.clone();
        let request = Uuid::new_v4();
        self.snapshot = Some(Review::loading(
            root.clone(),
            id.clone(),
            request,
            "正在读取任务快照…",
        ));
        self.page = Timeline;
        let worker_id = id.clone();
        self.job(
            move || {
                Ok(catch_unwind(AssertUnwindSafe(|| {
                    ReviewData::load(&root, &home().join("snapshots"), &worker_id)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("读取快照任务异常终止"))))
            },
            move |s, result| {
                // A different turn/project may have been opened while this
                // worker was running. Never replace a newer review.
                if !s
                    .snapshot
                    .as_ref()
                    .is_some_and(|r| r.request == request && r.project == s.project)
                {
                    return;
                }
                if s.snapshot_origin(&id).is_none() {
                    // The association was removed while reading. Do not
                    // expose a late review after the owner removed its record.
                    s.snapshot = None;
                    return;
                }
                match result {
                    Ok(data) => s.snapshot = Some(Review::new(data, request)),
                    Err(error) => {
                        if let Some(review) = s.snapshot.as_mut() {
                            review.loading = false;
                            review.load_error = Some(format!("{error:#}"));
                        }
                    }
                }
            },
        );
        Ok(())
    }
    fn show_change_patch(&mut self, path: &Path) -> Result<()> {
        let review = self.snapshot.as_mut().context("没有快照")?;
        if review.patch_path.as_deref() == Some(path) {
            review.patch_path = None;
            review.patch_request = None;
            review.patch = None;
            review.patch_error = None;
            return Ok(());
        }
        let change = review
            .changes
            .iter()
            .find(|c| c.path == path)
            .context("没有此文件")?
            .clone();
        let request = review.request;
        let patch_request = Uuid::new_v4();
        let path = path.to_owned();
        review.patch_path = Some(path.clone());
        review.patch_request = Some(patch_request);
        review.patch = None;
        review.patch_error = None;
        review.diff_page = 0;
        self.job(
            move || {
                Ok(catch_unwind(AssertUnwindSafe(|| {
                    snapshot::patch(&change).map(DiffPreview::new)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("差异生成任务异常终止"))))
            },
            move |s, result| {
                if let Some(review) = s.snapshot.as_mut() {
                    if review.request == request
                        && review.patch_path.as_ref() == Some(&path)
                        && review.patch_request == Some(patch_request)
                    {
                        match result {
                            Ok(preview) => review.patch = Some(preview),
                            Err(error) => review.patch_error = Some(format!("{error:#}")),
                        }
                    }
                }
            },
        );
        Ok(())
    }

    fn open_review_file(&mut self, path: &Path, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(!self.project_io_busy(&self.project), "等待项目后台操作完成");
        let review = self.snapshot.as_ref().context("没有快照")?;
        ensure!(review.project == self.project, "项目已切换");
        let change = review
            .changes
            .iter()
            .find(|c| c.path == path)
            .context("找不到关联文件")?;
        ensure!(
            change.before.text().is_some() || change.after.text().is_some(),
            "此文件没有可浏览的文本记录"
        );
        // Ordinary current-file navigation intentionally makes no historical
        // line claim; a modified buffer remains available without replacement.
        self.open_file(path, 0, w, cx)?;
        self.enter_directory(path.parent().unwrap_or(Path::new("")).to_owned(), w, cx)
    }

    fn open_diff_jump(&mut self, jump: &DiffJump, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.page == Timeline, "代码审查已关闭，请重新选择");
        let review = self.snapshot.as_ref().context("没有快照")?;
        ensure!(
            review.project == self.project
                && review.request == jump.source.review
                && review.patch_request == Some(jump.source.patch)
                && review.patch_path.as_ref() == Some(&jump.source.path),
            "快照或差异已改变，请重新选择"
        );
        let preview = review.patch.as_ref().context("差异还未加载")?;
        ensure!(
            jump.location.line(preview) == Some(jump.line),
            "差异行已改变，请重新选择"
        );
        let expected = review.navigation_text(&jump.source.path)?.to_owned();
        self.open_verified_review_line(&jump.source.path, &expected, jump.line, w, cx)?;
        self.enter_directory(
            jump.source
                .path
                .parent()
                .unwrap_or(Path::new(""))
                .to_owned(),
            w,
            cx,
        )
    }

    fn snapshot_origin(&self, id: &str) -> Option<(usize, usize)> {
        self.store
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.deleted && s.project == self.project)
            .find_map(|(i, s)| {
                s.messages
                    .iter()
                    .position(|m| m.snapshot.as_deref() == Some(id))
                    .map(|j| (i, j))
            })
    }

    /// Navigable history remains useful when a persisted snapshot was pruned
    /// or corrupt. Listing reads only bounded message-reference metadata, not
    /// the underlying snapshot or live worktree.
    pub fn start_snapshot_history(&mut self) -> Result<()> {
        self.snapshot_history = None;
        self.show_snapshot_history()
    }

    pub fn show_snapshot_history(&mut self) -> Result<()> {
        ensure!(self.project.is_dir(), "请先打开一个本地项目");
        self.snapshot = None;
        let active = HistoryView::current_index(&self.store.sessions, &self.project, self.session);
        if !self
            .snapshot_history
            .as_ref()
            .is_some_and(|h| h.project == self.project && h.current_session == active)
        {
            self.snapshot_history = Some(HistoryView::collect(
                &self.store.sessions,
                &self.project,
                self.session,
                true,
            ));
        }
        Ok(())
    }

    fn refresh_snapshot_history(&mut self, all_sessions: bool, generation: Uuid) -> Result<()> {
        ensure!(
            self.page == Timeline
                && self.snapshot.is_none()
                && self
                    .snapshot_history
                    .as_ref()
                    .is_some_and(|h| { h.project == self.project && h.generation == generation }),
            "快照历史已切换，请重新打开"
        );
        self.snapshot_history = Some(HistoryView::collect(
            &self.store.sessions,
            &self.project,
            self.session,
            all_sessions,
        ));
        Ok(())
    }

    fn select_snapshot_reference(
        &mut self,
        reference: &history::Reference,
        generation: Uuid,
    ) -> Result<()> {
        ensure!(
            self.page == Timeline
                && self.snapshot.is_none()
                && self.snapshot_history.as_ref().is_some_and(|h| {
                    h.project == self.project
                        && h.generation == generation
                        && h.visible().any(|listed| listed == reference)
                }),
            "快照历史已切换，请重新打开"
        );
        let id = reference.resolve(&self.store.sessions, &self.project)?;
        self.open_snapshot(id)
    }

    fn turn_history(&self, history: &HistoryView, cx: &C) -> Div {
        let generation = history.generation;
        let all_sessions = history.all_sessions;
        let mut panel = card().p_3().gap_2().child(
            row().flex_wrap()
                .child(
                    group()
                        .when(history.current_session.is_some(), |d| {
                            d.child(tab(cx, "本会话", !all_sessions, move |s, _, _| {
                                s.refresh_snapshot_history(false, generation)
                            }))
                        })
                        .child(tab(cx, "项目内会话", all_sessions, move |s, _, _| {
                            s.refresh_snapshot_history(true, generation)
                        })),
                )
                .child(spacer())
                .child(btn(cx, "刷新历史", I::Redo2, move |s, _, _| {
                    s.refresh_snapshot_history(all_sessions, generation)
                })),
        )
        .child(hint("仅列出当前项目保存的消息快照引用；点击一条记录后单独核验快照、查看差异。引用不等于存在、完整或可恢复。"))
        .child(hint(format!("已收录 {} 条引用 · 按消息本地时间倒序（同一分钟按记录顺序）", history.rows.len())));
        if history.limited {
            panel = panel.child(hint("达到有界扫描上限；此列表不是全部历史。可切换到本会话缩小范围。旧快照可能已由存储策略清理。"));
        }
        if history.rows.is_empty() {
            return panel.child(hint("此范围内没有找到快照引用。"));
        }
        for (offset, reference) in history.visible().enumerate() {
            let caption = col()
                .min_w_0()
                .flex_1()
                .child(
                    text(format!(
                        "{} · 消息 #{}",
                        reference.title,
                        reference.message_index + 1
                    ))
                    .truncate(),
                )
                .child(
                    hint(format!(
                        "{} · {}",
                        reference.time,
                        if reference.valid_id() {
                            "待打开核验"
                        } else {
                            "无效引用，不可打开"
                        }
                    ))
                    .truncate(),
                );
            if reference.valid_id() {
                let reference = reference.clone();
                let action = click(
                    cx,
                    format!("snapshot-ref-{generation}-{offset}"),
                    move |s, _, _| s.select_snapshot_reference(&reference, generation),
                )
                .py_2()
                .px_2()
                .child(icon(I::File))
                .child(caption)
                .child(icon(I::ArrowRight));
                #[cfg(all(test, any(windows, target_os = "linux")))]
                let action = native_revision_test::mark(format!("history-ref-{offset}"), action);
                panel = panel.child(action);
            } else {
                panel = panel.child(row().py_2().px_2().child(icon(I::File)).child(caption));
            }
        }
        let page = history.page;
        let page_count = history.page_count();
        panel.child(
            row()
                .flex_wrap()
                .child(hint(format!("第 {} / {} 页", page + 1, page_count)))
                .child(spacer())
                .when(page > 0, |d| {
                    d.child(btn(cx, "上一页", I::ArrowLeft, move |s, _, _| {
                        s.history_page(generation, page, page - 1)
                    }))
                })
                .when(page + 1 < page_count, |d| {
                    d.child(btn(cx, "下一页", I::ArrowRight, move |s, _, _| {
                        s.history_page(generation, page, page + 1)
                    }))
                }),
        )
    }

    fn history_page(&mut self, generation: Uuid, current: usize, next: usize) -> Result<()> {
        ensure!(
            self.page == Timeline && self.snapshot.is_none(),
            "快照历史已关闭"
        );
        let history = self.snapshot_history.as_mut().context("没有快照历史")?;
        ensure!(
            history.project == self.project
                && history.generation == generation
                && history.page == current
                && next < history.page_count(),
            "快照历史已改变，请重新选择"
        );
        history.page = next;
        Ok(())
    }

    fn diff_panel(&self, review: &Review, cx: &C, wide: bool) -> Div {
        if let Some(error) = &review.patch_error {
            return text(error).text_color(rgb(RED));
        }
        let Some(preview) = &review.patch else {
            return hint("正在生成差异…");
        };
        let source = review
            .patch_path
            .as_ref()
            .zip(review.patch_request)
            .filter(|(path, _)| review.can_locate(path))
            .map(|(path, patch)| DiffSource {
                review: review.request,
                patch,
                path: path.clone(),
            });
        let split = wide && review.split && preview.aligned;
        let len = if split {
            preview.rows.len()
        } else {
            preview.unified.split_terminator('\n').count()
        };
        let pages = len.div_ceil(DIFF_PAGE_SIZE).max(1);
        let page = review.diff_page.min(pages - 1);
        let mut controls = row().flex_wrap();
        if wide && preview.aligned {
            controls = controls.child(
                group()
                    .child(tab(cx, "左右对照", review.split, |s, _, _| {
                        let r = s.snapshot.as_mut().context("没有快照")?;
                        r.split = true;
                        r.diff_page = 0;
                        Ok(())
                    }))
                    .child(tab(cx, "统一差异", !review.split, |s, _, _| {
                        let r = s.snapshot.as_mut().context("没有快照")?;
                        r.split = false;
                        r.diff_page = 0;
                        Ok(())
                    })),
            );
        } else if !wide && preview.aligned {
            controls = controls.child(hint("窗口较窄，自动使用统一差异；放大后可左右对照。"));
        } else if !preview.aligned {
            controls = controls.child(hint("此记录无可对齐的完整文本区段，显示统一差异。"));
        }
        controls = controls
            .child(
                click(cx, "snapshot-wrap-lines", |s, _, _| {
                    let r = s.snapshot.as_mut().context("没有快照")?;
                    r.wrap_lines = !r.wrap_lines;
                    Ok(())
                })
                .px_2()
                .py_1()
                .text_color(rgb(BLUE))
                .child(if review.wrap_lines {
                    "关闭换行"
                } else {
                    "显示长行"
                }),
            )
            .child(spacer())
            .child(
                click(cx, "snapshot-copy-diff", |s, _, cx| {
                    let preview = s
                        .snapshot
                        .as_ref()
                        .context("没有快照")?
                        .patch
                        .as_ref()
                        .context("没有差异")?;
                    cx.write_to_clipboard(ClipboardItem::new_string(preview.unified.clone()));
                    s.info("已复制当前差异（显示上限内）");
                    Ok(())
                })
                .px_2()
                .py_1()
                .text_color(rgb(BLUE))
                .child("复制差异"),
            );
        if let Some(jump) = source
            .as_ref()
            .and_then(|s| s.jump(preview, DiffLocation::FirstNearby))
        {
            controls = controls.child(
                click(cx, jump.id(), move |s, w, cx| {
                    s.open_diff_jump(&jump, w, cx)
                })
                .p_1()
                .text_color(rgb(BLUE))
                .child("定位首处变更附近"),
            );
        }
        let mut panel = col().gap_2().min_w_0().child(controls);
        if source.is_some() && preview.aligned {
            panel = panel.child(hint("点击蓝色新侧行号定位当前文件；仅磁盘及编辑标签仍与差异新版本一致时跳转，不覆盖草稿。"));
        } else if preview.aligned {
            panel = panel.child(hint(
                "此记录只读、已恢复或存在冲突；历史行号仅供查看，可打开当前文件。",
            ));
        }
        panel = panel.child(if split {
            split_diff(preview, page, review.wrap_lines, source.as_ref(), cx)
        } else {
            unified_diff(preview, page, review.wrap_lines, source.as_ref(), cx)
        });
        panel = panel.child(hint(
            "单行最多显示 512 字符；长行可换行查看或复制有界差异。恢复仍使用完整快照。",
        ));
        if pages > 1 {
            panel = panel.child(
                row()
                    .when(page > 0, |d| {
                        d.child(btn(cx, "上一段", I::ArrowLeft, move |s, _, _| {
                            s.snapshot.as_mut().context("没有快照")?.diff_page = page - 1;
                            Ok(())
                        }))
                    })
                    .child(hint(format!("第 {} / {} 段", page + 1, pages)))
                    .when(page + 1 < pages, |d| {
                        d.child(btn(cx, "下一段", I::ArrowRight, move |s, _, _| {
                            s.snapshot.as_mut().context("没有快照")?.diff_page = page + 1;
                            Ok(())
                        }))
                    }),
            );
        }
        panel
    }
    fn confirm_revision(
        &mut self,
        paths: Vec<PathBuf>,
        direction: RevisionDirection,
        request: Uuid,
    ) -> Result<()> {
        ensure!(self.save_enabled, "本地历史只读，不能应用快照版本");
        ensure!(
            !self.project_io_busy(&self.project),
            "项目正在处理快照，请等待"
        );
        let review = self.snapshot.as_ref().context("没有快照")?;
        ensure!(
            review.completed
                && !review.loading
                && review.project == self.project
                && review.request == request
                && !paths.is_empty(),
            "快照已切换或没有可应用的版本"
        );
        ensure!(
            self.snapshot_origin(&review.id).is_some(),
            "此快照不再关联当前项目的会话"
        );
        ensure!(
            paths.iter().all(|path| review
                .changes
                .iter()
                .any(|c| &c.path == path && direction.eligible(c.current))),
            "请选择当前磁盘没有冲突的改动"
        );
        // Reapply is deliberately one file at a time: it is a new explicit
        // write of the recorded task result, not a replay of the task.
        ensure!(
            direction != RevisionDirection::Reapply || paths.len() == 1,
            "每次仅可重新应用一个文件，请逐项审查"
        );
        self.snapshot.as_mut().context("没有快照")?.confirm =
            Some(RevisionConfirm { paths, direction });
        Ok(())
    }
    fn apply_revision(&mut self, request: Uuid, cx: &mut C) -> Result<()> {
        ensure!(self.save_enabled, "本地历史只读，不能应用快照版本");
        self.check_doc(cx)?;
        let root = self.project.clone();
        let overlaps = |project: &Path| project.starts_with(&root) || root.starts_with(project);
        ensure!(!self.project_io_busy(&root), "项目正在处理快照，请等待");
        ensure!(
            !self.pending_snapshots.keys().any(|i| self
                .store
                .sessions
                .get(*i)
                .is_some_and(|s| overlaps(&s.project))),
            "请等待任务快照结算完成"
        );
        ensure!(
            !self.agents.iter().any(|(i, a)| a.state.busy
                && self
                    .store
                    .sessions
                    .get(*i)
                    .is_some_and(|s| overlaps(&s.project))),
            "请先暂停此项目的所有运行任务"
        );
        let review = self.snapshot.as_ref().context("没有快照")?;
        ensure!(
            review.project == root
                && !review.loading
                && review.request == request
                && review.completed,
            "项目或快照已切换、仍在读取或未完成"
        );
        ensure!(
            self.snapshot_origin(&review.id).is_some(),
            "此快照不再关联当前项目的会话"
        );
        let confirmation = review
            .confirm
            .as_ref()
            .context("请先确认应用快照版本")?
            .clone();
        let paths = confirmation.paths;
        let direction = confirmation.direction;
        ensure!(
            paths.iter().all(|path| review
                .changes
                .iter()
                .any(|c| &c.path == path && direction.eligible(c.current))),
            "文件状态已变化，请重新审查"
        );
        let id = review.id.clone();
        let request = Uuid::new_v4();
        // Reserve the overlapping project before launching any disk writes.
        // Root's gate also protects accepted prompts and local write actions.
        let ticket = self.begin_project_io(
            &root,
            match direction {
                RevisionDirection::Restore => "恢复快照",
                RevisionDirection::Reapply => "重新应用快照",
            },
        )?;
        let Some(mut review) = self.snapshot.take() else {
            self.end_project_io(&root, ticket);
            anyhow::bail!("快照已关闭");
        };
        review.confirm = None;
        self.snapshot = Some(Review::loading(
            root.clone(),
            id.clone(),
            request,
            &format!("正在验证并{}文件…", direction.label()),
        ));
        let worker_root = root.clone();
        let count = paths.len();
        self.job(
            move || {
                // Always return the reservation's result, including panic,
                // so the view releases the barrier on every worker outcome.
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    let backup = home().join("snapshot-recovery");
                    match direction {
                        RevisionDirection::Restore => {
                            snapshot::recover(&review.data, &paths, &backup)
                        }
                        RevisionDirection::Reapply => {
                            snapshot::reapply(&review.data, &paths, &backup)
                        }
                    }
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("快照写入任务异常终止，请检查恢复备份")));
                let refreshed = catch_unwind(AssertUnwindSafe(|| {
                    ReviewData::load(&worker_root, &home().join("snapshots"), &id)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("恢复后刷新快照失败")));
                review.request = request;
                review.selected.clear();
                review.patch = None;
                review.patch_path = None;
                review.patch_request = None;
                review.patch_error = None;
                review.diff_page = 0;
                match refreshed {
                    Ok(data) => {
                        review.data = data;
                        review.loading = false;
                        review.load_error = None;
                    }
                    Err(error) => {
                        review.data.completed = false;
                        review.loading = false;
                        review.load_error = Some(format!("恢复后刷新失败：{error:#}"));
                    }
                }
                Ok((review, outcome))
            },
            move |s, (review, outcome)| {
                s.end_project_io(&root, ticket);
                if s.snapshot
                    .as_ref()
                    .is_some_and(|r| r.request == request && r.project == s.project)
                {
                    s.snapshot = Some(review);
                }
                // The user can navigate/type during a worker. Do not clear a
                // potentially newer editor draft. Document::save checks the
                // original disk bytes and rejects stale overwrites.
                match outcome {
                    Ok(backup) => s.info(format!(
                        "已{} {count} 个文件，操作前备份：{}。如原文件仍在编辑器中，请重新打开。",
                        direction.label(),
                        backup.display()
                    )),
                    Err(error) => s.report(Err(error)),
                }
            },
        );
        Ok(())
    }
    pub fn timeline(&self, w: &Window, cx: &C) -> Stateful<Div> {
        // Same content-area calculation as the workbench; timeline has no right sidebar.
        let viewport = f32::from(w.viewport_size().width);
        let sidebar = if self.collapsed {
            64.
        } else {
            self.store
                .layout
                .left_width
                .min((viewport - 580.).max(190.))
        };
        let wide = viewport - sidebar - 40. >= 680.;
        let mut heading = row()
            .flex_wrap()
            .child(title("代码改动与任务快照"))
            .child(spacer());
        if self.snapshot.is_some() {
            let back = btn(cx, "快照历史", I::ArrowLeft, |s, _, _| {
                s.show_snapshot_history()
            });
            #[cfg(all(test, any(windows, target_os = "linux")))]
            let back = native_revision_test::mark("history-back".into(), back);
            heading = heading.child(back);
        }
        let mut d =
            scroll_list("timeline").child(heading.child(jump(cx, "返回对话", I::ArrowLeft, Chat)));
        let Some(review) = &self.snapshot else {
            if let Some(history) = self
                .snapshot_history
                .as_ref()
                .filter(|h| h.project == self.project)
            {
                return d.child(self.turn_history(history, cx));
            }
            return d.child(btn(cx, "查看快照历史", I::File, |s, _, _| {
                s.show_snapshot_history()
            }));
        };
        if review.loading {
            return d.child(hint(&review.notice));
        }
        if let Some(error) = &review.load_error {
            return d.child(
                card()
                    .p_3()
                    .child(text(error).text_color(rgb(RED)))
                    .child(btn(cx, "重新读取快照", I::Redo2, |s, _, _| {
                        let id = s.snapshot.as_ref().context("没有快照")?.id.clone();
                        s.open_snapshot(id)
                    })),
            );
        }
        if self.snapshot_origin(&review.id).is_none() {
            return d.child(hint("该快照已不再关联当前项目的会话。"));
        }
        let request = review.request;
        let mut source_label = None;
        if let Some((i, j)) = self.snapshot_origin(&review.id) {
            let session = &self.store.sessions[i];
            let message = &session.messages[j];
            source_label = Some(format!("{} · {}", session.title, message.time));
        }
        let mut source_row = row().flex_wrap();
        if let Some(label) = source_label {
            source_row = source_row.child(hint(label).min_w_0().flex_1().truncate());
        }
        d = d.child(source_row.child(spacer()));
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
                        .child(title(format!("{files} 项已观察到的变更")))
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
                .when(self.save_enabled && review.completed && ready > 0, |d| {
                    d.child(
                        row()
                            .child(btn(
                                cx,
                                "全选可恢复（全部）",
                                I::Check,
                                |s, _, _| {
                                    let r = s.snapshot.as_mut().context("没有快照")?;
                                    r.selected = r
                                        .changes
                                        .iter()
                                        .filter(|c| c.current == Current::Ready)
                                        .map(|c| c.path.clone())
                                        .collect();
                                    Ok(())
                                },
                            ))
                            .child(btn(cx, "清除选择", I::Close, |s, _, _| {
                                s.snapshot.as_mut().context("没有快照")?.selected.clear();
                                Ok(())
                            })),
                    )
                    .child(
                        row()
                            .when(!review.selected.is_empty(), |d| {
                                d.child(primary_btn(
                                    cx,
                                    format!("恢复所选 ({})", review.selected.len()),
                                    I::Undo2,
                                    move |s, _, _| {
                                        let paths = s
                                            .snapshot
                                            .as_ref()
                                            .context("没有快照")?
                                            .selected
                                            .iter()
                                            .cloned()
                                            .collect();
                                        s.confirm_revision(
                                            paths,
                                            RevisionDirection::Restore,
                                            request,
                                        )
                                    },
                                ))
                            })
                            .child(btn(
                                cx,
                                "恢复全部可恢复文件",
                                I::Undo2,
                                move |s, _, _| {
                                    let paths = s
                                        .snapshot
                                        .as_ref()
                                        .context("没有快照")?
                                        .changes
                                        .iter()
                                        .filter(|c| c.current == Current::Ready)
                                        .map(|c| c.path.clone())
                                        .collect();
                                    s.confirm_revision(paths, RevisionDirection::Restore, request)
                                },
                            )),
                    )
                }),
        );
        if let Some(confirmation) = &review.confirm {
            let paths = &confirmation.paths;
            let reapply = confirmation.direction == RevisionDirection::Reapply;
            let cancel = btn(cx, "取消", I::Close, move |s, _, _| {
                let review = s.snapshot.as_mut().context("没有快照")?;
                ensure!(review.request == request, "快照已切换");
                review.confirm = None;
                Ok(())
            });
            let confirm = primary_btn(
                cx,
                if reapply {
                    "确认重新应用"
                } else {
                    "确认恢复"
                },
                if reapply { I::Redo2 } else { I::Undo2 },
                move |s, _, cx| s.apply_revision(request, cx),
            );
            #[cfg(all(test, any(windows, target_os = "linux")))]
            let cancel = native_revision_test::mark("cancel".into(), cancel);
            #[cfg(all(test, any(windows, target_os = "linux")))]
            let confirm = native_revision_test::mark("confirm".into(), confirm);
            d = d.child(card().p_3().border_color(rgb(RED))
                .child(title(format!("确认{} {} 个文件", confirmation.direction.label(), paths.len())))
                .child(text(if reapply {
                    "将此文件替换为本轮结束时记录的版本：包括本轮新增、删除或修改。可能包含任务期间的手动改动，不会再次运行 AI 或任何命令。"
                } else {
                    "修改/删除的文件会恢复到任务开始前的内容；该任务期间新增的文件会被删除。包括任务期间可能由你手动产生的改动。"
                }))
                .child(hint(if reapply {
                    "请先核对差异，暂停此项目所有 AI 与外部程序。只在磁盘仍精确等于任务开始前版本时写入，先创建备份；后续改动不会被强制覆盖。"
                } else {
                    "请先暂停此项目的 AI 与外部程序修改。恢复会逐个核对磁盘与任务结束快照，先创建可追溯备份，再执行写入；冲突不会覆盖。"
                }))
                .children(paths.iter().take(12).map(|p| {
                    let operation = review.changes.iter().find(|c| &c.path == p).map(|c| {
                        let (current, target) = if reapply {(&c.before, &c.after)} else {(&c.after, &c.before)};
                        if matches!(target, State::Missing) {"将删除"}
                        else if matches!(current, State::Missing) {"将创建"}
                        else {"将替换"}
                    }).unwrap_or("路径");
                    hint(format!("{operation} · {}", p.display()))
                }))
                .when(paths.len() > 12, |d| d.child(hint(format!("另有 {} 项", paths.len() - 12))))
                .child(row().child(cancel).child(confirm)));
        }
        if review.changes.is_empty() {
            return d.child(hint("当前快照范围内没有发现差异"));
        }
        let mut filters = group().flex_wrap();
        for (label, filter) in [
            ("全部", ChangeFilter::All),
            ("新增", ChangeFilter::Added),
            ("修改", ChangeFilter::Modified),
            ("删除", ChangeFilter::Removed),
            ("其他", ChangeFilter::Other),
        ] {
            filters = filters.child(tab(cx, label, review.filter == filter, move |s, _, _| {
                let r = s.snapshot.as_mut().context("没有快照")?;
                r.filter = filter;
                r.file_page = 0;
                r.patch = None;
                r.patch_path = None;
                r.patch_request = None;
                r.patch_error = None;
                Ok(())
            }));
        }
        d = d.child(
            row()
                .flex_wrap()
                .child(filters)
                .child(spacer())
                .child(hint(format!(
                    "已选 {} 项（包含全部分页）",
                    review.selected.len()
                ))),
        );
        let filtered: Vec<_> = review
            .changes
            .iter()
            .enumerate()
            .filter(|(_, change)| review.filter.matches(change))
            .collect();
        if filtered.is_empty() {
            return d.child(hint("此筛选没有匹配的文件"));
        }
        let pages = filtered.len().div_ceil(FILE_PAGE_SIZE).max(1);
        let page = review.file_page.min(pages - 1);
        for (n, change) in filtered
            .into_iter()
            .skip(page * FILE_PAGE_SIZE)
            .take(FILE_PAGE_SIZE)
        {
            let mut item = card().p_3().gap_2();
            let path = &change.path;
            let selected = review.selected.contains(path);
            let (label, color) = match change.current {
                Current::Ready if self.save_enabled => ("可恢复", GREEN),
                Current::Restored if self.save_enabled => ("已是任务前内容 · 可重新应用", DIM),
                Current::Ready | Current::Restored => ("仅查看：历史只读", DIM),
                Current::Conflict => ("当前磁盘已改变，拒绝覆盖", RED),
                Current::ReadOnly if !change.before.restorable() || !change.after.restorable() => {
                    ("仅查看 · 不可恢复", DIM)
                }
                Current::ReadOnly => ("仅查看", DIM),
            };
            let mut header = row();
            if self.save_enabled && change.current == Current::Ready {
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
            if let Some(summary) = change.metadata_summary() {
                item = item.child(hint(summary));
            }
            let p = path.clone();
            let expanded = review.patch_path.as_ref() == Some(path);
            let mut actions = row().flex_wrap().child(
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
            // A deleted file cannot be opened while its recorded absence is
            // still the current disk state. Other conflicts are checked again
            // by the existing editor when the user explicitly navigates.
            if (change.after.text().is_some() || change.before.text().is_some())
                && !(matches!(change.after, State::Missing)
                    && matches!(change.current, Current::Ready | Current::ReadOnly))
                && !(matches!(change.before, State::Missing) && change.current == Current::Restored)
            {
                let p = path.clone();
                actions = actions.child(
                    click(cx, format!("snapshot-open-file-{n}"), move |s, w, cx| {
                        s.open_review_file(&p, w, cx)
                    })
                    .p_1()
                    .text_color(rgb(BLUE))
                    .child("打开当前文件")
                    .child(icon(I::ArrowRight)),
                );
            } else if change.before.restorable()
                && change.after.restorable()
                && (matches!(change.after, State::Missing)
                    || matches!(change.before, State::Missing))
            {
                actions = actions.child(hint("当前文件不存在时，可重新应用或恢复已记录版本"));
            }
            if self.save_enabled
                && (change.current == Current::Ready || change.current == Current::Restored)
            {
                let direction = if change.current == Current::Ready {
                    RevisionDirection::Restore
                } else {
                    RevisionDirection::Reapply
                };
                let p = path.clone();
                let restoring = direction == RevisionDirection::Restore;
                let action = click(
                    cx,
                    format!(
                        "snapshot-{}-{n}",
                        if restoring { "restore" } else { "reapply" }
                    ),
                    move |s, _, _| s.confirm_revision(vec![p.clone()], direction, request),
                )
                .p_1()
                .text_color(rgb(if restoring { RED } else { BLUE }))
                .child(if restoring {
                    "恢复此文件"
                } else {
                    "重新应用本轮改动"
                })
                .child(icon(if restoring { I::Undo2 } else { I::Redo2 }));
                #[cfg(all(test, any(windows, target_os = "linux")))]
                let action = native_revision_test::mark(
                    format!(
                        "{}:{}",
                        if restoring { "restore" } else { "reapply" },
                        path.display()
                    ),
                    action,
                );
                actions = actions.child(spacer()).child(action);
            }
            item = item.child(actions);
            if expanded {
                item = item.child(self.diff_panel(review, cx, wide));
            }
            d = d.child(item);
        }
        if pages > 1 {
            d = d.child(
                row()
                    .when(page > 0, |d| {
                        d.child(btn(cx, "上一页文件", I::ArrowLeft, move |s, _, _| {
                            s.snapshot.as_mut().context("没有快照")?.file_page = page - 1;
                            Ok(())
                        }))
                    })
                    .child(hint(format!("文件第 {} / {} 页", page + 1, pages)))
                    .when(page + 1 < pages, |d| {
                        d.child(btn(cx, "下一页文件", I::ArrowRight, move |s, _, _| {
                            s.snapshot.as_mut().context("没有快照")?.file_page = page + 1;
                            Ok(())
                        }))
                    }),
            );
        }
        d
    }
}
