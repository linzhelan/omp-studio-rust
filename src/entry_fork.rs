//! Explicit original OMP history node picker. One bounded page in memory;
//! no original transcript is copied into the Studio store.
use super::*;

pub struct Picker {
    index: usize,
    id: String,
    project: PathBuf,
    page: Option<rpc::EntryPage>,
    back: Vec<Option<String>>,
    selected: Option<rpc::EntrySelection>,
    loading: Option<uuid::Uuid>,
}
#[derive(Clone, Copy)]
enum Direction {
    Latest,
    Older,
    Newer,
}

impl Studio {
    pub fn open_entry_fork(&mut self, i: usize, w: &mut Window, cx: &mut C) -> Result<()> {
        self.ensure_idle_session(i)?;
        self.select(i, w, cx)?;
        let source = self.store.sessions.get(i).context("找不到原会话")?;
        ensure!(
            !source.deleted && !source.archived && self.save_enabled,
            "会话不可进行分支"
        );
        self.entry_picker = Some(Picker {
            index: i,
            id: source.id.clone(),
            project: source.project.clone(),
            page: None,
            back: Vec::new(),
            selected: None,
            loading: None,
        });
        self.session_menu = None;
        self.go(NativeEntries, w, cx)
    }

    fn entry_page_load(&mut self, direction: Direction) -> Result<()> {
        ensure!(self.page == NativeEntries, "原生历史选择器已关闭");
        let picker = self.entry_picker.as_ref().context("请先打开原生历史")?;
        ensure!(picker.loading.is_none(), "正在读取原生历史");
        let (i, id, project) = (picker.index, picker.id.clone(), picker.project.clone());
        ensure!(
            self.store
                .sessions
                .get(i)
                .is_some_and(|s| !s.deleted && !s.archived && s.id == id && s.project == project),
            "原会话已改变"
        );
        ensure!(self.save_enabled, "历史记录只读");
        self.ensure_idle_session(i)?;
        ensure!(!self.project_io_busy(&project), "请等待项目后台操作完成");
        ensure!(
            !self.pending_snapshots.contains_key(&i) && !self.finishing_snapshots.contains_key(&i),
            "请等待任务快照结束"
        );
        ensure!(
            self.attachments.get(&i).is_none_or(Vec::is_empty),
            "请先移除或发送待发送附件"
        );
        if !self.agents.contains_key(&i) {
            self.agent(i)?;
            self.info("正在连接 OMP；连接就绪后再次点击读取历史");
            return Ok(());
        }
        self.agents
            .get(&i)
            .context("OMP 已断开")?
            .ensure_fork_ready(&id)?;
        let picker = self.entry_picker.as_ref().context("原生历史选择器已关闭")?;
        let (before, leaf, mut back) = match direction {
            Direction::Latest => (None, None, Vec::new()),
            Direction::Older => {
                let page = picker.page.as_ref().context("请先读取最新历史")?;
                let mut back = picker.back.clone();
                // Keep the most recent 128 forward/back cursors, not entire pages.
                if back.len() >= 128 {
                    back.remove(0);
                }
                back.push(page.before.clone());
                (
                    Some(page.next_before.clone().context("没有更早节点")?),
                    Some(page.leaf_id.clone()),
                    back,
                )
            }
            Direction::Newer => {
                let page = picker.page.as_ref().context("请先读取最新历史")?;
                let mut back = picker.back.clone();
                let before = back.pop().context("没有更新分页")?;
                (before, Some(page.leaf_id.clone()), back)
            }
        };
        back.shrink_to_fit();
        let ticket = self.begin_project_io(&project, "读取原生历史分页")?;
        self.forking_sessions.insert(i);
        let mut agent = self.agents.remove(&i).expect("agent was checked");
        let token = uuid::Uuid::new_v4();
        let picker = self.entry_picker.as_mut().unwrap();
        picker.loading = Some(token);
        picker.selected = None;
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    agent.native_entry_page(&id, &project, before.as_deref(), leaf.as_deref())
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("原生分页读取异常终止")));
                // If framing/identity/idle validation failed, never reinsert a
                // possibly desynchronized process. Drop before releasing guards.
                let agent = if result.is_ok() {
                    Some(agent)
                } else {
                    drop(agent);
                    None
                };
                Ok((i, id, project, ticket, token, back, agent, result))
            },
            |s, (i, id, project, ticket, token, back, agent, result)| {
                s.end_project_io(&project, ticket);
                s.forking_sessions.remove(&i);
                let valid = s.store.sessions.get(i).is_some_and(|old| {
                    !old.deleted && !old.archived && old.id == id && old.project == project
                });
                if valid {
                    if let Some(agent) = agent {
                        // A new connection to the same UUID was guarded until now.
                        if !s.agents.contains_key(&i) {
                            s.agents.insert(i, agent);
                        } else {
                            s.entry_picker = None;
                            s.report(Err(anyhow::anyhow!("原生历史连接发生冲突，已关闭副连接")));
                            return;
                        }
                    }
                } else {
                    drop(agent);
                }
                let on_page = s.page == NativeEntries;
                let Some(picker) = s
                    .entry_picker
                    .as_mut()
                    .filter(|p| on_page && p.index == i && p.id == id && p.loading == Some(token))
                else {
                    return;
                };
                picker.loading = None;
                if !valid {
                    picker.page = None;
                    s.report(Err(anyhow::anyhow!("原会话已改变")));
                    return;
                }
                match result {
                    Ok(page) => {
                        picker.page = Some(page);
                        picker.back = back;
                        s.info("已读取一页真实原生历史；尚未创建分支");
                    }
                    Err(error) => {
                        picker.page = None;
                        picker.back.clear();
                        s.report(Err(error));
                    }
                }
            },
        );
        Ok(())
    }

    fn select_native_entry(&mut self, id: &str) -> Result<()> {
        let picker = self.entry_picker.as_mut().context("原生历史选择器已关闭")?;
        ensure!(
            self.page == NativeEntries && picker.loading.is_none(),
            "请等待原生分页完成"
        );
        let page = picker.page.as_ref().context("请先读取原生节点")?;
        picker.selected = Some(page.selection(id)?);
        Ok(())
    }

    fn confirm_entry_fork(&mut self, editing: bool) -> Result<()> {
        let picker = self.entry_picker.as_ref().context("原生历史选择器已关闭")?;
        ensure!(
            self.page == NativeEntries && picker.loading.is_none(),
            "正在读取原生历史"
        );
        ensure!(
            self.store
                .sessions
                .get(picker.index)
                .is_some_and(|source| !source.deleted
                    && !source.archived
                    && source.id == picker.id
                    && source.project == picker.project),
            "原会话已改变，请重新打开选择器"
        );
        let selected = picker
            .selected
            .clone()
            .context("请选择一个真实原生消息节点")?;
        let i = picker.index;
        // EntrySelection is built only from the currently visible page;
        // fork_native_at re-fetches the page + checks digest/leaf before RPC.
        if editing {
            self.start_native_edit_at(i, selected)?;
        } else {
            self.start_native_fork_at(i, Some(selected))?;
        }
        self.entry_picker = None;
        self.page = Chat;
        Ok(())
    }

    pub fn entry_fork_view(&self, cx: &C) -> Div {
        let d = col().flex_1().min_h_0().min_w_0().gap_3().child(
            row()
                .flex_wrap()
                .child(title("从原生历史分支 / 修改问题"))
                .child(spacer())
                .child(btn(cx, "返回对话", I::ArrowLeft, |s, w, cx| {
                    s.go(Chat, w, cx)
                })),
        );
        let Some(picker) = &self.entry_picker else {
            return d.child(hint("请从会话菜单打开原生历史"));
        };
        let active = self.store.sessions.get(picker.index).is_some_and(|s| {
            !s.deleted && !s.archived && s.id == picker.id && s.project == picker.project
        });
        if !active {
            return d.child(hint("原会话已改变，请重新打开选择器"));
        }
        let connected = self.agents.contains_key(&picker.index);
        let loading = picker.loading.is_some();
        let title_text = self.store.sessions[picker.index].title.clone();
        let mut d=d.child(hint(format!("来源：{title_text} · 原生会话 {}",picker.id)))
            .child(hint("只显示原生 user/assistant 消息文本摘要，工具参数、工具结果、思考与图片不会展示。原生追加顺序可能含其他历史路径；节点 ID 来自 OMP，不是 Studio 消息序号。选择后需再次确认。用户的纯文本问题可创建独立修改分支；不依据 Studio 消息序号猜测。"));
        if loading {
            return d.child(hint("正在读取本地原生历史分页…"));
        }
        d = d.child(
            row()
                .flex_wrap()
                .gap_2()
                .child(btn(
                    cx,
                    if connected {
                        "读取最新节点"
                    } else {
                        "连接 OMP（准备读取）"
                    },
                    I::Redo2,
                    |s, _, _| s.entry_page_load(Direction::Latest),
                ))
                .when(!picker.back.is_empty(), |d| {
                    d.child(btn(cx, "较新一页", I::ArrowRight, |s, _, _| {
                        s.entry_page_load(Direction::Newer)
                    }))
                })
                .when(
                    picker
                        .page
                        .as_ref()
                        .is_some_and(|p| p.next_before.is_some()),
                    |d| {
                        d.child(btn(cx, "更早一页", I::ArrowLeft, |s, _, _| {
                            s.entry_page_load(Direction::Older)
                        }))
                    },
                ),
        );
        let Some(page) = &picker.page else {
            return d.child(hint("连接空闲且已有持久化历史的 OMP 会话后，读取节点"));
        };
        d = d.child(hint(format!(
            "本页原生记录 {} 条 · 可选消息 {} 条 · 叶节点 {}",
            page.total_records,
            page.rows.len(),
            page.leaf_id
        )));
        if page.truncated {
            d = d.child(hint(
                "本页节点过大，OMP 已截断；不会将不完整消息作为分支目标。可继续翻页。",
            ));
        }
        let mut list = scroll_list("native-entry-fork-page").gap_2();
        for (n, choice) in page.rows.iter().enumerate().rev() {
            let id = choice.id.clone();
            let selected = picker
                .selected
                .as_ref()
                .is_some_and(|sel| sel.choice.id == id);
            list = list.child(
                click(cx, format!("native-entry-choice-{n}"), move |s, _, _| {
                    s.select_native_entry(&id)
                })
                .p_3()
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if selected { BLUE } else { LINE }))
                .when(selected, |d| d.bg(rgb(TINT)))
                .flex()
                .flex_col()
                .items_start()
                .gap_1()
                .child(
                    row()
                        .flex_wrap()
                        .child(pill(if choice.role == "user" {
                            "用户"
                        } else {
                            "助手"
                        }))
                        .child(hint(format!("{} · {}", choice.timestamp, choice.id)))
                        .when(selected, |d| d.child(pill("已选择"))),
                )
                .child(text(&choice.preview).whitespace_normal()),
            );
        }
        if page.rows.is_empty() {
            list = list.child(hint("本页没有可安全选择的完整消息，请翻页"));
        }
        d = d.child(list);
        if let Some(selected) = &picker.selected {
            d=d.child(card().p_3().gap_2()
                .child(title(format!("确认原生节点 {}",selected.choice.id)))
                .child(hint(format!("{} · {}",if selected.choice.role=="user"{"用户"}else{"助手"},selected.choice.timestamp)))
                .child(hint(selected.choice.preview.chars().take(140).collect::<String>()).min_w_0().w_full().whitespace_normal().line_clamp(2))
                .child(hint("保留节点分支：保留该消息及原生祖先（必要工具结果可能随同保留）。修改问题分支：只在新的原生会话里回到问题之前并预填文字草稿，尚不调用模型。原会话、历史草稿与快照均保留；项目文件不会自动恢复，之后再次发送可能计费。"))
                .when(selected.choice.can_edit_text(), |d| d.child(hint("可在新分支编辑或原样再次发送以获得新回答。已有附件不自动重发，发送前请检查文本引用并重新添加所需附件。")))
                .when(selected.choice.role == "user" && !selected.choice.can_edit_text(), |d| d.child(hint("此用户消息包含非纯文本内容、空白或文字超出安全范围，当前不支持修改分支；仍可选择保留节点。")))
                .child(row().flex_wrap()
                    .child(primary_btn(cx,"确认保留节点分支",I::Check,|s,_,_|s.confirm_entry_fork(false)))
                    .when(selected.choice.can_edit_text(),|r|r.child(primary_btn(cx,"确认新分支修改 / 重答",I::Check,|s,_,_|s.confirm_entry_fork(true))))
                    .child(btn(cx,"取消选择",I::Close,|s,_,_|{if let Some(p)=&mut s.entry_picker {p.selected=None;} Ok(())}))));
        }
        d
    }
}
