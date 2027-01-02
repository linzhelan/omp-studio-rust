//! Read-only presentation of real Git unified hunks. The line numbers come from
//! hunk coordinates, never from comparing unrelated lines at equal indexes.
use std::collections::VecDeque;

const MAX_CELL_CHARS: usize = 512;
const MAX_SPLIT_ROWS: usize = 1600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Context,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLine {
    pub number: usize,
    pub text: String,
    pub mark: Mark,
    pub no_newline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffRow {
    Hunk(String),
    Pair {
        old: Option<CodeLine>,
        new: Option<CodeLine>,
    },
    Notice(String),
}

pub struct DiffPreview {
    pub unified: String,
    pub rows: Vec<DiffRow>,
    pub aligned: bool,
    pub first_new_line: Option<usize>,
    unified_new_lines: Vec<Option<usize>>,
}

#[derive(Clone, Copy)]
struct Range {
    next: usize,
    left: usize,
}
impl Range {
    fn parse(field: &str, prefix: char) -> Result<Self, &'static str> {
        let field = field.strip_prefix(prefix).ok_or("差异区段缺少范围")?;
        let (start, count) = field.split_once(',').unwrap_or((field, "1"));
        let next: usize = start.parse().map_err(|_| "差异区段行号无效")?;
        let left: usize = count.parse().map_err(|_| "差异区段行数无效")?;
        if next == 0 && left != 0 {
            return Err("差异区段行号不能为零");
        }
        Ok(Self { next, left })
    }
    fn take(&mut self, text: &str, mark: Mark) -> Result<CodeLine, &'static str> {
        if self.left == 0 {
            return Err("差异行超过 Git 区段范围");
        }
        let number = self.next;
        self.next = self.next.checked_add(1).ok_or("差异行号过大")?;
        self.left -= 1;
        Ok(CodeLine {
            number,
            text: text.to_owned(),
            mark,
            no_newline: false,
        })
    }
}

struct Hunk {
    old: Range,
    new: Range,
}
impl Hunk {
    fn parse(header: &str) -> Result<Self, &'static str> {
        let mut words = header.split_whitespace();
        if words.next() != Some("@@") {
            return Err("差异区段标记无效");
        }
        let old = Range::parse(words.next().ok_or("缺少旧范围")?, '-')?;
        let new = Range::parse(words.next().ok_or("缺少新范围")?, '+')?;
        if words.next() != Some("@@") {
            return Err("差异区段标记不完整");
        }
        Ok(Self { old, new })
    }
    fn complete(&self) -> bool {
        self.old.left == 0 && self.new.left == 0
    }
}

#[derive(Clone, Copy)]
enum Last {
    Old,
    New,
    Context,
    None,
}

fn flush_block(
    rows: &mut Vec<DiffRow>,
    old: &mut VecDeque<CodeLine>,
    new: &mut VecDeque<CodeLine>,
) {
    // Git identifies a changed block, not a semantic pairing of the individual
    // replacement lines. Pair the ordered removed/added rows in that block;
    // unmatched lines are represented by genuinely empty cells.
    while !old.is_empty() || !new.is_empty() {
        rows.push(DiffRow::Pair {
            old: old.pop_front(),
            new: new.pop_front(),
        });
    }
}

