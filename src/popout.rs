// A secondary window shares the running agent and history, but keeps an independent saved draft.
use super::*;
use chat::transcript::{Pager, live_preview, needs_preview, preview};
struct Popout {
    studio: Entity<Studio>,
    session: usize,
    input: Field,
    model_search: Field,
    menu: Option<composer_chrome::Menu>,
    scroll: ScrollHandle,
    pager: Pager,
    expanded: HashSet<usize>,
    error: String,
    reference_search: Option<PopoutReferenceSearch>,
    reference_running: bool,
    approval_draft: Option<chat::ApprovalDraft>,
}

/// One bounded project metadata search belongs to this exact independent draft.
struct PopoutReferenceSearch {
    id: String,
    project: PathBuf,
    token: chat::completion::Context,
    result: Option<Result<chat::references::SearchResult>>,
}

pub fn open(i: usize, cx: &mut C) -> Result<()> {
    let studio = cx.entity();
    App::defer(cx, move |cx| {
        if let Err(error) = open_window(i, studio.clone(), cx) {
            studio.update(cx, |s, cx| {
                s.report(Err(error));
                cx.notify();
            });
        }
    });
    Ok(())
}
fn open_window(i: usize, studio: Entity<Studio>, cx: &mut App) -> Result<()> {
    let (id, initial) = {
        let s = studio.read(cx);
        let session = s
            .store
            .sessions
            .get(i)
            .filter(|s| !s.deleted && !s.archived)
            .context("会话已关闭")?;
        (session.id.clone(), session.popout_draft.clone())
    };
    // These IDs are non-owning window handles, not view entities. Prune any
    // closed windows before reusing one, so a reopened session gets a fresh
    // composer initialized from its persisted independent draft.
    let live = cx.windows();
    let existing = studio.update(cx, |s, _| {
        s.popout_windows.retain(|_, handle| live.contains(handle));
        s.popout_windows.get(&id).copied()
    });
    if let Some(existing) = existing {
        if existing.update(cx, |_, w, _| w.activate_window()).is_ok() {
            return Ok(());
        }
        studio.update(cx, |s, _| {
            s.popout_windows.remove(&id);
        });
    }
    let owner = studio.clone();
    let bounds = Bounds::centered(None, size(px(640.), px(680.)), cx);
    let handle = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("OMP Studio · 对话".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let panel = cx.new(|cx: &mut Context<Popout>| {
                cx.observe(&studio, |view, _, cx| {
                    if view
                        .pager
                        .take_follow_correction(chat::transcript_position(&view.scroll))
                    {
                        view.scroll.scroll_to_bottom();
                    }
                    cx.notify();
                })
                .detach();
                cx.spawn(async move |this, cx| {
                    loop {
                        Timer::after(Duration::from_millis(250)).await;
                        if this
                            .update(cx, |view, cx| {
                                let position = chat::transcript_position(&view.scroll);
                                if view.pager.take_follow_correction(position) {
                                    view.scroll.scroll_to_bottom();
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                let input = cx.new(|cx| {
                    InputState::new(w, cx)
                        .auto_grow(2, 8)
                        .placeholder("发送给此会话…")
                        .default_value(initial.clone())
                });
                cx.subscribe_in(&input, w, |panel, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        panel.keep_draft(cx);
                    }
                })
                .detach();
                let model_search = cx.new(|cx| InputState::new(w, cx).placeholder("搜索模型"));
                cx.observe(&model_search, |_, _, cx| cx.notify()).detach();
                let scroll = ScrollHandle::new();
                scroll.scroll_to_bottom();
                Popout {
                    studio,
                    session: i,
                    input,
                    model_search,
                    menu: None,
                    scroll,
                    pager: Pager::default(),
                    expanded: HashSet::new(),
                    error: String::new(),
                    reference_search: None,
                    reference_running: false,
                    approval_draft: None,
                }
            });
            cx.new(|cx| Root::new(panel, w, cx))
        },
    )?;
    owner.update(cx, |s, _| {
        s.popout_windows.insert(id, handle.into());
    });
    Ok(())
}
#[cfg(test)]
pub(crate) fn probe_input(root: AnyView, cx: &App) -> Result<Field> {
    let root = root
        .downcast::<Root>()
        .map_err(|_| anyhow::anyhow!("popout root mismatch"))?;
    let panel = root
        .read(cx)
        .view()
        .clone()
        .downcast::<Popout>()
        .map_err(|_| anyhow::anyhow!("popout view mismatch"))?;
    Ok(panel.read(cx).input.clone())
}
#[cfg(test)]
pub(crate) fn probe_menu(root: AnyView, cx: &App) -> Result<Option<composer_chrome::Menu>> {
    let root = root
        .downcast::<Root>()
        .map_err(|_| anyhow::anyhow!("popout root mismatch"))?;
    let panel = root
        .read(cx)
        .view()
        .clone()
        .downcast::<Popout>()
        .map_err(|_| anyhow::anyhow!("popout view mismatch"))?;
    Ok(panel.read(cx).menu)
}
impl Popout {
    fn keep_draft(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let token = chat::composer::current(&self.input, cx);
        if self
            .reference_search
            .as_ref()
            .is_some_and(|search| token.as_ref() != Some(&search.token))
        {
            // Invalidate immediately when the text no longer contains the
            // searched token. An old worker may finish, but cannot attach
            // its result to a later request.
            self.reference_search = None;
        }
        let i = self.session;
        self.studio.update(cx, |s, cx| {
            if let Some(session) = s
                .store
                .sessions
                .get_mut(i)
                .filter(|session| !session.deleted)
            {
                if session.popout_draft != text {
                    session.popout_draft = text;
                    s.dirty = true;
                    cx.notify();
                }
            }
        });
    }
    fn send(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if composer_is_composing(&self.input, w, cx) {
            return;
        }
        let message = self.input.read(cx).value().trim().to_owned();
        if message.is_empty() {
            return;
        }
        let i = self.session;
        let result: Result<()> = self.studio.update(cx, |s, cx| {
            ensure!(
                s.attachments.get(&i).is_none_or(Vec::is_empty),
                "请先在主窗口处理待发送附件"
            );
            s.prompt(i, message)?;
            s.store.sessions[i].popout_draft.clear();
            s.dirty = true;
            s.save();
            cx.notify();
            Ok(())
        });
        match result {
            Ok(()) => {
                self.error.clear();
                self.menu = None;
                self.pager.latest();
                self.scroll.scroll_to_bottom();
                self.input.update(cx, |f, cx| f.set_value("", w, cx));
            }
            Err(e) => self.error = format!("{e:#}"),
        }
        cx.notify();
    }
    fn choose_completion(
        &mut self,
        id: &str,
        expected: &chat::completion::Context,
        choice: &chat::completion::Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let field = self.input.clone();
        let now = chat::composer::current(&field, cx).context("补全位置已改变")?;
        {
            let s = self.studio.read(cx);
            ensure!(
                s.save_enabled
                    && s.store
                        .sessions
                        .get(self.session)
                        .is_some_and(|s| s.id == id && !s.deleted && !s.archived),
                "会话已关闭或只读"
            );
            ensure!(
                chat::composer::valid(
                    &now,
                    expected,
                    choice,
                    s.agents.get(&self.session).map(|a| &a.state)
                ),
                "运行时目录、Agent 或输入已变化，请重新选择"
            );
        }
        chat::composer::replace(&field, expected, &choice.insertion, w, cx)?;
        self.keep_draft(cx);
        Ok(())
    }
    fn reference_binding(
        &self,
        expected: &chat::completion::Context,
        cx: &App,
    ) -> Result<(String, PathBuf)> {
        ensure!(
            chat::composer::current(&self.input, cx).as_ref() == Some(expected),
            "引用位置已改变，请重新查询"
        );
        let studio = self.studio.read(cx);
        let session = studio
            .store
            .sessions
            .get(self.session)
            .filter(|s| studio.save_enabled && !s.archived && !s.deleted)
            .context("会话已关闭或只读")?;
        Ok((session.id.clone(), session.project.clone()))
    }

    fn begin_reference_search(
        &mut self,
        expected: &chat::completion::Context,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !composer_is_composing(&self.input, w, cx),
            "请先完成输入法组合"
        );
        let chat::completion::Trigger::Mention { query, .. } = &expected.trigger else {
            anyhow::bail!("当前不是文件引用");
        };
        ensure!(!self.reference_running, "正在搜索项目路径，请稍候");
        let (id, project) = self.reference_binding(expected, cx)?;
        self.reference_search = Some(PopoutReferenceSearch {
            id,
            project: project.clone(),
            token: expected.clone(),
            result: None,
        });
        self.reference_running = true;
        let query = query.clone();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                chat::references::search(&project, &query)
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("文件引用搜索线程异常终止")))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |p, cx| {
                p.reference_running = false;
                if let Some(search) = p.reference_search.as_mut() {
                    search.result = Some(result);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }

    fn choose_reference(
        &mut self,
        expected: &chat::completion::Context,
        candidate: &chat::references::Candidate,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !composer_is_composing(&self.input, w, cx),
            "请先完成输入法组合"
        );
        let (id, project) = self.reference_binding(expected, cx)?;
        ensure!(
            self.reference_search.as_ref().is_some_and(|search| {
                search.id == id
                    && search.project == project
                    && &search.token == expected
                    && search.result.as_ref().is_some_and(|result| {
                        result.as_ref().is_ok_and(|r| {
                            r.entries.iter().any(|c| {
                                c.path == candidate.path && c.directory == candidate.directory
                            })
                        })
                    })
            }),
            "搜索结果已变化，请重新选择"
        );
        // Recheck the picked path at insertion, including type and containment.
        // Only the native path token is added; no file content or runtime call.
        let reference = chat::references::project_reference(&project, &candidate.path)?;
        ensure!(
            reference.relative == candidate.path && reference.directory == candidate.directory,
            "引用目标已改变，请重新选择"
        );
        chat::composer::replace(&self.input, expected, &reference.token, w, cx)?;
        self.reference_search = None;
        self.keep_draft(cx);
        self.error.clear();
        cx.notify();
        Ok(())
    }

    fn first_completion(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<bool> {
        if composer_is_composing(&self.input, w, cx) {
            return Ok(false);
        }
        let Some(token) = chat::composer::current(&self.input, cx) else {
            return Ok(false);
        };
        let (id, choice) = {
            let s = self.studio.read(cx);
            let id = s
                .store
                .sessions
                .get(self.session)
                .context("会话已关闭")?
                .id
                .clone();
            let choice =
                chat::composer::options(&token, s.agents.get(&self.session).map(|a| &a.state))
                    .into_iter()
                    .next();
            (id, choice)
        };
        if let Some(choice) = choice {
            self.choose_completion(&id, &token, &choice, w, cx)?;
            return Ok(true);
        }
        if !matches!(token.trigger, chat::completion::Trigger::Mention { .. }) {
            return Ok(false);
        }
        let (id, project) = self.reference_binding(&token, cx)?;
        let first = self
            .reference_search
            .as_ref()
            .filter(|search| search.id == id && search.project == project && search.token == token)
            .and_then(|search| search.result.as_ref().and_then(|r| r.as_ref().ok()))
            .and_then(|r| r.entries.first())
            .cloned();
        if let Some(candidate) = first {
            self.choose_reference(&token, &candidate, w, cx)?;
        } else if !self.reference_running {
            self.begin_reference_search(&token, w, cx)?;
        }
        Ok(true)
    }
    fn completion_panel(&self, w: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if composer_is_composing(&self.input, w, cx) {
            return None;
        }
        let token = chat::composer::current(&self.input, cx)?;
        let (id, ready, connected, picks) = {
            let s = self.studio.read(cx);
            let session = s
                .store
                .sessions
                .get(self.session)
                .filter(|r| !r.deleted && !r.archived && s.save_enabled)?;
            let live = s.agents.get(&self.session).map(|a| &a.state);
            (
                session.id.clone(),
                live.is_some_and(|l| l.ready),
                live.is_some(),
                chat::composer::options(&token, live),
            )
        };
        let mention = matches!(token.trigger, chat::completion::Trigger::Mention { .. });
        if picks.is_empty() && matches!(token.trigger, chat::completion::Trigger::Subcommand { .. })
        {
            return None;
        }
        let mut d = card().gap_1().child(hint(if mention {
            "@ 引用 · 项目文件 / 文件夹与原生 Agent"
        } else {
            "原生 OMP 指令 · 只填入草稿，发送时才执行"
        }));
        if picks.is_empty() {
            if mention {
                d = d.child(hint("无匹配的本会话原生 Agent；可查找项目路径。"));
            } else if !connected {
                d = d.child(Self::action(
                    cx,
                    "pop-native-connect",
                    "连接 OMP 获取原生指令",
                    move |p, _, cx| {
                        let i = p.session;
                        let result = p.studio.update(cx, |s, cx| {
                            let result = s.connect_composer_catalog(i, &id);
                            cx.notify();
                            result
                        });
                        if let Err(e) = result {
                            p.error = format!("{e:#}");
                            cx.notify();
                        }
                    },
                ));
            } else if !ready {
                d = d.child(hint("等待 OMP 连接和指令目录"));
            } else {
                d = d.child(hint("没有匹配的可用原生指令"));
            }
        } else {
            d = d.child(hint("Tab 补全首项 · 点击选择"));
            let mut list = col()
                .gap_1()
                .max_h(px(180.))
                .id("pop-native-completion")
                .overflow_y_scroll();
            for (n, choice) in picks.into_iter().enumerate() {
                let expect = token.clone();
                let id = id.clone();
                let label = format!("{}\n{}", choice.label, choice.detail);
                list = list.child(Self::action(
                    cx,
                    format!("pop-native-{n}"),
                    label,
                    move |p, w, cx| {
                        if let Err(e) = p.choose_completion(&id, &expect, &choice, w, cx) {
                            p.error = format!("{e:#}");
                            cx.notify();
                        }
                    },
                ));
            }
            d = d.child(list);
        }
        if mention {
            let expected = token.clone();
            let binding = self.reference_binding(&token, cx).ok();
            let search = self.reference_search.as_ref().filter(|search| {
                binding.as_ref().is_some_and(|(id, project)| {
                    &search.id == id && &search.project == project && search.token == token
                })
            });
            d = d.child(hint(
                "路径引用只填入 OMP @ token；不自动发送或传输完整文件。",
            ));
            if self.reference_running {
                d = d.child(hint("正在后台搜索项目路径…"));
            } else {
                d = d.child(Self::action(
                    cx,
                    "pop-file-search",
                    "查找项目文件 / 文件夹",
                    move |p, w, cx| {
                        if let Err(e) = p.begin_reference_search(&expected, w, cx) {
                            p.error = format!("{e:#}");
                            cx.notify();
                        }
                    },
                ));
            }
            if let Some(result) = search.and_then(|search| search.result.as_ref()) {
                match result {
                    Ok(result) if result.entries.is_empty() => {
                        d = d.child(hint("没有匹配的项目文件或文件夹"));
                    }
                    Ok(result) => {
                        let mut files = col()
                            .gap_1()
                            .max_h(px(150.))
                            .id("pop-file-results")
                            .overflow_y_scroll();
                        for (n, candidate) in result.entries.iter().take(12).cloned().enumerate() {
                            let expect = token.clone();
                            let label = format!(
                                "{} · {}",
                                if candidate.directory {
                                    "文件夹"
                                } else {
                                    "文件"
                                },
                                candidate.path.display()
                            );
                            files = files.child(Self::action(
                                cx,
                                format!("pop-file-{n}"),
                                label,
                                move |p, w, cx| {
                                    if let Err(e) = p.choose_reference(&expect, &candidate, w, cx) {
                                        p.error = format!("{e:#}");
                                        cx.notify();
                                    }
                                },
                            ));
                        }
                        d = d.child(files);
                        if result.truncated || result.entries.len() > 12 {
                            d = d.child(hint("仅显示前 12 个结果；请缩小路径关键字后再次查找。"));
                        }
                    }
                    Err(error) => d = d.child(hint(format!("无法查询项目路径：{error:#}"))),
                }
            }
        }
        Some(d)
    }
    fn sync_approval_draft(
        &mut self,
        request: Option<&(V, rpc::UiRequestBinding)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((q, binding)) =
            request.filter(|(q, _)| !matches!(string(&q["method"]), "confirm" | "select"))
        else {
            self.approval_draft = None;
            return;
        };
        if self
            .approval_draft
            .as_ref()
            .is_none_or(|draft| draft.binding() != binding)
        {
            self.approval_draft = Some(chat::ApprovalDraft::new(q, binding.clone(), w, cx));
        }
    }
    fn approval_draft_mut(
        &mut self,
        binding: &rpc::UiRequestBinding,
        cx: &App,
    ) -> Result<&mut chat::ApprovalDraft> {
        ensure!(
            self.studio
                .read(cx)
                .agents
                .get(&self.session)
                .is_some_and(|a| a.state.matches_request(binding)),
            "请求已取消、替换或处理"
        );
        let draft = self.approval_draft.as_mut().context("请求已取消")?;
        ensure!(draft.binding() == binding, "交互草稿已失效");
        Ok(draft)
    }
    fn submit_approval(
        &mut self,
        binding: &rpc::UiRequestBinding,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| {
            let draft = self.approval_draft_mut(binding, cx)?;
            draft.ensure_committed(w, cx)?;
            draft.answer(cx)
        })();
        match result {
            Ok(answer) => self.answer(binding, answer, cx),
            Err(e) => {
                self.error = format!("{e:#}");
                cx.notify();
            }
        }
    }
    fn answer(&mut self, binding: &rpc::UiRequestBinding, answer: V, cx: &mut Context<Self>) {
        let i = self.session;
        let result: Result<()> = self.studio.update(cx, |s, cx| {
            s.reply(i, binding, answer)?;
            cx.notify();
            Ok(())
        });
        match result {
            Ok(()) => {
                self.error.clear();
                if self
                    .approval_draft
                    .as_ref()
                    .is_some_and(|draft| draft.binding() == binding)
                {
                    self.approval_draft = None;
                }
            }
            Err(e) => self.error = format!("{e:#}"),
        }
        cx.notify();
    }
    fn chrome_action(
        cx: &Context<Self>,
        button: gpui_component::button::Button,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> Result<()> + 'static,
    ) -> gpui_component::button::Button {
        button.on_click(cx.listener(move |p, _, w, cx| {
            match f(p, w, cx) {
                Ok(()) => p.error.clear(),
                Err(e) => p.error = format!("{e:#}"),
            }
            cx.notify();
        }))
    }
    fn toggle_menu(&mut self, menu: composer_chrome::Menu) {
        self.menu = if self.menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
    }
    fn append_composer_trigger(
        &mut self,
        trigger: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !composer_is_composing(&self.input, w, cx),
            "请先完成输入法组合"
        );
        let mut draft = self.input.read(cx).value().to_string();
        if trigger == "/" {
            ensure!(draft.trim().is_empty(), "请在新消息开头输入 / 指令");
            draft.clear();
        } else if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
            draft.push(' ');
        }
        draft.push_str(trigger);
        self.input.update(cx, |field, cx| {
            field.set_value(draft, w, cx);
            field.focus(w, cx);
        });
        self.keep_draft(cx);
        self.menu = None;
        Ok(())
    }
    fn open_main_attachment_menu(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let i = self.session;
        let (main, id) = {
            let studio = self.studio.read(cx);
            let session = studio
                .store
                .sessions
                .get(i)
                .filter(|s| !s.deleted && !s.archived)
                .context("会话已关闭")?;
            (studio.main_window, session.id.clone())
        };
        let studio = self.studio.clone();
        let weak = cx.weak_entity();
        self.menu = None;
        App::defer(cx, move |cx| {
            let result = main
                .update(cx, |_, w, cx| {
                    studio.update(cx, |s, cx| -> Result<()> {
                        ensure!(
                            s.store
                                .sessions
                                .get(i)
                                .is_some_and(|r| r.id == id && !r.deleted && !r.archived),
                            "会话已关闭"
                        );
                        if s.session != Some(i) || s.page != Chat {
                            s.select(i, w, cx)?;
                        }
                        s.show_picker = false;
                        s.composer_menu = Some(composer_chrome::Menu::More);
                        w.activate_window();
                        s.info("附件在主窗口处理；独立窗口草稿未修改");
                        cx.notify();
                        Ok(())
                    })
                })
                .and_then(|r| r);
            if let Err(e) = result {
                let _ = weak.update(cx, |p, cx| {
                    p.error = format!("{e:#}");
                    cx.notify();
                });
            }
        });
        Ok(())
    }
    fn more_menu(&self, cx: &Context<Self>) -> Div {
        use composer_chrome as chrome;
        chrome::menu_card().child(title("添加与更多").text_size(px(13.)))
            .child(row().flex_wrap()
                .child(chrome::measured("pop-reference", Self::chrome_action(cx,chrome::option("pop-composer-reference","追加 @ 引用",false,cx),
                    |p,w,cx|p.append_composer_trigger("@",w,cx))))
                .child(Self::chrome_action(cx,chrome::option("pop-composer-slash","/ 指令",false,cx),
                    |p,w,cx|p.append_composer_trigger("/",w,cx)))
                .child(chrome::measured("pop-handoff", Self::chrome_action(cx,chrome::option("pop-composer-attachments","主窗口添加附件",false,cx),
                    |p,_,cx|p.open_main_attachment_menu(cx)))))
            .child(hint("独立窗口草稿与主窗口分别保存；附件在主窗口处理。Enter 发送 · Shift+Enter 换行 · Tab 补全。"))
    }
    fn permission_menu(&self, readonly: bool, follow: bool, cx: &Context<Self>) -> Div {
        use composer_chrome as chrome;
        let i = self.session;
        chrome::menu_card().child(title("会话权限").text_size(px(13.)))
            .child(hint(chrome::permission_tip(readonly,follow)))
            .child(row().flex_wrap()
                .child(chrome::measured("pop-permission-mode", Self::chrome_action(cx,chrome::option("pop-permission-mode",if readonly{"启用项目工具"}else{"切换仅对话"},false,cx),
                    move|p,_,cx|p.studio.update(cx,|s,cx|{let r=s.toggle_composer_readonly(i);cx.notify();r}))))
                .when(!readonly,|d|d.child(Self::chrome_action(cx,chrome::option("pop-approval-mode",
                    if follow{"切换每次询问"}else{"切换遵循 OMP 审批"},false,cx),
                    move|p,_,cx|p.studio.update(cx,|s,cx|{let r=s.toggle_composer_approval(i);cx.notify();r})))))
            .child(hint("仅在信任项目时启用工具。与主窗口共享会话权限；切换将在下次连接生效，运行、排队或待审批时不能切换。"))
    }
    fn model_menu(&self, thinking: &str, cx: &Context<Self>) -> Div {
        use composer_chrome as chrome;
        let i = self.session;
        let studio = self.studio.read(cx);
        let live = studio.agents.get(&i).map(|a| &a.state);
        let q = self.model_search.read(cx).value().to_lowercase();
        let mut d = chrome::menu_card()
            .child(
                row()
                    .child(title("模型与思考强度").text_size(px(13.)))
                    .child(spacer())
                    .child(Self::chrome_action(
                        cx,
                        chrome::option("pop-model-close", "关闭", false, cx),
                        |p, _, _| {
                            p.menu = None;
                            Ok(())
                        },
                    )),
            )
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.model_search)),
                    )
                    .child(Self::chrome_action(
                        cx,
                        chrome::option(
                            "pop-model-refresh",
                            if live.is_some() {
                                "获取模型"
                            } else {
                                "连接并获取模型"
                            },
                            false,
                            cx,
                        ),
                        move |p, _, cx| {
                            p.studio.update(cx, |s, cx| {
                                let r = s.request_composer_models(i);
                                cx.notify();
                                r
                            })
                        },
                    )),
            );
        let mut choices = col()
            .gap_1()
            .max_h(px(122.))
            .id("pop-composer-models-scroll")
            .overflow_y_scroll();
        if let Some(a) = live {
            let mut models = a
                .models
                .iter()
                .filter(|m| m.to_lowercase().contains(&q))
                .collect::<Vec<_>>();
            models.sort_by_key(|m| !studio.store.model_favorites.contains(*m));
            if models.is_empty() {
                choices = choices.child(hint("暂无匹配模型"));
            }
            for id in models.into_iter().take(80) {
                let target = id.to_owned();
                let label = if studio.store.model_favorites.contains(id) {
                    format!("★ {id}")
                } else {
                    id.to_owned()
                };
                let display = label.chars().take(52).collect::<String>();
                choices = choices.child(Self::chrome_action(
                    cx,
                    chrome::option(format!("pop-model-{id}"), display, a.current == *id, cx)
                        .tooltip(label)
                        .w_full()
                        .justify_start(),
                    move |p, _, cx| {
                        p.studio.update(cx, |s, cx| {
                            let r = s.choose_composer_model(i, &target);
                            cx.notify();
                            r
                        })?;
                        p.menu = None;
                        Ok(())
                    },
                ));
            }
        } else {
            choices = choices.child(hint("点击获取模型会连接 OMP；不会发送对话。"));
        }
        d = d.child(choices);
        let mut levels = row().flex_wrap().gap_1().child(hint("思考强度"));
        for level in chrome::levels(live) {
            let active = thinking == level;
            let label = chrome::thinking_name(&level);
            let target = level.clone();
            levels = levels.child(chrome::measured(
                format!("pop-thinking-{level}"),
                Self::chrome_action(
                    cx,
                    chrome::option(format!("pop-thinking-{level}"), label, active, cx),
                    move |p, _, cx| {
                        p.studio.update(cx, |s, cx| {
                            let r = s.choose_composer_thinking(i, &target);
                            cx.notify();
                            r
                        })
                    },
                ),
            ));
        }
        d.child(levels)
    }
    fn action(
        cx: &Context<Self>,
        id: impl Into<String>,
        label: impl Into<String>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        Self::action_style(cx, id, label, f, false)
    }
    fn action_style(
        cx: &Context<Self>,
        id: impl Into<String>,
        label: impl Into<String>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        primary: bool,
    ) -> Stateful<Div> {
        row()
            .id(SharedString::from(id.into()))
            .cursor_pointer()
            .p_2()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if primary { BLUE } else { LINE }))
            .when(primary, |v| v.bg(rgb(BLUE)).text_color(white()))
            .hover(move |v| {
                if primary {
                    v.bg(rgb(0x1d4ed8)).text_color(white())
                } else {
                    v.bg(rgb(GRAY)).text_color(rgb(BLUE))
                }
            })
            .child(label.into())
            .on_click(cx.listener(move |p, _, w, cx| f(p, w, cx)))
    }
    fn question(&self, q: &V, binding: &rpc::UiRequestBinding, cx: &Context<Self>) -> Div {
        let mut d = card()
            .p_3()
            .border_color(rgb(BLUE))
            .child(pill(if q["approval"] == true {
                "权限确认"
            } else {
                "等待回答"
            }))
            .child(title(string(&q["title"])))
            .child(text(string(&q["message"])));
        if let Some(path) = q["planFilePath"].as_str() {
            d = d.child(hint(format!("待批准计划：{path}")));
        }
        if q["timeout"].as_u64().is_some() {
            d = d.child(hint(
                "超时由 OMP 管理（可能采用原生默认值）；Studio 不代为提交。",
            ));
        }
        match string(&q["method"]) {
            "confirm" => {
                let accepted = binding.clone();
                let refused = binding.clone();
                d = d.child(
                    row()
                        .child(Self::action(cx, "pop-accept", "同意", move |p, _, cx| {
                            p.answer(&accepted, json!({"confirmed":true}), cx)
                        }))
                        .child(Self::action(cx, "pop-refuse", "拒绝", move |p, _, cx| {
                            p.answer(&refused, json!({"confirmed":false}), cx)
                        })),
                );
            }
            "select" => {
                for (n, opt) in q["options"].as_array().into_iter().flatten().enumerate() {
                    let Some(value) = opt.as_str().map(str::to_owned) else {
                        continue;
                    };
                    let target = binding.clone();
                    let label = chat::select_caption(q, n, &value);
                    let desc = q["optionDetails"]
                        .get(n)
                        .and_then(|v| v["description"].as_str())
                        .unwrap_or("");
                    let label = if desc.is_empty() {
                        label
                    } else {
                        format!("{label}\n{desc}")
                    };
                    d = d.child(Self::action(
                        cx,
                        format!("pop-choice-{}-{n}", binding.id()),
                        label,
                        move |p, _, cx| p.answer(&target, json!({"value":value}), cx),
                    ));
                }
            }
            _ => {
                if let Some(draft) = self
                    .approval_draft
                    .as_ref()
                    .filter(|d| d.binding() == binding)
                {
                    let request = binding.clone();
                    let (body, supported) = draft.render_body(
                        &format!("pop-approval-{}", binding.id()),
                        cx,
                        move |p, field, value, cx| {
                            match p
                                .approval_draft_mut(&request, cx)
                                .and_then(|d| d.toggle(field, value))
                            {
                                Ok(()) => p.error.clear(),
                                Err(e) => p.error = format!("{e:#}"),
                            }
                            cx.notify();
                        },
                    );
                    d = d.child(body);
                    if supported {
                        let request = binding.clone();
                        d = d.child(Self::action_style(
                            cx,
                            format!("pop-approval-submit-{}", binding.id()),
                            "提交回答",
                            move |p, w, cx| p.submit_approval(&request, w, cx),
                            true,
                        ));
                    }
                } else {
                    d = d.child(hint("等待交互面板初始化"));
                }
            }
        }
        let request = binding.clone();
        d.child(Self::action(
            cx,
            "pop-cancel",
            "取消请求",
            move |p, _, cx| p.answer(&request, json!({"cancelled":true}), cx),
        ))
    }
}
impl Render for Popout {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let i = self.session;
        // Detached windows keep their own pager and scroll position. Clone only
        // the mounted message page, never the session's entire history.
        let (
            title_text,
            project,
            total,
            range,
            visible,
            partial,
            partial_images,
            busy,
            request,
            steering,
            readonly,
            follow_runtime_approval,
            model,
            thinking,
            attachment_waiting,
            writable,
            tail,
            following,
        ) = {
            let studio = self.studio.read(cx);
            let Some(session) = studio
                .store
                .sessions
                .get(i)
                .filter(|s| !s.deleted && !s.archived)
            else {
                return col().size_full().p_5().child(title("此会话已关闭"));
            };
            let total = session.messages.len();
            let range = self
                .pager
                .range(total, chat::transcript_position(&self.scroll));
            let tail = self.pager.is_tail();
            let following = self.pager.following();
            if self
                .pager
                .take_follow_correction(chat::transcript_position(&self.scroll))
            {
                self.scroll.scroll_to_bottom();
            }
            let live = studio.agents.get(&i).map(|a| &a.state);
            (
                session.title.clone(),
                name(&session.project),
                total,
                range.clone(),
                range
                    .map(|j| {
                        let message = &session.messages[j];
                        let full = self.expanded.contains(&j);
                        let (display, shortened) = preview(&message.text, full);
                        (
                            j,
                            message.role.clone(),
                            message.time.clone(),
                            display.to_owned(),
                            full,
                            shortened,
                            shortened || (full && needs_preview(&message.text)),
                            message.images.clone(),
                            message.images_omitted,
                        )
                    })
                    .collect::<Vec<_>>(),
                if tail {
                    live.map(|l| l.partial.clone()).unwrap_or_default()
                } else {
                    String::new()
                },
                if tail {
                    live.map(|l| l.partial_images.clone()).unwrap_or_default()
                } else {
                    Vec::new()
                },
                live.is_some_and(|l| l.busy),
                live.and_then(|l| {
                    let q = l.requests.front()?;
                    let binding = l.request_binding(q["id"].as_str()?)?;
                    Some((q.clone(), binding))
                }),
                studio.chat_mode.get(&i).copied().unwrap_or(false),
                session.readonly,
                session.follow_runtime_approval,
                live.map(|l| l.current.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&session.model)
                    .to_owned(),
                live.map(|l| l.thinking_level.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&session.thinking)
                    .to_owned(),
                studio.attachments.get(&i).is_some_and(|a| !a.is_empty())
                    || studio.attachment_import == Some(i)
                    || studio
                        .attachment_compression
                        .get(&i)
                        .is_some_and(|v| !v.is_empty())
                    || studio
                        .attachment_references
                        .get(&i)
                        .is_some_and(|v| !v.is_empty()),
                studio.save_enabled,
                tail,
                following,
            )
        };
        self.sync_approval_draft(request.as_ref(), w, cx);
        let first = if range.is_empty() { 0 } else { range.start + 1 };
        let navigation = row()
            .gap_2()
            .flex_wrap()
            .child(hint(format!("显示 {first}–{} / {total} 条消息", range.end)))
            .child(spacer())
            .when(range.start > 0, |d| {
                d.child(Self::action(cx, "pop-older", "更早消息", |p, _, cx| {
                    p.pager.previous();
                    p.scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }))
            })
            .when(range.end < total, |d| {
                d.child(Self::action(
                    cx,
                    "pop-newer",
                    "更新消息",
                    move |p, _, cx| {
                        let total = p
                            .studio
                            .read(cx)
                            .store
                            .sessions
                            .get(i)
                            .map_or(0, |s| s.messages.len());
                        p.pager.next(total);
                        p.scroll.set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    },
                ))
            })
            .when(!tail || !following, |d| {
                d.child(Self::action(
                    cx,
                    "pop-latest",
                    if range.end < total {
                        format!("回到最新 · {} 条", total - range.end)
                    } else {
                        "回到最新".into()
                    },
                    |p, _, cx| {
                        p.pager.latest();
                        p.scroll.scroll_to_bottom();
                        cx.notify();
                    },
                ))
            });
        let mut msgs = scroll_list("messages").track_scroll(&self.scroll);
        for (j, role, time, display, full, shortened, long, images, images_omitted) in visible {
            let content = if role == "OMP" {
                chat::markdown(format!("pop-reply-{i}-{j}"), display, w, cx).into_any_element()
            } else {
                text(display).line_height(px(22.)).into_any_element()
            };
            msgs = msgs.child(
                col()
                    .gap_2()
                    .p_2()
                    .when(role == "你", |d| d.bg(rgb(TINT)))
                    .child(
                        row()
                            .child(hint(format!("{role}   {time}")))
                            .child(spacer())
                            .child(Self::action(
                                cx,
                                format!("pop-copy-{j}"),
                                "复制",
                                move |p, _, cx| {
                                    let value = p
                                        .studio
                                        .read(cx)
                                        .store
                                        .sessions
                                        .get(i)
                                        .and_then(|s| s.messages.get(j))
                                        .map(|m| m.text.clone());
                                    if let Some(value) = value {
                                        cx.write_to_clipboard(ClipboardItem::new_string(value));
                                    }
                                },
                            )),
                    )
                    .child(content)
                    .when(!images.is_empty() || images_omitted > 0, |d| {
                        d.child(media::strip(
                            &format!("pop-message-{i}-{j}"),
                            &images,
                            images_omitted,
                        ))
                    })
                    .when(long, |d| {
                        d.child(
                            row()
                                .gap_2()
                                .when(shortened, |d| d.child(hint("长消息预览 · 可复制完整记录")))
                                .child(Self::action(
                                    cx,
                                    format!("pop-expand-{j}"),
                                    if full {
                                        "收起长消息"
                                    } else {
                                        "展开完整消息"
                                    },
                                    move |p, _, cx| {
                                        if !p.expanded.insert(j) {
                                            p.expanded.remove(&j);
                                        }
                                        cx.notify();
                                    },
                                )),
                        )
                    }),
            );
        }
        if tail {
            if busy {
                msgs = msgs.child(hint("执行中…"));
            }
            if !partial.is_empty() {
                let key = usize::MAX;
                let full = self.expanded.contains(&key);
                let (display, shortened) = live_preview(&partial, full);
                msgs = msgs.child(
                    col()
                        .gap_2()
                        .child(pill("流式回复"))
                        .child(chat::markdown(
                            format!("pop-live-{i}"),
                            display.to_owned(),
                            w,
                            cx,
                        ))
                        .when(shortened || (full && needs_preview(&partial)), |d| {
                            d.child(
                                row()
                                    .gap_2()
                                    .when(shortened, |d| d.child(hint("正在显示最新部分")))
                                    .child(Self::action(
                                        cx,
                                        "pop-live-expand",
                                        if full {
                                            "收起长回复"
                                        } else {
                                            "完整实时回复"
                                        },
                                        move |p, _, cx| {
                                            if !p.expanded.insert(key) {
                                                p.expanded.remove(&key);
                                            }
                                            cx.notify();
                                        },
                                    )),
                            )
                        }),
                );
            }
            if !partial_images.is_empty() {
                msgs = msgs.child(
                    col()
                        .gap_1()
                        .child(hint("OMP · 流式图片"))
                        .child(media::strip(
                            &format!("pop-live-image-{i}"),
                            partial_images.iter().map(|(_, img)| img),
                            0,
                        )),
                );
            }
            if let Some((q, binding)) = &request {
                msgs = msgs.child(self.question(q, binding, cx));
            }
        }
        let live_notice = (!tail && (busy || request.is_some())).then(|| {
            row()
                .gap_2()
                .rounded(px(8.))
                .bg(rgb(GRAY))
                .p_2()
                .child(hint(if request.is_some() {
                    "有待处理审批或回答。"
                } else {
                    "AI 仍在运行，此页保持阅读位置。"
                }))
                .child(spacer())
                .child(Self::action(
                    cx,
                    "pop-live-task",
                    "查看实时任务",
                    |p, _, cx| {
                        p.pager.latest();
                        p.scroll.scroll_to_bottom();
                        cx.notify();
                    },
                ))
        });
        use composer_chrome as chrome;
        let toolbar = chrome::toolbar()
            .child(chrome::measured(
                "pop-plus",
                Self::chrome_action(
                    cx,
                    chrome::plus(
                        "pop-composer-plus",
                        "添加与更多",
                        self.menu == Some(chrome::Menu::More),
                        cx,
                    ),
                    |p, _, _| {
                        p.toggle_menu(chrome::Menu::More);
                        Ok(())
                    },
                ),
            ))
            .child(chrome::measured(
                "pop-permission",
                Self::chrome_action(
                    cx,
                    chrome::chip(
                        "pop-composer-permission",
                        chrome::permission_label(readonly, follow_runtime_approval),
                        chrome::permission_tip(readonly, follow_runtime_approval),
                        self.menu == Some(chrome::Menu::Permission),
                        cx,
                    ),
                    |p, _, _| {
                        p.toggle_menu(chrome::Menu::Permission);
                        Ok(())
                    },
                ),
            ))
            .child(spacer())
            .child(chrome::measured(
                "pop-model",
                Self::chrome_action(
                    cx,
                    chrome::chip(
                        "pop-composer-model",
                        chrome::model_label(&model, &thinking),
                        chrome::model_tip(&model, &thinking),
                        self.menu == Some(chrome::Menu::Model),
                        cx,
                    ),
                    |p, _, _| {
                        p.toggle_menu(chrome::Menu::Model);
                        Ok(())
                    },
                ),
            ))
            .when(busy, |d| {
                d.child(Self::chrome_action(
                    cx,
                    chrome::chip(
                        "pop-composer-queue",
                        if steering { "转向" } else { "排队" },
                        if steering {
                            "当前转向；点击切换排队"
                        } else {
                            "当前排队；点击切换转向"
                        },
                        false,
                        cx,
                    ),
                    move |p, _, cx| {
                        p.studio.update(cx, |s, cx| {
                            s.chat_mode.insert(i, !steering);
                            cx.notify();
                        });
                        Ok(())
                    },
                ))
                .child(Self::chrome_action(
                    cx,
                    chrome::stop("pop-stop", cx),
                    move |p, _, cx| {
                        p.studio.update(cx, |s, _| {
                            s.agents
                                .get_mut(&i)
                                .context("连接已关闭")?
                                .send(json!({"type":"abort"}))
                        })
                    },
                ))
            })
            .child(chrome::measured(
                "pop-send",
                chrome::send(
                    "pop-composer-send",
                    if busy && steering {
                        "转向发送"
                    } else if busy {
                        "排队发送"
                    } else {
                        "发送 · Enter"
                    },
                    writable
                        && !attachment_waiting
                        && !self.input.read(cx).value().trim().is_empty(),
                    cx,
                )
                .on_click(cx.listener(|p, _, w, cx| p.send(w, cx))),
            ));
        let completion = self.completion_panel(w, cx);
        col()
            .size_full()
            .p_5()
            .gap_3()
            .bg(white())
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape"
                    && !e.keystroke.modifiers.modified()
                    && p.menu.is_some()
                    && !composer_is_composing(&p.input, w, cx)
                    && !composer_is_composing(&p.model_search, w, cx)
                {
                    p.menu = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .text_color(rgb(INK))
            .text_size(px(14.))
            .child(
                row()
                    .child(badge(I::Bot))
                    .child(title(title_text).truncate())
                    .child(spacer())
                    .child(pill(project)),
            )
            .child(navigation)
            .when_some(live_notice, |d, notice| d.child(notice))
            .child(msgs)
            .when(!self.error.is_empty(), |d| {
                d.child(text(&self.error).text_color(rgb(RED)))
            })
            .when(self.menu == Some(chrome::Menu::More), |d| {
                d.child(self.more_menu(cx))
            })
            .when(self.menu == Some(chrome::Menu::Permission), |d| {
                d.child(self.permission_menu(readonly, follow_runtime_approval, cx))
            })
            .when(self.menu == Some(chrome::Menu::Model), |d| {
                d.child(self.model_menu(&thinking, cx))
            })
            .child(
                chrome::shell()
                    .child(
                        div()
                            .key_context("StudioPrompt")
                            .on_action(cx.listener(|p, _: &SendPrompt, w, cx| {
                                if !composer_is_composing(&p.input, w, cx) {
                                    p.send(w, cx);
                                }
                            }))
                            .on_action(cx.listener(|p, _: &ComposerNewline, w, cx| {
                                composer_keys::newline(&p.input, w, cx);
                            }))
                            .on_action(cx.listener(|p, _: &CompleteComposer, w, cx| {
                                if composer_is_composing(&p.input, w, cx) {
                                    return;
                                }
                                match p.first_completion(w, cx) {
                                    Ok(true) => cx.notify(),
                                    Ok(false) => cx.propagate(),
                                    Err(e) => {
                                        p.error = format!("{e:#}");
                                        cx.notify();
                                    }
                                }
                            }))
                            .child(Input::new(&self.input).appearance(false)),
                    )
                    .when(attachment_waiting, |d| {
                        d.child(hint("主窗口有待处理附件；独立窗口发送前请在主窗口处理。"))
                    })
                    .children(completion)
                    .child(toolbar),
            )
    }
}

#[cfg(all(test, unix))]
#[path = "popout_approval_native_tests.rs"]
mod approval_native_tests;
