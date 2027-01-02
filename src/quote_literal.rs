//! Shared literal quoting for explicitly selected text only. No source reads,
//! clipboard, serialization, prompt dispatch or secret detection.
use anyhow::{Result, ensure};

const MAX_DRAFT_BYTES: usize = 900_000;

#[derive(Clone, Copy)]
pub(crate) enum Layout {
    Terminal,
    Code,
    Metadata,
}

pub(crate) fn escape_visible(input: &str, limit: usize, layout: Layout) -> Result<(String, bool)> {
    let mut literal = String::with_capacity(input.len().min(limit));
    let mut transformed = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        let layout_char = match layout {
            Layout::Terminal => ch == '\n',
            Layout::Code => ch == '\n' || ch == '\t' || (ch == '\r' && chars.peek() == Some(&'\n')),
            Layout::Metadata => false,
        };
        let invisible = matches!(ch,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{180e}'
            | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}');
        // Markdown fences alone do not disable OMP @ expansion.
        if ch == '@' || (ch.is_control() && !layout_char) || invisible {
            use std::fmt::Write;
            write!(literal, "\\u{{{:04X}}}", ch as u32)?;
            transformed = true;
        } else {
            literal.push(ch);
        }
        ensure!(literal.len() <= limit, "安全转义后文本过长，请缩小选区");
    }
    Ok((literal, transformed))
}

pub(crate) fn fenced(label: &str, literal: &str, limit: usize) -> Result<String> {
    let mut max_run = 0;
    let mut run = 0;
    for ch in literal.chars() {
        if ch == '`' {
            run += 1;
            max_run = max_run.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat((max_run + 1).max(3));
    let quote = format!("{label}\n{fence}\n{literal}\n{fence}");
    ensure!(quote.len() <= limit, "安全引用过长，请缩小选区");
    Ok(quote)
}

pub(crate) fn append(draft: &str, quote: &str) -> Result<String> {
    let separator = if draft.is_empty() { "" } else { "\n\n" };
    ensure!(
        draft
            .len()
            .saturating_add(separator.len())
            .saturating_add(quote.len())
            < MAX_DRAFT_BYTES,
        "当前草稿过长，请先拆分；没有更改草稿"
    );
    Ok(format!("{draft}{separator}{quote}"))
}
