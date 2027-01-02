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
    /// Borrow the exact JSON string tokens already reviewed (quotes included).
    /// Never decode into raw control characters or create another retained copy.
    /// The native contract emits exactly four ordered fields. If that display
    /// contract changes, keep the original full JSON, not a guessed comparison.
    pub(super) fn fragment_views(&self) -> Option<(&str, &str)> {
        fragments(&self.json)
    }
}

// Scan one printable ASCII JSON string token. The originating display
// contract escapes spaces, controls and every non-ASCII scalar; preserve those
// bytes verbatim including escaped quotes, backslashes and surrogate pairs.
fn string_token(input: &str) -> Option<(&str, &str)> {
    let bytes = input.as_bytes();
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some((&input[..=i], &input[i + 1..])),
            b'\\' => {
                i += 1;
                match *bytes.get(i)? {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {}
                    b'u' => {
                        let digits = bytes.get(i + 1..i + 5)?;
                        if !digits.iter().all(u8::is_ascii_hexdigit) {
                            return None;
                        }
                        i += 4;
                    }
                    _ => return None,
                }
            }
            b'!'..=b'~' => {}
            _ => return None,
        }
        i += 1;
    }
    None
}
fn fragments(json: &str) -> Option<(&str, &str)> {
    if json.len() > MAX_REVIEW_DISPLAY {
        return None;
    }
    let (_, rest) = string_token(json.strip_prefix(r#"{"path":"#)?)?;
    let (_, rest) = string_token(rest.strip_prefix(r#","expected_sha256":"#)?)?;
    let (old, rest) = string_token(rest.strip_prefix(r#","old_text":"#)?)?;
    let (new, rest) = string_token(rest.strip_prefix(r#","new_text":"#)?)?;
    (old != "\"\"" && rest == "}").then_some((old, new))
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
    fn fragment_comparison_borrows_exact_tokens_without_decoding() {
        let review = r#"{"path":"a.rs","expected_sha256":"sha","old_text":"a\u0020\"new_text\"\r\n\ud83d\ude00","new_text":"\\\u200b"}"#;
        let p = metadata();
        let receipt = Candidate::new("call".into(), p.clone(), review.into())
            .unwrap()
            .confirm("call", &p)
            .unwrap();
        let (old, new) = receipt.fragment_views().unwrap();
        assert_eq!(old, r#""a\u0020\"new_text\"\r\n\ud83d\ude00""#);
        assert_eq!(new, r#""\\\u200b""#);
        assert!(receipt.json().contains(old) && receipt.json().contains(new));
        assert_eq!(
            fragments(r#"{"path":"a","expected_sha256":"b","old_text":"x","new_text":""}"#),
            Some(("\"x\"", "\"\""))
        );
    }

    #[test]
    fn fragment_comparison_never_guesses_noncanonical_or_invalid_tokens() {
        for invalid in [
            r#"{"old_text":"x","new_text":"y"}"#,
            r#"{"path":"a","expected_sha256":"b","old_text":"x","new_text":"y","extra":"z"}"#,
            r#"{"path":"a","expected_sha256":"b","old_text":"x y","new_text":"y"}"#,
            r#"{"path":"a","expected_sha256":"b","old_text":"x\q","new_text":"y"}"#,
            r#"{"path":"a","expected_sha256":"b","old_text":"x","new_text":"\uZZZZ"}"#,
            r#"{"path":"a","expected_sha256":"b","old_text":"","new_text":"y"}"#,
        ] {
            assert!(fragments(invalid).is_none());
        }
    }

    #[test]
    fn empty_and_oversized_review_are_not_retained() {
        let p = metadata();
        assert!(Candidate::new(String::new(), p.clone(), REVIEW.into()).is_none());
        assert!(Candidate::new("call-1".into(), p.clone(), String::new()).is_none());
        assert!(Candidate::new("call-1".into(), p, "x".repeat(MAX_REVIEW_DISPLAY + 1)).is_none());
    }
}
