//! A bounded index of snapshot *references* in existing messages. No snapshot
//! file, project file, prompt body, native journal, or file-system metadata is
//! opened by the index. Selecting a valid reference explicitly enters the
//! existing independently checked snapshot loader/review path.
use crate::data::Session;
use anyhow::{Context, Result, ensure};
use chrono::NaiveDateTime;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(super) const PAGE_SIZE: usize = 12;
const MAX_ROWS: usize = 512;
const MAX_MESSAGES_EXAMINED: usize = 50_000;
const MAX_SESSIONS_EXAMINED: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Reference {
    session_index: usize,
    session_id: String,
    history_revision: u64,
    pub(super) message_index: usize,
    snapshot_id: Option<String>,
    pub(super) title: String,
    pub(super) time: String,
    date: Option<NaiveDateTime>,
}
impl Reference {
    pub(super) fn valid_id(&self) -> bool {
        self.snapshot_id.is_some()
    }

    /// Bind a UI selection to the exact project, session ID, history revision
    /// and snapshot reference shown at the time of indexing. Session/message
    /// indices alone are never trusted: mutations or replacement require
    /// refreshing the history first.
    pub(super) fn resolve(&self, sessions: &[Session], project: &Path) -> Result<String> {
        let id = self.snapshot_id.as_ref().context("无效的快照引用")?;
        let session = sessions.get(self.session_index).context("会话记录已改变")?;
        ensure!(
            !session.deleted
                && session.project == project
                && session.id == self.session_id
                && session.messages.revision() == self.history_revision,
            "会话历史已改变，请刷新快照历史"
        );
        ensure!(
            session
                .messages
                .get(self.message_index)
                .and_then(|m| m.snapshot.as_ref())
                == Some(id),
            "快照引用已改变，请刷新快照历史"
        );
        Ok(id.clone())
    }
}

pub struct HistoryView {
    pub(super) project: PathBuf,
    pub(super) current_session: Option<usize>,
    pub(super) all_sessions: bool,
    pub(super) generation: Uuid,
    pub(super) page: usize,
    pub(super) rows: Vec<Reference>,
    pub(super) limited: bool,
}

