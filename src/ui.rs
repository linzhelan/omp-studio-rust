use super::*;
pub const BLUE: u32 = 0x2563eb;
pub const INK: u32 = 0x182238;
pub const DIM: u32 = 0x64748b;
pub const LINE: u32 = 0xe2e8f0;
pub const TINT: u32 = 0xEAF1FF;
pub const GRAY: u32 = 0xf6f8fb;
pub const RED: u32 = 0xdc2626;
pub const GREEN: u32 = 0x16a34a;
pub fn row() -> Div {
    div().flex().items_center().gap_2()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn card() -> Div {
    col()
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(8.))
        .bg(white())
        .p_5()
        .gap_3()
}
pub fn spacer() -> Div {
    div().flex_1().min_w_0()
}
pub fn text(t: impl Into<String>) -> Div {
    div().child(t.into())
}
pub fn hint(t: impl Into<String>) -> Div {
    text(t).text_size(px(12.)).text_color(rgb(DIM))
}
pub fn title(t: impl Into<String>) -> Div {
    text(t).font_weight(FontWeight::SEMIBOLD).text_size(px(16.))
}
pub fn icon(i: I) -> Icon {
    Icon::new(i).size(px(17.))
}
pub fn badge(i: I) -> Div {
    row()
        .justify_center()
        .size(px(37.))
        .rounded(px(8.))
        .bg(rgb(TINT))
        .text_color(rgb(BLUE))
        .child(Icon::new(i).size(px(20.)))
}
pub fn pill(t: impl Into<String>) -> Div {
    text(t)
        .px_2()
        .py_1()
        .text_size(px(11.))
        .rounded_full()
        .bg(rgb(TINT))
        .text_color(rgb(BLUE))
}
pub fn group() -> Div {
    row().gap_1().bg(rgb(0xf1f4f8)).p_1().rounded(px(9.))
}
pub fn scroll_list(id: &'static str) -> Stateful<Div> {
    col().flex_1().min_h_0().id(id).overflow_y_scroll().gap_3()
}
pub fn mono(t: impl Into<String>) -> Div {
    text(t)
        .font_family(if cfg!(windows) {
            "Consolas"
        } else {
            "monospace"
        })
        .text_size(px(13.))
        .line_height(px(20.))
}
pub fn click(
    cx: &C,
    id: impl Into<String>,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    click_style(cx, id, f, false)
}
fn click_style(
    cx: &C,
    id: impl Into<String>,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
    primary: bool,
) -> Stateful<Div> {
    row()
        .id(SharedString::from(id.into()))
        .cursor_pointer()
        .rounded(px(8.))
        .hover(move |d| {
            if primary {
                d.bg(rgb(0x1d4ed8)).text_color(white())
            } else {
                d.bg(rgb(TINT)).text_color(rgb(BLUE))
            }
        })
        .on_click(cx.listener(move |s, _, w, cx| {
            s.status.clear();
            let r = f(s, w, cx);
            s.report(r);
            s.dirty = true;
            cx.notify();
        }))
}
pub fn btn(
    cx: &C,
    label: impl Into<String>,
    i: I,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    button_style(cx, label, i, f, false)
}
pub fn primary_btn(
    cx: &C,
    label: impl Into<String>,
    i: I,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    button_style(cx, label, i, f, true)
}
fn button_style(
    cx: &C,
    label: impl Into<String>,
    i: I,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
    primary: bool,
) -> Stateful<Div> {
    let label = label.into();
    click_style(cx, label.clone(), f, primary)
        .border_1()
        .border_color(rgb(if primary { BLUE } else { LINE }))
        .bg(rgb(if primary { BLUE } else { 0xffffff }))
        .when(primary, |d| d.text_color(white()))
        .px_3()
        .h(px(35.))
        .justify_center()
        .text_size(px(13.))
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(icon(i))
        .child(label)
}
pub fn tab(
    cx: &C,
    label: &'static str,
    active: bool,
    f: impl Fn(&mut Studio, &mut Window, &mut C) -> Result<()> + 'static,
) -> Stateful<Div> {
    click(cx, label, f)
        .text_size(px(13.))
        .h(px(27.))
        .px_3()
        .when(active, |d| d.bg(white()).text_color(rgb(BLUE)))
        .when(!active, |d| d.text_color(rgb(DIM)))
        .child(label)
}
pub fn jump(cx: &C, label: &'static str, i: I, p: Page) -> Stateful<Div> {
    btn(cx, label, i, move |s, w, cx| s.go(p, w, cx))
}
const NAV: [(Page, I, &str); 10] = [
    (Home, I::LayoutDashboard, "工作台"),
    (Chat, I::Bot, "编程对话"),
    (History, I::Undo2, "会话历史"),
    (Agents, I::GalleryVerticalEnd, "Agent 中心"),
    (Files, I::FolderClosed, "文件与搜索"),
    (Git, I::Replace, "Git 变更"),
    (Shell, I::SquareTerminal, "终端"),
    (Connect, I::Globe, "连接与项目"),
    (Usage, I::ChartPie, "用量统计"),
    (Settings, I::Settings, "设置"),
];
impl Studio {
    fn nav_row(&self, p: Page, i: I, label: &str, cx: &C) -> Stateful<Div> {
        let active = self.page == p;
        click(cx, format!("nav-{label}"), move |s, w, cx| s.go(p, w, cx))
            .px_2()
            .h(px(34.))
            .gap_3()
            .flex_shrink_0()
            .text_color(rgb(if active { BLUE } else { INK }))
            .when(active, |d| {
                d.bg(rgb(TINT)).font_weight(FontWeight::SEMIBOLD)
            })
            .when(self.collapsed, |d| d.justify_center())
            .child(icon(i))
            .when(!self.collapsed, |d| d.child(label.to_owned()))
    }
    fn sidebar(&self, width: f32, cx: &C) -> Div {
        let small = self.collapsed;
        let mut side = col()
            .h_full()
            .flex_shrink_0()
            .bg(rgb(GRAY))
            .w(px(width))
            .px_2()
            .py_4()
            .gap_1()
            .child(
                row()
                    .px_2()
                    .mb_4()
                    .gap_2()
                    .child(
                        badge(I::SquareTerminal)
                            .bg(rgb(BLUE))
                            .text_color(white())
                            .size(px(34.)),
                    )
                    .when(!small, |d| d.child(title("OMP Studio").text_size(px(17.)))),
            )
            .child(
                click_style(cx, "new-chat", |s, w, cx| s.create(w, cx), true)
                    .bg(rgb(BLUE))
                    .text_color(white())
                    .justify_center()
                    .h(px(38.))
                    .mb_3()
                    .child(icon(I::Plus))
                    .when(!small, |d| d.child("新建对话")),
            );
        for (p, i, label) in NAV.into_iter().take(3) {
            side = side.child(self.nav_row(p, i, label, cx));
        }
        if !small {
            let mut projects = scroll_list("project-navigation").gap_1();
            for (n, project) in self.store.grouped_projects().into_iter().enumerate() {
                let folded = self.store.folded_projects.contains(project);
                let pinned = self.store.pinned_projects.contains(project);
                let active = self.project == *project;
                let p_fold = project.clone();
                let p_visit = project.clone();
                let p_menu = project.clone();
                let p_context = project.clone();
                let mut section = col().gap_1().child(
                    row()
                        .gap_0()
                        .id(SharedString::from(format!("project-group-{n}")))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |s, _, _, cx| {
                                s.project_menu = Some(p_context.clone());
                                s.session_menu = None;
                                cx.notify();
                            }),
                        )
                        .child(
                            click(cx, format!("group-fold-{n}"), move |s, _, _| {
                                s.store.toggle_fold(&p_fold);
                                Ok(())
                            })
                            .size(px(25.))
                            .justify_center()
                            .child(icon(if folded {
                                I::ChevronRight
                            } else {
                                I::ChevronDown
                            })),
                        )
                        .child(
                            click(cx, format!("group-open-{n}"), move |s, w, cx| {
                                s.visit(p_visit.clone(), w, cx)
                            })
                            .flex_1()
                            .min_w_0()
                            .h_8()
                            .gap_1()
                            .px_1()
                            .when(active, |d| {
                                d.text_color(rgb(BLUE)).font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(icon(I::FolderClosed))
                            .child(text(name(project)).truncate().flex_1())
                            .when(pinned, |d| d.child(icon(I::Star).text_color(rgb(BLUE)))),
                        )
                        .child(
                            click(cx, format!("group-menu-{n}"), move |s, _, _| {
                                s.project_menu = if s.project_menu.as_ref() == Some(&p_menu) {
                                    None
                                } else {
                                    Some(p_menu.clone())
                                };
                                s.session_menu = None;
                                Ok(())
                            })
                            .size(px(26.))
                            .justify_center()
                            .child(icon(I::Ellipsis))
                            .text_color(rgb(DIM)),
                        ),
                );
                if self.project_menu.as_ref() == Some(project) {
                    let p = project.clone();
                    let p2 = project.clone();
                    let p3 = project.clone();
                    section = section.child(
                        col()
                            .rounded(px(8.))
                            .p_1()
                            .border_1()
                            .border_color(rgb(LINE))
                            .bg(white())
                            .gap_1()
                            .child(
                                click(cx, format!("project-pin-{n}"), move |s, _, _| {
                                    ensure!(s.save_enabled, "本地历史为只读");
                                    s.store.toggle_pin(&p);
                                    s.project_menu = None;
                                    Ok(())
                                })
                                .h_8()
                                .px_2()
                                .child(icon(I::Star))
                                .child(if pinned {
                                    "取消置顶"
                                } else {
                                    "置顶项目"
                                }),
                            )
                            .child(
                                click(cx, format!("project-new-{n}"), move |s, w, cx| {
                                    s.visit(p2.clone(), w, cx)?;
                                    s.create(w, cx)
                                })
                                .h_8()
                                .px_2()
                                .child(icon(I::Plus))
                                .child("新建项目对话"),
                            )
                            .child(
                                click(cx, format!("project-remove-{n}"), move |s, w, cx| {
                                    s.remove_project(p3.clone(), w, cx)
                                })
                                .h_8()
                                .px_2()
                                .child(icon(I::Close))
                                .child("移出最近项目"),
                            ),
                    );
                }
                if !folded {
                    for j in self.store.session_order(Some(project), false) {
                        let session = &self.store.sessions[j];
                        let selected = self.session == Some(j) && self.page == Chat;
                        let color = match self.agents.get(&j) {
                            Some(a) if !a.state.requests.is_empty() => 0xf59e0b,
                            Some(a) if a.state.busy => GREEN,
                            Some(a) if a.state.unread => BLUE,
                            _ => 0xcbd5e1,
                        };
                        section = section.child(
                            row()
                                .gap_0()
                                .pl_3()
                                .id(SharedString::from(format!("session-row-{j}")))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |s, _, _, cx| {
                                        s.session_menu = Some(j);
                                        s.project_menu = None;
                                        s.confirm_delete = None;
                                        cx.notify();
                                    }),
                                )
                                .when(selected, |d| d.bg(rgb(TINT)).rounded(px(8.)))
                                .child(
                                    click(cx, format!("session-{j}"), move |s, w, cx| {
                                        s.select(j, w, cx)
                                    })
                                    .h_8()
                                    .flex_1()
                                    .min_w_0()
                                    .px_2()
                                    .gap_2()
                                    .when(selected, |d| d.text_color(rgb(BLUE)))
                                    .child(
                                        div()
                                            .size(px(7.))
                                            .flex_shrink_0()
                                            .rounded_full()
                                            .bg(rgb(color)),
                                    )
                                    .child(
                                        text(&session.title).text_size(px(13.)).truncate().flex_1(),
                                    )
                                    .when(session.favorite, |d| {
                                        d.child(icon(I::Star).text_color(rgb(BLUE)))
                                    }),
                                )
                                .child(
                                    click(cx, format!("session-menu-{j}"), move |s, _, _| {
                                        s.session_menu = if s.session_menu == Some(j) {
                                            None
                                        } else {
                                            Some(j)
                                        };
                                        s.project_menu = None;
                                        s.confirm_delete = None;
                                        Ok(())
                                    })
                                    .size(px(25.))
                                    .justify_center()
                                    .text_color(rgb(DIM))
                                    .child(icon(I::Ellipsis)),
                                ),
                        );
                        if self.session_menu == Some(j) {
                            let mut menu = col()
                                .ml_3()
                                .p_1()
                                .gap_1()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(rgb(LINE))
                                .bg(white())
                                .child(
                                    click(cx, format!("favorite-{j}"), move |s, _, _| {
                                        s.toggle_favorite(j)
                                    })
                                    .h_8()
                                    .px_2()
                                    .child(icon(I::Star))
                                    .child(
                                        if session.favorite {
                                            "取消收藏"
                                        } else {
                                            "收藏对话"
                                        },
                                    ),
                                )
                                .child(
                                    click(cx, format!("rename-{j}"), move |s, w, cx| {
                                        s.select(j, w, cx)?;
                                        s.show_options = true;
                                        s.focus_field("title", w, cx);
                                        Ok(())
                                    })
                                    .h_8()
                                    .px_2()
                                    .child("重命名"),
                                )
                                .child(
                                    click(cx, format!("archive-{j}"), move |s, _, _| {
                                        s.archive_session(j)
                                    })
                                    .h_8()
                                    .px_2()
                                    .child("归档对话"),
                                );
                            if self.confirm_delete == Some(j) {
                                menu = menu
                                    .child(hint("仅删除 Studio 本地对话，无法撤销。").px_2())
                                    .child(
                                        click(cx, format!("confirm-{j}"), move |s, w, cx| {
                                            s.delete_session(j, w, cx)
                                        })
                                        .h_8()
                                        .px_2()
                                        .text_color(rgb(RED))
                                        .child("确认删除"),
                                    );
                            } else {
                                menu = menu.child(
                                    click(cx, format!("delete-{j}"), move |s, _, _| {
                                        s.confirm_delete = Some(j);
                                        Ok(())
                                    })
                                    .h_8()
                                    .px_2()
                                    .text_color(rgb(RED))
                                    .child("删除对话"),
                                );
                            }
                            section = section.child(menu);
                        }
                    }
                }
                projects = projects.child(section);
            }
            side = side
                .child(
                    row()
                        .mt_3()
                        .px_2()
                        .child(hint("项目"))
                        .child(spacer())
                        .child(
                            click(cx, "project-add", |s, w, cx| {
                                s.choose(w, cx);
                                Ok(())
                            })
                            .p_1()
                            .child(icon(I::Plus))
                            .text_color(rgb(DIM)),
                        ),
                )
                .child(projects);
        } else {
            side = side.child(spacer());
        }
        side = side.child(div().h(px(1.)).mx_2().my_2().bg(rgb(LINE)));
        for (p, i, label) in NAV.into_iter().skip(3) {
            side = side.child(self.nav_row(p, i, label, cx));
        }
        side
    }
    fn dashboard(&self, cx: &C) -> Stateful<Div> {
        let open = self.project.is_dir();
        let hero = row()
            .h(px(150.))
            .flex_shrink_0()
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(8.))
            .bg(rgb(0xf8faff))
            .child(
                col()
                    .pl_5()
                    .gap_2()
                    .w_full()
                    .pr_5()
                    .child(
                        title(if open {
                            name(&self.project)
                        } else {
                            "开始你的第一个项目".into()
                        })
                        .text_size(px(24.))
                        .truncate(),
                    )
                    .child(
                        text(if open {
                            self.project.display().to_string()
                        } else {
                            "打开本地文件夹，和 AI 一起阅读、编写和审查代码。".into()
                        })
                        .text_color(rgb(DIM))
                        .truncate(),
                    )
                    .child(
                        row()
                            .mt_3()
                            .child(if open {
                                primary_btn(cx, "新建编程对话", I::Plus, |s, w, cx| {
                                    s.create(w, cx)
                                })
                            } else {
                                primary_btn(cx, "打开文件夹", I::FolderOpen, |s, w, cx| {
                                    s.choose(w, cx);
                                    Ok(())
                                })
                            })
                            .child(jump(
                                cx,
                                if open {
                                    "切换项目"
                                } else {
                                    "连接远程主机"
                                },
                                if open { I::Folder } else { I::Globe },
                                Connect,
                            )),
                    ),
            );
        let mut quick = row().gap_4();
        for (i, label, desc, p) in [
            (I::Folder, "浏览文件", "查找并编辑项目文件", Files),
            (I::Replace, "审查变更", "查看差异与提交记录", Git),
            (I::SquareTerminal, "打开终端", "运行命令和测试", Shell),
        ] {
            quick = quick.child(
                click(cx, label, move |s, w, cx| s.go(p, w, cx))
                    .flex_1()
                    .min_w_0()
                    .border_1()
                    .border_color(rgb(LINE))
                    .p_4()
                    .gap_3()
                    .child(badge(i))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(text(label).font_weight(FontWeight::SEMIBOLD))
                            .child(hint(desc).truncate()),
                    )
                    .child(icon(I::ChevronRight).text_color(rgb(DIM))),
            );
        }
        let mut recent = card().flex_1().min_w_0().child(
            row().justify_between().child(title("最近项目")).child(
                click(cx, "projects", |s, w, cx| s.go(Connect, w, cx))
                    .text_color(rgb(BLUE))
                    .text_size(px(13.))
                    .child("全部项目")
                    .child(icon(I::ChevronRight)),
            ),
        );
        if self.store.projects.is_empty() {
            recent = recent.child(
                col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .flex_1()
                    .child(badge(I::FolderOpen).bg(rgb(GRAY)).text_color(rgb(DIM)))
                    .child(hint("打开过的项目会显示在这里"))
                    .child(
                        click(cx, "first", |s, w, cx| {
                            s.choose(w, cx);
                            Ok(())
                        })
                        .text_color(rgb(BLUE))
                        .child("选择文件夹"),
                    ),
            );
        }
        for (i, p) in self
            .store
            .grouped_projects()
            .into_iter()
            .take(4)
            .enumerate()
        {
            recent = recent.child(self.project_row(i, p, cx));
        }
        let mut sessions =
            card().child(row().child(title("最近对话")).child(spacer()).child(jump(
                cx,
                "全部历史",
                I::Undo2,
                History,
            )));
        let all = self.store.session_order(None, false);
        if all.is_empty() {
            sessions = sessions.child(hint("新建对话，开始你的第一个 AI 编程任务。"));
        }
        for j in all.into_iter().take(5) {
            let session = &self.store.sessions[j];
            sessions = sessions.child(
                click(cx, format!("dashboard-session-{j}"), move |s, w, cx| {
                    s.select(j, w, cx)
                })
                .p_2()
                .child(icon(I::Bot))
                .child(text(&session.title).flex_1().truncate())
                .child(hint(name(&session.project)).max_w(px(140.)).truncate())
                .child(hint(session.last_activity())),
            );
        }
        scroll_list("dashboard")
            .gap_6()
            .child(hero)
            .child(quick)
            .child(
                row()
                    .gap_4()
                    .child(
                        card().flex_1().child(hint("运行中的对话")).child(title(
                            self.agents
                                .values()
                                .filter(|a| a.state.busy)
                                .count()
                                .to_string(),
                        )),
                    )
                    .child(
                        card().flex_1().child(hint("等待审批")).child(title(
                            self.agents
                                .values()
                                .filter(|a| !a.state.requests.is_empty())
                                .count()
                                .to_string(),
                        )),
                    )
                    .child(
                        card()
                            .flex_1()
                            .child(hint("累计费用 · USD"))
                            .child(title(format!(
                                "${:.4}",
                                self.store
                                    .sessions
                                    .iter()
                                    .filter(|s| !s.deleted)
                                    .map(|s| s.cost)
                                    .sum::<f64>()
                                    .max(0.0)
                            ))),
                    ),
            )
            .child(
                row()
                    .map(|mut d| {
                        d.style().align_items = Some(AlignItems::Stretch);
                        d
                    })
                    .gap_5()
                    .child(recent)
                    .child(self.stats(true, cx)),
            )
            .child(sessions)
    }
    pub fn project_row(&self, i: usize, p: &Path, cx: &C) -> Stateful<Div> {
        let path = p.to_owned();
        click(cx, format!("project{i}"), move |s, w, cx| {
            s.visit(path.clone(), w, cx)
        })
        .gap_3()
        .py_2()
        .child(badge(I::Folder))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(text(name(p)).truncate())
                .child(hint(p.display().to_string()).truncate()),
        )
        .when(p == self.project, |d| d.child(pill("当前")))
        .child(icon(I::ChevronRight).text_color(rgb(DIM)))
    }
    fn stats(&self, compact: bool, cx: &C) -> Div {
        let days = self.period;
        let mut values = vec![0u64; days];
        let today = chrono::Local::now().date_naive();
        let mut count = 0;
        let mut cost = 0.;
        for s in self.store.sessions.iter().filter(|s| !s.deleted) {
            cost += s.cost;
            for m in &s.messages {
                if let Some(date) = m
                    .time
                    .get(..10)
                    .and_then(|t| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
                {
                    let age = (today - date).num_days() as usize;
                    if age < days {
                        values[days - 1 - age] += m.tokens;
                        if m.role == "你" {
                            count += 1;
                        }
                    }
                }
            }
        }
        let max = values.iter().max().copied().unwrap_or(0).max(1);
        let mut bars = row()
            .items_end()
            .gap_1()
            .h(px(if compact { 88. } else { 190. }));
        for (n, v) in values.iter().enumerate() {
            bars = bars.child(
                col()
                    .items_center()
                    .flex_1()
                    .gap_2()
                    .child(
                        div()
                            .h(px((if compact { 54. } else { 148. })
                                * (*v as f32 / max as f32)
                                + 3.))
                            .w_full()
                            .max_w(px(29.))
                            .rounded(px(3.))
                            .bg(rgb(if *v > 0 { BLUE } else { 0xdfe7f4 })),
                    )
                    .child(hint(if days == 7 || n % 5 == 0 {
                        (today - chrono::Days::new((days - 1 - n) as u64))
                            .format("%d")
                            .to_string()
                    } else {
                        " ".into()
                    })),
            );
        }
        let mut d = card()
            .flex_1()
            .min_w_0()
            .child(
                row().justify_between().child(title("用量概览")).child(
                    group()
                        .child(tab(cx, "7 天", days == 7, |s, _, _| {
                            s.period = 7;
                            Ok(())
                        }))
                        .child(tab(cx, "30 天", days == 30, |s, _, _| {
                            s.period = 30;
                            Ok(())
                        })),
                ),
            )
            .child(
                row()
                    .items_baseline()
                    .child(title(values.iter().sum::<u64>().to_string()).text_size(px(26.)))
                    .child(hint("Tokens"))
                    .child(spacer())
                    .child(hint(format!("{count} 次提问"))),
            )
            .child(bars);
        if !compact {
            d = d.child(hint(format!(
                "所有项目共 {} 个会话    ·    累计费用 ${cost:.4}    ·    根据 OMP 返回的数据统计",
                self.store.sessions.len()
            )));
        }
        d
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResizeAxis {
    Left,
    Right,
    Bottom,
}
struct EmptyDrag;
impl Render for EmptyDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(1.))
    }
}
fn resize_handle(axis: ResizeAxis, cx: &C) -> Stateful<Div> {
    let id = match axis {
        ResizeAxis::Left => "resize-left",
        ResizeAxis::Right => "resize-right",
        ResizeAxis::Bottom => "resize-terminal",
    };
    let handle = div()
        .id(id)
        .flex_shrink_0()
        .bg(rgb(LINE))
        .hover(|d| d.bg(rgb(BLUE)));
    let handle = match axis {
        ResizeAxis::Bottom => handle.h(px(5.)).w_full().cursor(CursorStyle::ResizeUpDown),
        _ => handle
            .w(px(5.))
            .h_full()
            .cursor(CursorStyle::ResizeLeftRight),
    };
    handle
        .on_drag(axis, |_, _, _, cx| cx.new(|_| EmptyDrag))
        .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<ResizeAxis>, w, cx| {
            if *e.drag(cx) != axis {
                return;
            }
            let size = w.viewport_size();
            match axis {
                ResizeAxis::Left => {
                    s.store.layout.left_width = f32::from(e.event.position.x).clamp(190., 420.)
                }
                ResizeAxis::Right => {
                    s.store.layout.right_width =
                        f32::from(size.width - e.event.position.x).clamp(230., 470.)
                }
                ResizeAxis::Bottom => {
                    s.store.layout.terminal_height =
                        f32::from(size.height - e.event.position.y).clamp(150., 480.)
                }
            }
            s.dirty = true;
            cx.notify();
        }))
}
impl Studio {
    fn preview_change(&mut self, path: String, status: String) {
        self.preview_generation = self.preview_generation.wrapping_add(1);
        let generation = self.preview_generation;
        let project = self.project.clone();
        let file = PathBuf::from(&path);
        self.right_preview = Some((file.clone(), "正在读取差异…".into()));
        self.job(
            move || {
                let result = workspace::diff(&project, &path, &status)
                    .map(|p| {
                        if p.len() > 22000 {
                            format!(
                                "{}\\n… 请在 Git 页查看完整差异",
                                &p[..p.floor_char_boundary(22000)]
                            )
                        } else {
                            p
                        }
                    })
                    .unwrap_or_else(|e| format!("无法读取差异：{e:#}"));
                Ok((generation, file, result))
            },
            |s, (generation, file, result)| {
                if s.preview_generation == generation {
                    s.right_preview = Some((file, result));
                }
            },
        );
    }
    fn right_panel(&self, width: f32, cx: &C) -> Div {
        let changes = self.store.layout.right_changes;
        let mut panel = col()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .min_h_0()
            .p_3()
            .gap_2()
            .bg(white())
            .child(
                row()
                    .child(
                        group()
                            .child(tab(cx, "文件", !changes, |s, _, cx| {
                                s.store.layout.right_changes = false;
                                s.preview_generation = s.preview_generation.wrapping_add(1);
                                s.right_preview = None;
                                s.index(cx);
                                Ok(())
                            }))
                            .child(tab(cx, "变更", changes, |s, _, _| {
                                s.store.layout.right_changes = true;
                                s.preview_generation = s.preview_generation.wrapping_add(1);
                                s.right_preview = None;
                                s.refresh_git();
                                Ok(())
                            })),
                    )
                    .child(spacer())
                    .child(
                        click(cx, "right-refresh", |s, _, cx| {
                            if s.store.layout.right_changes {
                                s.refresh_git();
                            } else {
                                s.index(cx);
                            }
                            Ok(())
                        })
                        .p_1()
                        .text_color(rgb(DIM))
                        .child(icon(I::Undo2)),
                    )
                    .child(
                        click(cx, "right-close", |s, _, cx| {
                            s.toggle_right(cx);
                            Ok(())
                        })
                        .p_1()
                        .text_color(rgb(DIM))
                        .child(icon(I::Close)),
                    ),
            );
        let mut entries = scroll_list("right-entries").gap_1();
        if changes {
            panel = panel.child(
                row()
                    .child(hint(format!("工作区 · {} 个变更", self.repo.changes.len())))
                    .child(spacer())
                    .child(
                        click(cx, "right-full-git", |s, w, cx| s.go(Git, w, cx))
                            .text_color(rgb(BLUE))
                            .child(hint("Git 页")),
                    ),
            );
            if let Some(i) = self.session
                && let Some(j) = self.store.sessions[i]
                    .messages
                    .iter()
                    .rposition(|m| m.snapshot.is_some())
            {
                panel = panel.child(btn(cx, "本轮 AI 快照", I::Undo2, move |s, _, _| {
                    s.show_snapshot(i, j)
                }));
            }
            if self.repo.changes.is_empty() {
                entries = entries.child(hint(if self.git_busy {
                    "正在读取 Git…"
                } else {
                    "暂无 Git 工作区变更"
                }));
            }
            for (n, (status, path)) in self.repo.changes.iter().enumerate() {
                let code = status.clone();
                let p = path.clone();
                entries = entries.child(
                    click(cx, format!("right-change-{n}"), move |s, _, _| {
                        s.preview_change(p.clone(), code.clone());
                        Ok(())
                    })
                    .h_8()
                    .px_1()
                    .child(
                        text(status)
                            .text_size(px(12.))
                            .text_color(rgb(BLUE))
                            .w(px(30.)),
                    )
                    .child(text(path).text_size(px(12.)).truncate().flex_1())
                    .when(self.repo.stats.contains_key(path), |d| {
                        d.child(hint(self.repo.stats[path].label()).flex_shrink_0())
                    }),
                );
            }
        } else {
            panel = panel.child(
                row()
                    .child(icon(I::FolderClosed))
                    .child(
                        hint(if self.file_dir.as_os_str().is_empty() {
                            name(&self.project)
                        } else {
                            self.file_dir.display().to_string()
                        })
                        .truncate()
                        .flex_1(),
                    )
                    .when(!self.file_dir.as_os_str().is_empty(), |d| {
                        let parent = self.file_dir.parent().unwrap_or(Path::new("")).to_owned();
                        d.child(
                            click(cx, "right-parent", move |s, w, cx| {
                                s.enter_directory(parent.clone(), w, cx)?;
                                s.page = Chat;
                                s.right_preview = None;
                                s.preview_generation = s.preview_generation.wrapping_add(1);
                                Ok(())
                            })
                            .p_1()
                            .child(icon(I::ChevronUp)),
                        )
                    }),
            );
            if self.file_loading {
                entries = entries.child(hint("正在读取文件…"));
            }
            if self.file_truncated {
                entries = entries.child(hint("仅展示部分结果；可在文件页搜索更多。"));
            }
            if self.files.is_empty() && !self.file_loading {
                entries = entries.child(hint("此目录暂无可显示的文件"));
            }
            let dirty_docs = self.dirty_documents(cx);
            for (n, path) in self.files.iter().enumerate() {
                let folder = self.file_dirs.contains(path);
                let p = path.clone();
                entries = entries.child(
                    click(cx, format!("right-file-{n}"), move |s, w, cx| {
                        if folder {
                            s.enter_directory(p.clone(), w, cx)?;
                            s.page = Chat;
                            s.right_preview = None;
                            s.preview_generation = s.preview_generation.wrapping_add(1);
                        } else {
                            s.preview_file(p.clone());
                        }
                        Ok(())
                    })
                    .h(px(30.))
                    .px_1()
                    .child(icon(if folder { I::FolderClosed } else { I::File }))
                    .child(text(name(path)).truncate().flex_1().text_size(px(13.)))
                    .when(dirty_docs.contains(&self.project.join(path)), |d| {
                        d.child(hint("未保存").text_color(rgb(BLUE)))
                    }),
                );
            }
            panel = panel.child(
                click(cx, "right-open-files", |s, w, cx| s.go(Files, w, cx))
                    .px_1()
                    .text_color(rgb(BLUE))
                    .child("搜索 / 打开完整文件页")
                    .text_size(px(12.)),
            );
        }
        panel = panel.child(entries);
        if let Some((path, content)) = &self.right_preview {
            let p = path.clone();
            let draft_open =
                !changes && self.dirty_documents(cx).contains(&self.project.join(path));
            panel = panel.child(
                col()
                    .h(relative(0.43))
                    .min_h_0()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt_2()
                    .gap_1()
                    .child(
                        row()
                            .child(hint(name(path)).flex_1().truncate())
                            .when(!changes, |d| {
                                d.child(
                                    click(cx, "open-preview", move |s, w, cx| {
                                        s.open_file(&p, 0, w, cx)
                                    })
                                    .p_1()
                                    .child(icon(I::ArrowRight)),
                                )
                            })
                            .child(
                                click(cx, "close-preview", |s, _, _| {
                                    s.right_preview = None;
                                    s.preview_generation = s.preview_generation.wrapping_add(1);
                                    Ok(())
                                })
                                .p_1()
                                .child(icon(I::Close)),
                            ),
                    )
                    .when(draft_open, |d| {
                        d.child(hint("磁盘预览；文件页存在独立的未保存草稿").text_color(rgb(BLUE)))
                    })
                    .child(
                        col()
                            .id("right-preview")
                            .flex_1()
                            .min_h_0()
                            .overflow_scroll()
                            .bg(rgb(GRAY))
                            .rounded(px(8.))
                            .p_2()
                            .child(mono(content).whitespace_nowrap().text_size(px(11.))),
                    ),
            );
        }
        panel
    }
    fn bottom_panel(&self, height: f32, cx: &C) -> Div {
        let mut tabs = row()
            .id("workbench-term-tabs")
            .overflow_x_scroll()
            .flex_1()
            .gap_1();
        for (i, t) in self
            .terminals
            .iter()
            .enumerate()
            .filter(|(_, t)| t.project == self.project)
        {
            tabs = tabs.child(
                click(cx, format!("workbench-term-{i}"), move |s, w, _| {
                    s.term = i;
                    w.focus(&s.focus);
                    Ok(())
                })
                .px_2()
                .h(px(27.))
                .flex_shrink_0()
                .when(self.term == i, |d| d.bg(rgb(TINT)).text_color(rgb(BLUE)))
                .child(icon(I::SquareTerminal))
                .child(hint(format!("{} {}", t.label, i + 1))),
            );
        }
        col()
            .h(px(height))
            .flex_shrink_0()
            .p_2()
            .gap_1()
            .child(
                row()
                    .child(title("终端").text_size(px(13.)))
                    .child(tabs)
                    .child(
                        click(cx, "workbench-term-new", |s, w, _| {
                            s.terminal("", w)?;
                            s.page = Chat;
                            s.split = true;
                            Ok(())
                        })
                        .p_1()
                        .child(icon(I::Plus)),
                    )
                    .child(
                        click(cx, "workbench-term-close", |s, _, _| {
                            s.split = false;
                            Ok(())
                        })
                        .p_1()
                        .child(icon(I::Close)),
                    ),
            )
            .when(
                self.terminals
                    .get(self.term)
                    .is_some_and(|t| t.project == self.project),
                |d| d.child(self.terminal_view(cx)),
            )
            .when(
                !self
                    .terminals
                    .get(self.term)
                    .is_some_and(|t| t.project == self.project),
                |d| d.child(hint("点击 ＋ 启动项目终端")),
            )
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut C) -> impl IntoElement {
        let label = NAV
            .iter()
            .find(|v| v.0 == self.page)
            .map(|v| v.2)
            .unwrap_or("代码快照");
        let header = row()
            .h(px(58.))
            .px_6()
            .gap_4()
            .border_b_1()
            .border_color(rgb(LINE))
            .flex_shrink_0()
            .child(
                click(cx, "fold", |s, _, _| {
                    s.collapsed = !s.collapsed;
                    Ok(())
                })
                .p_1()
                .text_color(rgb(DIM))
                .child(icon(I::PanelLeft)),
            )
            .child(div().h_4().w(px(1.)).bg(rgb(LINE)))
            .child(title(label))
            .child(spacer())
            .when(self.pending > 0, |d| d.child(hint("处理中…")))
            .child(
                click(cx, "pick", |s, w, cx| {
                    s.choose(w, cx);
                    Ok(())
                })
                .p_2()
                .max_w(px(250.))
                .text_color(rgb(DIM))
                .child(icon(I::FolderOpen))
                .child(
                    text(if self.project.is_dir() {
                        name(&self.project)
                    } else {
                        "打开项目".into()
                    })
                    .text_size(px(13.))
                    .truncate(),
                )
                .child(icon(I::ChevronDown)),
            )
            .child(div().h_4().w(px(1.)).bg(rgb(LINE)))
            .child(
                click(cx, "runtime-status", |s, w, cx| s.go(Settings, w, cx))
                    .child(div().size(px(7.)).rounded_full().bg(rgb(
                        if self.version.contains("omp/") {
                            GREEN
                        } else {
                            0xd5982c
                        },
                    )))
                    .child(hint(&self.version)),
            );
        let header = header.when(self.page == Chat, |d| {
            d.child(
                click(cx, "header-right", |s, _, cx| {
                    s.toggle_right(cx);
                    Ok(())
                })
                .p_2()
                .child(icon(I::PanelRight))
                .text_color(rgb(if self.store.layout.right_visible {
                    BLUE
                } else {
                    DIM
                })),
            )
            .child(
                click(cx, "header-terminal", |s, w, cx| s.toggle_terminal(w, cx))
                    .p_2()
                    .child(icon(I::PanelBottom))
                    .text_color(rgb(if self.split { BLUE } else { DIM })),
            )
        });
        let body =
            match self.page {
                Home => self.dashboard(cx).into_any_element(),
                Chat => self.chat(w, cx).into_any_element(),
                Timeline => self.timeline(cx).into_any_element(),
                History => self.history(cx).into_any_element(),
                Agents => self.agents_page(cx).into_any_element(),
                Files => self.file_page(cx).into_any_element(),
                Git => self.git_page(cx).into_any_element(),
                Shell => self.shell(cx).into_any_element(),
                Connect => self.connections(cx).into_any_element(),
                Settings => self.settings(cx).into_any_element(),
                Usage => {
                    scroll_list("usage")
                        .child(self.stats(false, cx))
                        .children(self.store.sessions.iter().rev().filter(|s| !s.deleted).map(
                            |s| {
                                row()
                                    .p_3()
                                    .child(text(&s.title).truncate())
                                    .child(spacer())
                                    .child(hint(format!("{} Tokens    ${:.4}", s.tokens, s.cost)))
                            },
                        ))
                        .into_any_element()
                }
            };
        let viewport = w.viewport_size();
        let vw = f32::from(viewport.width);
        let vh = f32::from(viewport.height);
        let left = if self.collapsed {
            64.
        } else {
            self.store.layout.left_width.min((vw - 580.).max(190.))
        };
        let show_right = self.page == Chat
            && self.project.is_dir()
            && self.store.layout.right_visible
            && vw - left >= 760.;
        let right = self
            .store
            .layout
            .right_width
            .min((vw - left - 485.).max(230.));
        let main_body = row()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_0()
            .map(|mut d| {
                d.style().align_items = Some(AlignItems::Stretch);
                d
            })
            .child(col().flex_1().min_w_0().min_h_0().px_5().py_4().child(body))
            .when(show_right, |d| {
                d.child(resize_handle(ResizeAxis::Right, cx))
                    .child(self.right_panel(right, cx))
            });
        row()
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.shortcut(&e.keystroke, w, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .gap_0()
            .size_full()
            .bg(white())
            .font_family(if cfg!(windows) {
                "Microsoft YaHei UI"
            } else if cfg!(target_os = "macos") {
                "PingFang SC"
            } else {
                "Noto Sans CJK SC"
            })
            .text_size(px(14.))
            .text_color(rgb(INK))
            .child(self.sidebar(left, cx))
            .when(!self.collapsed, |d| {
                d.child(resize_handle(ResizeAxis::Left, cx))
            })
            .child(
                col()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .child(header)
                    .when(!self.status.is_empty(), |d| {
                        d.child(
                            click(cx, "dismiss", |s, _, _| {
                                s.status.clear();
                                Ok(())
                            })
                            .mx_6()
                            .mt_3()
                            .p_3()
                            .bg(rgb(GRAY))
                            .child(
                                text(self.status.chars().take(350).collect::<String>())
                                    .flex_1()
                                    .text_color(rgb(if self.error { RED } else { BLUE })),
                            )
                            .child(icon(I::Close)),
                        )
                    })
                    .child(main_body)
                    .when(self.page == Chat && self.split, |d| {
                        d.child(resize_handle(ResizeAxis::Bottom, cx))
                            .child(self.bottom_panel(
                                self.store.layout.terminal_height.min((vh - 360.).max(150.)),
                                cx,
                            ))
                    }),
            )
    }
}
