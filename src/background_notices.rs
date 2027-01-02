//! In-app, bounded background session notices. Never display tool arguments,
//! prompts, approval content or credentials; only a session label and state.
//! Optional native notifications are a separate, privacy-limited companion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Completed,
    NeedsInput,
    Interrupted,
}
impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Completed => "一轮任务已完成",
            Self::NeedsInput => "等待用户操作",
            Self::Interrupted => "会话中止或连接中断",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub index: usize,
    pub id: String,
    pub title: String,
    pub kind: Kind,
}
#[derive(Default)]
pub struct Notices {
    pub open: bool,
    rows: Vec<Notice>,
}
impl Notices {
    pub fn rows(&self) -> &[Notice] {
        &self.rows
    }
    pub fn push(&mut self, index: usize, id: &str, title: &str, kind: Kind) -> bool {
        // Coalesce repeated notices of a kind; do not flood the workbench.
        self.rows.retain(|n| !(n.id == id && n.kind == kind));
        let title: String = title
            .chars()
            .filter(|ch| !ch.is_control())
            .take(80)
            .collect();
        self.rows.insert(
            0,
            Notice {
                index,
                id: id.to_owned(),
                title,
                kind,
            },
        );
        if self.rows.len() > 16 {
            // Keep pending user actions ahead of finished turns under load.
            // If all sixteen are waiting, remain bounded; the sidebar still
            // reflects other sessions' native request state.
            let oldest_finished = self.rows.iter().rposition(|n| n.kind != Kind::NeedsInput);
            let oldest = oldest_finished.unwrap_or(self.rows.len() - 1);
            self.rows.remove(oldest);
        }
        // Only a retained in-app row may accompany a genuine state transition.
        // A subsequent real completed turn may refresh an existing row.
        self.rows.iter().any(|n| n.id == id && n.kind == kind)
    }
    pub fn resolved_input(&mut self, id: &str) {
        self.rows
            .retain(|n| n.id != id || n.kind != Kind::NeedsInput);
        self.close_if_empty();
    }
    pub fn read_session(&mut self, id: &str) {
        self.rows
            .retain(|n| n.id != id || n.kind == Kind::NeedsInput);
        self.close_if_empty();
    }
    pub fn prune(&mut self, mut valid: impl FnMut(&Notice) -> bool) {
        self.rows.retain(|n| valid(n));
        self.close_if_empty();
    }
    pub fn clear_finished(&mut self) {
        self.rows.retain(|n| n.kind == Kind::NeedsInput);
        self.close_if_empty();
    }
    fn close_if_empty(&mut self) {
        if self.rows.is_empty() {
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notices_are_bounded_coalesced_and_do_not_hide_pending_input() {
        let mut n = Notices::default();
        n.push(1, "a", "test\nname", Kind::Completed);
        n.push(1, "a", "test name", Kind::Completed);
        assert_eq!(n.rows().len(), 1);
        assert_eq!(n.rows()[0].title, "test name");
        n.push(1, "a", "test name", Kind::NeedsInput);
        n.read_session("a");
        assert_eq!(n.rows().len(), 1);
        assert_eq!(n.rows()[0].kind, Kind::NeedsInput);
        n.clear_finished();
        assert_eq!(n.rows().len(), 1);
        n.open = true;
        n.resolved_input("a");
        assert!(!n.open && n.rows().is_empty());
        n.push(100, "pending", "approval", Kind::NeedsInput);
        for i in 0..30 {
            n.push(i, &i.to_string(), "task", Kind::Completed);
        }
        assert_eq!(n.rows().len(), 16);
        assert_eq!(n.rows()[0].index, 29);
        assert!(n.rows().iter().any(|row| row.id == "pending"));
        n.prune(|item| item.index == 29);
        assert_eq!(n.rows().len(), 1);
    }
}
