//! Authoritative whole-conversation and selected-entry fork over the EXISTING idle RPC process.
//! Normal RPC identity restrictions remain in force outside this one transition.
use super::*;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::mpsc::RecvTimeoutError,
};

pub struct VerifiedFork {
    pub id: String,
    pub native_file: PathBuf,
    pub source_file: PathBuf,
    pub inherited_tokens: u64,
    pub inherited_cost: f64,
    pub model: String,
    pub thinking: String,
    pub entry_id: Option<String>,
    /// Exact native parentSession path for an entry fork; whole forks use UUID.
    pub parent_reference: Option<String>,
}

fn standard_uuid(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id)
}

/// Only read the first bounded journal line. Never parse/reproduce the old
/// transcript or put journal contents into diagnostics.
pub(super) fn journal_header(
    path: &Path,
    expected_id: &str,
    project: &Path,
) -> Result<(PathBuf, V)> {
    ensure!(standard_uuid(expected_id), "无效的原生会话 ID");
    ensure!(
        path.is_absolute() && path.extension().is_some_and(|e| e == "jsonl"),
        "原生会话路径无效"
    );
    let metadata = fs::symlink_metadata(path).context("原生会话文件不存在或不可读取")?;
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink(),
        "原生会话不是普通文件"
    );
    let canonical = path.canonicalize().context("无法验证原生会话路径")?;
    let file = File::open(&canonical).context("无法读取原生会话文件")?;
    ensure!(file.metadata()?.is_file(), "原生会话文件类型已变化");
    let mut reader = BufReader::new(file);
    fn read_header_line(reader: &mut BufReader<File>) -> Result<V> {
        let mut line = Vec::new();
        reader.take(65537).read_until(b'\n', &mut line)?;
        ensure!(
            line.len() <= 65536 && line.last() == Some(&b'\n'),
            "原生会话头部不完整或超出安全上限"
        );
        serde_json::from_slice(&line).map_err(|_| anyhow::anyhow!("原生会话头部格式无效"))
    }
    // v19.9.2 journals commonly start with a fixed-size title slot, then
    // the true session header. Older journals may begin with the header.
    let first = read_header_line(&mut reader)?;
    let header = if first["type"] == "title" && first["v"] == 1 {
        read_header_line(&mut reader)?
    } else {
        first
    };
    ensure!(
        header["type"] == "session" && header["id"] == expected_id,
        "原生会话头部与预期 ID 不一致"
    );
    let cwd = header["cwd"].as_str().context("原生会话缺少项目路径")?;
    ensure!(
        Path::new(cwd).canonicalize().ok().as_ref() == Some(&project.canonicalize()?),
        "原生会话不属于当前项目"
    );
    Ok((canonical, header))
}

fn idle_state(state: &V) -> Result<()> {
    ensure!(
        state["isSettled"] == true
            && state["isStreaming"] == false
            && state["isCompacting"] == false
            && state["hasPendingAsyncWork"] == false
            && state["queuedMessageCount"] == 0,
        "OMP 未确认会话已空闲，不能分支"
    );
    Ok(())
}

fn usage(state: &V, id: &str, file: &Path) -> Result<(u64, f64)> {
    ensure!(state["sessionId"] == id, "OMP 用量不是预期原生会话");
    let stats_file = state["sessionFile"]
        .as_str()
        .context("OMP 用量缺少会话文件路径")?;
    ensure!(
        Path::new(stats_file).canonicalize().ok().as_deref() == Some(file),
        "OMP 用量会话路径不匹配"
    );
    let tokens = state["tokens"]["total"]
        .as_u64()
        .context("OMP 未提供准确的原生用量")?;
    let cost = state["cost"]
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.)
        .context("OMP 未提供准确的原生费用")?;
    Ok((tokens, cost))
}

pub(super) fn verify_parent(header: &V, parent: &str) -> Result<()> {
    ensure!(
        header["parentSession"] == parent && header["forkTrigger"] == "fork",
        "新原生会话没有确认来自原会话的完整分支"
    );
    Ok(())
}

fn verify_entry_parent(header: &V, source: &Path) -> Result<String> {
    let parent = header["parentSession"]
        .as_str()
        .context("原生节点分支缺少来源文件")?;
    ensure!(
        header["forkTrigger"] == "fork"
            && Path::new(parent).is_absolute()
            && Path::new(parent).canonicalize().ok().as_deref() == Some(source),
        "原生节点分支来源文件不匹配"
    );
    Ok(parent.to_owned())
}

