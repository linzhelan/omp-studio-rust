use super::*;
use workspace::{
    commit_detail, create_entry, diff, directory, find_files, git, push_current, search_content,
    terminal_key, validate_branch,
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
    pub fn index(&mut self, cx: &C) {
        let p = self.project.clone();
        let dir = self.file_dir.clone();
        let q = self.val("filter", cx);
        let content = self.content_search;
        self.file_generation = self.file_generation.wrapping_add(1);
        let generation = self.file_generation;
        self.file_loading = true;
        self.file_truncated = false;
        self.files.clear();
        self.file_dirs.clear();
        self.hits.clear();
        self.job(
            move || {
                let result = if content {
                    search_content(&p, q.trim())
                        .map(|r| (Vec::new(), HashSet::new(), r.hits, r.truncated))
                } else {
                    let list = if q.trim().is_empty() {
                        directory(&p, &dir)
                    } else {
                        find_files(&p, &q)
                    };
                    list.map(|r| (r.paths, r.directories, Vec::new(), r.truncated))
                };
                Ok((p, generation, result))
            },
            |s, (p, generation, result)| {
                // 丢弃旧项目、旧关键词或旧目录的异步完成结果。
                if s.project != p || s.file_generation != generation {
                    return;
                }
                s.file_loading = false;
                match result {
                    Ok((paths, dirs, hits, truncated)) => {
                        s.files = paths;
                        s.file_dirs = dirs;
                        s.hits = hits;
                        s.file_truncated = truncated;
                    }
                    Err(error) => s.report(Err(error)),
                }
            },
        );
    }
    pub fn enter_directory(&mut self, path: PathBuf, w: &mut Window, cx: &mut C) -> Result<()> {
        self.file_dir = path;
        self.content_search = false;
        self.set("filter", "", w, cx);
        self.index(cx);
        Ok(())
    }
    fn create_file_entry(&mut self, is_directory: bool, w: &mut Window, cx: &mut C) -> Result<()> {
        ensure!(!self.git_busy, "等待 Git 操作完成");
        if !is_directory {
            self.check_doc(cx)?;
        }
        let name = self.val("new_path", cx);
        let path = create_entry(&self.project, &self.file_dir, &name, is_directory)?;
        self.set("new_path", "", w, cx);
        if is_directory {
            self.enter_directory(path, w, cx)?;
        } else {
            self.content_search = false;
            self.set("filter", "", w, cx);
            self.index(cx);
            self.open_file(&path, 0, w, cx)?;
        }
        self.info("已新建，未覆盖已有文件");
        Ok(())
    }
    pub fn open_file(
        &mut self,
        path: &Path,
        line: usize,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        self.check_doc(cx)?;
        ensure!(!self.git_busy, "等待 Git 操作完成后再打开文件");
        let doc = Document::open(&self.project, path)?;
        let lang = match path.extension().and_then(|s| s.to_str()).unwrap_or("") {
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
        let target_line = line.min(doc.original.lines().count().max(1));
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .code_editor(lang)
                .line_number(true)
                .default_value(doc.original.clone())
        });
        self.fields.insert("editor".into(), field);
        self.doc = Some(doc);
        self.page = Files;
        if target_line > 0 {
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

    pub fn save_document(&mut self, cx: &mut C) -> Result<()> {
        ensure!(!self.git_busy, "等待 Git 操作完成后再保存");
        let doc = self.doc.as_ref().context("请先打开文件")?;
        let text = self.val("editor", cx);
        if text == doc.original {
            self.info("没有需要保存的修改");
            return Ok(());
        }
        self.doc
            .as_mut()
            .unwrap()
            .save(text, &home().join("backups"))?;
        self.info("已保存，旧版本已备份");
        Ok(())
    }
    fn previous(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        self.check_doc(cx)?;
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
                self.info("已载入上一个版本，保存后生效");
                return Ok(());
            }
        }
        anyhow::bail!("此文件暂无备份")
    }
    pub fn file_page(&self, cx: &C) -> Div {
        let mut tree = scroll_list("tree").gap_1();
        let rows: Vec<_> = if self.content_search {
            self.hits.clone()
        } else {
            self.files
                .iter()
                .map(|p| (p.clone(), 0, String::new()))
                .collect()
        };
        for (id, (path, line, summary)) in rows.into_iter().enumerate() {
            let is_dir = self.file_dirs.contains(&path);
            let label = if line != 0 {
                format!("{}:{line}", path.display())
            } else if self.val("filter", cx).trim().is_empty() {
                name(&path)
            } else {
                path.display().to_string()
            };
            let current = self
                .doc
                .as_ref()
                .is_some_and(|d| d.path == self.project.join(&path));
            tree = tree.child(
                click(cx, format!("file{id}"), move |s, w, cx| {
                    if is_dir {
                        s.enter_directory(path.clone(), w, cx)
                    } else {
                        s.open_file(&path, line, w, cx)
                    }
                })
                .py_2()
                .px_2()
                .when(current, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
                .child(icon(if is_dir { I::FolderOpen } else { I::File }))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(text(label).text_size(px(13.)).truncate())
                        .when(line > 0, |d| d.child(hint(summary).truncate())),
                ),
            );
        }
        if self.file_loading {
            tree = tree.child(hint("正在读取…").p_2());
        } else if self.files.is_empty() && self.hits.is_empty() {
            tree = tree.child(
                hint(
                    if self.content_search && self.val("filter", cx).is_empty() {
                        "输入内容后搜索"
                    } else {
                        "没有匹配的文件"
                    },
                )
                .p_2(),
            );
        }
        let mut pane = col().flex_1().min_w_0().gap_3();
        if let Some(doc) = &self.doc {
            let dirty = doc.original != self.val("editor", cx);
            pane = pane
                .child(
                    row()
                        .child(title(name(&doc.path)).truncate())
                        .when(dirty, |d| d.child(pill("未保存")))
                        .child(spacer())
                        .child(btn(cx, "重新读取", I::Redo2, |s, w, cx| {
                            let path = s.doc.as_ref().context("请打开文件")?.path.clone();
                            s.open_file(&path, 0, w, cx)
                        }))
                        .child(btn(cx, "上次保存前", I::Undo, |s, w, cx| {
                            s.previous(w, cx)
                        }))
                        .child(btn(cx, "放弃修改", I::Close, |s, w, cx| {
                            s.set("editor", s.doc.as_ref().unwrap().original.clone(), w, cx);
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
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.input("editor").h_full()),
                )
                .child(
                    row()
                        .child(btn(cx, "附到对话", I::Plus, |s, w, cx| {
                            s.check_doc(cx)?;
                            let path = s.doc.as_ref().unwrap().path.clone();
                            s.go(Chat, w, cx)?;
                            if let Some(i) = s.session {
                                s.add_attachments(i, vec![path])?;
                            }
                            Ok(())
                        }))
                        .child(spacer())
                        .child(primary(btn(
                            cx,
                            "保存文件 · Ctrl+S",
                            I::Check,
                            |s, _, cx| s.save_document(cx),
                        ))),
                );
        } else {
            pane = pane
                .justify_center()
                .items_center()
                .child(badge(I::File))
                .child(title("选择文件以开始编辑"))
                .child(hint("支持 2 MB 以内的 UTF-8 文本文件"));
        }
        col()
            .flex_1()
            .min_h_0()
            .gap_4()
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
                    .child(primary(btn(cx, "搜索", I::Search, |s, _, cx| {
                        s.index(cx);
                        Ok(())
                    })))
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
                                    .child(btn(cx, "上一级", I::ChevronUp, |s, w, cx| {
                                        let parent =
                                            s.file_dir.parent().unwrap_or(Path::new("")).to_owned();
                                        s.enter_directory(parent, w, cx)
                                    }))
                                    .child(btn(cx, "根目录", I::FolderOpen, |s, w, cx| {
                                        s.enter_directory(PathBuf::new(), w, cx)
                                    }))
                                    .child(btn(cx, "刷新", I::Redo2, |s, _, cx| {
                                        s.index(cx);
                                        Ok(())
                                    })),
                            )
                            .child(hint(format!("目录：/{}", self.file_dir.display())).truncate())
                            .child(hint(if self.file_truncated {
                                "结果已达数量或扫描预算上限，请缩小关键词/目录"
                            } else if self.content_search {
                                "全项目搜索 · 跳过二进制及超过 1 MB 的文件"
                            } else if self.val("filter", cx).trim().is_empty() {
                                "当前目录 · 展开文件夹按需加载"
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
        self.git_busy = true;
        self.git_generation = self.git_generation.wrapping_add(1);
        let generation = self.git_generation;
        let p = self.project.clone();
        self.patch.clear();
        self.git_detail.clear();
        self.git_selection.clear();
        self.job(
            move || {
                let result = action(&p);
                Ok((p, generation, result))
            },
            |s, (p, generation, result)| {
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

    pub fn git_page(&self, cx: &C) -> Div {
        let mut tabs = group();
        for (n, label) in ["文件变更", "提交历史", "分支", "工作树"]
            .into_iter()
            .enumerate()
        {
            tabs = tabs.child(tab(cx, label, self.git_tab == n, move |s, _, _| {
                s.git_tab = n;
                s.git_selection.clear();
                s.patch.clear();
                s.git_detail.clear();
                Ok(())
            }));
        }
        let mut d = col()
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
            return d
                .child(
                    card()
                        .child(title("新建工作树"))
                        .child(self.input("branch"))
                        .child(self.input("tree"))
                        .child(btn(cx, "创建分支与工作树", I::Plus, |s, _, cx| {
                            let branch = s.val("branch", cx).trim().to_owned();
                            let path = s.val("tree", cx);
                            ensure!(
                                !path.trim().is_empty() && !path.starts_with('-'),
                                "请填写有效的目录"
                            );
                            s.run_git(move |root| {
                                validate_branch(root, &branch)?;
                                git(root, &["worktree", "add", "-b", &branch, "--", &path])
                            })
                        })),
                )
                .child(scroll_list("worktrees").child(mono(&self.repo.trees)));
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
                .child(text(file).truncate()),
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
                        .child(changes)
                        .child(self.input("commit"))
                        .child(primary(btn(
                            cx,
                            "提交已暂存的改动",
                            I::Check,
                            |s, _, cx| {
                                let msg = s.val("commit", cx);
                                ensure!(!msg.trim().is_empty(), "需要填写提交说明");
                                ensure!(s.repo.staged() > 0, "请先暂存改动");
                                s.git_action(vec!["commit".into(), "-m".into(), msg])
                            },
                        ))),
                )
                .child(card().p_3().flex_1().min_w_0().child(patch_view(
                    "patch",
                    &self.patch,
                    "选择左侧文件查看改动",
                ))),
        )
    }
    pub fn terminal(&mut self, host: &str, w: &mut Window) -> Result<()> {
        ensure!(self.project.is_dir(), "请先打开本地工作目录");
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
        let t = self.terminals.get_mut(self.term).context("请先打开终端")?;
        t.paste(&value)?;
        t.input("\r")?;
        self.set("terminal_input", "", w, cx);
        w.focus(&self.focus);
        Ok(())
    }
    fn key(&mut self, k: &Keystroke, cx: &mut C) -> Result<()> {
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
    pub fn terminal_view(&self, cx: &C) -> Div {
        let Some(term) = self.terminals.get(self.term) else {
            return col().child(hint("终端已关闭，请新建终端"));
        };
        let (rows, cols) = term.size();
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
        let id = term.id;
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
                    if let (Some(rect), Some(t)) =
                        (down_bounds.borrow().as_ref(), s.terminals.get_mut(s.term))
                    {
                        let (row, col) = terminal_cell(rect, e.position, t.size());
                        t.select_start(row, col, e.click_count > 1);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.dragging() {
                    if let (Some(rect), Some(t)) =
                        (move_bounds.borrow().as_ref(), s.terminals.get_mut(s.term))
                    {
                        let (row, col) = terminal_cell(rect, e.position, t.size());
                        t.select_end(row, col);
                        cx.notify();
                    }
                }
            }))
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                if let Some(t) = s.terminals.get_mut(s.term) {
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
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                let result = s.key(&e.keystroke, cx);
                s.report(result);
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
                    .child(primary(btn(
                        cx,
                        "打开文件夹",
                        I::FolderOpen,
                        |s, w, cx| {
                            s.choose(w, cx);
                            Ok(())
                        },
                    ))),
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
    pub fn settings(&self, cx: &C) -> Stateful<Div> {
        let mut levels = group();
        for (level, label) in [
            ("", "自动"),
            ("off", "关闭"),
            ("low", "低"),
            ("medium", "中"),
            ("high", "高"),
            ("xhigh", "极高"),
        ] {
            levels = levels.child(tab(
                cx,
                label,
                self.store.thinking == level,
                move |s, _, _| {
                    s.store.thinking = level.into();
                    Ok(())
                },
            ));
        }
        let mut actions = row();
        for (label, args) in [
            ("登录账号", vec!["login"]),
            ("模型列表", vec!["models"]),
            ("已装插件", vec!["plugin", "list"]),
            ("插件诊断", vec!["plugin", "doctor"]),
        ] {
            actions = actions.child(btn(cx, label, I::SquareTerminal, move |s, w, cx| {
                let term = Terminal::omp(&s.project, s.val("runtime", cx).trim(), label, &args)?;
                s.term = s.terminals.len();
                s.terminals.push(term);
                s.page = Shell;
                w.focus(&s.focus);
                Ok(())
            }));
        }
        let runtime=card()
            .child(row().child(badge(I::Bot)).child(title("oh-my-pi")).child(pill(&self.version)).child(spacer())
            .child(btn(cx,"安装说明",I::ExternalLink,|_,_,cx|{
                cx.open_url("https://github.com/can1357/oh-my-pi#install");Ok(())
            })))
            .child(hint("首次使用请点击登录账号，用终端右上的向上按钮查看服务商，输入对应序号并回车。已有登录会自动沿用。"))
            .child(actions)
            .child(row().child(self.input("runtime")).child(btn(cx,"检查运行环境",I::Redo2,|s,_,cx|{
                s.store.runtime=s.val("runtime",cx).trim().into();s.detect();Ok(())
            })));
        let access = group()
            .child(tab(cx, "仅对话", self.store.readonly, |s, _, _| {
                s.store.readonly = true;
                Ok(())
            }))
            .child(tab(
                cx,
                "使用 OMP 工具",
                !self.store.readonly,
                |s, _, _| {
                    s.store.readonly = false;
                    Ok(())
                },
            ));
        let defaults = card()
            .child(title("新对话默认设置"))
            .child(hint("模型标识"))
            .child(self.input("model"))
            .child(row().child(hint("思考强度")).child(levels))
            .child(row().child(hint("工具权限")).child(access))
            .child(hint(
                "启用工具后，OMP 可以按其自身配置读写文件和执行命令。仅在信任的项目中使用。",
            ))
            .child(
                row().child(primary(btn(cx, "保存设置", I::Check, |s, _, cx| {
                    s.store.runtime = s.val("runtime", cx).trim().into();
                    s.store.model = s.val("model", cx).trim().into();
                    s.detect();
                    s.info("已保存，将用于新对话");
                    s.save();
                    Ok(())
                }))),
            );
        let snapshots=card()
            .child(row().child(title("任务前代码快照")).child(spacer()).child(group()
            .child(tab(cx,"关闭",!self.store.checkpoints,|s,_,_|{s.store.checkpoints=false;Ok(())}))
            .child(tab(cx,"开启",self.store.checkpoints,|s,_,_|{s.store.checkpoints=true;Ok(())}))))
            .child(hint("仅适用于 Git 项目。每次发送前，备份已跟踪的文本到本地，可能包括敏感内容。每份最多 32 MB，单文件限 2 MB。"));
        let about = card()
            .child(title("OMP Studio  ·  0.1.0"))
            .child(hint(format!(
                "会话和编辑备份以明文保存在本机 {}",
                home().display()
            )))
            .child(
                row()
                    .child(btn(cx, "项目主页", I::GitHub, |_, _, cx| {
                        cx.open_url("https://github.com/linzhelan/omp-studio-rust");
                        Ok(())
                    }))
                    .child(btn(cx, "查看更新", I::ExternalLink, |_, _, cx| {
                        cx.open_url("https://github.com/linzhelan/omp-studio-rust/actions");
                        Ok(())
                    })),
            );
        scroll_list("settings")
            .gap_5()
            .child(runtime)
            .child(defaults)
            .child(snapshots)
            .child(about)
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