fn display_text(value: &str, limit: usize) -> String {
    value
        .chars()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
fn eligible(session: &Session, project: &Path) -> bool {
    !session.deleted && session.project == project
}

impl HistoryView {
    pub(super) fn current_index(
        sessions: &[Session],
        project: &Path,
        current_session: Option<usize>,
    ) -> Option<usize> {
        current_session.filter(|&index| sessions.get(index).is_some_and(|s| eligible(s, project)))
    }

    pub(super) fn collect(
        sessions: &[Session],
        project: &Path,
        current_session: Option<usize>,
        all_sessions: bool,
    ) -> Self {
        let current_session = Self::current_index(sessions, project, current_session);
        let all_sessions = all_sessions || current_session.is_none();
        let mut view = Self {
            project: project.to_owned(),
            current_session,
            all_sessions,
            generation: Uuid::new_v4(),
            page: 0,
            rows: Vec::new(),
            limited: false,
        };
        let mut messages_examined = 0usize;
        // In session mode go straight to the selected index, even when
        // thousands of unrelated sessions precede it.
        let session_indices: Box<dyn Iterator<Item = usize>> = if all_sessions {
            Box::new((0..sessions.len()).rev())
        } else {
            Box::new(current_session.into_iter())
        };
        for (session_count, i) in session_indices.enumerate() {
            if session_count == MAX_SESSIONS_EXAMINED {
                view.limited = true;
                break;
            }
            let session = &sessions[i];
            if !eligible(session, project) {
                continue;
            }
            for (j, message) in session.messages.iter().enumerate().rev() {
                if messages_examined == MAX_MESSAGES_EXAMINED {
                    view.limited = true;
                    break;
                }
                messages_examined += 1;
                if let Some(id) = message.snapshot.as_deref() {
                    if view.rows.len() == MAX_ROWS {
                        view.limited = true;
                        break;
                    }
                    view.rows.push(Reference {
                        session_index: i,
                        session_id: if session.id.len() <= 128 {
                            session.id.clone()
                        } else {
                            String::new()
                        },
                        history_revision: session.messages.revision(),
                        message_index: j,
                        snapshot_id: (!session.id.is_empty() && session.id.len() <= 128)
                            .then(|| Uuid::parse_str(id).ok().map(|_| id.to_owned()))
                            .flatten(),
                        title: display_text(&session.title, 100),
                        time: display_text(&message.time, 32),
                        date: NaiveDateTime::parse_from_str(&message.time, "%Y-%m-%d %H:%M").ok(),
                    });
                }
            }
            if view.limited {
                break;
            }
        }
        // Dates are local timestamps to minute precision, not trusted runtime
        // ordering. Malformed dates sort last; stable in-history indices break ties.
        view.rows
            .sort_by_key(|r| std::cmp::Reverse((r.date, r.session_index, r.message_index)));
        view
    }

    pub(super) fn page_count(&self) -> usize {
        self.rows.len().div_ceil(PAGE_SIZE).max(1)
    }

    pub(super) fn visible(&self) -> impl Iterator<Item = &Reference> {
        self.rows.iter().skip(self.page * PAGE_SIZE).take(PAGE_SIZE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Message;
    use std::path::PathBuf;

    fn session(id: &str, project: &Path, count: usize) -> Session {
        let messages: Vec<_> = (0..count)
            .map(|index| Message {
                snapshot: Some(Uuid::new_v4().to_string()),
                text: "secret prompt not copied".into(),
                time: format!("2027-01-01 09:{:02}", index % 60),
                ..Default::default()
            })
            .collect();
        Session {
            id: id.into(),
            project: project.to_owned(),
            title: "Fixture\nname".into(),
            messages: messages.into(),
            ..Default::default()
        }
    }

    #[test]
    fn current_project_and_scope_filter_deleted_sessions_page_and_order() {
        let project = PathBuf::from("fixture");
        let other = PathBuf::from("other");
        let a = session("a", &project, 30);
        let b = session("b", &project, 15);
        let mut deleted = session("deleted", &project, 2);
        deleted.deleted = true;
        let sessions = [a, b, deleted, session("elsewhere", &other, 2)];
        let mut history = HistoryView::collect(&sessions, &project, Some(0), true);
        assert_eq!(history.rows.len(), 45);
        assert_eq!(history.page_count(), 4);
        let first: Vec<_> = history
            .visible()
            .map(|r| r.resolve(&sessions, &project).unwrap())
            .collect();
        assert_eq!(first.len(), PAGE_SIZE);
        assert_eq!(history.rows[0].message_index, 29);
        assert_eq!(history.rows[0].title, "Fixture name");
        assert!(!format!("{:?}", history.rows).contains("secret prompt"));
        history.page = 3;
        let last: Vec<_> = history
            .visible()
            .map(|r| r.resolve(&sessions, &project).unwrap())
            .collect();
        assert_eq!(last.len(), 9);
        assert!(last.iter().all(|r| !first.contains(r)));
        let local = HistoryView::collect(&sessions, &project, Some(1), false);
        assert_eq!(local.rows.len(), 15);
        assert!(local.rows.iter().all(|r| r.session_id == "b"));
    }

    #[test]
    fn malformed_snapshot_is_not_openable_and_mutations_reject_stale_clicks() {
        let project = PathBuf::from("fixture");
        let mut sessions = vec![session("a", &project, 2)];
        sessions[0].messages[1].snapshot = Some("../credentials".into());
        let history = HistoryView::collect(&sessions, &project, Some(0), true);
        let invalid = &history.rows[0];
        assert!(!invalid.valid_id());
        assert!(invalid.resolve(&sessions, &project).is_err());
        assert!(!format!("{invalid:?}").contains("../credentials"));
        let reference = &history.rows[1];
        assert!(reference.resolve(&sessions, &project).is_ok());
        assert!(reference.resolve(&sessions, Path::new("other")).is_err());
        sessions[0].messages[0].text = "changed history".into();
        assert!(reference.resolve(&sessions, &project).is_err());
        let fresh = HistoryView::collect(&sessions, &project, Some(0), true);
        sessions[0].id = "replacement-session".into();
        assert!(fresh.rows[1].resolve(&sessions, &project).is_err());
    }

    #[test]
    fn collection_limit_is_disclosed_and_current_session_is_still_directly_accessible() {
        let p = PathBuf::from("fixture");
        let mut sessions = vec![session("old", &p, 1)];
        sessions.extend((0..MAX_SESSIONS_EXAMINED).map(|_| Session::default()));
        let limited = HistoryView::collect(&sessions, &p, Some(0), true);
        assert!(limited.limited);
        assert!(limited.rows.is_empty());
        assert_eq!(
            HistoryView::collect(&sessions, &p, Some(0), false)
                .rows
                .len(),
            1
        );
        let sessions = [session("many", &p, MAX_ROWS + 1)];
        let limited = HistoryView::collect(&sessions, &p, Some(0), true);
        assert!(limited.limited && limited.rows.len() == MAX_ROWS);
    }
}
