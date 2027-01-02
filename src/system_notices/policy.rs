//! Local notification admission: private session identity stays on the GUI
//! thread. The native worker receives only a fixed, neutral Kind.
use crate::background_notices::Kind;
#[cfg(any(windows, test))]
use crate::background_notices::Notice;
use std::collections::HashMap;
#[cfg(any(windows, test))]
use std::time::{Duration, Instant};

// A selected chat is still background when no window of this application
// is globally foreground. An active exact-session popout counts as viewing.
pub(crate) fn is_background_view<T: Copy + Eq>(
    active: Option<T>,
    main: T,
    showing_in_main: bool,
    popout: Option<T>,
) -> bool {
    !active.is_some_and(|window| (window == main && showing_in_main) || popout == Some(window))
}

const CAP: usize = 16;
#[cfg(any(windows, test))]
const INTERVAL: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pending {
    index: usize,
    id: String,
    kind: Kind,
}
#[derive(Default)]
pub(super) struct Policy {
    waiting: HashMap<usize, String>,
    pending: Vec<Pending>,
    #[cfg(any(windows, test))]
    last: Option<Instant>,
}
impl Policy {
    pub fn observe(&mut self, index: usize, id: &str, kind: Kind, eligible: bool) {
        // Pending approval may be reinserted after in-app capacity eviction.
        // Until that actual request is resolved, don't emit a second alert.
        if kind == Kind::NeedsInput {
            if self.waiting.get(&index).is_some_and(|seen| seen == id) {
                return;
            }
            self.waiting.insert(index, id.to_owned());
        }
        if !eligible {
            return;
        }
        self.pending
            .retain(|p| !(p.index == index && p.id == id && p.kind == kind));
        self.pending.push(Pending {
            index,
            id: id.into(),
            kind,
        });
        if self.pending.len() > CAP {
            let oldest = self
                .pending
                .iter()
                .position(|p| p.kind != Kind::NeedsInput)
                .unwrap_or(0);
            self.pending.remove(oldest);
        }
    }
    pub fn resolved_input(&mut self, index: usize, id: &str) {
        if self.waiting.get(&index).is_some_and(|seen| seen == id) {
            self.waiting.remove(&index);
        }
        self.pending
            .retain(|p| !(p.index == index && p.id == id && p.kind == Kind::NeedsInput));
    }
    pub fn prune_waiting(&mut self, mut valid: impl FnMut(usize, &str) -> bool) {
        self.waiting.retain(|i, id| valid(*i, id));
    }
    pub fn clear_pending(&mut self) {
        self.pending.clear();
        #[cfg(any(windows, test))]
        {
            self.last = None;
        }
    }
    #[cfg(any(windows, test))]
    pub fn next(
        &mut self,
        now: Instant,
        rows: &[Notice],
        mut background: impl FnMut(usize, &str) -> bool,
    ) -> Option<Kind> {
        // Do not queue stale notices once the row was resolved/read/evicted,
        // or when the user is already looking at that exact native session.
        self.pending.retain(|p| {
            background(p.index, &p.id)
                && rows
                    .iter()
                    .any(|r| r.index == p.index && r.id == p.id && r.kind == p.kind)
        });
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < INTERVAL)
        {
            return None;
        }
        // At most one OS banner per interval. Pending approvals take priority;
        // all notices (including coalesced cases) remain available in-app.
        let kind = self
            .pending
            .iter()
            .map(|p| p.kind)
            .max_by_key(|kind| match kind {
                Kind::NeedsInput => 3,
                Kind::Interrupted => 2,
                Kind::Completed => 1,
            })?;
        self.pending.clear();
        self.last = Some(now);
        Some(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background_notices::Notices;
    #[test]
    fn background_notices_coalesce_prioritize_and_do_not_replay_when_disabled() {
        let mut rows = Notices::default();
        let mut policy = Policy::default();
        let now = Instant::now();
        assert!(rows.push(1, "a", "private title", Kind::NeedsInput));
        policy.observe(1, "a", Kind::NeedsInput, false);
        assert!(policy.next(now, rows.rows(), |_, _| true).is_none());
        policy.observe(1, "a", Kind::NeedsInput, true);
        assert!(policy.next(now, rows.rows(), |_, _| true).is_none());
        // A later actual resolution and another request can alert normally.
        rows.resolved_input("a");
        policy.resolved_input(1, "a");
        assert!(rows.push(1, "a", "private", Kind::NeedsInput));
        policy.observe(1, "a", Kind::NeedsInput, true);
        assert!(rows.push(2, "b", "secret", Kind::Completed));
        policy.observe(2, "b", Kind::Completed, true);
        assert_eq!(
            policy.next(now, rows.rows(), |_, _| true),
            Some(Kind::NeedsInput)
        );
        assert_eq!(policy.next(now + INTERVAL, rows.rows(), |_, _| true), None);
        // A subsequent real turn may refresh the coalesced in-app row.
        assert!(rows.push(2, "b", "next completion", Kind::Completed));
        policy.observe(2, "b", Kind::Completed, true);
        assert_eq!(
            policy.next(now + INTERVAL, rows.rows(), |_, _| true),
            Some(Kind::Completed)
        );
        // A new real notice during rate interval waits, then goes only if
        // still background. Clearing/read/foreground drop pending notices.
        assert!(rows.push(3, "c", "private", Kind::Interrupted));
        policy.observe(3, "c", Kind::Interrupted, true);
        assert_eq!(
            policy.next(
                now + INTERVAL + Duration::from_secs(1),
                rows.rows(),
                |_, _| true
            ),
            None
        );
        assert_eq!(
            policy.next(now + INTERVAL * 2, rows.rows(), |_, _| false),
            None
        );
        assert!(rows.push(4, "d", "private", Kind::Completed));
        policy.observe(4, "d", Kind::Completed, true);
        rows.read_session("d");
        assert_eq!(
            policy.next(now + INTERVAL * 2, rows.rows(), |_, _| true),
            None
        );
        assert!(rows.push(5, "e", "private", Kind::Completed));
        policy.observe(5, "e", Kind::Completed, true);
        policy.clear_pending(); // Opt-out drops queued hints.
        assert_eq!(
            policy.next(now + INTERVAL * 2, rows.rows(), |_, _| true),
            None
        );
    }
    #[test]
    fn minimized_current_chat_and_exact_popout_foreground() {
        assert!(is_background_view(None, 1u32, true, Some(2)));
        assert!(!is_background_view(Some(1), 1, true, Some(2)));
        assert!(is_background_view(Some(1), 1, false, Some(2)));
        assert!(!is_background_view(Some(2), 1, false, Some(2)));
        assert!(is_background_view(Some(3), 1, true, Some(2)));
    }
    #[test]
    fn approval_eviction_cannot_repeat_and_pending_is_bounded() {
        let mut notices = Notices::default();
        let mut policy = Policy::default();
        let now = Instant::now();
        for i in 0..35 {
            let id = i.to_string();
            notices.push(i, &id, "private", Kind::NeedsInput);
            policy.observe(i, &id, Kind::NeedsInput, true);
        }
        assert!(policy.pending.len() <= CAP);
        assert_eq!(
            policy.next(now, notices.rows(), |_, _| true),
            Some(Kind::NeedsInput)
        );
        // Reinsert an evicted yet unresolved request; should not re-alert.
        notices.push(0, "0", "private", Kind::NeedsInput);
        policy.observe(0, "0", Kind::NeedsInput, true);
        assert_eq!(
            policy.next(now + INTERVAL, notices.rows(), |_, _| true),
            None
        );
        policy.prune_waiting(|i, _| i != 0);
        notices.resolved_input("0");
        assert!(notices.push(0, "renamed-id", "private", Kind::NeedsInput));
        policy.observe(0, "renamed-id", Kind::NeedsInput, true);
        assert_eq!(
            policy.next(now + INTERVAL, notices.rows(), |_, _| true),
            Some(Kind::NeedsInput)
        );
    }
}
