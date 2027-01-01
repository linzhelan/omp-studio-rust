//! GUI-side exclusive ownership and bookkeeping for a verified OMP fork.
use super::*;

pub(crate) fn branch_session(source: &data::Session, fork: rpc::VerifiedFork) -> data::Session {
    let parent = source.id.clone();
    let title: String = source.title.chars().take(100).collect();
    let entry_id = fork.entry_id.clone();
    let mut branch = data::Session {
        id: fork.id,
        project: source.project.clone(),
        title: format!(
            "{title} · {}",
            if entry_id.is_some() {
                "节点分支"
            } else {
                "分支"
            }
        ),
        created: data::now(),
        updated: data::now(),
        readonly: source.readonly,
        follow_runtime_approval: source.follow_runtime_approval,
        model: fork.model,
        thinking: fork.thinking,
        native_session_file: Some(fork.native_file.clone()),
        fork_origin: Some(data::ForkOrigin {
            parent_id: parent,
            native_file: fork.native_file,
            inherited_tokens: fork.inherited_tokens,
            inherited_cost: fork.inherited_cost,
            recorded_tokens: 0,
            recorded_cost: 0.,
            entry_id: fork.entry_id,
            parent_reference: fork.parent_reference,
        }),
        ..Default::default()
    };
    if let Some(id) = entry_id {
        branch.add("通知",format!("已从 {title} 的原生消息节点 {id} 创建 OMP 分支。OMP 保留该节点及其原生祖先，不重放后续消息；必要工具结果可随同保留。Studio 从分支点记录新消息和费用；原会话历史、草稿、快照保持独立。"));
    } else {
        branch.add("通知",format!("已创建原生 OMP 分支，来源：{title}。OMP 已保留原会话上下文；Studio 从这个分支点记录新消息，旧消息、快照、草稿和费用仍在原会话中。可通过会话菜单查看来源。"));
    }
    branch
}

impl Studio {
    pub fn start_native_fork(&mut self, i: usize) -> Result<()> {
        self.start_native_fork_at(i, None)
    }
    pub(crate) fn start_native_fork_at(
        &mut self,
        i: usize,
        selection: Option<rpc::EntrySelection>,
    ) -> Result<()> {
        ensure!(self.save_enabled, "历史记录只读，不能创建分支");
        self.ensure_idle_session(i)?;
        let source = self.store.sessions.get(i).context("找不到原会话")?;
        ensure!(!source.deleted && !source.archived, "会话已删除或归档");
        ensure!(
            self.attachments.get(&i).is_none_or(Vec::is_empty),
            "请先移除或发送待发送附件"
        );
        ensure!(
            !self.pending_snapshots.contains_key(&i) && !self.finishing_snapshots.contains_key(&i),
            "请先等待任务快照完全结束"
        );
        let id = source.id.clone();
        let project = source.project.clone();
        ensure!(
            !self
                .store
                .sessions
                .iter()
                .enumerate()
                .any(|(j, s)| j != i && !s.deleted && s.id == id),
            "发现重复的本地会话 ID，不能安全分支"
        );
        ensure!(
            !self.project_io_busy(&project),
            "请等待该项目的其他操作完成"
        );
        if !self.agents.contains_key(&i) {
            ensure!(selection.is_none(), "原生连接已关闭，请重新连接和选择节点");
            // This click only connects. No automatic fork after startup: the
            // next click rechecks pending requests, queue and actual journal.
            self.agent(i)?;
            self.info("正在连接原生 OMP；连接就绪后再次点击创建分支");
            return Ok(());
        }
        self.agents
            .get(&i)
            .context("OMP 连接已关闭")?
            .ensure_fork_ready(&id)?;
        let ticket = self.begin_project_io(&project, "原生会话分支")?;
        self.forking_sessions.insert(i);
        // The worker owns the exact already-connected process. Never spawn
        // a second Agent with either native UUID while the transition runs.
        let agent = self.agents.remove(&i).expect("fork agent already verified");
        self.session_menu = None;
        self.info("正在创建并核验原生会话分支；原对话草稿与历史保留");
        self.job(
            move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    agent.fork_native_at(&id, &project, selection.as_ref())
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("原生分支结果未知，未创建本地分支")));
                Ok((i, id, project, ticket, result))
            },
            |s, (i, id, project, ticket, result)| {
                // Agent and its input/output have been dropped/reaped already.
                s.end_project_io(&project, ticket);
                s.forking_sessions.remove(&i);
                let Some(source) = s
                    .store
                    .sessions
                    .get(i)
                    .filter(|old| !old.deleted && old.id == id && old.project == project)
                else {
                    s.report(Err(anyhow::anyhow!(
                        "分支期间原会话记录已改变；请核对 OMP 原生历史"
                    )));
                    return;
                };
                match result {
                    Ok(fork) => {
                        if s.store.sessions.iter().any(|item| item.id == fork.id) {
                            s.report(Err(anyhow::anyhow!("新原生 ID 与本地历史冲突，未注册分支")));
                            return;
                        }
                        let source_file = fork.source_file.clone();
                        let branch = branch_session(source, fork);
                        s.store.sessions[i].native_session_file = Some(source_file);
                        let title = branch.title.clone();
                        s.store.sessions.push(branch);
                        s.dirty = true;
                        s.usage_stale = true;
                        s.info(format!(
                            "原生分支已确认：{title}。请在会话列表打开；原会话可重新连接。"
                        ));
                        s.save();
                    }
                    Err(error) => s.report(Err(error)),
                }
            },
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::branch_session;
    use crate::{data, rpc};
    use std::path::PathBuf;
    #[test]
    fn new_branch_keeps_source_and_starts_new_drafts_and_usage() {
        let mut original = data::Session {
            id: uuid::Uuid::new_v4().to_string(),
            title: "原会话".into(),
            draft: "未发送的草稿".into(),
            popout_draft: "窗口草稿".into(),
            tokens: 500,
            cost: 0.3,
            ..Default::default()
        };
        original.add("你", "原始消息");
        let id = uuid::Uuid::new_v4().to_string();
        let mut branch = branch_session(
            &original,
            rpc::VerifiedFork {
                id: id.clone(),
                native_file: PathBuf::from("native.jsonl"),
                source_file: PathBuf::from("parent.jsonl"),
                inherited_tokens: 500,
                inherited_cost: 0.3,
                model: "studio/test".into(),
                thinking: "off".into(),
                entry_id: None,
                parent_reference: None,
            },
        );
        assert_eq!(branch.id, id);
        assert_eq!(branch.fork_origin.as_ref().unwrap().parent_id, original.id);
        assert!(branch.draft.is_empty() && branch.popout_draft.is_empty());
        assert_eq!(branch.tokens, 0);
        assert_eq!(branch.cost, 0.);
        assert_eq!(branch.messages.len(), 1);
        assert_eq!(original.draft, "未发送的草稿");
        assert_eq!(original.tokens, 500);
        branch.apply_runtime_usage(Some(500), Some(0.3));
        assert_eq!(branch.tokens, 0);
        branch.apply_runtime_usage(Some(550), Some(0.4));
        branch.record_runtime_usage(50, Some(0.1));
        assert_eq!(branch.tokens, 50);
        branch.apply_runtime_usage(Some(100), Some(0.01));
        assert_eq!(branch.tokens, 50);
        assert!((branch.cost - 0.1).abs() < 1e-8);
        let usage =
            data::UsageSummary::collect(&[original, branch], chrono::Local::now().date_naive(), 7);
        assert_eq!(usage.session_tokens, 550);
        assert_eq!(usage.period.prompts, 1);
    }
}
