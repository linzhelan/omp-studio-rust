use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Local;
use gpui_component::text::TextView;
fn payload(message: &str, paths: &[PathBuf]) -> Result<V> {
    let mut text = message.to_owned();
    let mut images = vec![];
    let mut bytes = 0;
    for p in paths {
        ensure!(p.is_file(), "附件不存在");
        bytes += p.metadata()?.len();
        ensure!(bytes < 680000, "附件合计请小于 680 KB");
        let mime = match p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase()
            .as_str()
        {
            "jpg" | "jpeg" => Some("image/jpeg"),
            "png" => Some("image/png"),
            "webp" => Some("image/webp"),
            _ => None,
        };
        if let Some(mime) = mime {
            images.push(
                json!({"type":"image","mimeType":mime,"data":STANDARD.encode(std::fs::read(p)?)}),
            );
        } else {
            text.push_str(&format!(
                "\n\n--- {} ---\n{}",
                name(p),
                std::fs::read_to_string(p)?
            ));
        }
    }
    Ok(json!({"type":"prompt","message":text,"images":images,"streamingBehavior":"followUp"}))
}
impl Studio {
    fn agent(&mut self, i: usize) -> Result<&mut Agent> {
        if let std::collections::hash_map::Entry::Vacant(e) = self.agents.entry(i) {
            e.insert(Agent::start(&self.store.runtime, &self.store.sessions[i])?);
        }
        Ok(self.agents.get_mut(&i).unwrap())
    }
    pub fn prompt(&mut self, i: usize, text: String) -> Result<()> {
        self.dispatch(i, text, true)
    }
    pub fn dispatch(&mut self, i: usize, text: String, include_files: bool) -> Result<()> {
        let paths = if include_files {
            self.attachments.get(&i).cloned().unwrap_or_default()
        } else {
            vec![]
        };
        let v = payload(&text, &paths)?;
        let snapshot = if self.store.checkpoints {
            Some(timeline::Snapshot::capture(
                &self.store.sessions[i].project,
                &home().join("snapshots"),
            )?)
        } else {
            None
        };
        let a = self.agent(i)?;
        a.send(v)?;
        a.state.busy = true;
        let s = &mut self.store.sessions[i];
        if s.title == "新对话" {
            s.title = text.lines().next().unwrap_or("").chars().take(32).collect();
        }
        let mut msg = text;
        for p in paths {
            msg.push_str(&format!("\n附件 · {}", name(&p)));
        }
        if include_files {
            self.attachments.remove(&i);
        }
        s.add("你", msg);
        s.messages.last_mut().unwrap().snapshot = snapshot;
        self.dirty = true;
        self.scroll.scroll_to_bottom();
        Ok(())
    }
    pub fn submit(&mut self, w: &mut Window, cx: &mut C) -> Result<()> {
        let i = self.session.context("请选择会话")?;
        let msg = self.val("prompt", cx).trim().to_string();
        ensure!(!msg.is_empty(), "请先输入任务");
        let delay = self.val("minutes", cx);
        if !delay.trim().is_empty() {
            let n: i64 = delay.trim().parse()?;
            ensure!((1..=43200).contains(&n), "延时范围为 1 至 43200 分钟");
            ensure!(
                self.attachments.get(&i).is_none_or(Vec::is_empty),
                "定时任务不支持附件"
            );
            ensure!(
                self.store.sessions[i].scheduled.is_none(),
                "请先取消已有的定时任务"
            );
            self.store.sessions[i].scheduled = Some((Local::now().timestamp() + n * 60, msg));
            self.set("minutes", "", w, cx);
        } else {
            self.prompt(i, msg)?;
        }
        self.set("prompt", "", w, cx);
        self.store.sessions[i].draft.clear();
        self.save();
        Ok(())
    }
    fn attach(&mut self, i: usize, w: &mut Window, cx: &mut C) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("添加文本或图片".into()),
        });
        cx.spawn_in(w, async move |weak, cx| {
            let paths = paths.await;
            let _ = weak.update(cx, |s, cx| {
                match paths {
                    Ok(Ok(Some(p))) => s.attachments.entry(i).or_default().extend(p),
                    Ok(Ok(None)) => {}
                    _ => s.info("选择失败，可从文件页添加文本"),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn reply(&mut self, i: usize, mut value: V, w: &mut Window, cx: &mut C) -> Result<()> {
        let a = self.agents.get_mut(&i).context("连接已关闭")?;
        value["type"] = json!("extension_ui_response");
        value["id"] = a.state.requests.front().context("请求已取消")?["id"].clone();
        a.send(value)?;
        a.state.requests.pop_front();
        self.set("reply", "", w, cx);
        Ok(())
    }
    fn question(&self, i: usize, q: &V, cx: &C) -> Div {
        let mut d = card()
            .border_color(rgb(BLUE))
            .child(title(string(&q["title"])))
            .child(text(string(&q["message"])));
        match string(&q["method"]) {
            "confirm" => {
                d = d.child(
                    row()
                        .child(btn(cx, "同意", I::Check, move |s, w, cx| {
                            s.reply(i, json!({"confirmed":true}), w, cx)
                        }))
                        .child(btn(cx, "拒绝", I::Close, move |s, w, cx| {
                            s.reply(i, json!({"confirmed":false}), w, cx)
                        })),
                );
            }
            "select" => {
                for opt in q["options"].as_array().into_iter().flatten() {
                    let value = opt.clone();
                    d = d.child(btn(cx, string(opt), I::ChevronRight, move |s, w, cx| {
                        s.reply(i, json!({"value":value}), w, cx)
                    }));
                }
            }
            "input" | "editor" if q["secret"] != true => {
                d = d.child(row().child(self.input("reply")).child(btn(
                    cx,
                    "回复",
                    I::ArrowUp,
                    move |s, w, cx| s.reply(i, json!({"value":s.val("reply",cx)}), w, cx),
                )));
            }
            _ => d = d.child(hint("此请求需要安全输入或交互表单，请在 OMP 终端中处理。")),
        }
        d.child(btn(cx, "取消请求", I::Close, move |s, w, cx| {
            s.reply(i, json!({"cancelled":true}), w, cx)
        }))
    }
    fn picker(&self, i: usize, cx: &C) -> Div {
        let mut d = card()
            .max_h(px(234.))
            .child(row().child(self.input("model_search")).child(btn(
                cx,
                "获取模型",
                I::Redo2,
                move |s, _, _| s.agent(i)?.send(json!({"type":"get_available_models"})),
            )));
        let q = self.val("model_search", cx).to_lowercase();
        let mut choices = scroll_list("models").gap_1();
        if let Some(a) = self.agents.get(&i) {
            for id in a
                .state
                .models
                .iter()
                .filter(|m| m.to_lowercase().contains(&q))
                .take(80)
            {
                let m = id.clone();
                choices = choices.child(
                    click(cx, format!("model-{id}"), move |s, _, _| {
                        let (p, model) = m.split_once('/').context("模型名无效")?;
                        s.agent(i)?
                            .send(json!({"type":"set_model","provider":p,"modelId":model}))?;
                        s.store.sessions[i].model = m.clone();
                        s.show_picker = false;
                        Ok(())
                    })
                    .p_1()
                    .child(id.clone()),
                );
            }
        }
        d = d.child(choices);
        let mut levels = group();
        for level in ["off", "low", "medium", "high", "xhigh"] {
            levels = levels.child(tab(
                cx,
                level,
                self.store.sessions[i].thinking == level,
                move |s, _, _| {
                    if let Some(a) = s.agents.get_mut(&i) {
                        a.send(json!({"type":"set_thinking_level","level":level}))?;
                    }
                    s.store.sessions[i].thinking = level.into();
                    Ok(())
                },
            ));
        }
        d.child(row().child(hint("思考强度")).child(levels))
    }
    pub fn chat(&self, w: &mut Window, cx: &mut C) -> Div {
        let Some(i) = self.session else { return col() };
        let session = &self.store.sessions[i];
        let live = self.agents.get(&i).map(|a| &a.state);
        let busy = live.is_some_and(|l| l.busy);
        let model = live
            .map(|a| a.current.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&session.model);
        let head = row()
            .child(badge(I::Bot))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(title(&session.title).truncate())
                    .child(hint(format!(
                        "{}   ·   {} Tokens",
                        if session.readonly {
                            "仅对话"
                        } else {
                            "允许 OMP 使用工具"
                        },
                        session.tokens
                    ))),
            )
            .child(
                click(cx, "detach", move |_, _, cx| popout::open(i, cx))
                    .p_2()
                    .child(icon(I::ExternalLink)),
            )
            .child(btn(cx, "选项", I::Settings2, |s, _, _| {
                s.show_options = !s.show_options;
                Ok(())
            }))
            .child(btn(
                cx,
                if self.split {
                    "收起终端"
                } else {
                    "分屏终端"
                },
                I::PanelRight,
                |s, w, _| {
                    if !s.split {
                        if let Some(n) = s.terminals.iter().rposition(|t| t.project == s.project) {
                            s.term = n;
                        } else {
                            s.terminal("", w)?;
                        }
                    }
                    s.split = !s.split;
                    s.page = Chat;
                    Ok(())
                },
            ));
        let mut body = col().flex_1().min_w_0().gap_3().child(head);
        if self.show_options {
            body = body.child(
                card()
                    .p_3()
                    .child(
                        row()
                            .child(self.input("title"))
                            .child(btn(cx, "重命名", I::Check, move |s, _, cx| {
                                let t = s.val("title", cx);
                                ensure!(!t.trim().is_empty(), "名称不能为空");
                                s.store.sessions[i].title = t;
                                Ok(())
                            }))
                            .child(btn(cx, "复制记录", I::Copy, move |s, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    s.store.sessions[i].export(),
                                ));
                                s.info("已复制 Markdown");
                                Ok(())
                            })),
                    )
                    .child(
                        row()
                            .child(hint("延时发送"))
                            .child(div().w(px(100.)).child(self.input("minutes")))
                            .child(hint("分钟后 · 需保持应用运行"))
                            .child(spacer())
                            .child(btn(cx, "断开会话", I::Close, move |s, _, _| {
                                s.agents.remove(&i);
                                Ok(())
                            })),
                    ),
            );
        }
        let mut messages = scroll_list("conversation")
            .track_scroll(&self.scroll)
            .gap_4();
        if session.messages.is_empty() {
            messages = messages.child(
                col()
                    .mt_8()
                    .items_center()
                    .gap_3()
                    .child(badge(I::Bot).size(px(52.)))
                    .child(title("今天想完成什么？").text_size(px(22.)))
                    .child(hint("填写任务或选择一个起点，发送前可以继续修改。"))
                    .children(
                        [
                            "梳理项目结构，介绍主要模块和运行方法",
                            "检查当前的 Git 变更，指出可能的问题",
                            "为核心功能补充测试，并告诉我测试结果",
                        ]
                        .into_iter()
                        .map(|t| {
                            click(cx, t, move |s, w, cx| {
                                s.set("prompt", t, w, cx);
                                s.fields["prompt"].update(cx, |f, cx| f.focus(w, cx));
                                Ok(())
                            })
                            .border_1()
                            .border_color(rgb(LINE))
                            .p_3()
                            .w_full()
                            .max_w(px(464.))
                            .child(icon(I::ArrowRight).text_color(rgb(BLUE)))
                            .child(t)
                        }),
                    ),
            );
        }
        for (j, m) in session.messages.iter().enumerate() {
            let fold = matches!(m.role.as_str(), "思考" | "工具结果" | "调用工具");
            let open = !fold || self.expanded.contains(&(i, j));
            let mut msg = col()
                .gap_2()
                .p_3()
                .rounded(px(8.))
                .when(m.role == "你", |d| d.bg(rgb(0xf0f6ff)))
                .when(fold, |d| d.bg(rgb(GRAY)))
                .child(
                    row()
                        .child(
                            text(&m.role)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if m.role == "错误" { RED } else { BLUE })),
                        )
                        .child(hint(&m.time))
                        .when(m.snapshot.is_some(), |d| {
                            d.child(
                                click(cx, format!("checkpoint-{j}"), move |s, _, _| {
                                    s.show_snapshot(i, j)
                                })
                                .child(icon(I::Undo2))
                                .child(hint("代码快照")),
                            )
                        })
                        .when(fold, |d| {
                            d.child(
                                click(cx, format!("expand{j}"), move |s, _, _| {
                                    if !s.expanded.insert((i, j)) {
                                        s.expanded.remove(&(i, j));
                                    }
                                    Ok(())
                                })
                                .child(icon(if open { I::ChevronUp } else { I::ChevronDown }))
                                .child(
                                    hint(m.text.chars().take(50).collect::<String>()).truncate(),
                                ),
                            )
                        })
                        .child(spacer())
                        .child(
                            click(cx, format!("copy{j}"), move |s, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    s.store.sessions[i].messages[j].text.clone(),
                                ));
                                s.info("已复制");
                                Ok(())
                            })
                            .child(icon(I::Copy).text_color(rgb(DIM))),
                        ),
                );
            if open {
                if m.role == "OMP" {
                    msg = msg.child(
                        TextView::markdown(
                            SharedString::from(format!("reply-{i}-{j}")),
                            m.text.clone(),
                            w,
                            cx,
                        )
                        .selectable(true),
                    );
                } else {
                    msg = msg.child(text(&m.text).line_height(px(23.)));
                }
            }
            messages = messages.child(msg);
        }
        if let Some(l) = live {
            if busy {
                messages = messages.child(hint(if !l.ready {
                    "正在启动 OMP…"
                } else if !l.thinking.is_empty() {
                    "思考中…"
                } else {
                    "执行中…"
                }));
            }
            if !l.partial.is_empty() {
                messages = messages.child(text(&l.partial));
            }
            if let Some(q) = l.requests.front() {
                messages = messages.child(self.question(i, q, cx));
            }
        }
        body = body.child(messages);
        if self.show_picker {
            body = body.child(self.picker(i, cx));
        }
        if let Some((time, msg)) = &session.scheduled {
            body = body.child(
                row()
                    .child(
                        hint(format!(
                            "{} · {msg}",
                            chrono::DateTime::from_timestamp(*time, 0)
                                .unwrap_or_default()
                                .with_timezone(&Local)
                                .format("%m-%d %H:%M")
                        ))
                        .truncate(),
                    )
                    .child(btn(cx, "取消定时", I::Close, move |s, _, _| {
                        s.store.sessions[i].scheduled = None;
                        Ok(())
                    })),
            );
        }
        let mut composer = card()
            .p_3()
            .border_color(rgb(0xb9ccef))
            .child(self.input("prompt").appearance(false));
        for (n, path) in self.attachments.get(&i).into_iter().flatten().enumerate() {
            composer = composer.child(
                click(cx, format!("remove{n}"), move |s, _, _| {
                    s.attachments.get_mut(&i).unwrap().remove(n);
                    Ok(())
                })
                .child(pill(name(path)))
                .child(icon(I::Close)),
            );
        }
        composer = composer.child(
            row()
                .child(
                    click(cx, "attach", move |s, w, cx| {
                        s.attach(i, w, cx);
                        Ok(())
                    })
                    .p_2()
                    .child(icon(I::Plus)),
                )
                .child(
                    click(cx, "models", |s, _, _| {
                        s.show_picker = !s.show_picker;
                        Ok(())
                    })
                    .max_w(px(210.))
                    .child(icon(I::Bot))
                    .child(
                        text(if model.is_empty() {
                            "默认模型"
                        } else {
                            model
                        })
                        .truncate(),
                    )
                    .child(icon(I::ChevronDown)),
                )
                .child(spacer())
                .when(busy, |d| {
                    d.child(
                        btn(cx, "停止", I::CircleX, move |s, _, _| {
                            s.agent(i)?.send(json!({"type":"abort"}))
                        })
                        .text_color(rgb(RED)),
                    )
                })
                .child(primary(btn(
                    cx,
                    if busy {
                        "排队"
                    } else if self.val("minutes", cx).is_empty() {
                        "发送"
                    } else {
                        "定时发送"
                    },
                    I::ArrowUp,
                    |s, w, cx| s.submit(w, cx),
                ))),
        );
        body = body.child(composer);
        row()
            .map(|mut d| {
                d.style().align_items = Some(AlignItems::Stretch);
                d
            })
            .flex_1()
            .min_h_0()
            .gap_4()
            .child(body)
            .when(self.split, |d| {
                d.child(col().w(relative(0.43)).child(self.terminal_view(cx)))
            })
    }
    pub fn history(&self, cx: &C) -> Div {
        let q = self.val("search", cx).to_lowercase();
        let mut list = scroll_list("history");
        let mut total = 0;
        for (i, t) in self
            .store
            .sessions
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, t)| {
                t.archived == self.archive
                    && (t.title.to_lowercase().contains(&q)
                        || t.messages
                            .iter()
                            .any(|m| m.text.to_lowercase().contains(&q)))
            })
        {
            total += 1;
            list = list.child(
                row()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .py_2()
                    .child(
                        click(cx, format!("load{i}"), move |s, w, cx| s.select(i, w, cx))
                            .flex_1()
                            .min_w_0()
                            .p_2()
                            .gap_3()
                            .child(badge(I::Bot))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(text(&t.title).truncate())
                                    .child(hint(format!(
                                        "{}  ·  {}  ·  {} 条消息",
                                        name(&t.project),
                                        t.created,
                                        t.messages.len()
                                    ))),
                            ),
                    )
                    .child(
                        click(cx, format!("archive{i}"), move |s, _, _| {
                            ensure!(
                                !s.agents.get(&i).is_some_and(|a| a.state.busy)
                                    && s.store.sessions[i].scheduled.is_none(),
                                "请先停止任务"
                            );
                            s.agents.remove(&i);
                            s.store.sessions[i].archived = !s.store.sessions[i].archived;
                            Ok(())
                        })
                        .p_2()
                        .child(icon(I::Inbox))
                        .child(if t.archived {
                            "移出归档"
                        } else {
                            "归档"
                        }),
                    ),
            );
        }
        col()
            .flex_1()
            .min_h_0()
            .gap_4()
            .child(
                row().child(self.input("search")).child(
                    group()
                        .child(tab(cx, "全部对话", !self.archive, |s, _, _| {
                            s.archive = false;
                            Ok(())
                        }))
                        .child(tab(cx, "已归档", self.archive, |s, _, _| {
                            s.archive = true;
                            Ok(())
                        })),
                ),
            )
            .child(hint(format!("共 {total} 条记录")))
            .child(list)
    }
    pub fn agents_page(&self, cx: &C) -> Stateful<Div> {
        let mut d = scroll_list("agents").child(
            row()
                .child(title("运行中的会话"))
                .child(pill(self.agents.len().to_string()))
                .child(spacer())
                .child(primary(btn(cx, "新对话", I::Plus, |s, w, cx| {
                    s.create(w, cx)
                }))),
        );
        if self.agents.is_empty() {
            d = d.child(card().child(hint("发送任务后，可以在这里查看各个会话的状态和子 Agent。")));
        }
        for (&i, a) in &self.agents {
            let mut item = card().child(
                row()
                    .child(badge(I::Bot))
                    .child(text(&self.store.sessions[i].title).truncate())
                    .child(pill(if !a.state.requests.is_empty() {
                        "等待确认"
                    } else if a.state.busy {
                        "运行中"
                    } else {
                        "空闲"
                    }))
                    .child(spacer())
                    .child(
                        click(cx, format!("workers{i}"), move |s, _, _| {
                            s.agent(i)?.send(json!({"type":"get_subagents"}))
                        })
                        .child(icon(I::Redo2))
                        .child("刷新子任务"),
                    )
                    .child(
                        click(cx, format!("agent{i}"), move |s, w, cx| s.select(i, w, cx))
                            .child("查看")
                            .child(icon(I::ArrowRight)),
                    ),
            );
            for v in &a.state.workers {
                let id = v["id"].clone();
                item = item.child(
                    row()
                        .child(pill(string(&v["status"])))
                        .child(
                            text(format!("{}   {}", string(&v["agent"]), string(&v["task"])))
                                .flex_1(),
                        )
                        .child(
                            click(cx, format!("stop{i}{id}"), move |s, _, _| {
                                s.agent(i)?
                                    .send(json!({"type":"cancel_subagent","subagentId":id}))
                            })
                            .child("停止"),
                        ),
                );
            }
            d = d.child(item);
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::{payload, string};
    #[test]
    fn attachments_are_explicit_and_bounded() {
        let d = tempfile::tempdir().unwrap();
        let text = d.path().join("hello.txt");
        let image = d.path().join("sample.png");
        std::fs::write(&text, "你好").unwrap();
        std::fs::write(&image, [0, 1, 2]).unwrap();
        let data = payload("read", &[text.clone(), image]).unwrap();
        assert_eq!(data["images"][0]["data"], "AAEC");
        assert!(string(&data["message"]).ends_with("你好"));
        std::fs::write(&text, vec![0; 680001]).unwrap();
        assert!(payload("read", &[text]).is_err());
    }
}
