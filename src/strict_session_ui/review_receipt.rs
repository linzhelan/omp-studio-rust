//! Read-only, process-memory-only review for the most recent exact native
//! edit that actually completed. This is not a rollback token, file snapshot,
//! or authority to write. Never serialize this type or include it in logs.
use super::{EditPreview, MAX_REVIEW_DISPLAY};
use zeroize::Zeroizing;

pub(super) struct Candidate {
    call_id: String,
    review: VerifiedReview,
}

pub(super) struct VerifiedReview {
    preview: EditPreview,
    json: Zeroizing<String>,
}

impl Candidate {
    // Called only after a successful explicit one-use approval submission.
    // Transfer the same full escaped JSON rendered in that approval.
    pub(super) fn new(call_id: String, preview: EditPreview, json: String) -> Option<Self> {
        let json = Zeroizing::new(json);
        if call_id.is_empty() || json.is_empty() || json.len() > MAX_REVIEW_DISPLAY {
            return None;
        }
        Some(Self {
            call_id,
            review: VerifiedReview { preview, json },
        })
    }

    // Consume once. The wire event is emitted only after verifying success
    // for that authorized native tool-call ID and exact predicted result.
    pub(super) fn confirm(self, call_id: &str, preview: &EditPreview) -> Option<VerifiedReview> {
        (self.call_id == call_id && self.review.preview == *preview).then_some(self.review)
    }
}

impl VerifiedReview {
    pub(super) fn preview(&self) -> &EditPreview {
        &self.preview
    }
    pub(super) fn json(&self) -> &str {
        &self.json
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn metadata() -> EditPreview {
        EditPreview {
            path: "src/a.rs".into(),
            before_sha256: "a".repeat(64),
            after_sha256: "b".repeat(64),
            before_bytes: 5,
            after_bytes: 6,
        }
    }
    const REVIEW: &str = r#"{"old_text":"old","new_text":"new!"}"#;

    #[test]
    fn exact_review_only_after_matching_native_call_and_result() {
        let p = metadata();
        let candidate = Candidate::new("call-1".into(), p.clone(), REVIEW.into()).unwrap();
        let verified = candidate.confirm("call-1", &p).unwrap();
        assert_eq!(verified.json(), REVIEW);
        assert!(verified.preview() == &p);
        let stale = Candidate::new("call-1".into(), p.clone(), REVIEW.into()).unwrap();
        assert!(stale.confirm("call-2", &p).is_none());
        let mismatch = Candidate::new("call-1".into(), p.clone(), REVIEW.into()).unwrap();
        let mut wrong = p;
        wrong.after_bytes += 1;
        assert!(mismatch.confirm("call-1", &wrong).is_none());
    }

    #[test]
    fn empty_and_oversized_review_are_not_retained() {
        let p = metadata();
        assert!(Candidate::new(String::new(), p.clone(), REVIEW.into()).is_none());
        assert!(Candidate::new("call-1".into(), p.clone(), String::new()).is_none());
        assert!(Candidate::new("call-1".into(), p, "x".repeat(MAX_REVIEW_DISPLAY + 1)).is_none());
    }
}
