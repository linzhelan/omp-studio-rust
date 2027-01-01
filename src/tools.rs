use super::*;
use workspace::{diff, files, git, search};
impl Studio {
    pub fn index(&mut self, cx: &C) {
        let p = self.project.clone();
        let q = self.val("filter", cx);
        let content = self.content_search;
        self.job(
            move || {
                let (paths, hits) = if content {
                    (vec![], search(&p, &q))
                } else {
                    (files(&p, &q), vec![])
                };
                Ok((p, paths, hits))
            },
            |s, (p, f, h)| {
                if s.project == p {
                    s.files = f;
                    s.hits = h;
                }
            },
        );
    }
    pub fn open_file(
        &mut self,
        path: &Path,
        line: usize,
        w: &mut Window,
        cx: &mut C,
    ) -> Result<()> {
        self.check_doc(cx)?;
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
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .code_editor(lang)
                .line_number(true)
                .default_value(doc.original.clone())
        });
        self.fields.insert("editor".into(), field);
        self.doc = Some(doc);
        self.page = Files;
        if line > 0 {
            self.fields["editor"].update(cx, |f, cx| {
                f.set_cursor_position(
                    gpui_component::input::Position::new((line - 1) as u32, 0),
                    w,
                    cx,
                )
            });
        }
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
            let (p, text): (PathBuf, String) = serde_json::from_slice(&std::fs::read(e.path())?)?;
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
            let label = if line == 0 {
                path.display().to_string()
            } else {
                format!("{}:{line}", path.display())
            };
            let current = self
                .doc
                .as_ref()
                .is_some_and(|d| d.path == self.project.join(&path));
            tree = tree.child(
                click(cx, format!("file{id}"), move |s, w, cx| {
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
                ),
            );
        }
        let mut pane = col().flex_1().min_w_0().gap_3();
        if let Some(doc) = &self.doc {
            pane = pane
                .child(
                    row()
                        .child(title(name(&doc.path)).truncate())
                        .child(spacer())
                        .child(btn(cx, "上次保存前", I::Undo, |s, w, cx| {
                            s.previous(w, cx)
                        }))
                        .child(btn(cx, "放弃修改", I::Close, |s, w, cx| {
                            s.set("editor", s.doc.as_ref().unwrap().original.clone(), w, cx);
                            Ok(())
                        })),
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
                            s.attachments
                                .entry(s.session.unwrap())
                                .or_default()
                                .push(path);
                            Ok(())
                        }))
                        .child(spacer())
                        .child(primary(btn(cx, "保存文件", I::Check, |s, _, cx| {
                            let text = s.val("editor", cx);
                            s.doc
                                .as_mut()
                                .unwrap()
                                .save(text, &home().join("backups"))?;
                            s.info("已保存，旧版本已备份");
                            Ok(())
                        }))),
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
                    }))),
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
                            .w(relative(0.32))
                            .gap_3()
                            .pr_3()
                            .border_r_1()
                            .border_color(rgb(LINE))
                            .child(hint(if self.content_search {
                                "前 500 个文件 · 最多 150 条"
                            } else {
                                "项目文件 · 最多显示 500 个"
                            }))
                            .child(tree),
                    )
                    .child(pane),
            )
    }
    pub fn refresh_git(&mut self) {
        self.patch.clear();
        let p = self.project.clone();
        self.job(
            move || Ok((Repo::read(&p)?, p)),
            |s, (repo, p)| {
                if p == s.project {
                    s.repo = repo;
                }
            },
        );
    }
    fn git_action(&mut self, args: Vec<String>) {
        let p = self.project.clone();
        self.job(
            move || {
                let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
                Ok((git(&p, &refs)?, p))
            },
            |s, (msg, p)| {
                if p == s.project {
                    s.info(if msg.is_empty() {
                        "操作完成".into()
                    } else {
                        msg
                    });
                    s.refresh_git();
                }
            },
        );
    }
    pub fn git_page(&self, cx: &C) -> Div {
        let mut tabs = group();
        for (n, label) in ["文件变更", "提交历史", "工作树"].into_iter().enumerate() {
            tabs = tabs.child(tab(cx, label, self.git_tab == n, move |s, _, _| {
                s.git_tab = n;
                Ok(())
            }));
        }
        let mut d = col().flex_1().min_h_0().gap_4().child(
            row()
                .child(tabs)
                .child(spacer())
                .child(hint(&self.repo.branch).truncate())
                .child(btn(cx, "刷新", I::Redo2, |s, _, _| {
                    s.refresh_git();
                    Ok(())
                })),
        );
        if self.git_tab == 1 {
            return d.child(
                scroll_list("log").children(
                    self.repo
                        .log
                        .lines()
                        .map(|l| mono(l).py_2().border_b_1().border_color(rgb(LINE))),
                ),
            );
        }
        if self.git_tab == 2 {
            return d
                .child(
                    card()
                        .child(title("新建工作树"))
                        .child(self.input("branch"))
                        .child(self.input("tree"))
                        .child(btn(cx, "创建分支与工作树", I::Plus, |s, _, cx| {
                            let b = s.val("branch", cx);
                            let p = s.val("tree", cx);
                            ensure!(
                                !b.is_empty()
                                    && !p.is_empty()
                                    && !b.starts_with('-')
                                    && !p.starts_with('-'),
                                "请填写有效的分支名和目录"
                            );
                            s.git_action(vec!["worktree".into(), "add".into(), "-b".into(), b, p]);
                            Ok(())
                        })),
                )
                .child(scroll_list("worktrees").child(mono(&self.repo.trees)));
        }
        let mut changes = scroll_list("changes").gap_1();
        for (n, (code, file)) in self.repo.changes.iter().enumerate() {
            let f = file.clone();
            let status = code.clone();
            let mut item = row().child(
                click(cx, format!("diff{n}"), move |s, _, _| {
                    let p = s.project.clone();
                    let f = f.clone();
                    let c = status.clone();
                    s.job(
                        move || Ok((diff(&p, &f, &c)?, p)),
                        |s, (patch, p)| {
                            if s.project == p {
                                s.patch = patch;
                            }
                        },
                    );
                    Ok(())
                })
                .flex_1()
                .min_w_0()
                .p_2()
                .child(pill(code))
                .child(text(file).truncate()),
            );
            for staged in [false, true] {
                if (staged && matches!(code.as_bytes()[0], b' ' | b'?'))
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
                        ]);
                        Ok(())
                    })
                    .p_1()
                    .text_size(px(12.))
                    .text_color(rgb(BLUE))
                    .child(if staged { "撤出" } else { "暂存" }),
                );
            }
            changes = changes.child(item);
        }
        let patch = if self.patch.is_empty() {
            scroll_list("patch").child(hint("选择左侧文件查看改动"))
        } else {
            scroll_list("patch")
                .gap_0()
                .children(self.patch.lines().take(2000).map(|l| {
                    let (fg, bg) = match l.chars().next() {
                        Some('+') => (GREEN, 0xebfaf3),
                        Some('-') => (RED, 0xffeff0),
                        Some('@') => (BLUE, TINT),
                        _ => (INK, 0xffffff),
                    };
                    mono(l).px_2().bg(rgb(bg)).text_color(rgb(fg))
                }))
        };
        d = d.child(
            row()
                .map(|mut d| {
                    d.style().align_items = Some(AlignItems::Stretch);
                    d
                })
                .flex_1()
                .min_h_0()
                .gap_4()
                .child(
                    col()
                        .w(relative(0.4))
                        .gap_3()
                        .child(title(format!("{} 个变更", self.repo.changes.len())))
                        .child(changes)
                        .child(self.input("commit"))
                        .child(primary(btn(
                            cx,
                            "提交已暂存的改动",
                            I::Check,
                            |s, _, cx| {
                                let msg = s.val("commit", cx);
                                ensure!(!msg.trim().is_empty(), "需要填写提交说明");
                                s.git_action(vec!["commit".into(), "-m".into(), msg]);
                                Ok(())
                            },
                        ))),
                )
                .child(card().p_3().flex_1().min_w_0().child(patch)),
        );
        d
    }
    pub fn terminal(&mut self, host: &str, w: &mut Window) -> Result<()> {
        ensure!(self.project.is_dir(), "请先打开本地工作目录");
        let t = Terminal::start(&self.project, host)?;
        self.term = self.terminals.len();
        self.terminals.push(t);
        self.page = Shell;
        w.focus(&self.focus);
        Ok(())
    }
    fn key(&mut self, k: &Keystroke, cx: &mut C) -> Result<()> {
        let t = self.terminals.get_mut(self.term).context("终端已关闭")?;
        let ctrl = k.modifiers.control;
        if (ctrl && k.modifiers.shift || k.modifiers.platform) && k.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|v| v.text()) {
                t.input(&text)?;
            }
            return Ok(());
        }
        if ctrl && k.key.len() == 1 && k.key.as_bytes()[0].is_ascii_alphabetic() {
            return t.input(&((k.key.as_bytes()[0] & 31) as char).to_string());
        }
        let text = match k.key.as_str() {
            "enter" => "\r",
            "space" => " ",
            "backspace" => "\x7f",
            "escape" => "\x1b",
            "up" => "\x1b[A",
            "down" => "\x1b[B",
            "right" => "\x1b[C",
            "left" => "\x1b[D",
            "tab" => "\t",
            "delete" => "\x1b[3~",
            "home" => "\x1b[H",
            "end" => "\x1b[F",
            _ => k
                .key_char
                .as_deref()
                .unwrap_or_else(|| if k.key.len() == 1 { &k.key } else { "" }),
        };
        t.input(text)
    }
    pub fn terminal_view(&self, cx: &C) -> Div {
        let Some(term) = self.terminals.get(self.term) else {
            return col().child(hint("终端已关闭"));
        };
        let head = row()
            .child(hint(if term.closed {
                "进程已退出"
            } else {
                &term.label
            }))
            .child(spacer())
            .child(
                click(cx, "up", |s, _, _| {
                    s.terminals[s.term].scroll(15);
                    Ok(())
                })
                .child(icon(I::ChevronUp)),
            )
            .child(
                click(cx, "down", |s, _, _| {
                    s.terminals[s.term].scroll(-15);
                    Ok(())
                })
                .child(icon(I::ChevronDown)),
            )
            .child(
                click(cx, "copy-terminal", |s, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        s.terminals[s.term].contents(),
                    ));
                    Ok(())
                })
                .child(icon(I::Copy)),
            );
        col().gap_3().flex_1().min_h_0().child(head).child(
            div()
                .track_focus(&self.focus)
                .id("terminal")
                .flex_1()
                .min_h_0()
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(8.))
                .bg(rgb(0xf8fafc))
                .p_3()
                .overflow_scroll()
                .focus(|d| d.border_color(rgb(BLUE)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, w, _| w.focus(&s.focus)),
                )
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                    let r = s.key(&e.keystroke, cx);
                    s.report(r);
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(
                    mono(term.contents())
                        .whitespace_nowrap()
                        .line_height(px(18.)),
                ),
        )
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
                click(cx, format!("tab{i}"), move |s, w, _| {
                    s.term = i;
                    w.focus(&s.focus);
                    Ok(())
                })
                .flex_shrink_0()
                .px_3()
                .py_2()
                .when(i == self.term, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
                .child(icon(I::SquareTerminal))
                .child(format!("{} {}", t.label, i + 1)),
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
                    .child(btn(cx, "关闭", I::Close, |s, _, _| {
                        s.terminals.remove(s.term);
                        s.split = false;
                        if let Some(i) = s.terminals.iter().rposition(|t| t.project == s.project) {
                            s.term = i;
                        } else {
                            s.page = Home;
                        }
                        Ok(())
                    })),
            )
            .child(self.terminal_view(cx))
            .child(hint(
                "点击终端输入命令    ·    Ctrl + Shift + V 粘贴    ·    上下按钮查看历史输出",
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
