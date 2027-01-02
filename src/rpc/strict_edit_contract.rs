//! Phase16 exact literal edit host contract. This is not a generic patch API.
//! The production v2 pin is unchanged. A v3 session separately negotiates the
//! exact tool surface and may predict an edit only from an approved native
//! UTF-8 read receipt, never a speculative local file read.
use super::super::{Failure, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const MAX_FILE: usize = 1024 * 1024;
const MAX_FRAGMENT: usize = 2048;
const MAX_NATIVE_REVIEW: usize = 8192;
const PREFIX: &str = "Approve one exact literal edit (JSON, full escaped text):\n";

fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn native_escape(json: &str) -> String {
    let mut out = String::new();
    for c in json.chars() {
        if matches!(c, '\u{7f}'..='\u{9f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        {
            out.push_str(&format!("\\u{:04x}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}
/// JSON-only reversible view: ASCII printable characters except spaces are
/// literal. All Unicode scalar values and spaces are shown as JSON escapes,
/// including UTF-16 surrogate pairs, so no bidi/zero-width glyph is hidden.
fn display_escape(json: &str) -> String {
    let mut out = String::new();
    for c in json.chars() {
        if c.is_ascii() && c != ' ' {
            out.push(c);
        } else {
            for u in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EditArgs {
    pub path: String,
    expected_sha256: String,
    old_text: String,
    new_text: String,
}
impl EditArgs {
    pub fn decode(args: &Value) -> Result<Self> {
        let value: Self = serde_json::from_value(args.clone()).map_err(|_| Failure::Protocol)?;
        if !valid_sha(&value.expected_sha256)
            || value.old_text.is_empty()
            || value.old_text == value.new_text
            || [&value.old_text, &value.new_text]
                .iter()
                .any(|s| s.len() > MAX_FRAGMENT || s.contains('\0'))
            || value.native_json()?.len() > MAX_NATIVE_REVIEW
        {
            return Err(Failure::Protocol);
        }
        Ok(value)
    }
    fn native_json(&self) -> Result<String> {
        serde_json::to_string(self)
            .map(|s| native_escape(&s))
            .map_err(|_| Failure::Protocol)
    }
    pub fn validate_title(&self, title: &Value) -> Result<()> {
        let want = format!("{PREFIX}{}", self.native_json()?);
        if title.as_str() != Some(want.as_str()) {
            return Err(Failure::Protocol);
        }
        Ok(())
    }
    pub fn review_json(&self) -> Result<String> {
        Ok(display_escape(&self.native_json()?))
    }
    pub fn expected_sha(&self) -> &str {
        &self.expected_sha256
    }
    /// Exact byte-level predicted result from the latest approved native
    /// read; never access the project file here or infer from model text.
    pub fn preview(&self, receipt: &ReadReceipt) -> Option<EditPreview> {
        if self.path != receipt.path || self.expected_sha256 != receipt.sha {
            return None;
        }
        let old = self.old_text.as_bytes();
        let mut at = receipt
            .text
            .as_bytes()
            .windows(old.len())
            .enumerate()
            .filter_map(|(i, w)| (w == old).then_some(i));
        let first = at.next()?;
        if at.next().is_some() {
            return None;
        }
        let size = receipt.text.len() - self.old_text.len() + self.new_text.len();
        if size > MAX_FILE {
            return None;
        }
        let mut next = Zeroizing::new(String::with_capacity(size));
        next.push_str(receipt.text.get(..first)?);
        next.push_str(&self.new_text);
        next.push_str(receipt.text.get(first + self.old_text.len()..)?);
        if receipt.text.starts_with('\u{feff}') != next.starts_with('\u{feff}')
            || line_style(&receipt.text) == 3
            || line_style(&receipt.text) != line_style(&next)
        {
            return None;
        }
        Some(EditPreview {
            path: self.path.clone(),
            before_sha256: receipt.sha.clone(),
            after_sha256: hash(&next),
            before_bytes: receipt.text.len(),
            after_bytes: next.len(),
        })
    }
}
// 0 none, 1 LF, 2 CRLF, 3 mixed/lone CR.
fn line_style(text: &str) -> u8 {
    let mut style = 0;
    let mut chars = text.bytes().peekable();
    while let Some(c) = chars.next() {
        let s = match c {
            b'\r' if chars.next_if_eq(&b'\n').is_some() => 2,
            b'\r' => return 3,
            b'\n' => 1,
            _ => continue,
        };
        if style != 0 && style != s {
            return 3;
        }
        style = s;
    }
    style
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadEnvelope {
    format: String,
    encoding: String,
    sha256: String,
    text: String,
}
fn content_text(result: &Value) -> Result<&str> {
    let rows = result["content"].as_array().ok_or(Failure::Protocol)?;
    if rows.len() != 1 || rows[0]["type"] != "text" {
        return Err(Failure::Protocol);
    }
    rows[0]["text"].as_str().ok_or(Failure::Protocol)
}
pub(super) struct ReadReceipt {
    path: String,
    sha: String,
    text: Zeroizing<String>,
}
impl ReadReceipt {
    pub fn from_result(path: &str, result: &Value) -> Result<Self> {
        let raw = content_text(result)?;
        if raw.len() > 6 * MAX_FILE + 512 {
            return Err(Failure::Protocol);
        }
        let read: ReadEnvelope = serde_json::from_str(raw).map_err(|_| Failure::Protocol)?;
        let text = Zeroizing::new(read.text);
        if read.format != "studio-strict-utf8-read-v1"
            || read.encoding != "utf-8"
            || text.len() > MAX_FILE
            || text.contains('\0')
            || !valid_sha(&read.sha256)
            || hash(&text) != read.sha256
        {
            return Err(Failure::Protocol);
        }
        Ok(Self {
            path: path.to_owned(),
            sha: read.sha256,
            text,
        })
    }
}
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EditPreview {
    pub path: String,
    pub before_sha256: String,
    pub after_sha256: String,
    pub before_bytes: usize,
    pub after_bytes: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NativeResult {
    format: String,
    path: String,
    before_sha256: String,
    after_sha256: String,
    before_bytes: usize,
    after_bytes: usize,
}
impl EditPreview {
    pub fn validate_result(&self, result: &Value) -> Result<()> {
        let content = content_text(result)?;
        if content.len() > 2048 {
            return Err(Failure::Protocol);
        }
        for native in [
            serde_json::from_str::<NativeResult>(content),
            serde_json::from_value::<NativeResult>(result["details"].clone()),
        ] {
            let native = native.map_err(|_| Failure::Protocol)?;
            if native.format != "studio-strict-literal-edit-v1"
                || native.path != self.path
                || native.before_sha256 != self.before_sha256
                || native.after_sha256 != self.after_sha256
                || native.before_bytes != self.before_bytes
                || native.after_bytes != self.after_bytes
            {
                return Err(Failure::Protocol);
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn args(before: &str, old: &str, new: &str) -> EditArgs {
        EditArgs::decode(&json!({"path":"source.txt","expected_sha256":hash(before),"old_text":old,"new_text":new})).unwrap()
    }
    fn receipt(before: &str) -> ReadReceipt {
        ReadReceipt::from_result("source.txt", &json!({"content":[{"type":"text","text":json!({"format":"studio-strict-utf8-read-v1","encoding":"utf-8","sha256":hash(before),"text":before}).to_string()}]})).unwrap()
    }
    #[test]
    fn exact_edit_full_json_title_and_prediction_preserve_bom_crlf_unicode() {
        let before = "\u{feff}hello 世界\r\nnext\r\n";
        let a = args(before, "hello 世界", "new \u{202e}🙂");
        let r = receipt(before);
        let p = a.preview(&r).unwrap();
        assert_eq!(p.after_sha256, hash("\u{feff}new \u{202e}🙂\r\nnext\r\n"));
        let title = format!("{PREFIX}{}", a.native_json().unwrap());
        assert!(a.validate_title(&json!(title)).is_ok());
        assert!(a.validate_title(&json!("partial")).is_err());
        let display = a.review_json().unwrap();
        assert!(display.is_ascii());
        assert!(display.contains("\\u202e"));
        assert!(display.contains("\\ud83d\\ude42"));
        assert!(display.contains("\\u0020"));
        assert!(serde_json::from_str::<EditArgs>(&display).ok().as_ref() == Some(&a));
        let expected = json!({"format":"studio-strict-literal-edit-v1","path":p.path,"beforeSha256":p.before_sha256,"afterSha256":p.after_sha256,"beforeBytes":p.before_bytes,"afterBytes":p.after_bytes});
        let mut end =
            json!({"content":[{"type":"text","text":expected.to_string()}],"details":expected});
        assert!(p.validate_result(&end).is_ok());
        end["details"]["afterBytes"] = json!(0);
        assert!(p.validate_result(&end).is_err());
    }
    #[test]
    fn exact_edit_requires_verified_read_and_single_nonoverlap_match() {
        let a = args("aaa", "aa", "z");
        assert!(a.preview(&receipt("aaa")).is_none());
        let a = args("a\r\nb", "b", "c\n");
        assert!(a.preview(&receipt("a\r\nb")).is_none());
        let a = args("\u{feff}x", "\u{feff}", "");
        assert!(a.preview(&receipt("\u{feff}x")).is_none());
        let a = args("hello", "hello", "world");
        assert!(a.preview(&receipt("stale")).is_none());
        assert!(
            ReadReceipt::from_result(
                "source.txt",
                &json!({"content":[{"type":"text","text":"unverified"}]})
            )
            .is_err()
        );
        assert!(EditArgs::decode(&json!({"path":"source.txt","expected_sha256":hash("x"),"old_text":"x","new_text":"y","extra":true})).is_err());
    }
}
