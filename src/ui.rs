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
            s.usage_stale = true;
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
fn stretch_row() -> Div {
    row().map(|mut d| {
        d.style().align_items = Some(AlignItems::Stretch);
        d
    })
}

fn format_tokens(tokens: u64) -> String {
    let number = tokens.to_string();
    let mut formatted = String::with_capacity(number.len() + number.len() / 3);
    for (index, ch) in number.chars().enumerate() {
        if index > 0 && (number.len() - index) % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(ch);
    }
    formatted
}

fn metric_tile(label: &str, value: String, desc: impl Into<String>, wide: bool) -> Div {
    card()
        .when(wide, |d| d.flex_1())
        .min_w_0()
        .gap_2()
        .child(hint(label))
        .child(title(value).text_size(px(23.)).truncate())
        .child(hint(desc))
}

const NAV: [(Page, I, &str); 11] = [
    (Home, I::LayoutDashboard, "工作台"),
    (Chat, I::Bot, "编程对话"),
    (History, I::Undo2, "会话历史"),
    (Agents, I::GalleryVerticalEnd, "Agent 中心"),
    (Timeline, I::File, "时光回溯"),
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
        click(cx, format!("nav-{label}"), move |s, w, cx| {
            s.go(p, w, cx)?;
            if p == Timeline && s.page == Timeline {
                s.start_snapshot_history()?;
            }
            Ok(())
        })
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
                                );
                            menu = menu.child(
                                click(cx, format!("native-fork-{j}"), move |s, _, _| {
                                    s.start_native_fork(j)
                                })
                                .h_8()
                                .px_2()
                                .child(
                                    if self.forking_sessions.contains(&j) {
                                        "正在核验原生分支…"
                                    } else if !self.agents.contains_key(&j) {
                                        "连接 OMP（准备分支）"
                                    } else {
                                        "创建原生会话分支"
                                    },
                                ),
                            );
                            menu = menu.child(
                                click(cx, format!("native-entry-fork-{j}"), move |s, w, cx| {
                                    s.open_entry_fork(j, w, cx)
                                })
                                .h_8()
                                .px_2()
                                .child("从原生消息节点分支"),
                            );
                            menu = menu.child(
                                click(cx, format!("archive-{j}"), move |s, _, _| {
                                    s.archive_session(j)
                                })
                                .h_8()
                                .px_2()
                                .child("归档对话"),
                            );
                            if let Some(origin) = &session.fork_origin
                                && let Some(parent) =
                                    self.store.sessions.iter().position(|candidate| {
                                        !candidate.deleted && candidate.id == origin.parent_id
                                    })
                            {
                                menu = menu.child(
                                    click(cx, format!("fork-parent-{j}"), move |s, w, cx| {
                                        s.select(parent, w, cx)
                                    })
                                    .h_8()
                                    .px_2()
                                    .child("查看分支来源"),
                                );
                            }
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
    fn first_run_guide(&self, width: f32, project_ready: bool, cx: &C) -> Div {
        use onboarding::{Model, Runtime};
        let runtime = Runtime::observed(
            self.version == "检测中",
            !self.runtime_path.is_empty(),
            !self.runtime_error.is_empty(),
        );
        let model = Model::observed(
            &self.store.model,
            self.settings_panel.model_probe_observation(
                &self.store.model,
                &self.project,
                &self.store.runtime,
            ),
        );
        let (runtime_status, runtime_detail, runtime_ready) = match runtime {
            Runtime::Detecting => (
                "正在本地检测",
                "检查随包或已安装的 OMP，无需联网。".into(),
                false,
            ),
            Runtime::Unavailable => (
                "尚未找到",
                "Windows 请使用含 OMP 的完整 ZIP / MSI，或在 Runtime 设置选择本机已安装的 OMP。"
                    .into(),
                false,
            ),
            Runtime::Detected => (
                "已通过本地检测",
                format!("{} · 已找到 OMP 程序；模型服务仍须另行验证。", self.version),
                true,
            ),
        };
        let (model_status, model_detail, model_tested) = match model {
            Model::NoStudioDefault => (
                "尚未选择工作台默认模型",
                "可登录已有账号，或配置自定义服务商。OMP 可能已有自身默认值。".into(),
                false,
            ),
            Model::SelectedNotTested => (
                "已选择 · 当前无实测结果",
                format!("{} · 目录可见或已选择不代表连接成功。", self.store.model),
                false,
            ),
            Model::TestNotSuccessful => (
                "已选择 · 本次测试未成功",
                format!("{} · 请前往模型设置查看或重新测试。", self.store.model),
                false,
            ),
            Model::TestedThisRun => (
                "本次测试曾成功",
                format!(
                    "{} · 实际短消息返回成功；配置或服务变化后应重新验证。",
                    self.store.model
                ),
                true,
            ),
        };
        let compact = width < 540.;
        let step = |number: &'static str,
                    label: &'static str,
                    status: &'static str,
                    detail: String,
                    done: bool,
                    action: Stateful<Div>| {
            let summary = row()
                .when(!compact, |d| d.flex_1())
                .min_w_0()
                .gap_3()
                .child(
                    div()
                        .flex_shrink_0()
                        .w(px(32.))
                        .h(px(32.))
                        .rounded(px(8.))
                        .bg(rgb(if done { 0xE8F7ED } else { TINT }))
                        .text_color(rgb(if done { GREEN } else { BLUE }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(if done {
                            icon(I::Check).into_any_element()
                        } else {
                            text(number)
                                .font_weight(FontWeight::SEMIBOLD)
                                .into_any_element()
                        }),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            row()
                                .flex_wrap()
                                .gap_2()
                                .child(text(label).font_weight(FontWeight::SEMIBOLD))
                                .child(text(status).text_size(px(12.)).text_color(rgb(if done {
                                    GREEN
                                } else {
                                    DIM
                                }))),
                        )
                        .child(hint(detail).whitespace_normal()),
                );
            if compact {
                col().gap_2().child(summary).child(action)
            } else {
                row().gap_3().child(summary).child(action)
            }
        };
        card()
            .gap_3()
            .child(
                row()
                    .child(title("开始使用 · 三步准备"))
                    .child(spacer())
                    .when(self.save_enabled, |d| {
                        d.child(
                            click(cx, "onboarding-dismiss", |s, _, _| {
                                ensure!(s.save_enabled, "设置为只读，无法保存");
                                s.store.onboarding_dismissed = true;
                                s.dirty = true;
                                s.save();
                                Ok(())
                            })
                            .px_2()
                            .py_1()
                            .text_color(rgb(DIM))
                            .text_size(px(12.))
                            .child("不再提示"),
                        )
                    }),
            )
            .child(hint("完整 Windows 安装包已含 OMP 运行引擎。按需完成这些步骤；新手提示不会自动登录或发送 AI 请求。"))
            .child(step(
                "1",
                "运行引擎",
                runtime_status,
                runtime_detail,
                runtime_ready,
                btn(cx, "运行引擎设置", I::Settings, |s, w, cx| {
                    s.settings_panel.select_runtime();
                    s.go(Settings, w, cx)
                }),
            ))
            .child(div().h(px(1.)).bg(rgb(LINE)))
            .child(step(
                "2",
                "打开项目",
                if project_ready { "已选文件夹" } else { "尚未选择" },
                if project_ready {
                    name(&self.project)
                } else {
                    "选择要让 AI 帮你读取或修改的本地代码目录。".into()
                },
                project_ready,
                btn(cx, "选择项目", I::FolderOpen, |s, w, cx| {
                    s.choose(w, cx);
                    Ok(())
                }),
            ))
            .child(div().h(px(1.)).bg(rgb(LINE)))
            .child(step(
                "3",
                "配置 AI 模型",
                model_status,
                model_detail,
                model_tested,
                btn(cx, "配置与测试", I::Bot, |s, w, cx| {
                    s.settings_panel.select_models();
                    s.go(Settings, w, cx)
                }),
            ))
            .child(hint("连接测试由你主动确认，可能产生少量 Token 用量和计费。准备好后，可点击「新建编程对话」。"))
    }

    fn dashboard(&self, width: f32, usage: &data::UsageSummary, cx: &C) -> Stateful<Div> {
        let open = self.project.is_dir();
        let wide = width >= 740.;
        let show_guide =
            onboarding::show(self.store.onboarding_dismissed, self.store.sessions.len());
        let hero = row()
            .flex_shrink_0()
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(8.))
            .bg(rgb(0xf8faff))
            .p_5()
            .gap_4()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(hint(if open {
                        "当前工作区"
                    } else {
                        "欢迎使用 OMP Studio"
                    }))
                    .child(
                        title(if open {
                            name(&self.project)
                        } else {
                            "让 AI 成为你的编程搭档".into()
                        })
                        .text_size(px(24.))
                        .truncate(),
                    )
                    .child(
                        text(if open {
                            self.project.display().to_string()
                        } else {
                            "选择本地项目，启动对话、阅读代码并审查 AI 的修改。".into()
                        })
                        .text_color(rgb(DIM))
                        .text_size(px(13.))
                        .truncate(),
                    )
                    .when(!show_guide&&!self.runtime_error.is_empty(),|d|d.child(
                        col().gap_1()
                            .child(text("尚未找到可用的本地 OMP Runtime").text_color(rgb(RED)))
                            .child(hint("Windows 用户请使用完整的官方 ZIP / MSI（含 omp.exe），或选择已安装的 OMP；Studio 不会自动下载运行时。"))
                            .child(btn(cx,"设置本地 Runtime",I::Settings,|s,w,cx|{s.settings_panel.select_runtime();s.go(Settings,w,cx)}))
                    ))
                    .when(!show_guide&&self.runtime_path.is_empty()&&self.runtime_error.is_empty(),|d|d.child(hint("正在本地检测随包或已安装的 OMP Runtime，不联网。")))
                    .child(
                        row()
                            .mt_2()
                            .gap_2()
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
                            .child(if open {
                                jump(cx, "切换项目", I::Folder, Connect)
                            } else {
                                btn(cx, "模型设置", I::Settings, |s, w, cx| {
                                    s.settings_panel.select_models();
                                    s.go(Settings, w, cx)
                                })
                            }),
                    ),
            )
            .when(wide, |d| d.child(badge(I::SquareTerminal).size(px(58.))));
        let mut quick = (if wide { stretch_row() } else { col() }).gap_3();
        for (i, label, desc, p) in [
            (I::Folder, "浏览文件", "查找并编辑项目文件", Files),
            (I::Replace, "审查变更", "查看差异与提交记录", Git),
            (I::SquareTerminal, "打开终端", "运行命令和测试", Shell),
        ] {
            quick = quick.child(
                click(cx, label, move |s, w, cx| s.go(p, w, cx))
                    .when(wide, |d| d.flex_1())
                    .min_w_0()
                    .border_1()
                    .border_color(rgb(LINE))
                    .p_3()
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
        let mut recent = card().when(wide, |d| d.flex_1()).min_w_0().child(
            row().child(title("最近项目")).child(spacer()).child(
                click(cx, "projects", |s, w, cx| s.go(Connect, w, cx))
                    .text_color(rgb(BLUE))
                    .text_size(px(13.))
                    .child("全部")
                    .child(icon(I::ChevronRight)),
            ),
        );
        if self.store.projects.is_empty() {
            recent = recent.child(
                col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .py_5()
                    .child(badge(I::FolderOpen).bg(rgb(GRAY)).text_color(rgb(DIM)))
                    .child(hint("打开过的项目会显示在这里"))
                    .child(btn(cx, "选择文件夹", I::Plus, |s, w, cx| {
                        s.choose(w, cx);
                        Ok(())
                    })),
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
            sessions = sessions.child(
                col()
                    .items_center()
                    .py_4()
                    .gap_2()
                    .child(badge(I::Bot).bg(rgb(GRAY)).text_color(rgb(DIM)))
                    .child(hint("新建对话，开始你的第一个 AI 编程任务。")),
            );
        }
        for j in all.into_iter().take(5) {
            let session = &self.store.sessions[j];
            sessions = sessions.child(
                click(cx, format!("dashboard-session-{j}"), move |s, w, cx| {
                    s.select(j, w, cx)
                })
                .p_2()
                .child(icon(I::Bot))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(text(&session.title).truncate())
                        .child(hint(name(&session.project)).truncate()),
                )
                .when(wide, |d| d.child(hint(session.last_activity()))),
            );
        }
        let today = usage.days.last().cloned().unwrap_or_default();
        let running = self.agents.values().filter(|a| a.state.busy).count();
        let approvals = self
            .agents
            .values()
            .filter(|a| !a.state.requests.is_empty())
            .count();
        let metrics = (if wide { stretch_row() } else { col() })
            .gap_3()
            .child(metric_tile(
                "今日 Tokens",
                format_tokens(today.tokens),
                "基于 OMP 已记录消息",
                wide,
            ))
            .child(metric_tile(
                "运行中的对话",
                running.to_string(),
                format!("{approvals} 个会话等待审批"),
                wide,
            ))
            .child(metric_tile(
                "累计会话费用 · USD",
                usage.aggregate_cost_label(),
                "仅统计运行时报告金额",
                wide,
            ));
        let pair = (if wide { stretch_row() } else { col() })
            .gap_3()
            .child(recent)
            .child(self.stats(true, usage, cx));
        scroll_list("dashboard")
            .gap_4()
            .child(hero)
            .when(show_guide, |d| d.child(self.first_run_guide(width, open, cx)))
            .child(metrics)
            .child(self.task_overview(cx))
            .child(pair)
            .child(quick)
            .child(sessions)
            .child(hint(if cfg!(target_os="macos") {
                "⌘ N 新建对话 · ⌘ O 打开项目 · ⌘ K 搜索会话 · ⌘ P 查找文件 · ⌘ B 左栏 · ⇧ ⌘ B 右栏 · ⌘ J 终端"
            } else {
                "Ctrl+N 新建对话 · Ctrl+O 打开项目 · Ctrl+K 搜索会话 · Ctrl+P 查找文件 · Ctrl+B 左栏 · Ctrl+Shift+B 右栏 · Ctrl+J 终端"
            }).px_1())
    }

    fn task_overview(&self, cx: &C) -> Div {
        let mut active = Vec::new();
        for (i, session) in self
            .store
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.deleted && !s.archived)
        {
            let live = self.agents.get(&i).map(|a| &a.state);
            let (label, color) = if live.is_some_and(|s| !s.requests.is_empty()) {
                ("等待审批", 0xf59e0b)
            } else if live.is_some_and(|s| s.busy) {
                ("运行中", GREEN)
            } else if self.pending_snapshots.contains_key(&i)
                || self.finishing_snapshots.contains_key(&i)
            {
                ("正在处理快照", BLUE)
            } else if session
                .messages
                .last()
                .is_some_and(|m| m.role == "准备发送")
            {
                ("准备发送", BLUE)
            } else if session.scheduled.is_some() {
                ("定时任务", DIM)
            } else {
                continue;
            };
            active.push((i, label, color));
        }
        active.sort_by_key(|(_, label, _)| match *label {
            "等待审批" => 0,
            "运行中" => 1,
            "正在处理快照" => 2,
            "准备发送" => 3,
            _ => 4,
        });
        let mut panel = card().child(
            row()
                .child(title("进行中的任务"))
                .child(spacer())
                .child(jump(cx, "Agent 中心", I::GalleryVerticalEnd, Agents)),
        );
        if active.is_empty() {
            return panel.child(
                row()
                    .py_2()
                    .child(badge(I::Bot).bg(rgb(GRAY)).text_color(rgb(DIM)))
                    .child(
                        col()
                            .gap_1()
                            .child(text("当前没有活动任务"))
                            .child(hint("新建对话后，运行状态和待审批任务会显示在这里。")),
                    ),
            );
        }
        for (i, label, color) in active.iter().copied().take(6) {
            let session = &self.store.sessions[i];
            let queued = self.agents.get(&i).map_or(0, |a| a.state.queued_count);
            panel = panel.child(
                click(cx, format!("dashboard-task-{i}"), move |s, w, cx| {
                    s.select(i, w, cx)
                })
                .p_2()
                .gap_2()
                .child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .bg(rgb(color))
                        .flex_shrink_0(),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(text(&session.title).truncate())
                        .child(hint(name(&session.project)).truncate()),
                )
                .when(queued > 0, |d| d.child(hint(format!("{queued} 条排队"))))
                .child(hint(label).text_color(rgb(color)))
                .child(icon(I::ChevronRight).text_color(rgb(DIM))),
            );
        }
        if active.len() > 6 {
            panel = panel.child(hint(format!(
                "另有 {} 个活动任务，可在 Agent 中心查看。",
                active.len() - 6
            )));
        }
        panel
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
    fn stats(&self, compact: bool, usage: &data::UsageSummary, cx: &C) -> Div {
        let days = usage.days.len();
        let max = usage
            .days
            .iter()
            .map(|d| d.tokens)
            .max()
            .unwrap_or(0)
            .max(1);
        let mut bars = row()
            .items_end()
            .gap_1()
            .h(px(if compact { 94. } else { 190. }));
        for (n, day) in usage.days.iter().enumerate() {
            let date = usage.today - chrono::Days::new((days - 1 - n) as u64);
            bars = bars.child(
                col()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .when(days == 7 && !compact, |d| {
                        d.child(hint(format_tokens(day.tokens)).truncate())
                    })
                    .child(
                        div()
                            .h(px((if compact { 60. } else { 138. })
                                * (day.tokens as f32 / max as f32)
                                + 3.))
                            .w_full()
                            .max_w(px(30.))
                            .rounded(px(3.))
                            .bg(rgb(if day.tokens > 0 { BLUE } else { 0xdfe7f4 })),
                    )
                    .child(
                        hint(if days == 7 || n % 7 == 0 || n + 1 == days {
                            date.format("%d").to_string()
                        } else {
                            " ".into()
                        })
                        .truncate(),
                    ),
            );
        }
        let mut panel = card()
            .min_w_0()
            .child(
                row().child(title("Token 趋势")).child(spacer()).child(
                    group()
                        .child(tab(cx, "7 天", days == 7, |s, _, _| {
                            s.set_usage_period(7);
                            Ok(())
                        }))
                        .child(tab(cx, "30 天", days == 30, |s, _, _| {
                            s.set_usage_period(30);
                            Ok(())
                        })),
                ),
            )
            .child(
                row()
                    .items_baseline()
                    .child(title(format_tokens(usage.period.tokens)).text_size(px(25.)))
                    .child(hint("Tokens"))
                    .child(spacer())
                    .child(hint(format!("{} 次提问", usage.period.prompts))),
            )
            .child(bars)
            .child(hint(if usage.period.responses == 0 {
                "此时段暂无 OMP 回复数据".into()
            } else {
                format!(
                    "{} 条已记录回复 · 费用 {}",
                    usage.period.responses,
                    usage.period.cost_label()
                )
            }));
        if compact {
            panel = panel.flex_1().child(
                click(cx, "usage-more", |s, w, cx| s.go(Usage, w, cx))
                    .text_color(rgb(BLUE))
                    .text_size(px(13.))
                    .child("查看完整用量与模型统计")
                    .child(icon(I::ChevronRight)),
            );
        }
        panel
    }
    fn usage_page(&self, width: f32, usage: &data::UsageSummary, cx: &C) -> Stateful<Div> {
        let wide = width >= 740.;
        let today = usage.days.last().cloned().unwrap_or_default();
        let tiles = (if wide { stretch_row() } else { col() })
            .gap_3()
            .child(metric_tile(
                "今日 Tokens",
                format_tokens(today.tokens),
                format!("{} 次提问", today.prompts),
                wide,
            ))
            .child(metric_tile(
                "累计会话 Tokens",
                format_tokens(usage.session_tokens),
                format!("{} 个本地会话", usage.session_count),
                wide,
            ))
            .child(metric_tile(
                "累计会话费用 · USD",
                usage.aggregate_cost_label(),
                "OMP 会话汇总；可能含尚无消息明细的数据",
                wide,
            ));
        let mut models = card().child(
            row()
                .child(title(format!("最近 {} 天模型用量", usage.days.len())))
                .child(spacer())
                .child(hint("仅按已报告模型归类")),
        );
        if usage.models.is_empty() {
            models = models.child(hint(
                "暂无模型用量。发送 AI 消息后，运行时返回的真实模型与费用会显示在这里。",
            ));
        }
        for model in &usage.models {
            models = models.child(
                col()
                    .gap_1()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt_3()
                    .child(
                        row()
                            .child(
                                text(model.label())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(hint(format!(
                                "{} Tokens",
                                format_tokens(model.metric.tokens)
                            ))),
                    )
                    .child(
                        row()
                            .child(hint(format!("{} 条回复", model.metric.responses)))
                            .child(spacer())
                            .child(hint(format!("费用 {}", model.metric.cost_label()))),
                    )
                    .child(
                        div().w_full().h(px(5.)).bg(rgb(GRAY)).rounded_full().child(
                            div()
                                .h_full()
                                .w(relative(
                                    (model.metric.tokens as f64 / usage.period.tokens.max(1) as f64)
                                        .clamp(0., 1.) as f32,
                                ))
                                .bg(rgb(BLUE))
                                .rounded_full(),
                        ),
                    ),
            );
        }
        let mut sessions = card().child(
            row()
                .child(title("会话用量"))
                .child(spacer())
                .child(hint("OMP 会话汇总")),
        );
        let mut indexes: Vec<_> = self
            .store
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.deleted)
            .collect();
        indexes.sort_by(|a, b| b.1.tokens.cmp(&a.1.tokens));
        if indexes.is_empty() {
            sessions = sessions.child(hint("暂无会话历史。"));
        }
        for (i, session) in indexes {
            sessions = sessions.child(
                click(cx, format!("usage-session-{i}"), move |s, w, cx| {
                    s.select(i, w, cx)
                })
                .p_2()
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(text(&session.title).truncate())
                        .child(hint(name(&session.project)).truncate()),
                )
                .child(
                    col()
                        .items_end()
                        .gap_1()
                        .child(text(format!("{} Tokens", format_tokens(session.tokens))))
                        .child(hint(
                            if session.cost.is_finite()
                                && session.cost >= 0.
                                && (session.cost > 0.
                                    || session.messages.iter().any(|m| {
                                        m.usage_cost.is_some_and(|v| v.is_finite() && v >= 0.)
                                    }))
                            {
                                format!("${:.4}", session.cost)
                            } else {
                                "费用未报告".into()
                            },
                        )),
                )
                .child(icon(I::ChevronRight).text_color(rgb(DIM))),
            );
        }
        let explanation=col().gap_1().px_1()
            .child(hint("数据来自实际 OMP 回复和会话汇总。不同模型的费用可能未返回，不将未报告费用视为零。旧会话无法确认模型时单独归为未知。"))
            .when(usage.unattributed_tokens>0,|d|d.child(hint(format!("另有 {} Tokens 来自运行时会话汇总但缺少逐条消息记录，未计入趋势或模型统计。",format_tokens(usage.unattributed_tokens)))));
        scroll_list("usage")
            .gap_4()
            .child(tiles)
            .child(self.stats(false, usage, cx))
            .child(models)
            .child(sessions)
            .child(explanation)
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
                            .child(tab(cx, "文件", !changes, |s, _, _| {
                                s.store.layout.right_changes = false;
                                s.preview_generation = s.preview_generation.wrapping_add(1);
                                s.right_preview = None;
                                s.refresh_tree(true);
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
                        click(cx, "right-refresh", |s, _, _| {
                            if s.store.layout.right_changes {
                                s.refresh_git();
                            } else {
                                s.refresh_tree(true);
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
                    .child(hint(name(&self.project)).truncate().flex_1()),
            );
            entries = entries.children(self.tree_items(cx, true));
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
                        click(cx, "workbench-term-close", |s, w, _| {
                            s.split = false;
                            if s.focus.is_focused(w) {
                                w.focus(&s.workbench_focus);
                            }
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
impl Studio {
    fn background_notice_panel(&self, cx: &C) -> Div {
        use crate::background_notices::Kind;
        let mut list = scroll_list("background-notice-list")
            .max_h(px(220.))
            .gap_1();
        for (n, notice) in self.background_notices.rows().iter().enumerate() {
            let index = notice.index;
            let id = notice.id.clone();
            let color = match notice.kind {
                Kind::Completed => GREEN,
                Kind::NeedsInput => 0xf59e0b,
                Kind::Interrupted => RED,
            };
            list = list.child(
                row()
                    .p_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(text(notice.kind.title()).text_color(rgb(color)))
                            .child(hint(&notice.title).truncate()),
                    )
                    .child(
                        click(
                            cx,
                            format!("background-notice-open-{n}"),
                            move |s, w, cx| {
                                ensure!(
                                    s.store
                                        .sessions
                                        .get(index)
                                        .is_some_and(|session| !session.deleted
                                            && !session.archived
                                            && session.id == id),
                                    "会话已改变"
                                );
                                s.select(index, w, cx)?;
                                s.background_notices.open = false;
                                Ok(())
                            },
                        )
                        .gap_1()
                        .p_2()
                        .text_color(rgb(BLUE))
                        .child(text("查看"))
                        .child(icon(I::ArrowRight)),
                    ),
            );
        }
        card()
            .mx_4()
            .mt_2()
            .p_3()
            .gap_2()
            .child(
                row()
                    .child(title("后台会话提醒"))
                    .child(spacer())
                    .child(btn(cx, "清除已结束", I::Close, |s, _, _| {
                        s.background_notices.clear_finished();
                        Ok(())
                    }))
                    .child(btn(cx, "收起", I::ChevronUp, |s, _, _| {
                        s.background_notices.open = false;
                        Ok(())
                    })),
            )
            .child(hint(
                "此处显示应用内实际会话状态，不显示提示词或工具参数。可在常规设置开启受支持的本机系统通知。",
            ))
            .child(list)
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut C) -> impl IntoElement {
        self.discard_stale_terminal_quote();
        self.discard_stale_editor_quote();
        self.sync_runtime_setting_field(w, cx);
        let viewport = w.viewport_size();
        let fit = self.store.layout.fit(
            f32::from(viewport.width),
            f32::from(viewport.height),
            self.collapsed,
            self.split,
            self.page == Chat && self.project.is_dir(),
        );
        let compact_header = fit.workspace < 750.;
        let label = NAV
            .iter()
            .find(|v| v.0 == self.page)
            .map(|v| v.2)
            .unwrap_or(if self.page == NativeEntries {
                "原生历史节点"
            } else {
                "代码快照"
            });
        let header = row()
            .h(px(58.))
            .when(compact_header, |d| d.px_3().gap_2())
            .when(!compact_header, |d| d.px_6().gap_4())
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
            .child(title(label).when(compact_header, |d| d.text_size(px(14.))))
            .child(spacer())
            .when(!self.background_notices.rows().is_empty(), |d| {
                d.child(
                    click(cx, "background-notices", |s, _, _| {
                        s.background_notices.open = !s.background_notices.open;
                        Ok(())
                    })
                    .px_2()
                    .py_1()
                    .bg(rgb(TINT))
                    .rounded(px(8.))
                    .text_color(rgb(BLUE))
                    .child(icon(I::Bell))
                    .child(
                        hint(format!("{}", self.background_notices.rows().len()))
                            .text_color(rgb(BLUE)),
                    ),
                )
            })
            .when(self.has_new_update(), |d| {
                d.child(
                    click(cx, "studio-update-notice", |s, w, cx| {
                        s.open_update_settings(w, cx)
                    })
                    .px_2()
                    .py_1()
                    .bg(rgb(TINT))
                    .text_color(rgb(BLUE))
                    .flex_shrink_0()
                    .child(icon(I::ArrowUp))
                    .child(
                        hint(if compact_header {
                            "更新"
                        } else {
                            "有新版本"
                        })
                        .text_color(rgb(BLUE)),
                    ),
                )
            })
            .when(self.pending > self.quiet_pending && !compact_header, |d| {
                d.child(hint("处理中…"))
            })
            .child(
                click(cx, "pick", |s, w, cx| {
                    s.choose(w, cx);
                    Ok(())
                })
                .p_2()
                .max_w(px(if compact_header { 130. } else { 250. }))
                .min_w_0()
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
                click(cx, "runtime-status", |s, w, cx| {
                    s.settings_panel.select_runtime();
                    s.go(Settings, w, cx)
                })
                .child(div().size(px(7.)).rounded_full().bg(rgb(
                    if !self.runtime_path.is_empty() && self.runtime_error.is_empty() {
                        GREEN
                    } else {
                        0xd5982c
                    },
                )))
                .when(!compact_header, |d| d.child(hint(&self.version))),
            );
        let header = header.when(self.page == Chat, |d| {
            d.child(
                click(cx, "header-right", |s, w, cx| {
                    s.toggle_right_for_window(w, cx);
                    Ok(())
                })
                .p_2()
                .child(icon(I::PanelRight))
                .text_color(rgb(if fit.right.is_some() { BLUE } else { DIM })),
            )
            .child(
                click(cx, "header-terminal", |s, w, cx| s.toggle_terminal(w, cx))
                    .p_2()
                    .child(icon(I::PanelBottom))
                    .text_color(rgb(if self.split { BLUE } else { DIM })),
            )
        });
        let body = match self.page {
            Home => {
                let usage = self.usage_summary();
                self.dashboard(fit.center - 40., &usage, cx)
                    .into_any_element()
            }
            Chat => self.chat(w, cx).into_any_element(),
            Timeline => self.timeline(w, cx).into_any_element(),
            NativeEntries => self.entry_fork_view(cx).into_any_element(),
            History => self.history(cx).into_any_element(),
            Agents => self.agents_page(cx).into_any_element(),
            Files => self.file_page(cx).into_any_element(),
            Git => self.git_page(cx).into_any_element(),
            Shell => self.shell(cx).into_any_element(),
            Connect => self.connections(cx).into_any_element(),
            Settings => self.settings(fit.center - 40., cx).into_any_element(),
            Usage => {
                let usage = self.usage_summary();
                self.usage_page(fit.center - 40., &usage, cx)
                    .into_any_element()
            }
        };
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
            .when(fit.right.is_some(), |d| {
                d.child(resize_handle(ResizeAxis::Right, cx))
                    .child(self.right_panel(fit.right.unwrap(), cx))
            });
        row()
            .track_focus(&self.workbench_focus)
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
            .child(self.sidebar(fit.left, cx))
            .when(!self.collapsed, |d| {
                d.child(resize_handle(ResizeAxis::Left, cx))
            })
            .child(
                col()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .child(header)
                    .when(
                        self.background_notices.open && !self.background_notices.rows().is_empty(),
                        |d| d.child(self.background_notice_panel(cx)),
                    )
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
                    .when(fit.terminal.is_some(), |d| {
                        d.child(resize_handle(ResizeAxis::Bottom, cx))
                            .child(self.bottom_panel(fit.terminal.unwrap(), cx))
                    }),
            )
    }
}
