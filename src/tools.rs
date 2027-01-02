use super::*;
#[path = "file_menu.rs"]
mod file_menu;
use file_menu::Origin;
use workspace::{
    commit_detail, compare_refs, compare_text, create_entry, diff, directory_page, find_files, git,
    push_current, search_content, terminal_key, validate_branch,
    worktrees::{self, Worktree},
};

const TERM_CELL_WIDTH: f32 = 7.82;
const TERM_LINE_HEIGHT: f32 = 18.0;

fn terminal_cell(bounds: &Bounds<Pixels>, position: Point<Pixels>, size: (u16, u16)) -> (u16, u16) {
    let row = (f32::from(position.y - bounds.origin.y) / TERM_LINE_HEIGHT)
        .floor()
        .max(0.0) as u16;
    let col = (f32::from(position.x - bounds.origin.x) / TERM_CELL_WIDTH)
        .floor()
        .max(0.0) as u16;
    (row.min(size.0 - 1), col.min(size.1 - 1))
}

impl Studio {
    fn read_tree_requests(&mut self, requests: Vec<file_tree::Request>) {
        if requests.is_empty() {
            return;
        }
        let project = self.project.clone();
        self.job_if_changed(
            move || {
                let results = requests
                    .into_iter()
                    .map(|request| {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            directory_page(&project, &request.path, request.after.as_ref())
                        }))
                        .map_err(|_| "目录读取异常中止".to_owned())
                        .and_then(|result| result.map_err(|err| format!("{err:#}")));
                        (request, result)
                    })
                    .collect::<Vec<_>>();
                Ok((project, results))
            },
            |s, (project, results)| {
                if s.project != project {
                    return false;
                }
                let mut changed = false;
                for (request, result) in results {
                    changed |= s.file_tree.complete(request, result);
                }
                let selected = s.file_tree.closest_open(&s.file_dir);
                changed |= selected != s.file_dir;
                s.file_dir = selected;
                changed | s.advance_tree_reveal()
            },
        );
    }
    pub fn refresh_tree(&mut self, all: bool) {
        let requests = self.file_tree.refresh(all);
        self.read_tree_requests(requests);
    }
    fn ensure_tree_root(&mut self) {
        if let file_tree::Expand::Request(request) = self.file_tree.expand(Path::new("")) {
            self.read_tree_requests(vec![request]);
        }
    }
    pub fn toggle_tree_dir(&mut self, path: &Path) -> Result<()> {
        self.file_reveal = None;
        if self.file_tree.expanded(path) {
            self.file_tree.collapse(path);
            self.file_dir = self.file_tree.closest_open(&self.file_dir);
            return Ok(());
        }
        match self.file_tree.expand(path) {
            file_tree::Expand::Request(request) => {
                self.file_dir = path.to_owned();
                self.read_tree_requests(vec![request]);
            }
            file_tree::Expand::AlreadyOpen => self.file_dir = path.to_owned(),
            file_tree::Expand::Hidden => anyhow::bail!("目录已不在当前树中，请刷新"),
            file_tree::Expand::Limit => anyhow::bail!("已达展开目录或深度上限，请先折叠部分目录"),
        }
        Ok(())
    }
    fn collapse_tree(&mut self) {
        self.file_reveal = None;
        self.file_tree.reset();
        self.file_dir.clear();
        self.ensure_tree_root();
    }
    pub fn index(&mut self, cx: &C) {
        let p = self.project.clone();
        let q = self.val("filter", cx).trim().to_owned();
        let content = self.content_search;
        self.file_generation = self.file_generation.wrapping_add(1);
        let generation = self.file_generation;
        self.file_loading = false;
        self.file_truncated = false;
        self.file_search_query = q.clone();
        self.file_search_content = content;
        self.files.clear();
        self.hits.clear();
        if q.is_empty() && !content {
            self.refresh_tree(true);
            return;
        }
        self.ensure_tree_root();
        if q.is_empty() {
            return;
        }
        self.file_loading = true;
        self.job(
            move || {
                let result = if content {
                    search_content(&p, &q).map(|r| (Vec::new(), r.hits, r.truncated))
                } else {
                    find_files(&p, &q).map(|r| (r.paths, Vec::new(), r.truncated))
                };
                Ok((p, generation, result))
            },
            |s, (p, generation, result)| {
                // Drop stale searches without disturbing expanded folders.
                if s.project != p || s.file_generation != generation {
                    return;
                }
                s.file_loading = false;
                match result {
                    Ok((paths, hits, truncated)) => {
                        s.files = paths;
                        s.hits = hits;
                        s.file_truncated = truncated;
                    }
                    Err(error) => s.report(Err(error)),
                }
            },
        );
    }
    fn select_creation_dir(&mut self, path: PathBuf) {
        self.file_reveal = None;
        self.file_dir = self.file_tree.closest_open(&path);
    }
    fn reveal_tree_dir(&mut self, path: PathBuf) {
        self.file_reveal = Some(path);
        self.advance_tree_reveal();
    }
    fn advance_tree_reveal(&mut self) -> bool {
        let Some(target) = self.file_reveal.clone() else {
            return false;
        };
        match self.file_tree.reveal(&target) {
            file_tree::Reveal::Request(request) => {
                self.read_tree_requests(vec![request]);
                true
            }
            file_tree::Reveal::Waiting => false,
            file_tree::Reveal::Done(path) => {
                self.file_reveal = None;
                if path != target {
                    self.info("目标目录不在当前可展开的树页内，请翻页、刷新或折叠部分目录");
                }
                self.file_dir = path;
                true
            }
        }
    }
    pub fn enter_directory(&mut self, path: PathBuf, w: &mut Window, cx: &mut C) -> Result<()> {
        self.content_search = false;
        self.set("filter", "", w, cx);
        self.index(cx);
        self.reveal_tree_dir(path);
        Ok(())
    }
    fn create_file_entry(&mut self, is_directory: bool, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(!self.git_busy, "等待 Git 操作完成");
        ensure!(!self.project_io_busy(&self.project), "等待项目快照操作完成");
        self.invalidate_project_snapshots(&self.project.clone(), "任务期间手动创建文件或目录");
        if !is_directory {
            ensure!(
                self.editor_order.len() < 16,
                "已打开 16 个标签，请先关闭一个"
            );
        }
        let name = self.val("new_path", cx);
        let path = create_entry(&self.project, &self.file_dir, &name, is_directory)?;
        self.set("new_path", "", w, cx);
        self.content_search = false;
        self.set("filter", "", w, cx);
        self.index(cx);
        if is_directory {
            self.reveal_tree_dir(path);
        } else {
            self.open_file(&path, 0, w, cx)?;
        }
        self.info("已新建，未覆盖已有文件");
        Ok(())
    }
    fn editor_field(&self, doc: &Document, w: &mut Window, cx: &mut C) -> Field {
        let lang = match doc.path.extension().and_then(|s| s.to_str()).unwrap_or("") {
            "rs" => "rust",
            "ts" => "typescript",
            "tsx" => "tsx",
            "js" => "javascript",
            "py" => "python",
            "md" => "markdown",
            "json" => "json",
            "toml" => "toml",
            "html" => "html",
            "css" => "css",
            "go" => "go",
            "cpp" => "cpp",
            "java" => "java",
            "yml" | "yaml" => "yaml",
            _ => "text",
        };
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .code_editor(lang)
                .searchable(false)
                .line_number(true)
                .default_value(doc.original.clone())
        });
        // 编辑器本身重绘还不够：父视图的标签未保存标记也需要实时更新。
        cx.subscribe_in(&field, w, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        field
    }

    fn selected_editor_text(
        &self,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<Option<(std::ops::Range<usize>, String)>> {
        let field = self.fields.get("editor").context("请先打开文件")?;
        ensure!(!composer_is_composing(field, w, cx), "请先完成输入法输入");
        field.update(cx, |state, cx| {
            let selection = gpui::EntityInputHandler::selected_text_range(state, true, w, cx)
                .context("无法读取选区")?
                .range;
            if selection.is_empty() {
                return Ok(None);
            }
            ensure!(
                selection.len() <= editor_find::MAX_QUOTE_BYTES,
                "选区超过 32 KB，请缩小选区"
            );
            let mut adjusted = None;
            let selected = gpui::EntityInputHandler::text_for_range(
                state,
                selection.clone(),
                &mut adjusted,
                w,
                cx,
            )
            .context("无法读取选区")?;
            ensure!(
                adjusted.as_ref() == Some(&selection),
                "选区已变化，请重新选择"
            );
            Ok(Some((selection, selected)))
        })
    }
    pub fn open_editor_find(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.doc.is_some(), "请先打开文件");
        if !self.editor_find.open && matches!(self.doc_view, EditorView::Edit) {
            if let Ok(Some((_, selected))) = self.selected_editor_text(w, cx) {
                if selected.len() <= 4096 && !selected.contains(['\n', '\r']) {
                    self.set("editor_query", selected, w, cx);
                }
            }
        }
        self.doc_view = EditorView::Edit;
        self.editor_find.open = true;
        self.focus_field("editor_query", w, cx);
        Ok(())
    }
    fn navigate_editor_find(&mut self, forward: bool, w: &mut Window, cx: &mut C) -> Result<()> {
        if !self.editor_find.open {
            return self.open_editor_find(w, cx);
        }
        ensure!(
            matches!(self.doc_view, EditorView::Edit),
            "请切换到编辑视图"
        );
        let field = self.fields.get("editor").context("请先打开文件")?.clone();
        ensure!(!composer_is_composing(&field, w, cx), "请先完成输入法输入");
        if composer_is_composing(&self.fields["editor_query"], w, cx) {
            return Ok(());
        }
        let query = self.val("editor_query", cx);
        use gpui_component::input::RopeExt as _;
        let state = field.read(cx);
        let position = self
            .editor_find
            .with_matches(state.text(), &query, |ranges| {
                editor_find::step(ranges, state.cursor(), forward)
                    .map(|i| state.text().offset_to_position(ranges[i].start))
            })?;
        if let Some(position) = position {
            let keep_query = self.fields["editor_query"]
                .read(cx)
                .focus_handle(cx)
                .is_focused(w);
            field.update(cx, |f, cx| f.set_cursor_position(position, w, cx));
            if keep_query {
                self.focus_field("editor_query", w, cx);
            }
        } else {
            self.info("当前草稿没有匹配内容");
        }
        Ok(())
    }
    fn replace_editor_find(&mut self, all: bool, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(
            self.editor_find.open && matches!(self.doc_view, EditorView::Edit),
            "请打开当前文件查找"
        );
        let field = self.fields.get("editor").context("请先打开文件")?.clone();
        ensure!(!composer_is_composing(&field, w, cx), "请先完成输入法输入");
        ensure!(
            !composer_is_composing(&self.fields["editor_query"], w, cx)
                && !composer_is_composing(&self.fields["editor_replace"], w, cx),
            "请先完成输入法输入"
        );
        let query = self.val("editor_query", cx);
        let replacement = self.val("editor_replace", cx);
        let state = field.read(cx);
        let text = state.value().to_string();
        let edit =
            self.editor_find
                .with_matches(state.text(), &query, |ranges| -> Result<_> {
                    ensure!(!ranges.is_empty(), "没有匹配内容");
                    if all {
                        let next = editor_find::replaced(&text, ranges, &replacement)?;
                        Ok((0..text.len(), next, ranges.len()))
                    } else {
                        let i = editor_find::current(ranges, state.cursor())
                            .context("请先定位要替换的命中")?;
                        let range = ranges[i].clone();
                        // Validate file length and all UTF-8 boundaries before applying the range.
                        ensure!(
                            text.len() - range.len() + replacement.len()
                                <= editor_find::MAX_DRAFT_BYTES,
                            "替换后草稿超过 2 MB"
                        );
                        ensure!(!replacement.contains('\0'), "替换文字不能含 NUL");
                        Ok((range, replacement.clone(), 1))
                    }
                })??;
        let (range, replacement, count) = edit;
        if text[range.clone()] != replacement {
            let range = editor_find::utf16_range(&text, range)?;
            // One real input edit, with a single undo record. Never set_value or save.
            field.update(cx, |state, cx| {
                gpui::EntityInputHandler::replace_text_in_range(
                    state,
                    Some(range),
                    &replacement,
                    w,
                    cx,
                );
                state.focus(w, cx);
            });
        }
        self.info(format!("已替换 {count} 处；仅修改当前草稿，未写入磁盘"));
        Ok(())
    }
    fn editor_find_bar(&self, cx: &C) -> Div {
        use gpui_component::input::RopeExt as _;
        let query = self.val("editor_query", cx);
        let state = self.fields["editor"].read(cx);
        let (count, current, status) =
            match self
                .editor_find
                .with_matches(state.text(), &query, |ranges| {
                    let current = editor_find::current(ranges, state.cursor());
                    let status = if query.is_empty() {
                        "请输入要查找的文字".into()
                    } else if ranges.is_empty() {
                        "0 处匹配".into()
                    } else if let Some(i) = current {
                        let r = &ranges[i];
                        let pos = state.text().offset_to_position(r.start);
                        let hit = state
                            .text()
                            .slice(r.clone())
                            .chars()
                            .take(60)
                            .collect::<String>();
                        format!(
                            "{}/{} · 第 {} 行，第 {} 列 · 命中：{}",
                            i + 1,
                            ranges.len(),
                            pos.line + 1,
                            pos.character + 1,
                            hit
                        )
                    } else {
                        format!("{} 处匹配 · 上一处/下一处定位", ranges.len())
                    };
                    (ranges.len(), current, status)
                }) {
                Ok(value) => value,
                Err(e) => (0, None, format!("{e:#}")),
            };
        card()
            .p_2()
            .gap_2()
            .child(
                row()
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.))
                            .key_context("StudioFindQuery")
                            .on_action(cx.listener(|s, _: &FindNext, w, cx| {
                                let r = s.navigate_editor_find(true, w, cx);
                                s.report(r);
                                cx.notify();
                            }))
                            .on_action(cx.listener(|s, _: &FindPrevious, w, cx| {
                                let r = s.navigate_editor_find(false, w, cx);
                                s.report(r);
                                cx.notify();
                            }))
                            .on_action(cx.listener(|s, _: &CloseFind, w, cx| {
                                if composer_is_composing(&s.fields["editor_query"], w, cx) {
                                    return;
                                }
                                s.editor_find.reset();
                                s.focus_field("editor", w, cx);
                                cx.notify();
                            }))
                            .child(self.input("editor_query")),
                    )
                    .child(tab(
                        cx,
                        "区分大小写",
                        self.editor_find.case_sensitive,
                        |s, _, _| {
                            s.editor_find.case_sensitive = !s.editor_find.case_sensitive;
                            Ok(())
                        },
                    ))
                    .when(count > 0, |d| {
                        d.child(btn(cx, "上一处", I::ChevronUp, |s, w, cx| {
                            s.navigate_editor_find(false, w, cx)
                        }))
                        .child(btn(
                            cx,
                            "下一处",
                            I::ChevronDown,
                            |s, w, cx| s.navigate_editor_find(true, w, cx),
                        ))
                    })
                    .child(btn(cx, "关闭查找", I::Close, |s, w, cx| {
                        s.editor_find.reset();
                        s.focus_field("editor", w, cx);
                        Ok(())
                    })),
            )
            .child(hint(status))
            .child(
                row()
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.))
                            .child(self.input("editor_replace")),
                    )
                    .when(current.is_some(), |d| {
                        d.child(btn(cx, "替换当前", I::Check, |s, w, cx| {
                            s.replace_editor_find(false, w, cx)
                        }))
                    })
                    .when(count > 0, |d| {
                        d.child(btn(
                            cx,
                            format!("全部替换 ({count})"),
                            I::Check,
                            |s, w, cx| s.replace_editor_find(true, w, cx),
                        ))
                    }),
            )
            .child(hint(
                "查找仅针对当前草稿。替换可用 Ctrl+Z 撤销，Ctrl+S 才会保存。",
            ))
    }
    fn editor_quote_scope(&self) -> Result<editor_quote::Scope> {
        ensure!(self.save_enabled, "历史记录目前只读");
        let doc = self.doc.as_ref().context("请先打开文件")?;
        ensure!(doc.root == self.project, "项目已改变，请重新选择");
        let relative = doc
            .path
            .strip_prefix(&self.project)
            .context("只能引用该项目内的文件")?
            .to_owned();
        let i = self
            .session
            .context("先打开当前项目中的可编辑会话，再选择代码")?;
        let session = self.store.sessions.get(i).context("当前会话不存在")?;
        ensure!(
            !session.deleted && !session.archived && session.project == self.project,
            "先打开当前项目中的可编辑会话"
        );
        let field = self.fields.get("editor").context("编辑器已关闭")?;
        let watch = self.doc_watch.as_ref().context("编辑器状态不完整")?;
        ensure!(
            watch.path == doc.path && watch.root == doc.root,
            "文件监视状态已改变"
        );
        let revision = watch.revision;
        Ok(editor_quote::Scope {
            project: self.project.clone(),
            relative,
            revision,
            field: field.entity_id().as_u64(),
            session_index: i,
            session_id: session.id.clone(),
        })
    }
    pub(super) fn discard_stale_editor_quote(&mut self) {
        if self.editor_quote.as_ref().is_some_and(|offer| {
            self.page != Files
                || !matches!(self.doc_view, EditorView::Edit)
                || self
                    .editor_quote_scope()
                    .map_or(true, |scope| scope != offer.scope)
        }) {
            self.editor_quote = None;
        }
    }
    fn captured_editor_selection(
        &self,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<editor_quote::Selection> {
        ensure!(
            self.page == Files && matches!(self.doc_view, EditorView::Edit),
            "请切换到文件编辑视图"
        );
        let (utf16, text) = self
            .selected_editor_text(w, cx)?
            .context("请先在编辑器中选择代码；不会引用整个文件")?;
        ensure!(
            text.len() <= editor_find::MAX_QUOTE_BYTES,
            "选区超过 32 KB，请缩小选区"
        );
        let field = self.fields.get("editor").context("编辑器已关闭")?;
        let (first_line, last_line) =
            editor_find::selected_lines(field.read(cx).text(), &utf16, &text)?;
        Ok(editor_quote::Selection {
            utf16,
            first_line,
            last_line,
            text,
            dirty: self.active_dirty(cx),
        })
    }
    fn quote_editor_selection(
        &mut self,
        expected_field: Option<u64>,
        expected_revision: Option<uuid::Uuid>,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(self.editor_quote.is_none(), "请先确认或取消当前预览");
        ensure!(
            !composer_is_composing(&self.fields["prompt"], w, cx),
            "请先完成对话输入法组合"
        );
        let scope = self.editor_quote_scope()?;
        ensure!(
            expected_field == Some(scope.field) && expected_revision == Some(scope.revision),
            "编辑器标签已改变，请重新选择代码"
        );
        let selected = self.captured_editor_selection(w, cx)?;
        self.editor_quote = Some(editor_quote::Offer::new(scope, selected)?);
        // The editor InputState remains untouched. Hiding the file page gives
        // the complete preview enough room and avoids accidental edits.
        w.focus(&self.workbench_focus);
        Ok(())
    }
    fn cancel_editor_quote(&mut self, id: uuid::Uuid, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(
            self.editor_quote
                .as_ref()
                .is_some_and(|offer| offer.id == id),
            "预览已关闭或改变"
        );
        self.editor_quote = None;
        self.focus_field("editor", w, cx);
        Ok(())
    }
    fn confirm_editor_quote(&mut self, id: uuid::Uuid, w: &mut Window, cx: &mut C) -> Result<()> {
        let scope = self.editor_quote_scope()?;
        ensure!(
            !composer_is_composing(&self.fields["prompt"], w, cx),
            "请先完成对话输入法组合"
        );
        let selected = self.captured_editor_selection(w, cx)?;
        let offer = self.editor_quote.as_ref().context("预览已关闭")?;
        ensure!(offer.id == id, "预览已改变，请重新选择");
        // Verify scope, raw selected bytes, UTF-16 range, line metadata and
        // original dirty label against the still-open editor, not the disk.
        let next = offer.append(&scope, &selected, &self.val("prompt", cx))?;
        self.editor_quote = None;
        self.go(Chat, w, cx)?;
        ensure!(
            self.page == Chat && self.editor_quote_scope()? == scope,
            "会话已改变，未修改草稿"
        );
        self.show_picker = false;
        self.reset_chat_panel(w, cx);
        self.set("prompt", next, w, cx);
        self.keep_draft(cx);
        self.focus_field("prompt", w, cx);
        self.info("已将选中代码追加到当前对话草稿，原文件与未保存编辑均未更改；尚未发送");
        Ok(())
    }
    fn editor_quote_view(&self, offer: &editor_quote::Offer, cx: &C) -> Div {
        let id = offer.id;
        let target = self
            .store
            .sessions
            .get(offer.scope.session_index)
            .filter(|s| s.id == offer.scope.session_id)
            .map(|s| s.title.as_str())
            .unwrap_or("会话已改变");
        col().flex_1().min_h_0().gap_3()
            .child(title("引用选中的代码 · 先预览"))
            .child(hint(format!("目标会话：{target} · 仅选区 {} 字节", offer.selected_bytes)))
            .child(card().p_3().border_color(rgb(0xd5982c))
                .child(text("代码可能包含密钥、Token、密码、私有路径或其它敏感内容。请完整检查预览；有敏感内容请取消并缩小选区。"))
                .child(hint("仅引用已打开编辑器中的选区；不会重新读取磁盘、保存文件或上传。确认后仅追加当前会话的普通本地草稿，之后主动发送才会交给 OMP / 模型。")))
            .when(offer.transformed, |d| d.child(hint("为避免 OMP 自动展开引用或不可见控制符混淆，ASCII @ 及非排版控制字符已转换为可见字面转义；代码的正常换行和制表符保留。").text_color(rgb(BLUE))))
            .child(div().id("editor-quote-preview")
                .flex_1().min_h_0().min_w_0().overflow_scroll()
                .bg(rgb(GRAY)).rounded(px(8.)).p_3()
                .child(mono(offer.preview()).whitespace_nowrap()))
            .child(row().flex_wrap()
                .child(btn(cx,"取消，不修改草稿",I::Close,move |s,w,cx|s.cancel_editor_quote(id,w,cx)))
                .child(spacer())
                .child(primary_btn(cx,"确认追加到草稿（不发送）",I::Check,move |s,w,cx|s.confirm_editor_quote(id,w,cx))))
    }

    pub fn dirty_documents(&self, cx: &App) -> Vec<PathBuf> {
        self.editor_order
            .iter()
            .filter(|p| self.document_dirty(p, cx))
            .cloned()
            .collect()
    }
    fn document_dirty(&self, path: &Path, cx: &App) -> bool {
        if let Some(doc) = self.doc.as_ref().filter(|doc| doc.path == path) {
            return self
                .fields
                .get("editor")
                .is_none_or(|field| field.read(cx).value().to_string() != doc.original);
        }
        self.editor_tabs
            .get(path)
            .is_some_and(|tab| tab.field.read(cx).value().to_string() != tab.doc.original)
    }
    fn active_dirty(&self, cx: &App) -> bool {
        self.doc
            .as_ref()
            .is_some_and(|doc| self.document_dirty(&doc.path, cx))
    }
    pub fn clear_editor_tabs(&mut self) {
        self.editor_quote = None;
        self.doc = None;
        self.doc_watch = None;
        self.doc_view = EditorView::Edit;
        self.fields.remove("editor");
        self.editor_tabs.clear();
        self.editor_order.clear();
        self.editor_close_pending = None;
        self.editor_find.reset();
        self.workspace_watch_generation = self.workspace_watch_generation.wrapping_add(1);
        self.workspace_watch_busy = false;
    }
    fn park_editor(&mut self) -> Result<()> {
        if self.doc.is_none() {
            return Ok(());
        }
        ensure!(
            self.fields.contains_key("editor") && self.doc_watch.is_some(),
            "编辑器状态不完整，请先保存草稿"
        );
        let doc = self.doc.take().unwrap();
        let field = self.fields.remove("editor").unwrap();
        let watch = self.doc_watch.take().unwrap();
        let view = std::mem::replace(&mut self.doc_view, EditorView::Edit);
        // 保留 InputState 实体，而不仅仅是字符串：光标、选择和撤销记录独立。
        self.editor_tabs.insert(
            doc.path.clone(),
            EditorTab {
                doc,
                field,
                watch,
                view,
            },
        );
        Ok(())
    }
    fn activate_editor(&mut self, path: &Path) -> Result<()> {
        if self.doc.as_ref().is_some_and(|doc| doc.path == path) {
            return Ok(());
        }
        ensure!(self.editor_tabs.contains_key(path), "文件标签已经关闭");
        self.park_editor()?;
        let tab = self.editor_tabs.remove(path).context("找不到文件标签")?;
        self.doc = Some(tab.doc);
        self.fields.insert("editor".into(), tab.field);
        self.doc_watch = Some(tab.watch);
        self.doc_view = tab.view;
        Ok(())
    }
    pub fn open_file(
        &mut self,
        path: &Path,
        line: usize,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        let candidate = if path.is_absolute() {
            path.to_owned()
        } else {
            self.project.join(path)
        };
        if self.editor_order.contains(&candidate) {
            self.activate_editor(&candidate)?;
        } else {
            ensure!(!self.git_busy, "等待 Git 操作完成后再打开文件");
            ensure!(
                self.editor_order.len() < 16,
                "已打开 16 个标签，请先关闭一个"
            );
            let doc = Document::open(&self.project, path)?;
            // 路径归一化后可能已经存在，优先恢复该标签的独立草稿。
            if self.editor_order.contains(&doc.path) {
                self.activate_editor(&doc.path)?;
            } else {
                let field = self.editor_field(&doc, w, cx);
                self.install_editor_document(doc, field)?;
            }
        }
        self.finish_open_file(line, w, cx)
    }
    fn install_editor_document(&mut self, doc: Document, field: Field) -> Result<()> {
        self.park_editor()?;
        self.editor_order.push(doc.path.clone());
        self.doc_watch = Some(doc.watcher());
        self.doc = Some(doc);
        self.doc_view = EditorView::Edit;
        self.fields.insert("editor".into(), field);
        Ok(())
    }
    /// Historical line links must open exactly the verified current document,
    /// never a stale cached tab or a changed buffer. All validation happens
    /// before activating/parking a tab or moving the editor caret.
    pub(super) fn open_verified_review_line(
        &mut self,
        path: &Path,
        snapshot: &str,
        line: usize,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(
            !self.git_busy && !self.project_io_busy(&self.project),
            "等待项目后台操作完成"
        );
        let doc = timeline::verified_document(&self.project, path, snapshot, line)?;
        let path = doc.path.clone();
        if self.editor_order.contains(&path) {
            let (original, field) =
                if let Some(current) = self.doc.as_ref().filter(|d| d.path == path) {
                    (
                        &current.original,
                        self.fields.get("editor").context("编辑器状态不完整")?,
                    )
                } else {
                    let tab = self.editor_tabs.get(&path).context("文件标签已经关闭")?;
                    (&tab.doc.original, &tab.field)
                };
            ensure!(!composer_is_composing(field, w, cx), "请先完成输入法输入");
            timeline::verify_editor(original, &field.read(cx).value().to_string(), snapshot)?;
            self.activate_editor(&path)?;
        } else {
            ensure!(
                self.editor_order.len() < 16,
                "已打开 16 个标签，请先关闭一个"
            );
            let field = self.editor_field(&doc, w, cx);
            timeline::verify_editor(&doc.original, &field.read(cx).value().to_string(), snapshot)?;
            self.install_editor_document(doc, field)?;
        }
        self.finish_open_file(line, w, cx)?;
        self.focus_field("editor", w, cx);
        self.info(format!("已定位当前文件第 {line} 行（与差异新版本一致）"));

        // InputState positions the caret immediately, but its scroll math initially
        // uses the old layout. The Files page and success banner change the
        // viewport after the click. Re-reveal the same caret after the new
        // layout is drawn; never move a newer caret or reopen/replace a draft.
        let field = self.fields["editor"].clone();
        let revision = self
            .doc_watch
            .as_ref()
            .context("编辑器状态不完整")?
            .revision;
        let status = self.status.clone();
        let project = self.project.clone();
        let target = gpui_component::input::Position::new((line - 1) as u32, 0);
        cx.on_next_frame(w, move |_, w, cx| {
            // GPUI executes next-frame callbacks before drawing. Schedule the
            // second one after a new frame containing the editor's actual bounds.
            cx.on_next_frame(w, move |s, w, cx| {
                if s.page != Files
                    || s.project != project
                    || s.status != status
                    || !matches!(s.doc_view, EditorView::Edit)
                    || s.doc.as_ref().is_none_or(|d| d.path != path)
                    || s.doc_watch.as_ref().is_none_or(|d| d.revision != revision)
                    || s.fields
                        .get("editor")
                        .is_none_or(|f| f.entity_id() != field.entity_id())
                    || !w.is_window_active()
                    || !field.read(cx).focus_handle(cx).is_focused(w)
                    || field.read(cx).cursor_position() != target
                    || s.document_dirty(&path, cx)
                    || composer_is_composing(&field, w, cx)
                {
                    return;
                }
                field.update(cx, |state, cx| {
                    let selection =
                        gpui::EntityInputHandler::selected_text_range(state, true, w, cx);
                    if selection.is_some_and(|selection| selection.range.is_empty())
                        && state.cursor_position() == target
                    {
                        state.set_cursor_position(target, w, cx);
                    }
                });
            });
            cx.notify();
        });
        Ok(())
    }
    fn finish_open_file(&mut self, line: usize, w: &mut Window, cx: &mut C) -> Result<()> {
        if let Some(parent) = self
            .doc
            .as_ref()
            .and_then(|doc| doc.path.strip_prefix(&self.project).ok())
            .and_then(Path::parent)
        {
            self.reveal_tree_dir(parent.to_owned());
        }
        self.page = Files;
        if line > 0 {
            self.doc_view = EditorView::Edit;
            let limit = self.val("editor", cx).lines().count().max(1);
            let target_line = line.min(limit);
            self.fields["editor"].update(cx, |f, cx| {
                f.set_cursor_position(
                    gpui_component::input::Position::new((target_line - 1) as u32, 0),
                    w,
                    cx,
                )
            });
        }
        Ok(())
    }
    fn close_clean_editor(&mut self, path: &Path) -> Result<()> {
        let pos = self
            .editor_order
            .iter()
            .position(|p| p == path)
            .context("文件标签已经关闭")?;
        self.editor_order.remove(pos);
        if self.doc.as_ref().is_some_and(|doc| doc.path == path) {
            self.doc = None;
            self.doc_watch = None;
            self.doc_view = EditorView::Edit;
            self.fields.remove("editor");
            if self.editor_order.is_empty() {
                self.editor_find.reset();
            }
            if let Some(next) = self
                .editor_order
                .get(pos.min(self.editor_order.len().saturating_sub(1)))
                .cloned()
            {
                self.activate_editor(&next)?;
            }
        } else {
            self.editor_tabs.remove(path);
        }
        if self.editor_close_pending.as_deref() == Some(path) {
            self.editor_close_pending = None;
        }
        Ok(())
    }
    pub fn request_close_document(&mut self, path: &Path, cx: &App) -> Result<()> {
        if self.document_dirty(path, cx) {
            self.editor_close_pending = Some(path.to_owned());
            self.page = Files;
            return Ok(());
        }
        self.close_clean_editor(path)
    }
    fn confirm_close_document(&mut self, save: bool, cx: &mut C) -> Result<()> {
        let path = self
            .editor_close_pending
            .clone()
            .context("没有待关闭文件")?;
        if save {
            self.activate_editor(&path)?;
            self.save_document(cx)?;
        }
        // 只有明确点击放弃并关闭，或保存成功之后，才允许关闭脏标签。
        self.close_clean_editor(&path)
    }
    fn reload_document(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(
            !self.active_dirty(cx),
            "当前标签有未保存的草稿；先比较或放弃草稿再重新读取"
        );
        ensure!(!self.git_busy, "等待 Git 操作完成后再读取");
        let current = self.doc.as_ref().context("请先打开文件")?;
        let doc = Document::open(&current.root, &current.path)?;
        let field = self.editor_field(&doc, w, cx);
        self.doc_watch = Some(doc.watcher());
        self.doc = Some(doc);
        self.fields.insert("editor".into(), field);
        self.doc_view = EditorView::Edit;
        self.info("已重新读取磁盘文件");
        Ok(())
    }
    pub fn save_document(&mut self, cx: &mut C) -> Result<()> {
        ensure!(!self.git_busy, "等待 Git 操作完成后再保存");
        let doc = self.doc.as_ref().context("请先打开文件")?;
        let root = doc.root.clone();
        ensure!(!self.project_io_busy(&root), "等待项目快照操作完成");
        let text = self.val("editor", cx);
        if text == doc.original {
            self.info("没有需要保存的修改");
            return Ok(());
        }
        self.invalidate_project_snapshots(&root, "任务期间手动保存文件");
        self.doc
            .as_mut()
            .unwrap()
            .save(text, &home().join("backups"))?;
        self.doc_watch = Some(self.doc.as_ref().unwrap().watcher());
        self.doc_view = EditorView::Edit;
        self.info("已保存，旧版本已备份");
        Ok(())
    }
    pub fn save_all_documents(&mut self, cx: &mut C) -> Result<()> {
        let dirty = self.dirty_documents(cx);
        if dirty.is_empty() {
            self.info("所有文件均已保存");
            return Ok(());
        }
        let previous = self.doc.as_ref().map(|doc| doc.path.clone());
        for (n, path) in dirty.iter().enumerate() {
            self.activate_editor(path)?;
            if let Err(error) = self.save_document(cx) {
                return Err(error.context(format!(
                    "已保存 {n} 个文件，{} 保留草稿，剩余文件尚未保存",
                    name(path)
                )));
            }
        }
        if let Some(path) = previous {
            self.activate_editor(&path)?;
        }
        self.info(format!("已保存全部 {} 个修改文件", dirty.len()));
        Ok(())
    }
    fn compare_editor(&mut self, disk: bool, cx: &mut C) -> Result<()> {
        let doc = self.doc.as_ref().context("请先打开文件")?;
        let root = doc.root.clone();
        let path = doc.path.clone();
        let previous = doc.original.clone();
        let draft = self.val("editor", cx);
        let request = uuid::Uuid::new_v4();
        let heading = if disk {
            "磁盘 → 当前草稿"
        } else {
            "上次读取 / 保存 → 当前草稿"
        }
        .to_owned();
        self.doc_view = EditorView::Comparison {
            request,
            title: heading.clone(),
            text: "正在比较…".into(),
        };
        self.job(move || {
            let result=(|| -> Result<String> {
                let before=if disk {Document::open(&root,&path)?.original} else {previous};
                Ok(compare_text(&before,&draft).patch)
            })();
            Ok((path,request,heading,result))
        },|s,(path,request,heading,result)| {
            let text=result.unwrap_or_else(|error|format!("无法比较：{error:#}"));
            let target=if s.doc.as_ref().is_some_and(|doc|doc.path==path) { Some(&mut s.doc_view) }
                else { s.editor_tabs.get_mut(&path).map(|tab|&mut tab.view) };
            if let Some(view)=target
                && matches!(view,EditorView::Comparison{request:current,..} if *current==request)
            { *view=EditorView::Comparison{request,title:heading,text}; }
        });
        Ok(())
    }
    fn previous(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(!self.active_dirty(cx), "当前标签有草稿，请先保存或放弃");
        let path = &self.doc.as_ref().context("请打开文件")?.path;
        let mut entries = std::fs::read_dir(home().join("backups"))
            .context("暂无备份")?
            .flatten()
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok());
        for e in entries.iter().rev() {
            let Ok(bytes) = std::fs::read(e.path()) else {
                continue;
            };
            let Ok((p, text)) = serde_json::from_slice::<(PathBuf, String)>(&bytes) else {
                continue;
            };
            if p == *path {
                self.set("editor", text, w, cx);
                self.doc_view = EditorView::Edit;
                self.info("已载入上一个版本，保存后生效");
                return Ok(());
            }
        }
        anyhow::bail!("此文件暂无备份")
    }

    /// 可见时仅探测打开的文档及当前目录。不自动重复全项目搜索，不覆盖编辑器草稿。
    pub fn poll_workspace(&mut self, cx: &C, deep: bool) {
        let visible = self.page == Files
            || (self.page == Chat
                && self.store.layout.right_visible
                && !self.store.layout.right_changes);
        if !visible
            || self.workspace_watch_busy
            || self.git_busy
            || self.project_io_busy(&self.project)
            || !self.project.is_dir()
        {
            return;
        }
        let mut watchers = Vec::new();
        if self.page == Files {
            if let Some(watch) = self.doc_watch.as_ref() {
                watchers.push(watch.clone());
            }
            watchers.extend(self.editor_tabs.values().map(|tab| tab.watch.clone()));
        }
        // Keep the tree independent of the flat search list; only open branches
        // are rescanned, at most three per periodic workspace poll.
        if self.page == Chat || (!self.content_search && self.val("filter", cx).trim().is_empty()) {
            self.refresh_tree(false);
        }
        if watchers.is_empty() {
            return;
        }
        let project = self.project.clone();
        self.workspace_watch_generation = self.workspace_watch_generation.wrapping_add(1);
        let generation = self.workspace_watch_generation;
        self.workspace_watch_busy = true;
        self.job_if_changed(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    watchers
                        .into_iter()
                        .map(|watch| watch.inspect(deep))
                        .collect::<Vec<_>>()
                }))
                .map_err(|_| anyhow::anyhow!("文件探测异常中止"));
                Ok((project, generation, result))
            },
            |s, (project, generation, result)| {
                if s.project != project || s.workspace_watch_generation != generation {
                    return false;
                }
                s.workspace_watch_busy = false;
                let Ok(states) = result else {
                    return false;
                };
                let mut changed = false;
                for state in states {
                    let current = if s.doc.as_ref().is_some_and(|doc| doc.path == state.path) {
                        s.doc_watch.as_mut()
                    } else {
                        s.editor_tabs.get_mut(&state.path).map(|tab| &mut tab.watch)
                    };
                    if let Some(current) = current
                        && current.revision == state.revision
                    {
                        changed |= current.state != state.state;
                        *current = state;
                    }
                }
                changed
            },
        );
    }

    fn tree_page_controls(
        &self,
        cx: &C,
        dir: &Path,
        compact: bool,
        depth: usize,
    ) -> Option<AnyElement> {
        use std::hash::{Hash, Hasher};
        let pager = self.file_tree.pager(dir)?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        dir.hash(&mut hasher);
        let id = format!(
            "{}-tree-page-{:x}",
            if compact { "side" } else { "full" },
            hasher.finish()
        );
        let mut controls = row()
            .gap_1()
            .flex_wrap()
            .pl(px(3.
                + depth.min(if compact { 8 } else { 14 }) as f32
                    * if compact { 10. } else { 14. }))
            .py_1()
            .child(hint(format!("第 {} 页", pager.page)));
        if pager.loading {
            return Some(controls.child(hint("加载中…")).into_any_element());
        }
        for (next, available, label) in [
            (false, pager.previous, "上一页"),
            (true, pager.next, "下一页"),
        ] {
            if !available {
                continue;
            }
            let project = self.project.clone();
            let dir = dir.to_owned();
            let ticket = pager.ticket;
            controls = controls.child(
                click(cx, format!("{id}-{next}"), move |s, _, cx| {
                    ensure!(s.project == project, "项目已切换，请重新选择");
                    if compact {
                        ensure!(
                            s.store.layout.right_visible && !s.store.layout.right_changes,
                            "文件侧栏已切换，请重新选择"
                        );
                    } else {
                        ensure!(
                            s.page == Files
                                && !s.content_search
                                && s.val("filter", cx).trim().is_empty(),
                            "文件树已切换，请重新选择"
                        );
                    }
                    ensure!(
                        dir.as_os_str().is_empty()
                            || s.file_tree
                                .rows()
                                .0
                                .iter()
                                .any(|row| row.directory && row.expanded && row.path == dir),
                        "目录已不在当前树中，请重新选择"
                    );
                    let request = s
                        .file_tree
                        .switch_page(&dir, ticket, next)
                        .context("分页已变化，请重新选择")?;
                    s.file_reveal = None;
                    s.file_dir = s.file_tree.closest_open(&s.file_dir);
                    s.read_tree_requests(vec![request]);
                    Ok(())
                })
                .px_1()
                .py_1()
                .child(text(label).text_size(px(12.)).text_color(rgb(BLUE))),
            );
        }
        Some(controls.child(hint("需手动刷新")).into_any_element())
    }

    /// Shared lazy tree renderer. The chat sidebar previews files; the full
    /// file page opens the existing editor tab (or starts a new independent one).
    pub fn tree_items(&self, cx: &C, compact: bool) -> Vec<AnyElement> {
        use std::hash::{Hash, Hasher};
        let (rows, truncated) = self.file_tree.rows();
        let mut items = Vec::new();
        if let Some(detail) = self.file_tree.root_detail() {
            items.push(hint(detail).p_2().into_any_element());
        }
        if let Some(pager) = self.tree_page_controls(cx, Path::new(""), compact, 0) {
            items.push(pager);
        }
        let dirty_docs: HashSet<_> = self.dirty_documents(cx).into_iter().collect();
        let git: HashMap<_, _> = self
            .repo
            .changes
            .iter()
            .map(|(status, path)| (PathBuf::from(path), status.as_str()))
            .collect();
        for row in rows {
            let path = row.path;
            let is_dir = row.directory;
            let expanded = row.expanded;
            let current = if is_dir {
                self.file_dir == path
            } else {
                self.doc
                    .as_ref()
                    .is_some_and(|doc| doc.path == self.project.join(&path))
            };
            let dirty = !is_dir && dirty_docs.contains(&self.project.join(&path));
            let status = git.get(&path).copied().map(str::to_owned);
            let title = name(&path);
            let detail = row.detail;
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            path.hash(&mut hasher);
            let id = format!(
                "{}-tree-{:x}",
                if compact { "side" } else { "full" },
                hasher.finish()
            );
            let menu_path = path.clone();
            let pager_path = path.clone();
            let item = click(cx, id.clone(), move |s, w, cx| {
                if is_dir {
                    s.toggle_tree_dir(&path)
                } else if compact {
                    s.preview_file(path.clone());
                    Ok(())
                } else {
                    s.open_file(&path, 0, w, cx)
                }
            })
            .pl(px(3.
                + (row.depth.min(if compact { 8 } else { 14 }) as f32)
                    * if compact { 10. } else { 14. }))
            .pr_1()
            .py_1()
            .when(current, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
            .child(div().w(px(14.)).flex_shrink_0().when(is_dir, |d| {
                d.child(icon(if expanded {
                    I::ChevronDown
                } else {
                    I::ChevronRight
                }))
            }))
            .child(icon(if is_dir {
                if expanded {
                    I::FolderOpen
                } else {
                    I::FolderClosed
                }
            } else {
                I::File
            }))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(text(title).text_size(px(13.)).truncate())
                    .children(detail.map(|detail| hint(detail).truncate())),
            )
            .when(dirty, |d| d.child(hint("未保存").text_color(rgb(BLUE))))
            .children(status.map(|status| hint(status).flex_shrink_0()));
            items.push(self.row_file_menu(
                item,
                &id,
                menu_path,
                is_dir,
                Origin::Tree { compact },
                cx,
            ));
            if is_dir
                && expanded
                && let Some(pager) =
                    self.tree_page_controls(cx, &pager_path, compact, row.depth + 1)
            {
                items.push(pager);
            }
        }
        if truncated {
            items.push(
                hint("已达可见行上限，请折叠部分目录或搜索文件。")
                    .p_2()
                    .into_any_element(),
            );
        }
        items
    }

    pub fn file_page(&self, cx: &C) -> Div {
        if let Some(offer) = self.editor_quote.as_ref().filter(|offer| {
            self.editor_quote_scope()
                .is_ok_and(|scope| scope == offer.scope)
        }) {
            return self.editor_quote_view(offer, cx);
        }
        let mut tree = scroll_list("tree").gap_1();
        let query = self.val("filter", cx);
        let searching = self.content_search || !query.trim().is_empty();
        let submitted = self.file_search_query == query.trim()
            && self.file_search_content == self.content_search;
        if !searching {
            tree = tree.children(self.tree_items(cx, false));
        } else if !submitted {
            tree = tree.child(hint("按 Enter 或点击搜索查找当前关键词").p_2());
        } else {
            let rows: Vec<_> = if self.content_search {
                self.hits.clone()
            } else {
                self.files
                    .iter()
                    .map(|p| (p.clone(), 0, String::new()))
                    .collect()
            };
            for (id, (path, line, summary)) in rows.into_iter().enumerate() {
                let label = if line != 0 {
                    format!("{}:{line}", path.display())
                } else {
                    path.display().to_string()
                };
                let current = self
                    .doc
                    .as_ref()
                    .is_some_and(|d| d.path == self.project.join(&path));
                let menu_path = path.clone();
                let row_id = format!("file-result-{id}");
                let item = click(cx, row_id.clone(), move |s, w, cx| {
                    s.open_file(&path, line, w, cx)
                })
                .py_2()
                .px_2()
                .when(current, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
                .child(icon(I::File))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(text(label).text_size(px(13.)).truncate())
                        .when(line > 0, |d| d.child(hint(summary).truncate())),
                );
                tree = tree.child(self.row_file_menu(
                    item,
                    &row_id,
                    menu_path,
                    false,
                    Origin::Search {
                        generation: self.file_generation,
                    },
                    cx,
                ));
            }
            if self.file_loading {
                tree = tree.child(hint("正在搜索…").p_2());
            } else if self.files.is_empty() && self.hits.is_empty() {
                tree = tree.child(
                    hint(if query.trim().is_empty() {
                        "输入内容后搜索"
                    } else {
                        "没有匹配的文件"
                    })
                    .p_2(),
                );
            }
        }
        let mut pane = col().flex_1().min_w_0().min_h_0().gap_2();
        let dirty_paths = self.dirty_documents(cx);
        if !self.editor_order.is_empty() {
            let mut strip = row()
                .id("file-editor-tabs")
                .overflow_x_scroll()
                .gap_1()
                .min_w_0();
            for (index, path) in self.editor_order.iter().enumerate() {
                let current = self.doc.as_ref().is_some_and(|doc| doc.path == *path);
                let dirty = dirty_paths.contains(path);
                let state = if current {
                    self.doc_watch.as_ref().map(|w| w.state)
                } else {
                    self.editor_tabs.get(path).map(|tab| tab.watch.state)
                };
                let changed = state.is_some_and(|s| s != data::DiskState::Current);
                let target = path.clone();
                let close = path.clone();
                let label = path
                    .strip_prefix(&self.project)
                    .unwrap_or(path)
                    .display()
                    .to_string();
                strip = strip.child(
                    row()
                        .gap_1()
                        .px_1()
                        .py_1()
                        .flex_shrink_0()
                        .border_1()
                        .border_color(rgb(LINE))
                        .rounded(px(6.))
                        .when(current, |d| d.bg(rgb(TINT)).border_color(rgb(BLUE)))
                        .child(
                            click(cx, format!("editor-tab{index}"), move |s, w, cx| {
                                s.activate_editor(&target)?;
                                if matches!(s.doc_view, EditorView::Edit) {
                                    s.focus_field("editor", w, cx);
                                }
                                Ok(())
                            })
                            .px_2()
                            .py_1()
                            .child(icon(I::File))
                            .child(text(label).truncate().max_w(px(180.)))
                            .when(dirty, |d| {
                                d.child(text("未保存").text_size(px(11.)).text_color(rgb(BLUE)))
                            })
                            .when(changed, |d| {
                                d.child(text("已变化").text_size(px(11.)).text_color(rgb(RED)))
                            }),
                        )
                        .child(
                            click(cx, format!("editor-close{index}"), move |s, _, cx| {
                                s.request_close_document(&close, cx)
                            })
                            .p_1()
                            .child(icon(I::Close)),
                        ),
                );
            }
            pane = pane.child(row().min_w_0().child(strip.flex_1()).when(
                !dirty_paths.is_empty(),
                |d| {
                    d.child(btn(
                        cx,
                        format!("保存全部 ({})", dirty_paths.len()),
                        I::Check,
                        |s, _, cx| s.save_all_documents(cx),
                    ))
                },
            ));
        }
        if let Some(path) = &self.editor_close_pending {
            pane = pane.child(
                card()
                    .p_3()
                    .border_color(rgb(BLUE))
                    .child(title(format!("{} 有未保存修改", name(path))))
                    .child(hint("保存成功后才会关闭；不确定时可以取消继续编辑。"))
                    .child(
                        row()
                            .flex_wrap()
                            .child(primary_btn(cx, "保存并关闭", I::Check, |s, _, cx| {
                                s.confirm_close_document(true, cx)
                            }))
                            .child(btn(cx, "放弃并关闭", I::Close, |s, _, cx| {
                                s.confirm_close_document(false, cx)
                            }))
                            .child(btn(cx, "取消", I::Undo, |s, _, _| {
                                s.editor_close_pending = None;
                                Ok(())
                            })),
                    ),
            );
        }
        if let Some(doc) = &self.doc {
            let dirty = self.active_dirty(cx);
            let state = self
                .doc_watch
                .as_ref()
                .map(|watch| watch.state)
                .unwrap_or(data::DiskState::Current);
            pane = pane
                .child(
                    row()
                        .flex_wrap()
                        .child(title(name(&doc.path)).truncate())
                        .when(dirty, |d| d.child(pill("未保存")))
                        .when(state != data::DiskState::Current, |d| {
                            d.child(text(state.label()).text_color(rgb(RED)).text_size(px(12.)))
                        })
                        .child(spacer())
                        .child(btn(cx, "重新读取", I::Redo2, |s, w, cx| {
                            s.reload_document(w, cx)
                        }))
                        .child(btn(cx, "上次保存前", I::Undo, |s, w, cx| {
                            s.previous(w, cx)
                        }))
                        .child(btn(cx, "放弃修改", I::Close, |s, w, cx| {
                            s.set("editor", s.doc.as_ref().unwrap().original.clone(), w, cx);
                            s.doc_view = EditorView::Edit;
                            Ok(())
                        })),
                )
                .child(
                    hint(
                        doc.path
                            .strip_prefix(&self.project)
                            .unwrap_or(&doc.path)
                            .display()
                            .to_string(),
                    )
                    .truncate(),
                )
                .child(
                    row()
                        .flex_wrap()
                        .child(
                            group()
                                .child(tab(
                                    cx,
                                    "编辑",
                                    matches!(self.doc_view, EditorView::Edit),
                                    |s, w, cx| {
                                        s.doc_view = EditorView::Edit;
                                        s.focus_field("editor", w, cx);
                                        Ok(())
                                    },
                                ))
                                .child(tab(
                                    cx,
                                    "只读预览",
                                    matches!(self.doc_view, EditorView::Preview),
                                    |s, _, _| {
                                        s.doc_view = EditorView::Preview;
                                        Ok(())
                                    },
                                )),
                        )
                        .child(btn(cx, "比较保存前", I::ArrowRight, |s, _, cx| {
                            s.compare_editor(false, cx)
                        }))
                        .child(btn(cx, "比较磁盘", I::ArrowRight, |s, _, cx| {
                            s.compare_editor(true, cx)
                        }))
                        .child(btn(cx, "查找 / 替换", I::Search, |s, w, cx| {
                            s.open_editor_find(w, cx)
                        })),
                );
            if state != data::DiskState::Current {
                pane = pane.child(
                    hint("磁盘已变化；草稿不会自动覆盖。先比较磁盘，确认后重新读取或手动合并。")
                        .text_color(rgb(RED)),
                );
            }
            if self.editor_find.open && matches!(self.doc_view, EditorView::Edit) {
                pane = pane.child(self.editor_find_bar(cx));
            }
            pane = match &self.doc_view {
                EditorView::Edit => pane.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .key_context("StudioFileEditor")
                        .on_action(cx.listener(|s, _: &FindEditor, w, cx| {
                            let r = s.open_editor_find(w, cx);
                            s.report(r);
                            cx.notify();
                        }))
                        .on_action(cx.listener(|s, _: &FindNext, w, cx| {
                            let r = s.navigate_editor_find(true, w, cx);
                            s.report(r);
                            cx.notify();
                        }))
                        .on_action(cx.listener(|s, _: &FindPrevious, w, cx| {
                            let r = s.navigate_editor_find(false, w, cx);
                            s.report(r);
                            cx.notify();
                        }))
                        .child(self.input("editor").h_full()),
                ),
                EditorView::Preview => {
                    let draft = self.val("editor", cx);
                    let end = draft.floor_char_boundary(draft.len().min(120_000));
                    let mut preview =
                        scroll_list("file-readonly-preview").child(mono(&draft[..end]));
                    if end < draft.len() {
                        preview = preview.child(hint("预览已截短。切换编辑查看完整文件。"));
                    }
                    pane.child(preview)
                }
                EditorView::Comparison {
                    title: heading,
                    text: patch,
                    ..
                } => pane.child(title(heading)).child(patch_view(
                    "editor-comparison",
                    patch,
                    "没有差异",
                )),
            };
            pane = pane.child(
                row()
                    .flex_wrap()
                    .when(matches!(self.doc_view, EditorView::Edit), |d| {
                        let field = self.fields.get("editor").map(|f| f.entity_id().as_u64());
                        let revision = self.doc_watch.as_ref().map(|w| w.revision);
                        d.child(btn(
                            cx,
                            "选区引用到对话 · 先预览",
                            I::Plus,
                            move |s, w, cx| s.quote_editor_selection(field, revision, w, cx),
                        ))
                    })
                    .child(btn(cx, "附到对话", I::Plus, |s, w, cx| {
                        ensure!(!s.active_dirty(cx), "先保存当前文件再附到对话");
                        let path = s.doc.as_ref().context("请先打开文件")?.path.clone();
                        s.go(Chat, w, cx)?;
                        if let Some(i) = s.session {
                            s.add_attachments(i, vec![path])?;
                        }
                        Ok(())
                    }))
                    .child(spacer())
                    .child(primary_btn(
                        cx,
                        "保存文件 · Ctrl+S",
                        I::Check,
                        |s, _, cx| s.save_document(cx),
                    )),
            );
        } else {
            pane = pane
                .justify_center()
                .items_center()
                .child(badge(I::File))
                .child(title("选择文件以开始编辑"))
                .child(hint(
                    "支持 2 MB 以内的 UTF-8 文本文件；每个标签拥有独立草稿",
                ));
        }
        col()
            .flex_1()
            .min_h_0()
            .gap_4()
            .when(
                self.snapshot
                    .as_ref()
                    .is_some_and(|r| r.project == self.project),
                |d| {
                    // Returning to the review leaves the current editor/draft in
                    // place. Recovery still requires the normal unsaved-draft check.
                    d.child(
                        row()
                            .flex_wrap()
                            .child(btn(cx, "返回代码审查", I::ArrowLeft, |s, w, cx| {
                                s.go(Timeline, w, cx)
                            }))
                            .child(hint("保留当前编辑草稿")),
                    )
                },
            )
            .child(
                row()
                    .child(
                        group()
                            .child(tab(cx, "文件名", !self.content_search, |s, _, cx| {
                                s.content_search = false;
                                s.index(cx);
                                Ok(())
                            }))
                            .child(tab(cx, "文件内容", self.content_search, |s, _, cx| {
                                s.content_search = true;
                                s.index(cx);
                                Ok(())
                            })),
                    )
                    .child(self.input("filter"))
                    .child(primary_btn(cx, "搜索", I::Search, |s, _, cx| {
                        s.index(cx);
                        Ok(())
                    }))
                    .child(btn(cx, "清除", I::Close, |s, w, cx| {
                        s.content_search = false;
                        s.set("filter", "", w, cx);
                        s.index(cx);
                        Ok(())
                    })),
            )
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .map(|mut d| {
                        d.style().align_items = Some(AlignItems::Stretch);
                        d
                    })
                    .child(
                        col()
                            .w(relative(0.33))
                            .gap_2()
                            .pr_3()
                            .border_r_1()
                            .border_color(rgb(LINE))
                            .child(
                                row()
                                    .flex_wrap()
                                    .child(btn(
                                        cx,
                                        "新建位置：上一级",
                                        I::ChevronUp,
                                        |s, _, _| {
                                            let parent = s
                                                .file_dir
                                                .parent()
                                                .unwrap_or(Path::new(""))
                                                .to_owned();
                                            s.select_creation_dir(parent);
                                            Ok(())
                                        },
                                    ))
                                    .child(btn(cx, "折叠全部", I::FolderClosed, |s, _, _| {
                                        s.collapse_tree();
                                        Ok(())
                                    }))
                                    .child(btn(cx, "刷新", I::Redo2, |s, _, cx| {
                                        s.index(cx);
                                        Ok(())
                                    })),
                            )
                            .child(
                                hint(format!("新建位置：/{}", self.file_dir.display())).truncate(),
                            )
                            .child(hint(if self.file_truncated {
                                "结果已达数量或扫描预算上限，请缩小关键词/目录"
                            } else if self.content_search {
                                "全项目搜索 · 跳过二进制及超过 1 MB 的文件"
                            } else if self.val("filter", cx).trim().is_empty() {
                                "项目树 · 点击文件夹展开/折叠；展开位置用于新建"
                            } else {
                                "全项目文件名搜索"
                            }))
                            .child(tree)
                            .child(self.input("new_path"))
                            .child(
                                row()
                                    .flex_wrap()
                                    .child(btn(cx, "新建文件", I::Plus, |s, w, cx| {
                                        s.create_file_entry(false, w, cx)
                                    }))
                                    .child(btn(cx, "新建目录", I::FolderOpen, |s, w, cx| {
                                        s.create_file_entry(true, w, cx)
                                    })),
                            ),
                    )
                    .child(pane),
            )
    }

    pub fn refresh_git(&mut self) {
        if self.git_busy {
            return;
        }
        self.git_ai.reset();
        self.patch.clear();
        self.git_detail.clear();
        self.git_selection.clear();
        self.git_generation = self.git_generation.wrapping_add(1);
        let generation = self.git_generation;
        let p = self.project.clone();
        self.job(
            move || {
                let result = Repo::read(&p);
                Ok((p, generation, result))
            },
            |s, (p, generation, result)| {
                if p != s.project || generation != s.git_generation {
                    return;
                }
                match result {
                    Ok(repo) => s.repo = repo,
                    Err(error) => {
                        s.repo = Repo::default();
                        s.report(Err(error));
                    }
                }
            },
        );
    }
    fn run_git(
        &mut self,
        action: impl FnOnce(&Path) -> Result<String> + Send + 'static,
    ) -> Result<()> {
        ensure!(!self.git_busy, "已有 Git 操作正在进行");
        let project = self.project.clone();
        let ticket = self.begin_project_io(&project, "Git 操作")?;
        self.git_ai.reset();
        self.invalidate_project_snapshots(&project, "任务期间手动执行 Git 操作");
        self.git_busy = true;
        self.git_generation = self.git_generation.wrapping_add(1);
        let generation = self.git_generation;
        let p = self.project.clone();
        self.patch.clear();
        self.git_detail.clear();
        self.git_selection.clear();
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| action(&p)))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Git 后台操作异常终止")));
                Ok((p, generation, result))
            },
            move |s, (p, generation, result)| {
                s.end_project_io(&p, ticket);
                if p != s.project || generation != s.git_generation {
                    return;
                }
                s.git_busy = false;
                match result {
                    Ok(msg) => s.info(if msg.trim().is_empty() {
                        "Git 操作完成".into()
                    } else {
                        msg
                    }),
                    Err(error) => s.report(Err(error)),
                }
                s.refresh_git();
            },
        );
        Ok(())
    }
    fn git_action(&mut self, args: Vec<String>) -> Result<()> {
        self.run_git(move |root| {
            let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
            git(root, &refs)
        })
    }
    fn select_git_file(&mut self, file: String, status: String) {
        self.git_ai.reset();
        let p = self.project.clone();
        let generation = self.git_generation;
        self.git_selection = file.clone();
        self.patch.clear();
        self.job(
            move || {
                let result = diff(&p, &file, &status);
                Ok((p, generation, file, result))
            },
            |s, (p, generation, file, result)| {
                if s.project != p || s.git_generation != generation || s.git_selection != file {
                    return;
                }
                match result {
                    Ok(patch) => s.patch = patch,
                    Err(error) => s.report(Err(error)),
                }
            },
        );
    }
    fn select_git_commit(&mut self, oid: String) {
        let p = self.project.clone();
        let generation = self.git_generation;
        self.git_selection = oid.clone();
        self.git_detail.clear();
        self.job(
            move || {
                let result = commit_detail(&p, &oid);
                Ok((p, generation, oid, result))
            },
            |s, (p, generation, oid, result)| {
                if s.project != p || s.git_generation != generation || s.git_selection != oid {
                    return;
                }
                match result {
                    Ok(detail) => s.git_detail = detail,
                    Err(error) => s.report(Err(error)),
                }
            },
        );
    }
    pub fn request_git_compare(&mut self, cx: &C) -> Result<()> {
        ensure!(!self.git_busy, "等待 Git 操作完成后再比较");
        let left = self.val("compare_base", cx).trim().to_owned();
        let right = self.val("compare_target", cx).trim().to_owned();
        ensure!(!left.is_empty(), "请填写比较基准");
        let project = self.project.clone();
        let generation = self.git_generation;
        let token = format!("compare:{}", uuid::Uuid::new_v4());
        self.git_selection = token.clone();
        self.git_detail = "正在比较…".into();
        self.git_tab = 4;
        self.page = Git;
        self.job(
            move || {
                let result = compare_refs(&project, &left, &right);
                Ok((project, generation, token, result))
            },
            |s, (project, generation, token, result)| {
                if s.project == project
                    && s.git_generation == generation
                    && s.git_selection == token
                {
                    s.git_detail = result.unwrap_or_else(|error| format!("无法比较：{error:#}"));
                }
            },
        );
        Ok(())
    }

    fn switch_branch(&mut self, name: String, create: bool, cx: &C) -> Result<()> {
        self.check_doc(cx)?;
        self.run_git(move |root| {
            validate_branch(root, &name)?;
            if create {
                git(root, &["switch", "-c", &name])
            } else {
                git(root, &["switch", "--", &name])
            }
        })
    }

    fn open_registered_worktree(
        &mut self,
        row: Worktree,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        self.check_doc(cx)?;
        ensure!(self.save_enabled, "本地历史只读，不能打开工作树到项目列表");
        ensure!(!self.git_busy, "请等待 Git 操作完成");
        let project = self.project.clone();
        let source = project.clone();
        let generation = self.git_generation;
        let token = format!("worktree-open:{}", uuid::Uuid::new_v4());
        self.git_selection = token.clone();
        self.info("正在核验 Git 注册工作树…");
        let task = cx
            .background_executor()
            .spawn(async move { worktrees::open(&source, &row) });
        cx.spawn_in(w, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if s.project != project
                    || s.git_generation != generation
                    || s.git_selection != token
                    || s.page != Git
                    || s.git_tab != 3
                {
                    return;
                }
                s.git_selection.clear();
                let result = result.and_then(|path| {
                    ensure!(!s.project_io_busy(&path), "工作树正在执行后台操作");
                    s.visit(path, w, cx)?;
                    s.info("已将 Git 注册工作树打开为项目；未切换原工作树分支");
                    Ok(())
                });
                s.report(result);
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    fn guard_worktree_removal(&self, row: &Worktree, target: &Path, cx: &C) -> Result<()> {
        self.check_doc(cx)?;
        ensure!(self.save_enabled, "本地历史只读，不能移除工作树");
        ensure!(!self.git_busy, "请等待 Git 操作完成");
        ensure!(
            !row.primary
                && !row.bare
                && !row.detached
                && row.locked.is_none()
                && row.prunable.is_none(),
            "只能移除未锁定、关联分支的非主工作树"
        );
        ensure!(
            !Self::paths_overlap(&self.project, target),
            "不能移除当前项目或与其重叠的工作树"
        );
        ensure!(
            !self.project_io_busy(&self.project) && !self.project_io_busy(target),
            "项目正在进行后台操作"
        );
        let related = |i: usize| {
            self.store.sessions.get(i).is_some_and(|s| {
                Self::paths_overlap(&s.project, &self.project)
                    || Self::paths_overlap(&s.project, target)
            })
        };
        ensure!(
            !self
                .agents
                .iter()
                .any(|(i, a)| related(*i) && (a.state.busy || !a.state.requests.is_empty())),
            "相关工作树存在运行中的 Agent 或审批"
        );
        ensure!(
            !self
                .pending_snapshots
                .keys()
                .chain(self.finishing_snapshots.keys())
                .copied()
                .any(related),
            "相关工作树有待完成快照，不能移除"
        );
        ensure!(
            !self.forking_sessions.iter().copied().any(related),
            "相关工作树正在核验原生会话分支"
        );
        ensure!(
            !self
                .store
                .sessions
                .iter()
                .any(|s| !s.deleted && Self::paths_overlap(&s.project, target)),
            "目标工作树有 Studio 会话或历史，保留工作树以保护草稿及快照；请使用系统 Git 自行处理"
        );
        ensure!(
            !self.terminals.iter().any(|t| !t.closed
                && (Self::paths_overlap(&t.project, target)
                    || Self::paths_overlap(&t.project, &self.project))),
            "相关工作树存在打开的终端，请先关闭"
        );
        ensure!(
            !self
                .store
                .projects
                .iter()
                .any(|p| p != target && p.starts_with(target)),
            "目标内还有其他 Studio 项目，不能移除"
        );
        Ok(())
    }

    fn remove_registered_worktree(&mut self, row: Worktree, cx: &C) -> Result<()> {
        // First click only selects a row and opens an inline confirmation.
        // On explicit confirmation recheck Studio state and lock both projects.
        let target = row
            .path
            .canonicalize()
            .context("目标工作树不存在或不可访问")?;
        self.guard_worktree_removal(&row, &target, cx)?;
        let source = self.project.clone();
        let source_ticket = self.begin_project_io(&source, "移除 Git 工作树")?;
        let target_ticket = match self.begin_project_io(&target, "移除 Git 工作树") {
            Ok(ticket) => ticket,
            Err(error) => {
                self.end_project_io(&source, source_ticket);
                return Err(error);
            }
        };
        self.git_ai.reset();
        self.git_busy = true;
        self.git_selection.clear();
        self.git_generation = self.git_generation.wrapping_add(1);
        let generation = self.git_generation;
        let source_job = source.clone();
        let target_job = target.clone();
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worktrees::remove(&source_job, &row, &target_job)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Git 工作树操作异常终止")));
                Ok(result)
            },
            move |s, result| {
                s.end_project_io(&source, source_ticket);
                s.end_project_io(&target, target_ticket);
                let refresh = s.project == source && s.git_generation == generation;
                if refresh {
                    s.git_busy = false;
                }
                match result {
                    Ok(()) => {
                        s.store.remove_recent(&target);
                        s.dirty = true;
                        s.info("已通过普通 Git 移除干净工作树；分支未删除");
                    }
                    Err(error) => s.report(Err(error)),
                }
                if refresh {
                    s.refresh_git();
                }
            },
        );
        Ok(())
    }

    pub fn git_page(&self, cx: &C) -> Div {
        let mut tabs = group();
        for (n, label) in ["文件变更", "提交历史", "分支", "工作树", "比较"]
            .into_iter()
            .enumerate()
        {
            tabs = tabs.child(tab(cx, label, self.git_tab == n, move |s, _, _| {
                s.git_ai.reset();
                s.git_tab = n;
                s.git_selection.clear();
                s.patch.clear();
                s.git_detail.clear();
                Ok(())
            }));
        }
        let d = col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                row()
                    .child(tabs)
                    .child(spacer())
                    .child(hint(&self.repo.branch).truncate())
                    .child(btn(cx, "刷新", I::Redo2, |s, _, _| {
                        s.refresh_git();
                        Ok(())
                    })),
            )
            .child(
                row()
                    .when(self.git_busy, |d| d.child(pill("Git 操作中…")))
                    .child(
                        hint(if self.repo.upstream.is_empty() {
                            "未设置上游".into()
                        } else {
                            format!("上游 {}", self.repo.upstream)
                        })
                        .truncate(),
                    )
                    .child(spacer())
                    .child(btn(cx, "获取远程", I::Redo2, |s, _, _| {
                        s.git_action(vec!["fetch".into()])
                    }))
                    .child(btn(cx, "拉取（快进）", I::ChevronDown, |s, _, cx| {
                        s.check_doc(cx)?;
                        s.git_action(vec![
                            "pull".into(),
                            "--ff-only".into(),
                            "--no-rebase".into(),
                        ])
                    }))
                    .when(!self.repo.upstream.is_empty(), |d| {
                        d.child(btn(cx, "推送当前分支", I::ChevronUp, |s, _, _| {
                            s.run_git(|root| push_current(root, None))
                        }))
                    }),
            );
        if self.git_tab == 1 {
            let mut log = scroll_list("log").gap_1();
            for (n, c) in self.repo.commits.iter().enumerate() {
                let oid = c.oid.clone();
                let current = self.git_selection == c.oid;
                log = log.child(
                    click(cx, format!("commit-history{n}"), move |s, _, _| {
                        s.select_git_commit(oid.clone());
                        Ok(())
                    })
                    .p_2()
                    .when(current, |d| d.bg(rgb(TINT)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(text(&c.subject).truncate())
                            .child(
                                hint(format!("{} · {} · {}", c.abbreviated, c.date, c.author))
                                    .truncate(),
                            ),
                    ),
                );
            }
            return d.child(
                row()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .map(|mut d| {
                        d.style().align_items = Some(AlignItems::Stretch);
                        d
                    })
                    .child(col().w(relative(0.38)).child(log))
                    .child(card().p_3().flex_1().min_w_0().child(patch_view(
                        "commit-detail",
                        &self.git_detail,
                        "选择提交查看完整说明与差异",
                    ))),
            );
        }
        if self.git_tab == 2 {
            let mut list = scroll_list("branches").gap_2();
            for (n, branch) in self.repo.branches.iter().enumerate() {
                let value = branch.clone();
                let active = branch == &self.repo.branch_name;
                list = list.child(
                    row()
                        .p_2()
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .child(text(branch).truncate())
                        .child(spacer())
                        .when(active, |d| d.child(pill("当前")))
                        .when(!active, |d| {
                            d.child(
                                click(cx, format!("switch{n}"), move |s, _, cx| {
                                    s.switch_branch(value.clone(), false, cx)
                                })
                                .child(hint("切换")),
                            )
                        }),
                );
            }
            let mut actions = card()
                .child(title("创建并切换分支"))
                .child(self.input("branch"))
                .child(btn(cx, "创建分支", I::Plus, |s, _, cx| {
                    s.switch_branch(s.val("branch", cx).trim().to_owned(), true, cx)
                }));
            if self.repo.upstream.is_empty() && !self.repo.branch_name.is_empty() {
                actions = actions.child(hint("首次推送请选择远程，将只发布当前分支"));
                for remote in &self.repo.remotes {
                    let name = remote.clone();
                    actions = actions.child(btn(
                        cx,
                        format!("发布到 {remote}"),
                        I::ChevronUp,
                        move |s, _, _| {
                            let remote = name.clone();
                            s.run_git(move |root| push_current(root, Some(&remote)))
                        },
                    ));
                }
            }
            return d.child(actions).child(list);
        }
        if self.git_tab == 3 {
            let mut list = scroll_list("worktrees").gap_2();
            if let Some(error) = &self.repo.tree_error {
                list = list.child(hint(format!("无法读取 Git 注册工作树：{error}")));
            } else if self.repo.trees.is_empty() {
                list = list.child(hint("尚未加载工作树；点击刷新"));
            }
            for (n, entry) in self.repo.trees.iter().enumerate() {
                let current = self.repo.current_tree.as_ref() == Some(&entry.path);
                let open_target = entry.clone();
                let remove_target = entry.clone();
                // Confirmation binds the exact displayed identity/state, not a stale index.
                let key = format!("worktree-remove:{entry:?}");
                let confirm = self.git_selection == key;
                let selectable = !entry.bare && entry.prunable.is_none() && !current;
                let removable =
                    selectable && !entry.primary && !entry.detached && entry.locked.is_none();
                let branch = if entry.bare {
                    "裸仓库".into()
                } else if entry.detached {
                    "分离 HEAD".into()
                } else {
                    entry
                        .branch
                        .as_deref()
                        .unwrap_or("未知分支")
                        .trim_start_matches("refs/heads/")
                        .to_owned()
                };
                let mut item = card()
                    .p_3()
                    .gap_2()
                    .child(
                        row()
                            .flex_wrap()
                            .child(title(worktrees::display(&branch)))
                            .child(spacer())
                            .when(current, |d| d.child(pill("当前")))
                            .when(entry.primary, |d| d.child(pill("主工作树")))
                            .when(entry.detached, |d| d.child(pill("分离 HEAD")))
                            .when(entry.locked.is_some(), |d| d.child(pill("已锁定")))
                            .when(entry.prunable.is_some(), |d| d.child(pill("可清理记录"))),
                    )
                    .child(text(worktrees::display(&entry.path.to_string_lossy())))
                    .when_some(entry.head.as_ref(), |d, head| {
                        d.child(hint(format!("HEAD {head}")))
                    })
                    .when_some(entry.locked.as_ref(), |d, reason| {
                        d.child(hint(format!(
                            "锁定原因：{}",
                            if reason.is_empty() {
                                "Git 已锁定".into()
                            } else {
                                worktrees::display(reason)
                            }
                        )))
                    })
                    .when_some(entry.prunable.as_ref(), |d, reason| {
                        d.child(hint(format!(
                            "可清理原因：{}",
                            if reason.is_empty() {
                                "目录失效".into()
                            } else {
                                worktrees::display(reason)
                            }
                        )))
                    });
                if selectable && !self.git_busy {
                    item = item.child(
                        row()
                            .flex_wrap()
                            .child(
                                click(cx, format!("worktree-open-{n}"), move |s, w, cx| {
                                    s.open_registered_worktree(open_target.clone(), w, cx)
                                })
                                .p_2()
                                .gap_1()
                                .child(icon(I::FolderOpen))
                                .child(hint("打开为项目")),
                            )
                            .when(removable && !confirm, |d| {
                                d.child(
                                    click(
                                        cx,
                                        format!("worktree-prepare-remove-{n}"),
                                        move |s, _, _| {
                                            s.git_selection = key.clone();
                                            Ok(())
                                        },
                                    )
                                    .p_2()
                                    .gap_1()
                                    .child(icon(I::Close))
                                    .child(hint("移除工作树…")),
                                )
                            }),
                    );
                }
                if confirm && removable && !self.git_busy {
                    item=item.child(col().p_2().gap_2().border_1().border_color(rgb(0xe1c68e)).rounded_md()
                        .child(hint("将删除该工作树目录（保留分支）。仅允许干净且未使用的注册工作树；含忽略文件、子模块、隐藏索引状态、Studio 会话或后台任务时拒绝。不会强制移除。 请先停止所有外部编辑器和终端对该目录的写入，确认无需要保留的本地文件；外部并发写入无法由 Studio 锁定。"))
                        .child(row().flex_wrap()
                            .child(click(cx,format!("worktree-confirm-remove-{n}"),move |s,_,cx|s.remove_registered_worktree(remove_target.clone(),cx)).p_2().gap_1().child(icon(I::Close)).child(hint("确认移除").text_color(rgb(RED))))
                            .child(click(cx,format!("worktree-cancel-remove-{n}"),|s,_,_|{s.git_selection.clear();Ok(())}).p_2().child(hint("取消")))));
                }
                list = list.child(item);
            }
            return d
                .child(
                    card()
                        .child(title("新建工作树"))
                        .child(hint(
                            "创建独立目录与新分支。打开已有工作树不会切换原目录分支。",
                        ))
                        .child(self.input("branch"))
                        .child(self.input("tree"))
                        .child(btn(cx, "创建分支与工作树", I::Plus, |s, _, cx| {
                            let branch = s.val("branch", cx).trim().to_owned();
                            let path = s.val("tree", cx).trim().to_owned();
                            ensure!(
                                !path.is_empty()
                                    && !path.starts_with('-')
                                    && !path.chars().any(char::is_control),
                                "请填写有效的目录"
                            );
                            s.run_git(move |root| {
                                validate_branch(root, &branch)?;
                                git(root, &["worktree", "add", "-b", &branch, "--", &path])
                            })
                        })),
                )
                .child(list);
        }
        if self.git_tab == 4 {
            return d.child(card().p_3().gap_2()
                .child(title("比较提交、分支或工作区"))
                .child(hint("使用提交 ID、分支、标签或 HEAD~1；目标留空会比较基准与当前工作区（包含暂存，不包含未跟踪文件）。仅查看，不改动本地文件。"))
                .child(row().child(self.input("compare_base")).child(self.input("compare_target"))
                    .child(primary_btn(cx,"比较",I::Search,|s,_,cx|s.request_git_compare(cx)))))
                .child(card().p_3().flex_1().min_h_0().child(patch_view("git-compare",&self.git_detail,"填写比较基准后点击比较")));
        }
        let mut changes = scroll_list("changes").gap_1();
        for (n, (code, file)) in self.repo.changes.iter().enumerate() {
            let f = file.clone();
            let status = code.clone();
            let is_selected = self.git_selection == *file;
            let mut item = row().child(
                click(cx, format!("diff{n}"), move |s, _, _| {
                    s.select_git_file(f.clone(), status.clone());
                    Ok(())
                })
                .flex_1()
                .min_w_0()
                .p_2()
                .when(is_selected, |d| d.bg(rgb(TINT)))
                .child(pill(code))
                .child(
                    col().flex_1().min_w_0().child(text(file).truncate()).when(
                        self.repo.stats.contains_key(file),
                        |d| {
                            let stats = &self.repo.stats[file];
                            let labels = [
                                stats.staged_label().map(|x| format!("暂存 {x}")),
                                stats.working_label().map(|x| format!("工作区 {x}")),
                            ]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · ");
                            d.child(hint(labels).truncate())
                        },
                    ),
                ),
            );
            for staged in [false, true] {
                if (staged && matches!(code.as_bytes().first().copied(), Some(b' ' | b'?')))
                    || (!staged && code.ends_with(' '))
                {
                    continue;
                }
                let f = file.clone();
                item = item.child(
                    click(cx, format!("stage-{n}-{staged}"), move |s, _, _| {
                        s.git_action(vec![
                            if staged { "reset" } else { "add" }.into(),
                            "--".into(),
                            f.clone(),
                        ])
                    })
                    .p_1()
                    .text_size(px(12.))
                    .text_color(rgb(BLUE))
                    .child(if staged { "撤出" } else { "暂存" }),
                );
            }
            changes = changes.child(item);
        }
        d.child(
            row()
                .flex_1()
                .min_h_0()
                .gap_3()
                .map(|mut d| {
                    d.style().align_items = Some(AlignItems::Stretch);
                    d
                })
                .child(
                    col()
                        .w(relative(0.4))
                        .gap_2()
                        .child(title(format!(
                            "{} 个变更 · {} 已暂存",
                            self.repo.changes.len(),
                            self.repo.staged()
                        )))
                        .child(
                            row()
                                .child(btn(cx, "全部暂存", I::Plus, |s, _, _| {
                                    s.git_action(vec![
                                        "add".into(),
                                        "-A".into(),
                                        "--".into(),
                                        ".".into(),
                                    ])
                                }))
                                .child(btn(cx, "全部撤出", I::Undo, |s, _, _| {
                                    s.git_action(vec!["reset".into(), "--".into(), ".".into()])
                                })),
                        )
                        .child(hint(
                            "增删行数按暂存 / 工作区分别统计；大文件或未统计对象不显示数字。",
                        ))
                        .child(changes)
                        .child(self.input("commit"))
                        .child(btn(
                            cx,
                            "AI 生成提交说明 · 先预览",
                            I::Search,
                            |s, _, _| s.start_git_ai_preview(),
                        ))
                        .child(primary_btn(
                            cx,
                            "提交已暂存的改动",
                            I::Check,
                            |s, _, cx| {
                                let msg = s.val("commit", cx);
                                ensure!(!msg.trim().is_empty(), "需要填写提交说明");
                                ensure!(s.repo.staged() > 0, "请先暂存改动");
                                s.git_action(vec!["commit".into(), "-m".into(), msg])
                            },
                        )),
                )
                .child(card().p_3().flex_1().min_w_0().map(|d| {
                    if self.git_ai_active() {
                        d.child(self.git_ai_view(cx))
                    } else {
                        d.child(patch_view("patch", &self.patch, "选择左侧文件查看改动"))
                    }
                })),
        )
    }
    pub fn terminal(&mut self, host: &str, w: &mut Window) -> Result<()> {
        self.terminal_quote = None;
        ensure!(self.project.is_dir(), "请先打开本地工作目录");
        ensure!(!self.project_io_busy(&self.project), "等待项目快照操作完成");
        ensure!(
            self.terminals.len() < 16,
            "终端数量已达到上限，请先关闭不用的终端"
        );
        let t = Terminal::start(&self.project, host)?;
        self.term = self.terminals.len();
        self.terminals.push(t);
        self.page = Shell;
        w.focus(&self.focus);
        Ok(())
    }
    pub fn send_terminal_line(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        let value = self.val("terminal_input", cx);
        let project = self
            .terminals
            .get(self.term)
            .context("请先打开终端")?
            .project
            .clone();
        ensure!(!self.project_io_busy(&project), "等待项目快照操作完成");
        self.invalidate_project_snapshots(&project, "任务期间用户向终端发送命令");
        let t = self.terminals.get_mut(self.term).context("请先打开终端")?;
        t.paste(&value)?;
        t.input("\r")?;
        self.set("terminal_input", "", w, cx);
        w.focus(&self.focus);
        Ok(())
    }
    fn key(&mut self, k: &Keystroke, cx: &mut C) -> Result<()> {
        let project = self
            .terminals
            .get(self.term)
            .context("终端已关闭")?
            .project
            .clone();
        ensure!(!self.project_io_busy(&project), "等待项目快照操作完成");
        if k.key == "enter" || k.key == "return" || k.key == "v" || k.key == "insert" {
            self.invalidate_project_snapshots(&project, "任务期间用户向终端发送输入");
        }
        let t = self.terminals.get_mut(self.term).context("终端已关闭")?;
        let ctrl = k.modifiers.control;
        let shift = k.modifiers.shift;
        let platform = k.modifiers.platform;
        if ((ctrl && shift || platform) && k.key == "v") || (shift && k.key == "insert") {
            if let Some(text) = cx.read_from_clipboard().and_then(|v| v.text()) {
                t.paste(&text)?;
            }
            return Ok(());
        }
        if k.key == "c" && (ctrl || platform) {
            if let Some(text) = t.selected_text() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                return Ok(());
            }
            if shift || platform {
                cx.write_to_clipboard(ClipboardItem::new_string(t.contents()));
                return Ok(());
            }
        }
        if shift && matches!(k.key.as_str(), "pageup" | "pagedown") {
            let step = t.size().0 as isize;
            t.scroll(if k.key == "pageup" { step } else { -step });
            return Ok(());
        }
        // 组合键与 UTF-8 普通字符分开编码，不把多字节键名丢弃。
        let text = terminal_key(
            &k.key,
            k.key_char.as_deref(),
            ctrl,
            k.modifiers.alt,
            shift,
            t.application_cursor(),
        );
        if !text.is_empty() {
            t.input(&text)?;
        }
        Ok(())
    }
    fn terminal_quote_destination(
        &self,
        expected_terminal: uuid::Uuid,
    ) -> Result<terminal_quote::Destination> {
        ensure!(self.save_enabled, "当前历史记录只读，不能添加对话草稿");
        let term = self.terminals.get(self.term).context("当前终端已关闭")?;
        ensure!(
            term.id == expected_terminal && term.project == self.project,
            "终端或项目已切换，请重新选择"
        );
        ensure!(
            !term.is_omp_session(),
            "OMP 专用终端可能包含登录凭据，不支持引用"
        );
        let i = self
            .session
            .context("先打开当前项目中的会话，再选择终端输出")?;
        let session = self.store.sessions.get(i).context("当前会话已关闭")?;
        ensure!(
            session.project == self.project && !session.deleted && !session.archived,
            "先打开当前项目中的可编辑会话"
        );
        Ok(terminal_quote::Destination {
            project: self.project.clone(),
            terminal: term.id,
            session_index: i,
            session_id: session.id.clone(),
        })
    }
    pub(super) fn discard_stale_terminal_quote(&mut self) {
        let stale = self.terminal_quote.as_ref().is_some_and(|offer| {
            self.page != Shell
                || self
                    .terminal_quote_destination(offer.destination.terminal)
                    .map_or(true, |current| current != offer.destination)
        });
        if stale {
            self.terminal_quote = None;
        }
    }
    fn preview_terminal_quote(
        &mut self,
        expected_terminal: uuid::Uuid,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(
            self.page == Shell || (self.page == Chat && self.split),
            "终端视图已改变，请重新选择"
        );
        ensure!(self.terminal_quote.is_none(), "请先确认或取消当前预览");
        ensure!(
            self.project.is_dir() && self.project.canonicalize()? == self.project,
            "项目目录已改变，请重新打开"
        );
        ensure!(
            !composer_is_composing(&self.fields["prompt"], w, cx),
            "请先完成对话输入法组合"
        );
        let destination = self.terminal_quote_destination(expected_terminal)?;
        // Only collect explicitly selected screen coordinates. Never fall
        // back to the full screen or scrollback, even if selection expired.
        let selected = self.terminals[self.term]
            .selected_text()
            .context("请拖选要引用的终端输出，选区失效时请重新选择")?;
        let offer = terminal_quote::Offer::new(destination, selected, self.page == Chat)?;
        self.terminal_quote = Some(offer);
        // Preview is scrollable even from a short Chat split. Do not use
        // go(Shell), which changes the active terminal to the last tab.
        self.page = Shell;
        w.focus(&self.workbench_focus);
        Ok(())
    }
    fn cancel_terminal_quote(&mut self, id: uuid::Uuid, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(
            self.terminal_quote
                .as_ref()
                .is_some_and(|offer| offer.id == id),
            "预览已关闭或改变"
        );
        let offer = self.terminal_quote.take().context("预览已关闭")?;
        if offer.from_split
            && self
                .terminal_quote_destination(offer.destination.terminal)
                .is_ok_and(|current| current == offer.destination)
        {
            self.go(Chat, w, cx)?;
        }
        w.focus(&self.focus);
        Ok(())
    }
    fn confirm_terminal_quote(&mut self, id: uuid::Uuid, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(self.page == Shell, "终端预览已关闭");
        let offer = self.terminal_quote.as_ref().context("预览已关闭")?;
        ensure!(offer.id == id, "预览已改变，请重新选择");
        let current = self.terminal_quote_destination(offer.destination.terminal)?;
        ensure!(
            self.project.is_dir() && self.project.canonicalize()? == self.project,
            "项目目录已改变，请重新打开"
        );
        ensure!(
            !composer_is_composing(&self.fields["prompt"], w, cx),
            "请先完成对话输入法组合"
        );
        // Read the latest live composer after rechecking the scope, not
        // a stale draft captured when the preview opened.
        let next = offer.append(&current, &self.val("prompt", cx))?;
        self.terminal_quote = None;
        self.go(Chat, w, cx)?;
        ensure!(
            self.page == Chat && self.terminal_quote_destination(current.terminal)? == current,
            "会话已改变，未修改草稿"
        );
        self.show_picker = false;
        self.reset_chat_panel(w, cx);
        self.set("prompt", next, w, cx);
        self.keep_draft(cx);
        self.focus_field("prompt", w, cx);
        self.info("已将选中终端输出追加到当前对话草稿，尚未发送；发送前可继续编辑或删除");
        Ok(())
    }
    fn terminal_quote_view(&self, offer: &terminal_quote::Offer, cx: &C) -> Div {
        let id = offer.id;
        let can_show = self
            .store
            .sessions
            .get(offer.destination.session_index)
            .filter(|s| s.id == offer.destination.session_id);
        col()
            .flex_1().min_h_0().gap_3()
            .child(title("引用选中的终端输出 · 先预览"))
            .child(hint(format!("目标会话：{} · 仅选区 {} 字节",
                can_show.map(|s| s.title.as_str()).unwrap_or("会话已改变"), offer.selected_bytes)))
            .child(card().p_3().border_color(rgb(0xd5982c))
                .child(text("终端输出可能包含密码、Token、密钥或私密路径。请完整检查下面将追加的文本；如有敏感内容，请取消并缩小选区。"))
                .child(hint("此预览未保存或上传。确认仅追加到当前会话的普通本地草稿；只有之后主动发送才会交给 OMP / 模型。")))
            .when(offer.transformed, |d| d.child(hint("为避免 OMP 自动展开引用或不可见控制符混淆，ASCII @ 及控制字符已转换为可见的 Unicode 字面转义；下面显示的就是实际追加文本。").text_color(rgb(BLUE))))
            .child(div().id("terminal-quote-preview")
                .flex_1().min_h_0().min_w_0().overflow_scroll()
                .bg(rgb(GRAY)).rounded(px(8.)).p_3()
                .child(mono(offer.preview()).whitespace_nowrap()))
            .child(row().flex_wrap()
                .child(btn(cx, "取消，不修改草稿", I::Close, move |s,w,cx| s.cancel_terminal_quote(id,w,cx)))
                .child(spacer())
                .child(primary_btn(cx, "确认追加到草稿（不发送）", I::Check, move |s,w,cx| s.confirm_terminal_quote(id,w,cx))))
    }
    pub fn terminal_view(&self, cx: &C) -> Div {
        if let Some(offer) = self.terminal_quote.as_ref().filter(|offer| {
            self.page == Shell
                && self
                    .terminal_quote_destination(offer.destination.terminal)
                    .is_ok_and(|current| current == offer.destination)
        }) {
            return self.terminal_quote_view(offer, cx);
        }
        let Some(term) = self
            .terminals
            .get(self.term)
            .filter(|term| term.project == self.project)
        else {
            return col().child(hint("终端已关闭，请新建终端"));
        };
        let (rows, cols) = term.size();
        let id = term.id;
        let head = row()
            .child(hint(if term.closed { &term.exit } else { &term.label }).truncate())
            .child(pill(format!("{cols}×{rows}")))
            .when(term.scrollback() > 0, |d| d.child(hint("历史输出")))
            .child(spacer())
            .when(term.closed, |d| {
                d.child(btn(cx, "重启", I::Redo2, |s, w, _| {
                    s.terminals
                        .get_mut(s.term)
                        .context("终端已关闭")?
                        .restart()?;
                    w.focus(&s.focus);
                    Ok(())
                }))
            })
            .child(
                click(cx, "term-up", |s, _, _| {
                    s.terminals[s.term].scroll(15);
                    Ok(())
                })
                .child(icon(I::ChevronUp)),
            )
            .child(
                click(cx, "term-down", |s, _, _| {
                    s.terminals[s.term].scroll(-15);
                    Ok(())
                })
                .child(icon(I::ChevronDown)),
            )
            .child(
                click(cx, "term-bottom", |s, _, _| {
                    s.terminals[s.term].scroll(isize::MIN);
                    Ok(())
                })
                .child(hint("最新")),
            )
            .when(!term.is_omp_session(), |d| {
                d.child(
                    click(cx, "quote-terminal-selection", move |s, w, cx| {
                        s.preview_terminal_quote(id, w, cx)
                    })
                    .text_color(rgb(if term.has_selection() { BLUE } else { DIM }))
                    .text_size(px(12.))
                    .flex_shrink_0()
                    .p_1()
                    .child("引用选中输出 · 先预览"),
                )
            })
            .child(
                click(cx, "copy-terminal", |s, _, cx| {
                    let t = &s.terminals[s.term];
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        t.selected_text().unwrap_or_else(|| t.contents()),
                    ));
                    Ok(())
                })
                .child(icon(I::Copy)),
            );
        // canvas 的实际布局尺寸用来同步 native PTY 网格，非窗口尺寸估算，分屏也可自动适配。
        let bounds = std::rc::Rc::new(std::cell::RefCell::new(None::<Bounds<Pixels>>));
        let measure_bounds = bounds.clone();
        let down_bounds = bounds.clone();
        let move_bounds = bounds.clone();
        let weak = cx.weak_entity();
        let measure = canvas(
            move |rect, window, _| {
                let fitted = (
                    ((f32::from(rect.size.height) / TERM_LINE_HEIGHT).floor() as u16).clamp(4, 100),
                    ((f32::from(rect.size.width) / TERM_CELL_WIDTH).floor() as u16).clamp(20, 240),
                );
                *measure_bounds.borrow_mut() = Some(rect);
                if fitted != (rows, cols) {
                    window.on_next_frame(move |_, app| {
                        let _ = weak.update(app, |s, cx| {
                            let resize = s
                                .terminals
                                .get_mut(s.term)
                                .filter(|t| t.id == id)
                                .map(|t| t.resize(fitted.0, fitted.1));
                            match resize {
                                Some(Ok(true)) => cx.notify(),
                                Some(Err(error)) => s.report(Err(error)),
                                _ => {}
                            }
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();

        let screen = col()
            .flex_shrink_0()
            .children(term.spans().into_iter().map(|spans| {
                div()
                    .flex()
                    .gap_0()
                    .h(px(TERM_LINE_HEIGHT))
                    .flex_shrink_0()
                    .children(spans.into_iter().map(|span| {
                        let style = span.style;
                        mono(span.text)
                            .w(px(f32::from(span.width) * TERM_CELL_WIDTH))
                            .h(px(TERM_LINE_HEIGHT))
                            .line_height(px(TERM_LINE_HEIGHT))
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .bg(rgb(style.bg))
                            .text_color(rgb(style.fg))
                            .when(style.bold, |d| d.font_weight(FontWeight::SEMIBOLD))
                    }))
            }));
        let grid = div()
            .id("terminal-grid")
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    w.focus(&s.focus);
                    let project = &s.project;
                    if let (Some(rect), Some(t)) = (
                        down_bounds.borrow().as_ref(),
                        s.terminals
                            .get_mut(s.term)
                            .filter(|t| t.id == id && &t.project == project),
                    ) {
                        let (row, col) = terminal_cell(rect, e.position, t.size());
                        t.select_start(row, col, e.click_count > 1);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.dragging() {
                    let project = &s.project;
                    if let (Some(rect), Some(t)) = (
                        move_bounds.borrow().as_ref(),
                        s.terminals
                            .get_mut(s.term)
                            .filter(|t| t.id == id && &t.project == project),
                    ) {
                        let (row, col) = terminal_cell(rect, e.position, t.size());
                        t.select_end(row, col);
                        cx.notify();
                    }
                }
            }))
            .on_scroll_wheel(cx.listener(move |s, e: &ScrollWheelEvent, _, cx| {
                let project = &s.project;
                if let Some(t) = s
                    .terminals
                    .get_mut(s.term)
                    .filter(|t| t.id == id && &t.project == project)
                {
                    let delta = f32::from(e.delta.pixel_delta(px(TERM_LINE_HEIGHT)).y);
                    if delta != 0.0 {
                        let steps =
                            (delta / TERM_LINE_HEIGHT).abs().ceil().clamp(1.0, 100.0) as isize;
                        t.scroll(if delta > 0.0 { steps } else { -steps });
                        cx.notify();
                    }
                }
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
                if s.terminals
                    .get(s.term)
                    .is_some_and(|t| t.id == id && t.project == s.project)
                {
                    let result = s.key(&e.keystroke, cx);
                    s.report(result);
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(screen)
            .child(measure);
        col()
            .gap_2()
            .flex_1()
            .min_h_0()
            .child(head)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .border_1()
                    .border_color(rgb(LINE))
                    .rounded(px(8.))
                    .bg(rgb(workspace::TERM_BG))
                    .child(grid),
            )
            // 普通按键直接转发；输入法通过通用 InputState 完成组合文字后按 Enter 发送。
            .when(!term.closed, |d| {
                d.child(
                    row()
                        .child(hint("输入法"))
                        .child(self.input("terminal_input"))
                        .child(btn(cx, "发送命令", I::ArrowRight, |s, w, cx| {
                            s.send_terminal_line(w, cx)
                        })),
                )
            })
    }
    pub fn shell(&self, cx: &C) -> Div {
        let mut tabs = row().id("terminal-tabs").overflow_x_scroll().flex_1();
        for (i, t) in self
            .terminals
            .iter()
            .enumerate()
            .filter(|(_, t)| t.project == self.project)
        {
            tabs = tabs.child(
                click(cx, format!("term-tab{i}"), move |s, w, _| {
                    if s.term != i {
                        s.terminal_quote = None;
                    }
                    s.term = i;
                    w.focus(&s.focus);
                    Ok(())
                })
                .flex_shrink_0()
                .px_3()
                .py_2()
                .when(i == self.term, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
                .child(icon(I::SquareTerminal))
                .child(format!("{} {}", t.label, i + 1))
                .when(t.closed, |d| d.child(hint("已退出"))),
            );
        }
        col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                row()
                    .child(tabs)
                    .child(btn(cx, "新终端", I::Plus, |s, w, _| s.terminal("", w)))
                    .when(self.terminals.get(self.term).is_some(), |d| {
                        d.child(btn(cx, "关闭", I::Close, |s, _, _| {
                            ensure!(s.term < s.terminals.len(), "终端已关闭");
                            s.terminal_quote = None;
                            s.terminals.remove(s.term);
                            s.split = false;
                            s.term = s
                                .terminals
                                .iter()
                                .rposition(|t| t.project == s.project)
                                .unwrap_or(usize::MAX);
                            Ok(())
                        }))
                    }),
            )
            .child(self.terminal_view(cx))
            .child(hint(
                "点击终端输入 · 滚轮/Shift+PgUp 查看历史 · 拖动选中文本复制 · Ctrl+Shift+V 粘贴",
            ))
    }
    pub fn open_url(&mut self, cx: &mut C) -> Result<()> {
        let url = self.val("url", cx);
        ensure!(
            url.starts_with("https://") || url.starts_with("http://"),
            "请输入完整的 http 或 https 地址"
        );
        cx.open_url(&url);
        self.store.bookmarks.retain(|u| u != &url);
        self.store.bookmarks.insert(0, url);
        self.dirty = true;
        Ok(())
    }
    pub fn connections(&self, cx: &C) -> Stateful<Div> {
        let mut projects = card()
            .child(
                row()
                    .child(title("本地项目"))
                    .child(spacer())
                    .child(primary_btn(
                        cx,
                        "打开文件夹",
                        I::FolderOpen,
                        |s, w, cx| {
                            s.choose(w, cx);
                            Ok(())
                        },
                    )),
            )
            .child(row().child(self.input("folder")).child(btn(
                cx,
                "打开",
                I::ArrowRight,
                |s, w, cx| s.visit(s.val("folder", cx).into(), w, cx),
            )));
        for (i, p) in self.store.projects.iter().enumerate() {
            projects = projects.child(
                row()
                    .child(self.project_row(i, p, cx).flex_1().min_w_0())
                    .when(p != &self.project, |d| {
                        d.child(
                            click(cx, format!("forget{i}"), move |s, _, _| {
                                s.store.projects.remove(i);
                                Ok(())
                            })
                            .child(hint("移出列表")),
                        )
                    }),
            );
        }
        let mut remote = card()
            .child(title("远程终端"))
            .child(hint("通过系统 SSH 连接，文件与 Git 仍使用当前本地项目。"))
            .child(
                row()
                    .child(self.input("host"))
                    .child(btn(cx, "连接 SSH", I::Globe, |s, w, cx| {
                        let host = s.val("host", cx);
                        ensure!(!host.is_empty(), "请输入主机名");
                        s.terminal(&host, w)?;
                        if !s.store.hosts.contains(&host) {
                            s.store.hosts.push(host);
                        }
                        Ok(())
                    }))
                    .when(cfg!(windows), |d| {
                        d.child(btn(cx, "WSL", I::SquareTerminal, |s, w, _| {
                            s.terminal("WSL", w)
                        }))
                    }),
            );
        for host in &self.store.hosts {
            let h = host.clone();
            remote = remote.child(
                click(cx, format!("host{host}"), move |s, w, _| s.terminal(&h, w))
                    .child(icon(I::Globe))
                    .child(host.clone()),
            );
        }
        let mut links = card()
            .child(title("浏览器"))
            .child(row().child(self.input("url")).child(btn(
                cx,
                "在浏览器打开",
                I::ExternalLink,
                |s, _, cx| s.open_url(cx),
            )));
        for url in self.store.bookmarks.iter().take(8) {
            let u = url.clone();
            links = links.child(
                click(cx, format!("link{url}"), move |_, _, cx| {
                    if u.starts_with("http://") || u.starts_with("https://") {
                        cx.open_url(&u);
                    }
                    Ok(())
                })
                .text_color(rgb(BLUE))
                .child(text(url).truncate()),
            );
        }
        scroll_list("connections")
            .child(projects)
            .child(remote)
            .child(links)
    }
    pub fn settings(&self, width: f32, cx: &C) -> Stateful<Div> {
        self.settings_view(width, cx)
    }
}

fn patch_view(id: &'static str, patch: &str, empty: &str) -> Stateful<Div> {
    if patch.is_empty() {
        return scroll_list(id).child(hint(empty));
    }
    let limit = 2_000;
    let mut view = scroll_list(id)
        .gap_0()
        .children(patch.lines().take(limit).map(|line| {
            let (fg, bg) = match line.chars().next() {
                Some('+') => (GREEN, 0xebfaf3),
                Some('-') => (RED, 0xffeff0),
                Some('@') => (BLUE, TINT),
                _ => (INK, 0xffffff),
            };
            mono(line).px_2().bg(rgb(bg)).text_color(rgb(fg))
        }));
    if patch.lines().count() > limit {
        view = view.child(hint("… 显示前 2000 行，请使用系统 Git 查看其余差异"));
    }
    view
}