fn aligned_rows(unified: &str) -> Result<(Vec<DiffRow>, Vec<Option<usize>>), &'static str> {
    let mut rows = Vec::new();
    let mut unified_new_lines = Vec::new();
    let mut removed: VecDeque<CodeLine> = VecDeque::new();
    let mut added: VecDeque<CodeLine> = VecDeque::new();
    let mut hunk: Option<Hunk> = None;
    let mut last = Last::None;
    // split_terminator retains a CR in a CRLF content line. Display it with a
    // visible glyph rather than silently hiding line-ending differences.
    for line in unified.split_terminator('\n') {
        let mut new_number = None;
        if line.starts_with("@@") {
            if hunk.as_ref().is_some_and(|h| !h.complete()) {
                return Err("上一个差异区段不完整");
            }
            flush_block(&mut rows, &mut removed, &mut added);
            hunk = Some(Hunk::parse(line)?);
            rows.push(DiffRow::Hunk(line.to_owned()));
            last = Last::None;
        } else if line.starts_with("… 差异显示已截短") {
            flush_block(&mut rows, &mut removed, &mut added);
            rows.push(DiffRow::Notice(line.to_owned()));
            // The engine deliberately truncates the display, never the actual
            // snapshot. A partial final hunk is expected here.
            hunk = None;
            last = Last::None;
        } else if let Some(cursor) = hunk.as_mut() {
            if let Some(content) = line.strip_prefix(' ') {
                flush_block(&mut rows, &mut removed, &mut added);
                let old = cursor.old.take(content, Mark::Context)?;
                let new = cursor.new.take(content, Mark::Context)?;
                new_number = Some(new.number);
                rows.push(DiffRow::Pair {
                    old: Some(old),
                    new: Some(new),
                });
                last = Last::Context;
            } else if let Some(content) = line.strip_prefix('-') {
                // A new removal after an addition belongs to a new changed block
                // when no context line separates them.
                if !added.is_empty() {
                    flush_block(&mut rows, &mut removed, &mut added);
                }
                removed.push_back(cursor.old.take(content, Mark::Removed)?);
                last = Last::Old;
            } else if let Some(content) = line.strip_prefix('+') {
                let new = cursor.new.take(content, Mark::Added)?;
                new_number = Some(new.number);
                added.push_back(new);
                last = Last::New;
            } else if line.starts_with("\\ ") {
                // Git's no-newline notice refers to the preceding physical line,
                // not an extra line with its own number.
                match last {
                    Last::Old => {
                        removed.back_mut().ok_or("无对应的旧文件行")?.no_newline = true;
                    }
                    Last::New => {
                        added.back_mut().ok_or("无对应的新文件行")?.no_newline = true;
                    }
                    Last::Context => {
                        let Some(DiffRow::Pair { old, new }) = rows.last_mut() else {
                            return Err("无对应的上下文行");
                        };
                        if let Some(old) = old {
                            old.no_newline = true;
                        }
                        if let Some(new) = new {
                            new.no_newline = true;
                        }
                    }
                    Last::None => return Err("无对应的文件行"),
                }
            } else if cursor.complete() {
                flush_block(&mut rows, &mut removed, &mut added);
                rows.push(DiffRow::Notice(line.to_owned()));
                hunk = None;
                last = Last::None;
            } else {
                return Err("差异区段内出现未知行");
            }
        } else if !line.starts_with("--- ") && !line.starts_with("+++ ") && !line.is_empty() {
            // A mode-only, empty-file, or unavailable snapshot has no text hunk.
            rows.push(DiffRow::Notice(line.to_owned()));
        }
        unified_new_lines.push(new_number);
        if rows.len() + removed.len().max(added.len()) > MAX_SPLIT_ROWS {
            // Defense in depth: the upstream patch generator already imposes
            // a lower line/byte cap. Do not build an unbounded GPUI element list.
            return Err("对照区段超出显示限制");
        }
    }
    if hunk.as_ref().is_some_and(|h| !h.complete()) {
        return Err("差异区段结束前缺少行");
    }
    flush_block(&mut rows, &mut removed, &mut added);
    Ok((rows, unified_new_lines))
}

fn first_new_line(rows: &[DiffRow]) -> Option<usize> {
    let mut previous = None;
    for (i, row) in rows.iter().enumerate() {
        if let DiffRow::Pair { old, new } = row {
            if new.as_ref().is_some_and(|l| l.mark == Mark::Added) {
                return new.as_ref().map(|l| l.number);
            }
            if old.as_ref().is_some_and(|l| l.mark == Mark::Removed) {
                return new
                    .as_ref()
                    .map(|l| l.number)
                    .or_else(|| {
                        rows[i + 1..].iter().find_map(|r| match r {
                            DiffRow::Pair {
                                new: Some(line), ..
                            } => Some(line.number),
                            _ => None,
                        })
                    })
                    .or(previous);
            }
            if let Some(new) = new {
                previous = Some(new.number);
            }
        }
    }
    None
}

impl DiffPreview {
    /// Exact 1-based new-side coordinate; metadata, deleted rows, and
    /// structurally invalid patches never have an editor target.
    pub fn new_line_at(&self, split: bool, index: usize) -> Option<usize> {
        if split {
            match self.rows.get(index)? {
                DiffRow::Pair {
                    new: Some(line), ..
                } => Some(line.number),
                _ => None,
            }
        } else {
            self.unified_new_lines.get(index).copied().flatten()
        }
    }

