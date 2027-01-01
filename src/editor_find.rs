//! Literal, Unicode-aware current-draft find/replace. All ranges are UTF-8 bytes
//! until the single GPUI EntityInputHandler edit boundary (UTF-16).
use anyhow::{Context as _, Result, ensure};
use gpui_component::input::Rope;
use regex::RegexBuilder;
use std::{cell::RefCell, ops::Range};

pub const MAX_DRAFT_BYTES: usize = 2_000_000;
const MAX_QUERY_BYTES: usize = 4096;
pub const MAX_QUOTE_BYTES: usize = 32_000;

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    pub case_sensitive: bool,
    cache: RefCell<Option<Cache>>,
}

struct Cache {
    text: Rope,
    query: String,
    case_sensitive: bool,
    ranges: Vec<Range<usize>>,
}

impl FindState {
    pub fn reset(&mut self) {
        self.open = false;
        self.cache.get_mut().take();
    }

    // Rope clones share storage. Avoid rebuilding the matcher on unrelated redraws.
    pub fn with_matches<T>(
        &self,
        text: &Rope,
        query: &str,
        f: impl FnOnce(&[Range<usize>]) -> T,
    ) -> Result<T> {
        let mut cache = self.cache.borrow_mut();
        if cache.as_ref().is_none_or(|c| {
            c.query != query || c.case_sensitive != self.case_sensitive || c.text != *text
        }) {
            ensure!(text.len() <= MAX_DRAFT_BYTES, "草稿超过 2 MB，请先缩小文件");
            *cache = Some(Cache {
                ranges: literal_matches(&text.to_string(), query, self.case_sensitive)?,
                text: text.clone(),
                query: query.to_owned(),
                case_sensitive: self.case_sensitive,
            });
        }
        Ok(f(&cache.as_ref().unwrap().ranges))
    }
}

pub fn literal_matches(text: &str, query: &str, case_sensitive: bool) -> Result<Vec<Range<usize>>> {
    if query.is_empty() {
        return Ok(vec![]);
    }
    ensure!(query.len() <= MAX_QUERY_BYTES, "查找词请小于 4 KB");
    let matcher = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!case_sensitive)
        .build()
        .context("无法查找该文本")?;
    Ok(matcher.find_iter(text).map(|m| m.range()).collect())
}

/// Current hit if the caret lies inside it, not merely somewhere on the same line.
pub fn current(ranges: &[Range<usize>], caret: usize) -> Option<usize> {
    let i = ranges.partition_point(|r| r.start <= caret);
    i.checked_sub(1).filter(|&i| ranges[i].contains(&caret))
}

pub fn step(ranges: &[Range<usize>], caret: usize, forward: bool) -> Option<usize> {
    if ranges.is_empty() {
        return None;
    }
    let i = if let Some(i) = current(ranges, caret) {
        if forward {
            (i + 1) % ranges.len()
        } else {
            (i + ranges.len() - 1) % ranges.len()
        }
    } else if forward {
        ranges.partition_point(|r| r.start < caret) % ranges.len()
    } else {
        ranges
            .partition_point(|r| r.start < caret)
            .checked_sub(1)
            .unwrap_or(ranges.len() - 1)
    };
    Some(i)
}

pub fn utf16_range(text: &str, range: Range<usize>) -> Result<Range<usize>> {
    ensure!(
        range.start <= range.end
            && range.end <= text.len()
            && text.is_char_boundary(range.start)
            && text.is_char_boundary(range.end),
        "无效文本范围"
    );
    let start = text[..range.start].encode_utf16().count();
    Ok(start..start + text[range].encode_utf16().count())
}

/// Build a bounded, literal edit (e.g. '$1' is not a regex substitution).
/// Compute resulting size before allocating, and keep all ranges non-overlapping.
pub fn replaced(text: &str, ranges: &[Range<usize>], replacement: &str) -> Result<String> {
    ensure!(!replacement.contains('\0'), "替换文字不能含 NUL");
    let mut size = text.len();
    let mut pos = 0;
    for r in ranges {
        ensure!(
            r.start >= pos
                && r.start < r.end
                && r.end <= text.len()
                && text.is_char_boundary(r.start)
                && text.is_char_boundary(r.end),
            "查找范围失效"
        );
        size = size
            .checked_sub(r.len())
            .and_then(|s| s.checked_add(replacement.len()))
            .context("替换后文件过大")?;
        pos = r.end;
    }
    ensure!(size <= MAX_DRAFT_BYTES, "替换后草稿超过 2 MB");
    let mut out = String::with_capacity(size);
    let mut pos = 0;
    for r in ranges {
        out.push_str(&text[pos..r.start]);
        out.push_str(replacement);
        pos = r.end;
    }
    out.push_str(&text[pos..]);
    Ok(out)
}