pub(super) fn verify_origin(header: &V, origin: &crate::data::ForkOrigin) -> Result<()> {
    match (&origin.entry_id, &origin.parent_reference) {
        (None, None) => verify_parent(header, &origin.parent_id),
        (Some(entry), Some(parent)) => {
            ensure!(
                native_entries::valid_entry_id(entry)
                    && Path::new(parent).is_absolute()
                    && header["parentSession"] == *parent
                    && header["forkTrigger"] == "fork",
                "原生节点分支的持久化来源不匹配"
            );
            Ok(())
        }
        _ => bail!("原生分支来源记录不完整"),
    }
}

impl Agent {
    pub fn ensure_fork_ready(&self, id: &str) -> Result<()> {
        ensure!(
            self.phase == Phase::Running
                && self.state.ready
                && self.state.modern
                && !self.stdout_closed
                && self.child_exit.is_none()
                && self.session_id == id
                && self.state.session_id == id
                && !self.state.session_file.is_empty(),
            "请先连接准确且已持久化的 OMP 会话"
        );
        ensure!(
            !self.state.busy
                && self.state.requests.is_empty()
                && self.state.pending.is_empty()
                && self.state.prompts.is_empty()
                && self.state.pending_prompts == 0
                && self.state.queued_count == 0
                && self.waiting.is_empty()
                && self.state.active_tools.is_empty()
                && self.state.partial_images.is_empty()
                && self.state.partial.is_empty()
                && self.state.thinking.is_empty()
                && !self.state.workers.iter().any(workers::running),
            "请先等待所有引用、审批、任务、子代理和队列完全结束"
        );
        idle_state(&self.state.state_data)?;
        Ok(())
    }

    /// The GUI transfers exclusive ownership of this Agent before invoking
    /// this method. No general send() permits session transitions; no polling
    /// events from the new identity are ever applied to the original Session.
    pub fn fork_native(self, parent: &str, project: &Path) -> Result<VerifiedFork> {
        self.fork_native_at(parent, project, None)
    }

    pub fn fork_native_at(
        mut self,
        parent: &str,
        project: &Path,
        selection: Option<&native_entries::EntrySelection>,
    ) -> Result<VerifiedFork> {
        let result = self.fork_native_inner(parent, project, selection);
        // Explicitly close/reap the old process (which now owns the native
        // child on success) before making either UUID eligible to reconnect.
        drop(self);
        result
    }

    /// Create a verified isolated child through the idle-only fork RPC. Only
    /// after the child UUID, journal and selected user message are verified
    /// may we use native navigate_tree on that *child*, never the source.
    /// With summarize=false there is no model generation. The UI receives a
    /// draft, never an automatically dispatched prompt.
    pub fn fork_native_edit(
        mut self,
        parent: &str,
        project: &Path,
        selected: &native_entries::EntrySelection,
    ) -> Result<(VerifiedFork, String)> {
        ensure!(
            selected.choice.can_edit_text(),
            "只支持完整纯文本用户消息，请重新选择"
        );
        let result = (|| -> Result<(VerifiedFork, String)> {
            let fork = self.fork_native_inner(parent, project, Some(selected))?;
            let started = Instant::now();
            // Recheck the live identity immediately before navigating. The
            // old Agent still has a local source identity, so do not use its
            // normal send/poll methods while this exclusive transition runs.
            let state = self.fork_request("get_state", started)?;
            idle_state(&state)?;
            ensure!(
                state["sessionId"] == fork.id,
                "新原生会话身份已改变，未回到问题之前"
            );
            let file = state["sessionFile"]
                .as_str()
                .context("新原生会话路径缺失")?;
            let (path, _) = journal_header(Path::new(file), &fork.id, project)?;
            ensure!(path == fork.native_file, "新原生会话文件已改变");
            let navigation = self.fork_frame(
                json!({
                    "type":"navigate_tree", "entryId":selected.choice.id, "summarize":false
                }),
                started,
            )?;
            let page = self.fork_frame(json!({"type":"get_entries","limit":1}), started)?;
            let draft = native_entries::verify_edit_rewind(selected, &navigation, &page)?;
            let state = self.fork_request("get_state", started)?;
            idle_state(&state)?;
            ensure!(state["sessionId"] == fork.id, "OMP 回退后的会话身份不匹配");
            let file = state["sessionFile"]
                .as_str()
                .context("新原生会话路径缺失")?;
            let (path, header) = journal_header(Path::new(file), &fork.id, project)?;
            ensure!(path == fork.native_file, "OMP 回退后的原生文件不匹配");
            let reference = verify_entry_parent(&header, &fork.source_file)?;
            ensure!(
                fork.parent_reference.as_deref() == Some(reference.as_str()),
                "OMP 回退后的原生来源不匹配"
            );
            journal_header(&fork.source_file, parent, project)?;
            let stats = self.fork_request("get_session_stats", started)?;
            let (tokens, cost) = usage(&stats, &fork.id, &fork.native_file)?;
            ensure!(
                tokens == fork.inherited_tokens && (cost - fork.inherited_cost).abs() <= 1e-8,
                "回到问题前的原生继承用量不一致"
            );
            Ok((fork, draft))
        })();
        drop(self);
        result.context("原生问题分支未能完整确认。原会话没有执行回退；OMP 可能已创建未注册的独立文件，请核对原生历史，不会自动重试或发送消息")
    }