    pub fn new(unified: String) -> Self {
        match aligned_rows(&unified) {
            Ok((rows, unified_new_lines)) => {
                let first_new_line = first_new_line(&rows);
                let aligned = rows.iter().any(|r| matches!(r, DiffRow::Pair { .. }));
                Self {
                    unified,
                    rows,
                    aligned,
                    first_new_line,
                    unified_new_lines,
                }
            }
            Err(reason) => Self {
                unified,
                rows: vec![DiffRow::Notice(format!("{reason}；请使用统一差异查看。"))],
                aligned: false,
                first_new_line: None,
                unified_new_lines: Vec::new(),
            },
        }
    }
}

/// Keep code in a renderable one-line cell. Copying the unified diff uses the
/// original bounded patch, not this presentation string.
pub fn visible_cell(text: &str) -> String {
    let mut output = String::new();
    let mut chars = text.chars();
    for ch in chars.by_ref().take(MAX_CELL_CHARS) {
        match ch {
            '\r' => output.push('␍'),
            '\t' => output.push_str("⇥   "),
            c if c.is_control() => output.extend(c.escape_default()),
            c => output.push(c),
        }
    }
    if chars.next().is_some() {
        output.push_str(" …");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(view: &DiffPreview) -> Vec<(Option<&CodeLine>, Option<&CodeLine>)> {
        view.rows
            .iter()
            .filter_map(|row| match row {
                DiffRow::Pair { old, new } => Some((old.as_ref(), new.as_ref())),
                _ => None,
            })
            .collect()
    }
    fn numbers(
        pairs: &[(Option<&CodeLine>, Option<&CodeLine>)],
    ) -> Vec<(Option<usize>, Option<usize>)> {
        pairs
            .iter()
            .map(|(old, new)| (old.map(|l| l.number), new.map(|l| l.number)))
            .collect()
    }

    #[test]
    fn unequal_replacement_aligns_actual_hunk_coordinates() {
        let view = DiffPreview::new(
            "--- a/example\n+++ b/example\n@@ -10,4 +20,5 @@ fn example\n context\n-old one\n-old two\n+new one\n+new two\n+new three\n tail\n".into()
        );
        assert!(view.aligned);
        let result = pairs(&view);
        assert_eq!(
            numbers(&result),
            vec![
                (Some(10), Some(20)),
                (Some(11), Some(21)),
                (Some(12), Some(22)),
                (None, Some(23)),
                (Some(13), Some(24)),
            ]
        );
        assert_eq!(result[1].0.unwrap().text, "old one");
        assert_eq!(result[1].1.unwrap().text, "new one");
        assert_eq!(result[3].1.unwrap().mark, Mark::Added);
        assert_eq!(view.first_new_line, Some(21));
    }

    #[test]
    fn exact_navigation_coordinates_for_split_unified_and_multiple_hunks() {
        let view = DiffPreview::new(
            "--- a/f\n+++ b/f\n@@ -10,3 +20,4 @@\n same\n-old\n+new\n+insert\n end\n@@ -50,2 +61,1 @@\n-delete\n tail\n".into(),
        );
        assert_eq!(
            (0..view.rows.len())
                .map(|i| view.new_line_at(true, i))
                .collect::<Vec<_>>(),
            vec![
                None,
                Some(20),
                Some(21),
                Some(22),
                Some(23),
                None,
                None,
                Some(61)
            ]
        );
        assert_eq!(
            (0..view.unified.lines().count())
                .map(|i| view.new_line_at(false, i))
                .collect::<Vec<_>>(),
            vec![
                None,
                None,
                None,
                Some(20),
                None,
                Some(21),
                Some(22),
                Some(23),
                None,
                None,
                Some(61)
            ]
        );
        let invalid = DiffPreview::new("@@ -1,1 +2,3 @@\n-old\n+new\n".into());
        assert!(!invalid.aligned);
        assert_eq!(invalid.new_line_at(false, 2), None);
        let deleted = DiffPreview::new("@@ -3,1 +2,0 @@\n-deleted\n".into());
        assert_eq!(deleted.new_line_at(false, 1), None);
        assert_eq!(deleted.new_line_at(true, 1), None);
    }

    #[test]
    fn insertion_deletion_and_multiple_hunks_do_not_shift_context() {
        let view = DiffPreview::new(
            "--- a/example\n+++ b/example\n@@ -1,2 +1,3 @@\n first\n+insert\n second\n@@ -12,3 +13,2 @@\n left\n-delete\n right\n".into()
        );
        let result = pairs(&view);
        assert_eq!(
            numbers(&result),
            vec![
                (Some(1), Some(1)),
                (None, Some(2)),
                (Some(2), Some(3)),
                (Some(12), Some(13)),
                (Some(13), None),
                (Some(14), Some(14)),
            ]
        );
        assert_eq!(view.first_new_line, Some(2));
    }

    #[test]
    fn new_and_deleted_file_ranges_and_no_newline_markers() {
        let added = DiffPreview::new(
            "--- /dev/null\n+++ b/file\n@@ -0,0 +1,2 @@\n+first\n+last\n\\ No newline at end of file\n".into()
        );
        let result = pairs(&added);
        assert_eq!(numbers(&result), vec![(None, Some(1)), (None, Some(2))]);
        assert!(result[1].1.unwrap().no_newline);
        let deleted = DiffPreview::new(
            "--- a/file\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-first\n-last\n\\ No newline at end of file\n".into()
        );
        let result = pairs(&deleted);
        assert_eq!(numbers(&result), vec![(Some(1), None), (Some(2), None)]);
        assert!(result[1].0.unwrap().no_newline);
        assert_eq!(deleted.first_new_line, None);
    }

    #[test]
    fn blank_lines_and_content_that_looks_like_headers() {
        let view =
            DiffPreview::new("--- a/file\n+++ b/file\n@@ -1,3 +1,3 @@\n \n---\n+++\n end\n".into());
        let result = pairs(&view);
        assert_eq!(
            numbers(&result),
            vec![(Some(1), Some(1)), (Some(2), Some(2)), (Some(3), Some(3))]
        );
        assert_eq!(result[0].0.unwrap().text, "");
        assert_eq!(result[1].0.unwrap().text, "--");
        assert_eq!(result[1].1.unwrap().text, "++");
    }

    #[test]
    fn truncated_hunk_and_long_cells_remain_bounded() {
        let view = DiffPreview::new(
            "--- a/file\n+++ b/file\n@@ -1,5 +1,5 @@\n old\n-old\n… 差异显示已截短，恢复仍使用完整快照。\n".into()
        );
        assert!(view.aligned);
        assert_eq!(
            numbers(&pairs(&view)),
            vec![(Some(1), Some(1)), (Some(2), None)]
        );
        assert!(matches!(view.rows.last(), Some(DiffRow::Notice(_))));
        assert!(visible_cell(&"中".repeat(1000)).chars().count() <= MAX_CELL_CHARS + 2);
        assert_eq!(visible_cell("x\r\t"), "x␍⇥   ");
    }

    #[test]
    fn parses_real_git_diff_with_crlf_and_insertions() {
        let unique = format!(
            "omp-diff-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir(&dir).unwrap();
        struct Temp(std::path::PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = Temp(dir);
        std::fs::write(dir.0.join("old"), b"head\r\nold\r\ntail\r\n").unwrap();
        std::fs::write(dir.0.join("new"), b"head\r\nnew\r\ninsert\r\ntail\r\n").unwrap();
        let output = std::process::Command::new("git")
            .current_dir(&dir.0)
            .args([
                "--no-pager",
                "-c",
                "color.ui=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.safecrlf=false",
                "diff",
                "--no-index",
                "--no-ext-diff",
                "--no-textconv",
                "--text",
                "--unified=3",
                "--",
                "old",
                "new",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let raw = String::from_utf8(output.stdout).unwrap();
        let hunks = raw
            .split_terminator('\n')
            .skip_while(|line| !line.starts_with("@@"))
            .collect::<Vec<_>>()
            .join("\n");
        let view = DiffPreview::new(format!("--- a/file\n+++ b/file\n{hunks}\n"));
        assert!(view.aligned);
        let result = pairs(&view);
        assert_eq!(
            numbers(&result),
            vec![
                (Some(1), Some(1)),
                (Some(2), Some(2)),
                (None, Some(3)),
                (Some(3), Some(4))
            ]
        );
        assert_eq!(result[1].0.unwrap().text, "old\r");
        assert_eq!(result[2].1.unwrap().text, "insert\r");
        assert_eq!(view.first_new_line, Some(2));
    }

    #[test]
    fn malformed_or_non_text_patch_does_not_invent_line_numbers() {
        let invalid = DiffPreview::new("@@ -1,1 +1,1 @@\n too few\n excess\n".into());
        assert!(!invalid.aligned);
        assert!(pairs(&invalid).is_empty());
        let mode = DiffPreview::new("--- a/f\n+++ b/f\n文本相同，权限变化。\n".into());
        assert!(!mode.aligned);
        assert!(matches!(mode.rows.first(), Some(DiffRow::Notice(_))));
    }
}
