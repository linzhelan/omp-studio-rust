//! Native roster and explicit controls. Nested task reports are read-only.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum WorkerFilter {
    #[default]
    All,
    Active,
    Completed,
    Failed,
    Stopped,
    Unknown,
}
impl WorkerFilter {
    const ALL: [Self; 6] = [
        Self::All,
        Self::Active,
        Self::Completed,
        Self::Failed,
        Self::Stopped,
        Self::Unknown,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Active => "等待 / 运行",
            Self::Completed => "完成",
            Self::Failed => "失败",
            Self::Stopped => "停止",
            Self::Unknown => "结果未知",
        }
    }
    fn includes(self, row: &V) -> bool {
        let state = string(&row["status"]);
        match self {
            Self::All => true,
            Self::Active => running(row),
            Self::Completed => state == "completed",
            Self::Failed => state == "failed",
            Self::Stopped => state == "aborted",
            Self::Unknown => !matches!(
                state,
                "pending" | "running" | "completed" | "failed" | "aborted"
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DetailSelection {
    session: usize,
    binding: uuid::Uuid,
}

/// View-only state; not stored in the project, not sent to OMP.
#[derive(Default)]
pub(crate) struct HubView {
    filter: WorkerFilter,
    selected: Option<DetailSelection>,
    transcript_page: usize,
}

const TRANSCRIPT_PAGE: usize = 20;

fn transcript_bounds(total: usize, page: usize) -> (usize, usize, usize) {
    let max_page = total.saturating_sub(1) / TRANSCRIPT_PAGE;
    let page = page.min(max_page);
    let end = total.saturating_sub(page * TRANSCRIPT_PAGE);
    (end.saturating_sub(TRANSCRIPT_PAGE), end, page)
}

// Filtering, reading an already cached observation and paging never touch the
// project or send a native command. Do not reuse the mutating click helper.
fn hub_button(
    cx: &C,
    id: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
    action: impl Fn(&mut Studio) + 'static,
) -> Stateful<Div> {
    row()
        .id(SharedString::from(id.into()))
        .cursor_pointer()
        .rounded(px(8.))
        .px_2()
        .py_1()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(if selected { TINT } else { 0xffffff }))
        .text_color(rgb(if selected { BLUE } else { DIM }))
        .text_size(px(12.))
        .whitespace_nowrap()
        .hover(|d| d.bg(rgb(TINT)))
        .child(label.into())
        .on_click(cx.listener(move |s, _, _, cx| {
            action(s);
            cx.notify();
        }))
}

fn running(w: &V) -> bool {
    matches!(string(&w["status"]), "running" | "pending")
}
fn status(v: &V) -> &str {
    status_label(string(v))
}
fn status_label(v: &str) -> &'static str {
    match v {
        "pending" => "等待",
        "running" => "运行中",
        "completed" => "已完成",
        "failed" => "失败",
        "aborted" => "已停止",
        "not_listed" => "离开运行列表 · 最终结果未知",
        _ => "状态未知",
    }
}
fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn number(v: &V) -> String {
    v.as_u64()
        .map(|v| v.to_string())
        .unwrap_or_else(|| "未报告".into())
}
fn matches(w: &V, q: &str) -> bool {
    q.is_empty()
        || [
            "id",
            "agent",
            "task",
            "description",
            "assignment",
            "parentToolCallId",
            "status",
        ]
        .into_iter()
        .any(|k| string(&w[k]).to_lowercase().contains(q))
}
fn todos(phases: &V) -> Div {
    let mut d = col().gap_1();
    let mut total = 0;
    let mut done = 0;
    for phase in phases.as_array().into_iter().flatten() {
        if !string(&phase["name"]).is_empty() {
            d = d.child(hint(cut(string(&phase["name"]), 160)));
        }
        for t in phase["tasks"].as_array().into_iter().flatten() {
            let label = match string(&t["status"]) {
                "completed" => {
                    done += 1;
                    "✓ 完成"
                }
                "in_progress" => "● 进行中",
                "pending" => "○ 待办",
                "abandoned" => "— 已放弃",
                _ => "未知",
            };
            total += 1;
            if total <= 20 {
                d = d.child(
                    row()
                        .child(pill(label))
                        .child(hint(cut(string(&t["content"]), 500)).flex_1().min_w_0()),
                );
            }
        }
    }
    d.child(hint(if total == 0 {
        "OMP 报告当前没有待办".into()
    } else {
        format!(
            "原生待办 · 完成 {done}/{total}{}",
            if total > 20 {
                "（仅展示前 20 项）"
            } else {
                ""
            }
        )
    }))
}
fn progress(p: &V) -> Div {
    let mut d = col().gap_1();
    if !p.is_object() {
        return d.child(hint("等待原生进度"));
    }
    d = d.child(hint(format!(
        "{} 次工具 · {} 次请求 · {} Tokens · {}",
        number(&p["toolCount"]),
        number(&p["requests"]),
        number(&p["tokens"]),
        p["durationMs"]
            .as_u64()
            .map(|ms| format!("{:.1}s", ms as f64 / 1000.))
            .unwrap_or_else(|| "用时未报告".into())
    )));
    if p["contextTokens"].as_u64().is_some() || p["contextWindow"].as_u64().is_some() {
        d = d.child(hint(format!(
            "原生上下文 · {} / {} Tokens",
            number(&p["contextTokens"]),
            number(&p["contextWindow"])
        )));
    }
    if let Some(cost) = p["cost"].as_f64().filter(|c| c.is_finite() && *c >= 0.) {
        d = d.child(hint(format!("原生累计花费 USD {cost:.5}")));
    }
    if let Some(n) = p["completionPercent"]
        .as_f64()
        .filter(|p| p.is_finite() && *p >= 0. && *p <= 100.)
    {
        d = d.child(hint(format!("Agent 自估进度 {n:.0}%（不是完成保证）")));
    }
    for (k, label) in [
        ("stage", "当前阶段"),
        ("resolvedModel", "实际模型"),
        ("lastIntent", "最近意图"),
    ] {
        if !string(&p[k]).is_empty() {
            d = d.child(hint(format!("{label}：{}", cut(string(&p[k]), 500))));
        }
    }
    if !string(&p["currentTool"]).is_empty() || !string(&p["currentToolIntent"]).is_empty() {
        d = d.child(
            row()
                .child(pill(format!("当前工具 · {}", string(&p["currentTool"]))))
                .child(
                    hint(cut(string(&p["currentToolIntent"]), 500))
                        .flex_1()
                        .min_w_0(),
                ),
        );
    }
    for (k, label) in [
        ("retryState", "OMP 自动重试中"),
        ("retryFailure", "OMP 重试失败"),
    ] {
        let t = &p[k];
        if t.is_object() {
            d = d.child(
                text(format!(
                    "{label} · 第 {} 次：{}",
                    number(&t["attempt"]),
                    cut(string(&t["errorMessage"]), 1000)
                ))
                .text_color(rgb(RED)),
            );
        }
    }
    for t in p["recentTools"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .rev()
        .take(3)
        .rev()
    {
        d = d.child(hint(format!(
            "{} · {} {}",
            if t["isError"] == true {
                "工具报错"
            } else {
                "最近工具"
            },
            string(&t["tool"]),
            cut(string(&t["intent"]), 250)
        )));
    }
    for l in p["recentOutput"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .rev()
        .take(3)
        .rev()
    {
        d = d.child(mono(cut(string(l), 500)));
    }
    d
}
fn nested(p: &V, depth: usize) -> Div {
    let mut d = col().gap_2();
    if depth >= 2 {
        return d;
    }
    if let Some(rows) = p["inflightTaskDetails"]["progress"]
        .as_array()
        .filter(|r| !r.is_empty())
    {
        d = d.child(hint("该 Agent 的原生下级任务（只读报告，不可跨会话控制）"));
        for w in rows.iter().take(12) {
            d = d.child(
                col()
                    .gap_1()
                    .pl_3()
                    .border_l_1()
                    .border_color(rgb(LINE))
                    .child(row().child(pill(status(&w["status"]))).child(text(format!(
                        "{} · {}",
                        string(&w["agent"]),
                        string(&w["id"])
                    ))))
                    .child(hint(cut(string(&w["task"]), 500)))
                    .child(progress(w))
                    .child(nested(w, depth + 1)),
            );
        }
    }
    d
}
impl Studio {
    pub fn agents_page(&self, cx: &C) -> Stateful<Div> {
        let q = self.val("worker_search", cx).trim().to_lowercase();
        let count = self
            .agents
            .values()
            .map(|a| a.state.workers.iter().filter(|w| running(w)).count())
            .sum::<usize>();
        let running_sessions = self.agents.values().filter(|a| a.state.busy).count();
        let pending = self
            .agents
            .values()
            .map(|a| a.state.requests.len())
            .sum::<usize>();
        let mut d=scroll_list("agents")
            .child(row().child(title("Agent 中心")).child(spacer()).child(primary_btn(cx,"新对话",I::Plus,|s,w,cx|s.create(w,cx))))
            .child(row().child(pill(format!("{} 个连接",self.agents.len()))).child(pill(format!("运行会话 {running_sessions}"))).child(pill(format!("原生运行子 Agent {count}"))).child(pill(format!("等待确认 {pending}"))))
            .child(self.input("worker_search"))
            .child(hint("按会话、Agent、任务或父工具调用搜索。按主会话和 OMP 的 parentToolCallId 分组。"))
            .child(hint("原生 RPC 不提供单独子 Agent 的暂停、恢复、重试或复活；暂停适用于整个会话进程。历史仅保留本次连接观察到的结果。"));
        let mut filters = row().flex_wrap().gap_1();
        for (n, filter) in WorkerFilter::ALL.into_iter().enumerate() {
            let count = self
                .agents
                .iter()
                .filter(|(i, _)| self.store.sessions.get(**i).is_some_and(|s| !s.deleted))
                .map(|(_, a)| {
                    a.state
                        .workers
                        .iter()
                        .filter(|w| filter.includes(w))
                        .count()
                })
                .sum::<usize>();
            filters = filters.child(hub_button(
                cx,
                format!("hub-filter-{n}"),
                format!("{} ({count})", filter.label()),
                self.agent_hub_view.filter == filter,
                move |s| {
                    s.agent_hub_view.filter = filter;
                },
            ));
        }
        d = d.child(filters).child(hint(
            "分类计数仅统计当前连接保留的观察记录。请选择一个子 Agent，查看时间线与原生记录。",
        ));
        if count > 0 {
            d = d
                .child(self.input("worker_prompt"))
                .child(hint("输入要求，再明确选择目标 Agent 发送。"));
        }
        if self.agents.is_empty() {
            return d.child(card().child(hint(
                "发送任务后在此查看会话及子 Agent。未连接会话不显示运行状态。",
            )));
        }
        let mut sessions = self.agents.keys().copied().collect::<Vec<_>>();
        sessions.sort_by_key(|i| (!self.agents[i].state.busy, *i));
        let mut shown = 0;
        for i in sessions {
            let state = &self.agents[&i].state;
            let Some(session) = self.store.sessions.get(i).filter(|s| !s.deleted) else {
                continue;
            };
            let parent_matches = q.is_empty()
                || format!(
                    "{} {} {}",
                    session.title,
                    session.project.display(),
                    session.id
                )
                .to_lowercase()
                .contains(&q);
            let visible = state
                .workers
                .iter()
                .filter(|w| {
                    (parent_matches || matches(w, &q)) && self.agent_hub_view.filter.includes(w)
                })
                .collect::<Vec<_>>();
            if visible.is_empty()
                && (!parent_matches || self.agent_hub_view.filter != WorkerFilter::All)
            {
                continue;
            }
            shown += 1;
            let paused = state.state_data["paused"].as_bool();
            let mut item=card().p_3().gap_3()
                .child(row().child(badge(I::Bot)).child(col().min_w_0().flex_1().child(title(&session.title).truncate()).child(hint(format!("主会话 · {} · {}",name(&session.project),if state.current.is_empty(){"模型未报告"}else{&state.current}))))
                    .child(pill(if !state.requests.is_empty(){"等待确认"}else if !state.ready{"连接中"}else if paused==Some(true){"已暂停新步骤"}else if state.busy{"运行中"}else{"空闲"})))
                .child(row().child(hint(format!("{} Tokens · 排队 {} · 待确认 {}",session.tokens,state.queued_count,state.requests.len())).flex_1()).child(click(cx,format!("hub-parent-{i}"),move|s,w,cx|s.select(i,w,cx)).child("查看主会话").child(icon(I::ArrowRight))))
                .child(hint(&state.last_status))
                .child(row()
                    .when(state.ready&&!state.worker_roster_pending(),|r|r.child(click(cx,format!("hub-refresh-{i}"),move|s,_,_|s.agents.get_mut(&i).context("连接已关闭")?.send(json!({"type":"get_subagents"}))).child(icon(I::Redo2)).child("刷新运行列表")))
                    .when(state.worker_roster_pending(),|r|r.child(pill("正在刷新名单")))
                    .when(state.ready&&!state.worker_pause_pending()&&paused.is_some(),|r|r.child(click(cx,format!("hub-pause-{i}"),move|s,_,_|{
                        ensure!(!s.project_io_busy(&s.store.sessions[i].project),"等待项目快照操作完成");
                        s.agents.get_mut(&i).context("连接已关闭")?.send(json!({"type":"set_paused","paused":paused==Some(false)}))
                    }).child(if paused==Some(true){"恢复整个会话进程"}else{"暂停整个会话进程"})))
                    .when(state.worker_pause_pending(),|r|r.child(pill("等待暂停/恢复确认"))));
            if paused.is_some() {
                item=item.child(hint("暂停在下一次模型调用或工具前生效；已开始的工具会完成。主 Agent、子 Agent、Advisor 都受影响。"));
            }
            if state.worker_subscription() == Some(false) {
                item = item.child(
                    text("Runtime 未确认原生事件订阅；实时状态无法保证，请尝试刷新。")
                        .text_color(rgb(RED)),
                );
            }
            if let Some(t) = state.worker_parent_todos() {
                item = item.child(title("主会话原生待办")).child(todos(t));
            }
            for t in state.active_tools.iter().take(5) {
                item = item.child(hint(format!(
                    "主会话当前工具：{} · {}",
                    string(&t["toolName"]),
                    cut(string(&t["intent"]), 200)
                )));
            }
            if let Some(line) = state.diagnostics.back().filter(|l| !l.is_empty()) {
                item = item.child(hint(line).truncate());
            }
            let mut groups: BTreeMap<String, Vec<&V>> = BTreeMap::new();
            for w in visible {
                groups
                    .entry(string(&w["parentToolCallId"]).to_owned())
                    .or_default()
                    .push(w);
            }
            for (parent, mut group) in groups {
                group.sort_by_key(|w| {
                    (
                        !running(w),
                        w["index"].as_u64().unwrap_or(u64::MAX),
                        string(&w["id"]).to_owned(),
                    )
                });
                let label = if parent.is_empty() {
                    "未报告父工具调用的子 Agent".into()
                } else if let Some(t) = state.worker_parent_tool(&parent) {
                    let label = match string(&t["status"]) {
                        "running" => "执行中",
                        "returned" => "已返回（子 Agent 可能仍运行）",
                        "error" => "工具返回错误",
                        _ => "状态未报告",
                    };
                    format!("父工具 {} · {label} · {parent}", string(&t["toolName"]))
                } else {
                    format!("父工具调用 ID · {parent}")
                };
                let mut g = col()
                    .gap_2()
                    .pl_3()
                    .border_l_1()
                    .border_color(rgb(LINE))
                    .child(hint(label));
                for w in group.into_iter().filter(|w| w["id"].is_string()) {
                    g = g.child(self.worker_card(cx, i, state, w));
                }
                item = item.child(g);
            }
            if state.workers.is_empty() {
                item = item.child(hint("当前连接未观察到子 Agent。"));
            }
            d = d.child(item);
        }
        if shown == 0 {
            d = d.child(hint("没有匹配的连接或 Agent。"));
        }
        d
    }
    fn worker_card(&self, cx: &C, i: usize, state: &rpc::Live, w: &V) -> Div {
        let id = string(&w["id"]).to_owned();
        let p = &w["progress"];
        let binding = state.worker_binding(&id);
        let selection = binding.map(|binding| DetailSelection {
            session: i,
            binding,
        });
        let detailed = selection.is_some() && self.agent_hub_view.selected == selection;
        let detail_id = id.clone();
        let mut d = card()
            .p_3()
            .gap_2()
            .bg(rgb(GRAY))
            .child(
                row()
                    .child(pill(status(&w["status"])))
                    .child(title(format!("{} · {id}", string(&w["agent"]))))
                    .child(spacer())
                    .when(selection.is_some(), |r| {
                        r.child(hub_button(
                            cx,
                            format!("hub-detail-{i}-{id}"),
                            if detailed {
                                "收起详情"
                            } else {
                                "查看详情"
                            },
                            detailed,
                            move |s| {
                                if s.agents.get(&i).is_some_and(|a| {
                                    a.state.ensure_worker_binding(&detail_id, binding).is_ok()
                                }) {
                                    s.agent_hub_view.selected =
                                        if s.agent_hub_view.selected == selection {
                                            None
                                        } else {
                                            selection
                                        };
                                    s.agent_hub_view.transcript_page = 0;
                                }
                            },
                        ))
                    }),
            )
            .child(text(cut(
                if w["task"].is_string() {
                    string(&w["task"])
                } else {
                    string(&w["description"])
                },
                if detailed { 1600 } else { 220 },
            )))
            .when(!string(&w["assignment"]).is_empty(), |d| {
                d.child(hint(format!(
                    "原生分配：{}",
                    cut(string(&w["assignment"]), if detailed { 600 } else { 120 })
                )))
            })
            .when(w["detached"] == true, |d| {
                d.child(pill("分离运行的后台任务"))
            });
        if !detailed {
            d = d.child(hint(format!(
                "{} 次工具 · {} 次请求 · {} Tokens",
                number(&p["toolCount"]),
                number(&p["requests"]),
                number(&p["tokens"])
            )));
            if !string(&p["stage"]).is_empty() {
                d = d.child(hint(format!(
                    "Agent 报告：{}",
                    cut(string(&p["stage"]), 140)
                )));
            }
            return d;
        }
        let source = match string(&w["agentSource"]) {
            "bundled" => "内置",
            "user" => "用户",
            "project" => "项目",
            _ => "未报告",
        };
        d = d
            .child(hint(format!(
                "原生 Agent 来源：{source} · 当前连接的固定生命周期详情"
            )))
            .child(progress(p));
        if let Some(history) = state.worker_observations(&id) {
            let mut timeline = col()
                .gap_1()
                .child(title("状态观察时间线"))
                .child(hint("本次连接的接收时间，非原生执行起止时间；无回放执行。"));
            if history.omitted > 0 {
                timeline = timeline.child(hint(format!(
                    "更早 {} 条变化已超出保留范围",
                    history.omitted
                )));
            }
            for observation in &history.rows {
                timeline = timeline.child(
                    row()
                        .flex_wrap()
                        .child(pill(status_label(observation.status)))
                        .child(hint(observation.source.label()))
                        .child(hint(format!(
                            "{} 秒前收到",
                            observation.received.elapsed().as_secs()
                        ))),
                );
            }
            d = d.child(timeline);
        }
        if let Some((label, output)) = state.worker_output(&id) {
            let preview = cut(output, 2400);
            d = d.child(col().gap_1().child(hint(label)).child(text(preview)));
        }
        if let Some(error) = state.worker_error(&id) {
            d = d.child(text(format!("最近原生错误：{error}")).text_color(rgb(RED)));
        }
        if let Some(t) = state.worker_todos(&id) {
            d = d.child(title("原生待办")).child(todos(t));
        } else {
            d = d.child(hint("未观察到此 Agent 的原生待办更新；不代表没有待办。"));
        }
        d = d.child(nested(p, 0));
        if let Some(note) = state.worker_note(&id) {
            d = d.child(hint(note));
        }
        let busy = state.worker_busy(&id);
        let control_ready = state.ready && !busy && binding.is_some();
        let pending_label = state.worker_pending_label(&id);
        let read = id.clone();
        let steer = id.clone();
        let stop = id.clone();
        let unarm = id.clone();
        d=d.child(row()
            .when(control_ready,|r|r.child(click(cx,format!("hub-read-{i}-{id}"),move|s,_,_|{
                let a=s.agents.get_mut(&i).context("连接已关闭")?;
                a.state.ensure_worker_binding(&read,binding)?;
                let pos=a.state.worker_offset(&read);
                a.send(json!({"type":"get_subagent_messages","subagentId":read,"fromByte":pos}))
            }).child(icon(I::File)).child(if state.worker_offset(&id)>0{"读取新增记录"}else{"读取原生记录"})))
            .when(control_ready&&running(w),|r|r.child(click(cx,format!("hub-steer-{i}-{id}"),move|s,w,cx|{
                let msg=s.val("worker_prompt",cx).trim().to_owned();ensure!(!msg.is_empty(),"请先输入补充要求");
                ensure!(!s.project_io_busy(&s.store.sessions[i].project),"等待项目快照操作完成");
                let a=s.agents.get_mut(&i).context("连接已关闭")?;
                a.state.ensure_worker_binding(&steer,binding)?;
                a.send(json!({"type":"steer_subagent","subagentId":steer,"message":msg}))?;
                s.set("worker_prompt","",w,cx);Ok(())
            }).child(icon(I::ArrowUp)).child("发送要求")))
            .when(busy,|r|r.child(pill(pending_label)))
            .child(spacer())
            .when(control_ready&&running(w),|r|r.child(click(cx,format!("hub-stop-{i}-{id}"),move|s,_,_|{
                let a=s.agents.get_mut(&i).context("连接已关闭")?;
                a.state.ensure_worker_binding(&stop,binding)?;
                if a.state.worker_arm_stop(&stop)?{a.send(json!({"type":"cancel_subagent","subagentId":stop}))?;}
                Ok(())
            }).child(icon(I::CircleX)).child(if state.worker_confirming(&id){"确认强制停止"}else{"强制停止"})))
            .when(state.worker_confirming(&id),|r|r.child(click(cx,format!("hub-unarm-{i}-{id}"),move|s,_,_|{
                let a=s.agents.get_mut(&i).context("连接已关闭")?;
                a.state.ensure_worker_binding(&unarm,binding)?;
                if a.state.worker_confirming(&unarm){a.state.worker_clear_confirmation();}
                Ok(())
            }).child("放弃"))));
        if !running(w) {
            d = d.child(hint(
                "此 Agent 不在运行中；仅可查看记录。OMP 不提供单独暂停、恢复或重试此任务的 RPC。",
            ));
        }
        if let Some(messages) = state.worker_messages.get(&id) {
            let mut transcript = col()
                .gap_2()
                .max_h(px(260.))
                .id(SharedString::from(format!("hub-transcript-{i}-{id}")))
                .overflow_y_scroll();
            if messages.is_empty() {
                transcript = transcript.child(hint("运行时尚未返回可显示的文本记录。"));
            }
            let (start, end, page) =
                transcript_bounds(messages.len(), self.agent_hub_view.transcript_page);
            for m in &messages[start..end] {
                transcript = transcript.child(
                    col()
                        .gap_1()
                        .child(hint(string(&m["role"])))
                        .child(text(cut(string(&m["content"]), 4000))),
                );
            }
            let mut pages = row().flex_wrap().gap_1().child(hint(format!(
                "已读取缓存 {} 条 · 显示 {}–{}（最多保留最近 200 条文本）",
                messages.len(),
                if messages.is_empty() { 0 } else { start + 1 },
                end
            )));
            if start > 0 {
                pages = pages.child(hub_button(
                    cx,
                    format!("hub-older-{i}-{id}"),
                    "更早",
                    false,
                    move |s| {
                        if s.agent_hub_view.selected == selection {
                            s.agent_hub_view.transcript_page = page + 1;
                        }
                    },
                ));
            }
            if page > 0 {
                pages = pages.child(hub_button(
                    cx,
                    format!("hub-newer-{i}-{id}"),
                    "更新",
                    false,
                    move |s| {
                        if s.agent_hub_view.selected == selection {
                            s.agent_hub_view.transcript_page = page.saturating_sub(1);
                        }
                    },
                ));
            }
            d = d
                .child(hint(
                    "原生子 Agent 记录 · 已读取文本（不展示工具参数或二进制）",
                ))
                .child(pages)
                .child(transcript);
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::{WorkerFilter, matches, transcript_bounds};
    use serde_json::json;

    #[test]
    fn filters_keep_unknown_distinct_from_terminal_success() {
        for (status, expected) in [
            ("pending", WorkerFilter::Active),
            ("running", WorkerFilter::Active),
            ("completed", WorkerFilter::Completed),
            ("failed", WorkerFilter::Failed),
            ("aborted", WorkerFilter::Stopped),
            ("not_listed", WorkerFilter::Unknown),
            ("", WorkerFilter::Unknown),
            ("unexpected", WorkerFilter::Unknown),
        ] {
            let row = json!({"status":status});
            assert!(WorkerFilter::All.includes(&row));
            assert_eq!(
                WorkerFilter::ALL
                    .into_iter()
                    .filter(|f| *f != WorkerFilter::All && f.includes(&row))
                    .collect::<Vec<_>>(),
                vec![expected]
            );
        }
        assert!(matches(
            &json!({"agent":"Review","parentToolCallId":"P123"}),
            "p123"
        ));
    }

    #[test]
    fn transcript_pages_cover_retained_text_without_overflow() {
        assert_eq!(transcript_bounds(0, 9), (0, 0, 0));
        assert_eq!(transcript_bounds(1, 9), (0, 1, 0));
        assert_eq!(transcript_bounds(41, 0), (21, 41, 0));
        assert_eq!(transcript_bounds(41, 1), (1, 21, 1));
        assert_eq!(transcript_bounds(41, usize::MAX), (0, 1, 2));
    }
}