    fn fork_preflight(
        &mut self,
        parent: &str,
        project: &Path,
        started: Instant,
    ) -> Result<PathBuf> {
        self.ensure_fork_ready(parent)?;
        let old_state = self.fork_request("get_state", started)?;
        idle_state(&old_state)?;
        ensure!(
            old_state["sessionId"] == parent,
            "原生会话 ID 已改变；未发起分支"
        );
        let old_file = old_state["sessionFile"]
            .as_str()
            .context("原生会话尚未保存")?;
        let (old_path, _) = journal_header(Path::new(old_file), parent, project)?;
        ensure!(
            Path::new(&self.state.session_file)
                .canonicalize()
                .ok()
                .as_ref()
                == Some(&old_path),
            "原生会话文件已改变；未发起分支"
        );
        Ok(old_path)
    }

    fn read_entries_raw(
        &mut self,
        before: Option<&str>,
        leaf: Option<&str>,
        started: Instant,
    ) -> Result<native_entries::RawPage> {
        let mut request = json!({"type":"get_entries","limit":native_entries::ENTRY_PAGE_LIMIT});
        if let Some(cursor) = before {
            ensure!(native_entries::valid_entry_id(cursor), "原生分页游标无效");
            request["before"] = json!(cursor);
        }
        let data = self.fork_frame(request, started)?;
        native_entries::raw_page(data, before, leaf)
    }

    /// Use the same idle Agent and native RPC, not local Studio messages or
    /// the entire persisted journal. The caller exclusively borrows it for
    /// this bounded read and must drop it if a response becomes uncertain.
    pub fn native_entry_page(
        &mut self,
        parent: &str,
        project: &Path,
        before: Option<&str>,
        leaf: Option<&str>,
    ) -> Result<native_entries::EntryPage> {
        let started = Instant::now();
        let source = self.fork_preflight(parent, project, started)?;
        let raw = self.read_entries_raw(before, leaf, started)?;
        // A fresh identity/idle check also detects a transition outside Studio.
        self.verify_source_state(parent, &source, started)?;
        native_entries::picker_page(raw, before)
    }

    fn verify_source_state(&mut self, parent: &str, source: &Path, started: Instant) -> Result<()> {
        let state = self.fork_request("get_state", started)?;
        idle_state(&state)?;
        ensure!(
            state["sessionId"] == parent
                && state["sessionFile"]
                    .as_str()
                    .and_then(|p| Path::new(p).canonicalize().ok())
                    .as_deref()
                    == Some(source),
            "读取原生历史期间会话发生变化"
        );
        Ok(())
    }

