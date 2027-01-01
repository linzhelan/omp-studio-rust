use super::*;
pub const BLUE: u32 = 0x2563eb;
pub const INK: u32 = 0x182238;
pub const DIM: u32 = 0x68758b;
pub const LINE: u32 = 0xe2e7ef;
pub const TINT: u32 = 0xEAF1FF;
pub const GRAY: u32 = 0xf6f8fb;
pub const RED: u32 = 0xbe3441;
pub const GREEN: u32 = 0x098365;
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
    row()
        .id(SharedString::from(id.into()))
        .cursor_pointer()
        .rounded(px(8.))
        .hover(|d| d.opacity(0.78))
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
    let label = label.into();
    click(cx, label.clone(), f)
        .border_1()
        .border_color(rgb(LINE))
        .bg(white())
        .px_3()
        .h(px(35.))
        .justify_center()
        .text_size(px(13.))
        .whitespace_nowrap()
        .flex_shrink_0()
        .child(icon(i))
        .child(label)
}
pub fn primary(b: Stateful<Div>) -> Stateful<Div> {
    b.bg(rgb(BLUE)).text_color(white()).border_color(rgb(BLUE))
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
    fn sidebar(&self, cx: &C) -> Div {
        let small = self.collapsed;
        let mut side = col()
            .h_full()
            .flex_shrink_0()
            .bg(rgb(GRAY))
            .border_r_1()
            .border_color(rgb(LINE))
            .w(px(if small { 67. } else { 214. }))
            .px_3()
            .py_5()
            .gap_1()
            .child(
                row()
                    .pl_1()
                    .gap_3()
                    .mb_5()
                    .child(
                        badge(I::SquareTerminal)
                            .bg(rgb(BLUE))
                            .text_color(white())
                            .size(px(34.)),
                    )
                    .when(!small, |d| d.child(title("OMP Studio").text_size(px(18.)))),
            )
            .child(primary(
                click(cx, "new", |s, w, cx| s.create(w, cx))
                    .justify_center()
                    .h_10()
                    .mb_4()
                    .child(icon(I::Plus))
                    .when(!small, |d| d.child("新建对话")),
            ));
        for (n, (p, i, label)) in NAV.into_iter().enumerate() {
            if n == 4 {
                side = side.child(div().h(px(1.)).mx_2().my_3().bg(rgb(LINE)));
            }
            if n == 9 {
                side = side.child(col().flex_1().min_h_0().overflow_hidden().when(
                    !small,
                    |mut d| {
                        d = d.child(hint("最近对话").mx_3().mt_6().mb_2());
                        for (j, session) in self
                            .store
                            .sessions
                            .iter()
                            .enumerate()
                            .rev()
                            .filter(|(_, s)| !s.archived && s.project == self.project)
                            .take(5)
                        {
                            let color = match self.agents.get(&j) {
                                Some(a) if a.state.busy => GREEN,
                                Some(a) if a.state.unread => BLUE,
                                _ => 0xc6cfde,
                            };
                            d = d.child(
                                click(cx, format!("recent{j}"), move |s, w, cx| s.select(j, w, cx))
                                    .h_8()
                                    .flex_shrink_0()
                                    .px_3()
                                    .gap_3()
                                    .child(div().size(px(6.)).bg(rgb(color)).rounded_full())
                                    .child(text(&session.title).truncate().text_size(px(13.))),
                            );
                        }
                        d
                    },
                ));
            }
            let active = self.page == p;
            side = side.child(
                click(cx, label, move |s, w, cx| s.go(p, w, cx))
                    .px_3()
                    .h(px(38.))
                    .gap_3()
                    .text_color(rgb(if active { BLUE } else { 0x48556b }))
                    .when(active, |d| {
                        d.bg(rgb(0xe2edff)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(icon(i))
                    .when(!small, |d| d.child(label)),
            );
        }
        side
    }
    fn dashboard(&self, cx: &C) -> Stateful<Div> {
        let open = self.project.is_dir();
        let hero = row()
            .relative()
            .h(px(172.))
            .flex_shrink_0()
            .border_1()
            .border_color(rgb(0xdbe7fe))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgb(0xf7faff), 0.),
                linear_color_stop(rgb(0xe9f1ff), 1.),
            ))
            .child(
                img(ImageSource::Resource(Resource::Embedded(
                    "studio.svg".into(),
                )))
                .absolute()
                .right_0()
                .w(px(338.))
                .h(px(172.)),
            )
            .child(
                col()
                    .pl_7()
                    .gap_2()
                    .max_w(relative(0.63))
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
                            .child(primary(if open {
                                btn(cx, "新建编程对话", I::Plus, |s, w, cx| {
                                    s.create(w, cx)
                                })
                            } else {
                                btn(cx, "打开文件夹", I::FolderOpen, |s, w, cx| {
                                    s.choose(w, cx);
                                    Ok(())
                                })
                            }))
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
        for (i, p) in self.store.projects.iter().take(4).enumerate() {
            recent = recent.child(self.project_row(i, p, cx));
        }
        scroll_list("dashboard")
            .gap_6()
            .child(hero)
            .child(quick)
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
        for s in &self.store.sessions {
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
        let body = match self.page {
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
            Usage => scroll_list("usage")
                .child(self.stats(false, cx))
                .children(self.store.sessions.iter().rev().map(|s| {
                    row()
                        .p_3()
                        .child(text(&s.title).truncate())
                        .child(spacer())
                        .child(hint(format!("{} Tokens    ${:.4}", s.tokens, s.cost)))
                }))
                .into_any_element(),
        };
        row()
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
            .child(self.sidebar(cx))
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
                    .child(col().flex_1().min_h_0().px_7().py_6().child(body)),
            )
    }
}