pub fn quote(
    path: &str,
    first_line: usize,
    last_line: usize,
    selected: &str,
    dirty: bool,
) -> Result<String> {
    ensure!(!selected.is_empty(), "请先在编辑器中选择代码");
    ensure!(
        selected.len() <= MAX_QUOTE_BYTES,
        "选区超过 32 KB，请缩小选区"
    );
    // Fence must be longer than any backtick run inside the exact user selection.
    let mut max_run = 0;
    let mut run = 0;
    for c in selected.chars() {
        if c == '`' {
            run += 1;
            max_run = max_run.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat((max_run + 1).max(3));
    let label = serde_json::to_string(path)?;
    let state = if dirty { "（未保存草稿）" } else { "" };
    Ok(format!(
        "文件 {label}，第 {first_line}–{last_line} 行{state}：\n{fence}\n{selected}\n{fence}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_unicode_case_and_navigation() {
        let text = "😀猫 Ä ä A a [a] 猫";
        let ranges = literal_matches(text, "ä", false).unwrap();
        assert_eq!(
            ranges.iter().map(|r| &text[r.clone()]).collect::<Vec<_>>(),
            ["Ä", "ä"]
        );
        assert_eq!(literal_matches(text, "ä", true).unwrap().len(), 1);
        assert_eq!(
            &text[literal_matches(text, "[a]", false).unwrap()[0].clone()],
            "[a]"
        );
        assert_eq!(step(&ranges, 0, true), Some(0));
        assert_eq!(step(&ranges, 0, false), Some(1));
        assert_eq!(step(&ranges, ranges[1].start, true), Some(0));
        assert_eq!(step(&ranges, ranges[0].start, false), Some(1));
        assert_eq!(current(&ranges, ranges[0].end), None);
        assert!(literal_matches(text, "", false).unwrap().is_empty());
    }
    #[test]
    fn replacement_preserves_unicode_and_is_literal() {
        let text = "😀猫 + 猫😀";
        let r = literal_matches(text, "猫", true).unwrap();
        assert_eq!(utf16_range(text, r[0].clone()).unwrap(), 2..3);
        assert_eq!(utf16_range(text, r[1].clone()).unwrap(), 6..7);
        assert_eq!(replaced(text, &r, "$1😀").unwrap(), "😀$1😀 + $1😀😀");
        assert_eq!(replaced(text, &r, "").unwrap(), "😀 + 😀");
        assert!(utf16_range(text, 1..4).is_err());
        assert!(replaced(text, &[1..3], "x").is_err());
        assert!(replaced(text, &r, &"x".repeat(MAX_DRAFT_BYTES)).is_err());
    }
    #[test]
    fn cache_rechecks_on_query_case_and_draft_switch() {
        let mut state = FindState::default();
        let mut a: Rope = "😀猫 Ä ä".into();
        let b: Rope = "猫猫".into();
        assert_eq!(state.with_matches(&a, "ä", |r| r.len()).unwrap(), 2);
        state.case_sensitive = true;
        assert_eq!(state.with_matches(&a, "ä", |r| r.len()).unwrap(), 1);
        assert_eq!(state.with_matches(&b, "猫", |r| r.len()).unwrap(), 2);
        assert_eq!(state.with_matches(&a, "猫", |r| r.len()).unwrap(), 1);
        a = "猫猫猫".into();
        assert_eq!(state.with_matches(&a, "猫", |r| r.len()).unwrap(), 3);
        state.reset();
        assert!(state.cache.borrow().is_none());
    }
    #[test]
    fn quote_contains_exact_selection_and_safe_fence() {
        let s = quote("a\n.rs", 2, 3, "猫😀\n```\n", true).unwrap();
        assert!(s.contains("a\\n.rs"));
        assert!(s.contains("未保存草稿"));
        assert!(s.contains("````\n猫😀\n```\n\n````"));
        assert!(quote("x", 1, 1, "", false).is_err());
        assert!(quote("x", 1, 1, &"a".repeat(MAX_QUOTE_BYTES + 1), false).is_err());
    }
}