    fn fork_native_inner(
        &mut self,
        parent: &str,
        project: &Path,
        selection: Option<&native_entries::EntrySelection>,
    ) -> Result<VerifiedFork> {
        let started = Instant::now();
        let old_path = self.fork_preflight(parent, project, started)?;
        let previous_usage = if selection.is_none() {
            Some(usage(
                &self.fork_request("get_session_stats", started)?,
                parent,
                &old_path,
            )?)
        } else {
            None
        };
        if let Some(selected) = selection {
            let page = self.read_entries_raw(
                selected.before.as_deref(),
                Some(&selected.leaf_id),
                started,
            )?;
            native_entries::verify_selection(&page, selected)?;
        }
        self.verify_source_state(parent, &old_path, started)?;

        // The official v19.9.2 RPC handler passes requireIdle=true into fork(),
        // flushes the original journal, then writes a new persisted session.
        // A missing entryId explicitly means the entire native conversation.
        let transition = (|| -> Result<VerifiedFork> {
            let result = if let Some(selected) = selection {
                self.fork_frame(json!({"type":"fork","entryId":selected.choice.id}), started)?
            } else {
                self.fork_request("fork", started)?
            };
            ensure!(result["cancelled"] == false, "OMP 拒绝或取消了分支");
            let state = self.fork_request("get_state", started)?;
            idle_state(&state)?;
            let id = state["sessionId"]
                .as_str()
                .filter(|id| standard_uuid(id) && *id != parent)
                .context("OMP 未返回新的原生会话 ID")?;
            let file = state["sessionFile"]
                .as_str()
                .context("新原生会话未持久化")?;
            let (native_file, header) = journal_header(Path::new(file), id, project)?;
            ensure!(
                native_file != old_path && native_file.parent() == old_path.parent(),
                "原生分支文件位置异常"
            );
            let parent_reference = if let Some(selected) = selection {
                let reference = verify_entry_parent(&header, &old_path)?;
                native_entries::verify_child_context(selected, |before, leaf| {
                    self.read_entries_raw(before, leaf, started)
                })?;
                Some(reference)
            } else {
                verify_parent(&header, parent)?;
                None
            };
            // The original must still exist under the same identity.
            journal_header(&old_path, parent, project)?;
            let stats = self.fork_request("get_session_stats", started)?;
            let (inherited_tokens, inherited_cost) = usage(&stats, id, &native_file)?;
            if let Some((old_tokens, old_cost)) = previous_usage {
                ensure!(
                    inherited_tokens == old_tokens && (inherited_cost - old_cost).abs() <= 1e-8,
                    "分支用量与原始完整会话不一致"
                );
            }
            Ok(VerifiedFork {
                id: id.to_owned(),
                native_file,
                source_file: old_path,
                inherited_tokens,
                inherited_cost,
                model: model(&state["model"]),
                thinking: state["configuredThinkingLevel"]
                    .as_str()
                    .or_else(|| state["thinkingLevel"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                entry_id: selection.map(|selected| selected.choice.id.clone()),
                parent_reference,
            })
        })();
        transition.context("原生分支未能完整确认。OMP 可能已经创建文件；原会话保留，不会自动重试或创建 Studio 分支。请在原生历史中核对")
    }

    fn fork_request(&mut self, command: &str, started: Instant) -> Result<V> {
        self.fork_frame(json!({"type":command}), started)
    }

    fn fork_frame(&mut self, mut request: V, started: Instant) -> Result<V> {
        ensure!(started.elapsed() < Duration::from_secs(45), "原生分支超时");
        let command = string(&request["type"]).to_owned();
        let id = self.id(&mut request)?;
        self.write(&request)?;
        loop {
            ensure!(started.elapsed() < Duration::from_secs(45), "原生分支超时");
            match self.rx.recv_timeout(Duration::from_millis(40)) {
                Ok(Incoming::Frame(mut frame)) => {
                    match string(&frame["type"]) {
                        "agent_start"
                        | "agent_end"
                        | "turn_start"
                        | "turn_end"
                        | "message_start"
                        | "message_end"
                        | "message_update"
                        | "tool_execution_start"
                        | "tool_execution_end"
                        | "manual_compaction_start"
                        | "auto_compaction_start"
                        | "prompt_result"
                        | "rpc_frame_error"
                        | "extension_error" => {
                            bail!("原生会话出现新任务或异常事件，分支未确认");
                        }
                        "extension_ui_request"
                            if !matches!(
                                string(&frame["method"]),
                                "notify" | "setStatus" | "setWidget" | "setTitle" | "cancel"
                            ) =>
                        {
                            // Never answer, auto-confirm, or guess extension requests.
                            bail!("原生分支需要额外交互，已中止，不自动批准");
                        }
                        "notice" if frame["level"] == "error" => bail!("OMP 报告异常"),
                        "response" => {
                            ensure!(
                                frame["id"] == id && frame["command"] == command,
                                "原生分支响应不匹配"
                            );
                            ensure!(frame["success"] == true, "OMP 原生命令未成功");
                            return Ok(frame["data"].take());
                        }
                        _ => {}
                    }
                }
                Ok(Incoming::Stderr(_)) => {}
                Ok(Incoming::Failed(_))
                | Ok(Incoming::Closed)
                | Err(RecvTimeoutError::Disconnected) => {
                    bail!("原生分支连接中断");
                }
                Err(RecvTimeoutError::Timeout) => {
                    ensure!(self.child.try_wait()?.is_none(), "原生分支进程提前退出");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fork_checks_authoritative_header_identity_and_source() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let parent = uuid::Uuid::new_v4().to_string();
        let child = uuid::Uuid::new_v4().to_string();
        let path = root.join("branch.jsonl");
        let header = json!({"type":"session","id":child,"cwd":root,"parentSession":parent,"forkTrigger":"fork"});
        fs::write(
            &path,
            format!("{{\"type\":\"title\",\"v\":1,\"title\":\"fixture\"}}\n{header}\n"),
        )
        .unwrap();
        let (_, read) = journal_header(&path, &child, &root).unwrap();
        verify_parent(&read, &parent).unwrap();
        assert!(journal_header(&path, &parent, &root).is_err());
        assert!(verify_parent(&read, &child).is_err());
        assert!(
            verify_parent(
                &json!({"parentSession":parent,"forkTrigger":"automatic"}),
                &parent
            )
            .is_err()
        );
        fs::write(&path, format!("{header}\n")).unwrap();
        journal_header(&path, &child, &root).unwrap();
        fs::write(&path, format!("{header}")).unwrap();
        assert!(journal_header(&path, &child, &root).is_err());
    }

    #[test]
    fn fork_refuses_missing_or_busy_state() {
        let mut state = json!({"isSettled":true,"isStreaming":false,"isCompacting":false,"hasPendingAsyncWork":false,"queuedMessageCount":0});
        idle_state(&state).unwrap();
        for key in [
            "isSettled",
            "isStreaming",
            "isCompacting",
            "hasPendingAsyncWork",
            "queuedMessageCount",
        ] {
            let old = state[key].take();
            assert!(idle_state(&state).is_err());
            state[key] = old;
        }
        state["queuedMessageCount"] = json!(1);
        assert!(idle_state(&state).is_err());
    }

    fn wait_idle(agent: &mut Agent, session: &mut Session) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            agent.poll(session).unwrap();
            if agent.ensure_fork_ready(&session.id).is_ok() {
                return;
            }
            assert!(Instant::now() < deadline, "OMP 没有空闲");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Run only against the repository's isolated localhost model profile.
    #[test]
    #[ignore = "requires verified official OMP and isolated loopback profile"]
    fn official_omp_native_fork_loopback() {
        let runtime = std::env::var("OMP_STUDIO_LOCAL_TEST_RUNTIME").unwrap();
        assert!(std::env::var_os("PI_CODING_AGENT_DIR").is_some());
        let root = tempfile::tempdir().unwrap();
        let mut old = Session {
            id: uuid::Uuid::new_v4().to_string(),
            project: root.path().canonicalize().unwrap(),
            model: "studio/test".into(),
            thinking: "off".into(),
            readonly: true,
            ..Default::default()
        };
        let mut agent = Agent::start(&runtime, &old).unwrap();
        wait_idle(&mut agent, &mut old);
        agent
            .send(json!({"type":"prompt","message":"Reply from loopback for native fork"}))
            .unwrap();
        wait_idle(&mut agent, &mut old);
        let source_path = PathBuf::from(&agent.state.session_file);
        let original = fs::read(&source_path).unwrap();
        let transcript = |bytes: &[u8]| -> Vec<V> {
            bytes
                .split(|b| *b == b'\n')
                .filter_map(|line| serde_json::from_slice::<V>(line).ok())
                .filter(|entry| entry["type"] == "message")
                .collect()
        };
        let fork = agent.fork_native(&old.id, &old.project).unwrap();
        assert_ne!(fork.id, old.id);
        assert!(fork.inherited_tokens > 0);
        assert_eq!(fs::read(&source_path).unwrap(), original);
        old.native_session_file = Some(fork.source_file.clone());
        let mut branch = crate::native_fork::branch_session(&old, fork);
        assert_eq!(branch.tokens, 0);
        assert_eq!(branch.cost, 0.);
        // Both persisted sessions can later be reopened independently.
        let mut original_agent = Agent::start(&runtime, &old).unwrap();
        wait_idle(&mut original_agent, &mut old);
        drop(original_agent);
        // Reconnecting the source may append OMP's own activation metadata.
        // Its existing transcript must remain unchanged, and the later child
        // turn must not touch the source file at all.
        let reopened = fs::read(&source_path).unwrap();
        assert_eq!(transcript(&reopened), transcript(&original));
        let mut branch_agent = Agent::start(&runtime, &branch).unwrap();
        wait_idle(&mut branch_agent, &mut branch);
        assert_eq!(branch.tokens, 0);
        branch_agent
            .send(json!({"type":"prompt","message":"Independent branch message"}))
            .unwrap();
        wait_idle(&mut branch_agent, &mut branch);
        assert!(branch.tokens > 0);
        assert_eq!(fs::read(&source_path).unwrap(), reopened);
    }
    #[test]
    #[ignore = "requires verified official OMP and isolated loopback profile"]
    fn official_omp_entry_fork_loopback() {
        let runtime = std::env::var("OMP_STUDIO_LOCAL_TEST_RUNTIME").unwrap();
        assert!(std::env::var_os("PI_CODING_AGENT_DIR").is_some());
        let root = tempfile::tempdir().unwrap();
        let mut old = Session {
            id: uuid::Uuid::new_v4().to_string(),
            project: root.path().canonicalize().unwrap(),
            model: "studio/test".into(),
            thinking: "off".into(),
            readonly: true,
            ..Default::default()
        };
        let mut agent = Agent::start(&runtime, &old).unwrap();
        wait_idle(&mut agent, &mut old);
        agent
            .send(json!({"type":"prompt","message":"PHASE5_EARLY_CONTEXT"}))
            .unwrap();
        wait_idle(&mut agent, &mut old);
        let path = PathBuf::from(&agent.state.session_file);
        let first = fs::read(&path).unwrap();
        let entries = |bytes: &[u8]| -> Vec<V> {
            bytes
                .split(|b| *b == b'\n')
                .filter_map(|line| serde_json::from_slice::<V>(line).ok())
                .filter(|entry| entry["type"] == "message")
                .collect()
        };
        let target = entries(&first)
            .into_iter()
            .find(|e| e["message"]["role"] == "assistant")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let first_tokens = old.tokens;
        assert!(first_tokens > 0);
        for number in 0..13 {
            agent
                .send(json!({"type":"prompt","message":format!("PHASE5_LATER_CONTEXT_{number}")}))
                .unwrap();
            wait_idle(&mut agent, &mut old);
        }
        let original = fs::read(&path).unwrap();
        assert!(old.tokens > first_tokens);
        let mut before: Option<String> = None;
        let mut leaf: Option<String> = None;
        let mut count = 0;
        let selection = loop {
            let page = agent
                .native_entry_page(&old.id, &old.project, before.as_deref(), leaf.as_deref())
                .unwrap();
            count += 1;
            if let Ok(selected) = page.selection(&target) {
                break selected;
            }
            leaf = Some(page.leaf_id);
            before = page.next_before;
            assert!(before.is_some(), "native target not found");
        };
        assert!(count > 1, "exercise actual before cursor pagination");
        let fork = agent
            .fork_native_at(&old.id, &old.project, Some(&selection))
            .unwrap();
        assert_eq!(fork.entry_id.as_deref(), Some(target.as_str()));
        assert_eq!(fork.inherited_tokens, first_tokens);
        assert_eq!(fs::read(&path).unwrap(), original);
        let child_messages = entries(&fs::read(&fork.native_file).unwrap());
        // OMP's partial-fork journal rewrite can add native metadata such
        // as errorId:0. Identity and visible transcript must be unchanged;
        // the actual fork verifier compares normalized RPC message digests.
        let transcript = |messages: Vec<V>| -> Vec<V> {
            messages
                .into_iter()
                .map(|entry| {
                    json!({
                        "id":entry["id"],"parentId":entry["parentId"],
                        "role":entry["message"]["role"],"content":entry["message"]["content"]
                    })
                })
                .collect()
        };
        assert_eq!(transcript(child_messages), transcript(entries(&first)));
        old.native_session_file = Some(fork.source_file.clone());
        let mut branch = crate::native_fork::branch_session(&old, fork);
        assert_eq!(branch.tokens, 0);
        let mut source_agent = Agent::start(&runtime, &old).unwrap();
        wait_idle(&mut source_agent, &mut old);
        drop(source_agent);
        let reopened = fs::read(&path).unwrap();
        assert_eq!(entries(&reopened), entries(&original));
        let mut child_agent = Agent::start(&runtime, &branch).unwrap();
        wait_idle(&mut child_agent, &mut branch);
        assert_eq!(branch.tokens, 0);
        child_agent
            .send(json!({"type":"prompt","message":"PHASE5_CHECK_PREFIX"}))
            .unwrap();
        wait_idle(&mut child_agent, &mut branch);
        assert!(
            branch
                .messages
                .iter()
                .any(|m| m.role == "OMP" && m.text.contains("Prefix preserved."))
        );
        assert!(branch.tokens > 0);
        assert_eq!(fs::read(&path).unwrap(), reopened);
    }
    #[test]
    #[ignore = "requires verified official OMP and isolated loopback profile"]
    fn official_omp_edit_branch_loopback() {
        let runtime = std::env::var("OMP_STUDIO_LOCAL_TEST_RUNTIME").unwrap();
        assert!(std::env::var_os("PI_CODING_AGENT_DIR").is_some());
        let root = tempfile::tempdir().unwrap();
        let mut old = Session {
            id: uuid::Uuid::new_v4().to_string(),
            project: root.path().canonicalize().unwrap(),
            model: "studio/test".into(),
            thinking: "off".into(),
            readonly: true,
            draft: "keep source draft".into(),
            ..Default::default()
        };
        let mut agent = Agent::start(&runtime, &old).unwrap();
        wait_idle(&mut agent, &mut old);
        for prompt in ["PHASE6_PREFIX", "PHASE6_EDIT_TARGET", "PHASE6_LATER"] {
            agent
                .send(json!({"type":"prompt","message":prompt}))
                .unwrap();
            wait_idle(&mut agent, &mut old);
        }
        let source = PathBuf::from(&agent.state.session_file);
        let original = fs::read(&source).unwrap();
        let source_tokens = old.tokens;
        let page = agent
            .native_entry_page(&old.id, &old.project, None, None)
            .unwrap();
        let target = page
            .rows
            .iter()
            .find(|row| row.role == "user" && row.preview == "PHASE6_EDIT_TARGET")
            .unwrap();
        assert!(target.can_edit_text());
        let selection = page.selection(&target.id).unwrap();
        let (fork, draft) = agent
            .fork_native_edit(&old.id, &old.project, &selection)
            .unwrap();
        assert_eq!(draft, "PHASE6_EDIT_TARGET");
        assert!(fork.inherited_tokens > 0 && fork.inherited_tokens < source_tokens);
        assert_ne!(fork.id, old.id);
        assert_eq!(fs::read(&source).unwrap(), original);
        let mut branch = crate::native_fork::branch_session(&old, fork);
        branch.draft = draft;
        assert_eq!(old.draft, "keep source draft");
        assert_eq!(old.tokens, source_tokens);
        assert_eq!(branch.tokens, 0);
        let mut next = Agent::start(&runtime, &branch).unwrap();
        wait_idle(&mut next, &mut branch);
        assert_eq!(branch.tokens, 0);
        assert_eq!(next.state.session_id, branch.id);
        // This explicit test send uses only the local deterministic server.
        // The fixture verifies the selected and later request are not in
        // provider context and the prefix and replacement appear exactly once.
        next.send(json!({"type":"prompt","message":"PHASE6_EDITED_REQUEST"}))
            .unwrap();
        wait_idle(&mut next, &mut branch);
        assert!(
            branch
                .messages
                .iter()
                .any(|m| m.role == "OMP" && m.text.contains("Edit prefix verified."))
        );
        assert!(branch.tokens > 0);
        assert_eq!(fs::read(&source).unwrap(), original);
    }
}
