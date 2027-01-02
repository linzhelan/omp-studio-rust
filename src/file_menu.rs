//! GPUI native context menu anchored to each visible file row.
use super::*;
use crate::file_actions::{self, ExternalEditor, PreparedEditor, Target};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};

#[derive(Clone, Copy)]
pub(super) enum Origin {
    Tree { compact: bool },
    Search { generation: u64 },
}
#[derive(Clone)]
struct Selection {
    project: PathBuf,
    path: PathBuf,
    directory: bool,
    page: Page,
    origin: Origin,
    session: Option<(usize, String)>,
}
impl Selection {
    fn visible(&self, s: &Studio, cx: &App) -> bool {
        if self.project != s.project || self.page != s.page {
            return false;
        }
        match self.origin {
            Origin::Tree { compact } => {
                if compact {
                    if !s.store.layout.right_visible || s.store.layout.right_changes {
                        return false;
                    }
                } else if s.page != Files
                    || s.content_search
                    || !s.val("filter", cx).trim().is_empty()
                {
                    return false;
                }
                s.file_tree
                    .rows()
                    .0
                    .iter()
                    .any(|r| r.path == self.path && r.directory == self.directory)
            }
            Origin::Search { generation } => {
                if s.page != Files
                    || generation != s.file_generation
                    || self.directory
                    || s.file_search_query != s.val("filter", cx).trim()
                    || s.file_search_content != s.content_search
                {
                    return false;
                }
                if s.content_search {
                    s.hits.iter().any(|(p, _, _)| p == &self.path)
                } else {
                    s.files.iter().any(|p| p == &self.path)
                }
            }
        }
    }
    fn current_session(&self, s: &Studio) -> Option<usize> {
        let (i, id) = self.session.as_ref()?;
        if !s.save_enabled || s.session != Some(*i) {
            return None;
        }
        s.store
            .sessions
            .get(*i)
            .filter(|session| {
                session.id == *id
                    && session.project == self.project
                    && !session.deleted
                    && !session.archived
            })
            .map(|_| *i)
    }
}
#[derive(Clone, Copy)]
enum Action {
    Relative,
    Absolute,
    Reveal,
    Edit,
    Reference,
    Attach,
}
fn dirty(s: &Studio, target: &Target, cx: &App) -> bool {
    let lexical = s.project.join(target.relative());
    s.dirty_documents(cx)
        .iter()
        .any(|p| p == target.path() || p == &lexical)
}
impl Studio {
    pub(crate) fn editor_project_roots(&self) -> Vec<PathBuf> {
        let mut projects = self.store.projects.clone();
        if !self.project.as_os_str().is_empty() && !projects.contains(&self.project) {
            projects.push(self.project.clone());
        }
        projects
    }
    pub(super) fn row_file_menu<E>(
        &self,
        row: E,
        id: &str,
        path: PathBuf,
        directory: bool,
        origin: Origin,
        cx: &C,
    ) -> AnyElement
    where
        E: ParentElement + Styled + IntoElement + 'static,
    {
        let session = self.session.and_then(|i| {
            self.store
                .sessions
                .get(i)
                .filter(|session| {
                    session.project == self.project
                        && !session.deleted
                        && !session.archived
                        && self.save_enabled
                })
                .map(|session| (i, session.id.clone()))
        });
        let selection = Selection {
            project: self.project.clone(),
            path,
            directory,
            page: self.page,
            origin,
            session,
        };
        let weak = cx.weak_entity();
        // ContextMenuExt's internal ID is fixed. A unique outer anchor per
        // tree/search row avoids sharing popup state across sibling rows.
        div()
            .id(SharedString::from(format!("{id}-menu-anchor")))
            .w_full()
            .child(row.context_menu(move |menu, _w, cx| {
                let Some(studio) = weak.upgrade() else {
                    return menu.label("工作区已关闭");
                };
                let s = studio.read(cx);
                if !selection.visible(s, cx) {
                    return menu.label("文件树或项目已改变，请刷新");
                }
                let target =
                    match Target::capture(&selection.project, &selection.path, selection.directory)
                    {
                        Ok(t) => t,
                        Err(_) => return menu.label("文件路径已改变或不安全，请刷新"),
                    };
                let can_draft = selection.current_session(s).is_some();
                let unsaved = !target.directory() && dirty(s, &target, cx);
                let chosen_editor = s.store.external_editor.clone();
                let item = |label: &str, action: Action, disabled: bool| {
                    let expected_editor = chosen_editor.clone();
                    let selection = selection.clone();
                    let target = target.clone();
                    let weak = weak.clone();
                    PopupMenuItem::new(label.to_owned())
                        .disabled(disabled)
                        .on_click(move |_, w, app| {
                            let _ = weak.update(app, |s, cx| {
                                let result = s.run_file_menu(
                                    &selection,
                                    &target,
                                    action,
                                    &expected_editor,
                                    w,
                                    cx,
                                );
                                s.report(result);
                                cx.notify();
                            });
                        })
                };
                let mut menu = menu
                    .label(name(target.relative()))
                    .item(item("复制项目相对路径", Action::Relative, false))
                    .item(item("复制完整绝对路径", Action::Absolute, false))
                    .item(item(
                        if directory {
                            "在系统文件管理器中定位文件夹"
                        } else {
                            "在系统文件管理器中定位文件"
                        },
                        Action::Reveal,
                        false,
                    ))
                    .separator();
                if !directory {
                    menu = menu.item(item(
                        if chosen_editor.is_some() {
                            if file_actions::trusted_editor_available() {
                                "在已选外部 IDE 中打开"
                            } else {
                                "已选外部 IDE（此平台不可用）"
                            }
                        } else if file_actions::editor_available() {
                            "使用系统文本编辑动作打开"
                        } else {
                            "外部文本编辑动作（此平台未验证）"
                        },
                        Action::Edit,
                        unsaved
                            || if chosen_editor.is_some() {
                                !file_actions::trusted_editor_available()
                            } else {
                                !file_actions::editor_available()
                            },
                    ));
                }
                menu = menu.item(item(
                    "添加 @ 引用到当前对话草稿",
                    Action::Reference,
                    !can_draft || unsaved,
                ));
                if !directory {
                    menu = menu.item(item(
                        "添加文件附件到当前对话草稿",
                        Action::Attach,
                        !can_draft || unsaved,
                    ));
                }
                if !can_draft {
                    menu = menu.label("先打开当前项目的可编辑会话");
                }
                if unsaved {
                    menu = menu.label("文件有未保存的 Studio 草稿，先保存或放弃");
                }
                if !directory && (chosen_editor.is_some() || file_actions::editor_available()) {
                    menu = menu.label("外部编辑仅支持验证通过的普通文本；不执行文件");
                }
                menu
            }))
            .into_any_element()
    }
    fn run_file_menu(
        &mut self,
        selection: &Selection,
        target: &Target,
        action: Action,
        expected_editor: &Option<ExternalEditor>,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        ensure!(
            selection.visible(self, cx),
            "文件行或当前项目已改变，请重新选择"
        );
        target.validate(&self.project)?;
        match action {
            Action::Relative => {
                cx.write_to_clipboard(ClipboardItem::new_string(target.relative_text()?));
                self.info("已复制项目相对路径");
            }
            Action::Absolute => {
                cx.write_to_clipboard(ClipboardItem::new_string(target.absolute_text()?));
                self.info("已复制完整绝对路径");
            }
            Action::Reveal => {
                // GPUI uses Explorer/Finder/FileManager1 (with directory
                // fallback), not a shell. It has no completion result.
                cx.reveal_path(&target.system_path());
                self.info("已请求系统文件管理器定位；如未打开可复制路径");
            }
            Action::Edit => {
                ensure!(
                    !target.directory() && !dirty(self, target, cx),
                    "先保存或放弃未保存的 Studio 草稿，再打开外部编辑器"
                );
                ensure!(
                    !self.project_io_busy(&self.project),
                    "等待当前项目后台操作完成"
                );
                ensure!(
                    &self.store.external_editor == expected_editor,
                    "当前外部编辑器设置已改变，请重新打开菜单"
                );
                let target = target.clone();
                if let Some(editor) = expected_editor.clone() {
                    ensure!(
                        file_actions::trusted_editor_available(),
                        "此平台未提供自选 IDE 安全启动"
                    );
                    let selection = selection.clone();
                    let projects = self.editor_project_roots();
                    let expected = editor.clone();
                    let task_target = target.clone();
                    let task_projects = projects.clone();
                    let task = cx.background_executor().spawn(async move {
                        PreparedEditor::prepare(editor, &task_target, &task_projects)
                    });
                    cx.spawn_in(w, async move |weak, cx| {
                        let prepared = task.await;
                        let _ = weak.update_in(cx, |s, _, cx| {
                            let result = (|| {
                                ensure!(
                                    selection.visible(s, cx)
                                        && s.store.external_editor.as_ref() == Some(&expected)
                                        && s.editor_project_roots() == projects,
                                    "文件行、工作区或外部编辑器设置已改变，请重新选择"
                                );
                                ensure!(
                                    !dirty(s, &target, cx) && !s.project_io_busy(&s.project),
                                    "项目有未保存草稿或正在后台操作，请先处理"
                                );
                                target.validate(&s.project)?;
                                prepared?.launch(&target, &projects)?;
                                s.info("已请求选定的外部 IDE 打开文件");
                                Ok(())
                            })();
                            s.report(result);
                            cx.notify();
                        });
                    })
                    .detach();
                } else {
                    self.job(
                        move || Ok(file_actions::launch_editor(&target)),
                        |s, result| match result {
                            Ok(()) => s.info("系统已接受文本编辑请求"),
                            Err(e) => s.report(Err(e)),
                        },
                    );
                }
            }
            Action::Reference | Action::Attach => {
                let i = selection
                    .current_session(self)
                    .context("当前会话已改变，请重新选择")?;
                ensure!(
                    !dirty(self, target, cx),
                    "先保存或放弃未保存草稿，避免引用或附加旧磁盘内容"
                );
                ensure!(
                    !self.project_io_busy(&self.project),
                    "等待当前项目后台操作完成"
                );
                ensure!(
                    !composer_is_composing(&self.fields["prompt"], w, cx),
                    "请先完成输入法组合"
                );
                match action {
                    Action::Reference => self.add_tree_reference(i, target, w, cx)?,
                    Action::Attach => self.add_tree_attachment(i, target, w, cx)?,
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }
}
