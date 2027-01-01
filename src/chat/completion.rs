//! Completion consumes only the native OMP command catalog and scoped agent IDs.
use serde_json::Value as V;
use std::{collections::HashSet, ops::Range};
const MAX: usize = 12;
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Trigger {
    Command { query: String },
    Subcommand { command: String, query: String },
    Mention { query: String, quoted: bool },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Context {
    pub trigger: Trigger,
    pub range: Range<usize>,
    pub original: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub insertion: String,
    pub label: String,
    pub detail: String,
    owner: Option<(String, String)>,
}
fn s(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
fn end_word(s: &str, start: usize) -> usize {
    s[start..]
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
        .map_or(s.len(), |(i, _)| start + i)
}
fn boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | '[' | '{' | '<' | '"' | '\'' | '\u{60}')
}
fn namesafe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':' | b'/'))
}
fn ctx(s: &str, trigger: Trigger, range: Range<usize>) -> Context {
    Context {
        trigger,
        original: s[range.clone()].into(),
        range,
    }
}
/// UTF-8 byte offsets, following the actual input caret, not the end of draft.
pub(crate) fn at(text: &str, cursor: usize) -> Option<Context> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    if let Some(start) = text
        .char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| i)
        .filter(|i| text[*i..].starts_with('/'))
    {
        let end = end_word(text, start);
        let command = &text[start + 1..end];
        if cursor > start && cursor <= end && (command.is_empty() || namesafe(command)) {
            return Some(ctx(
                text,
                Trigger::Command {
                    query: text[start + 1..cursor].into(),
                },
                start..end,
            ));
        }
        if cursor > end && namesafe(command) {
            let arg_start = text[end..]
                .char_indices()
                .find(|(_, c)| !c.is_whitespace())
                .map_or(text.len(), |(i, _)| end + i);
            let arg_end = end_word(text, arg_start);
            if cursor >= arg_start
                && cursor <= arg_end
                && !text[end..arg_start].contains(['\n', '\r'])
            {
                let arg = &text[arg_start..arg_end];
                if arg.is_empty() || namesafe(arg) {
                    return Some(ctx(
                        text,
                        Trigger::Subcommand {
                            command: command.into(),
                            query: text[arg_start..cursor].into(),
                        },
                        arg_start..arg_end,
                    ));
                }
            }
        }
    }
    // Never match email addresses or a completed, quoted file token.
    for (start, c) in text[..cursor].char_indices().rev() {
        if c != '@'
            || text[..start]
                .chars()
                .next_back()
                .is_some_and(|c| !boundary(c))
        {
            continue;
        }
        let after = start + 1;
        if let Some(quote) = text[after..]
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\''))
        {
            let content = after + quote.len_utf8();
            let line_end = text[content..]
                .find(['\r', '\n'])
                .map_or(text.len(), |i| content + i);
            let close = text[content..line_end].find(quote).map(|i| content + i);
            if cursor < content || cursor > line_end || close.is_some_and(|i| cursor > i) {
                continue;
            }
            let end = close.map_or(cursor, |i| i + quote.len_utf8());
            return Some(ctx(
                text,
                Trigger::Mention {
                    query: text[content..cursor].into(),
                    quoted: true,
                },
                start..end,
            ));
        }
        let end = text[after..]
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace() || matches!(c, ')' | ']' | '}' | '>' | '"' | '\'' | '\u{60}')
            })
            .map_or(text.len(), |(i, _)| after + i);
        if cursor > end {
            continue;
        }
        return Some(ctx(
            text,
            Trigger::Mention {
                query: text[after..cursor].into(),
                quoted: false,
            },
            start..end,
        ));
    }
    None
}
fn rank(v: &str, q: &str) -> Option<u8> {
    let v = v.to_lowercase();
    let q = q.to_lowercase();
    if q.is_empty() {
        Some(2)
    } else if v == q {
        Some(0)
    } else if v.starts_with(&q) {
        Some(1)
    } else if v.contains(&q) {
        Some(2)
    } else {
        None
    }
}
/// Native builtins that change local session/project identity or bypass the
/// dedicated context panel; also reject their actual native aliases.
pub(crate) fn blocked_command(command: &str, commands: &[V]) -> bool {
    let c = command.trim_start_matches('/').to_ascii_lowercase();
    let blocked = |n: &str| {
        matches!(
            n.to_ascii_lowercase().as_str(),
            "new"
                | "fork"
                | "branch"
                | "rewind"
                | "session"
                | "resume"
                | "tree"
                | "clear"
                | "delete"
                | "handoff"
                | "move"
                | "cd"
                | "wt"
                | "worktree"
        )
    };
    blocked(&c)
        || commands.iter().any(|r| {
            blocked(s(&r["name"]))
                && r["aliases"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|a| s(a).eq_ignore_ascii_case(&c))
        })
}
fn names(r: &V) -> impl Iterator<Item = &str> {
    std::iter::once(s(&r["name"]))
        .chain(
            r["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(V::as_str),
        )
        .filter(|n| namesafe(n))
}
fn detail(r: &V) -> String {
    [
        cut(s(&r["source"]), 60),
        cut(s(&r["description"]), 500),
        cut(s(&r["input"]["hint"]), 200),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}
pub(crate) fn agent_token(id: &str) -> Option<String> {
    // Native all/peers are reserved; numeric hosts may address another PID.
    if id.is_empty()
        || id.len() > 128
        || matches!(
            id.to_ascii_lowercase().as_str(),
            "." | ".." | "all" | "peers"
        )
        || id.bytes().all(|b| b.is_ascii_digit())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return None;
    }
    Some(format!("agent://{id}"))
}
pub(crate) fn choices(trigger: &Trigger, commands: &[V], workers: &[V]) -> Vec<Choice> {
    let mut result: Vec<(u8, usize, Choice)> = Vec::new();
    let mut seen = HashSet::new();
    match trigger {
        Trigger::Command { query } => {
            for (i, r) in commands.iter().enumerate() {
                let canonical = s(&r["name"]);
                if !namesafe(canonical) || blocked_command(canonical, commands) {
                    continue;
                }
                for alias in names(r) {
                    if blocked_command(alias, commands) {
                        continue;
                    }
                    let Some(score) = rank(alias, query) else {
                        continue;
                    };
                    if !seen.insert(alias.to_owned()) {
                        continue;
                    }
                    let token = format!("/{alias}");
                    result.push((
                        score,
                        i,
                        Choice {
                            insertion: token.clone(),
                            label: if alias == canonical {
                                token
                            } else {
                                format!("{token} · /{canonical} 的别名")
                            },
                            detail: detail(r),
                            owner: None,
                        },
                    ));
                }
            }
        }
        Trigger::Subcommand { command, query } => {
            if blocked_command(command, commands) {
                return vec![];
            }
            if let Some(r) = commands.iter().find(|r| names(r).any(|n| n == command)) {
                for (i, t) in r["subcommands"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let n = s(&t["name"]);
                    if !namesafe(n) || !seen.insert(n.to_owned()) {
                        continue;
                    }
                    if let Some(score) = rank(n, query) {
                        result.push((
                            score,
                            i,
                            Choice {
                                insertion: n.into(),
                                label: format!("/{command} {n}"),
                                detail: [cut(s(&t["description"]), 500), cut(s(&t["usage"]), 200)]
                                    .into_iter()
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · "),
                                owner: None,
                            },
                        ));
                    }
                }
            }
        }
        Trigger::Mention {
            query,
            quoted: false,
        } => {
            let q = query.strip_prefix("agent://").unwrap_or(query);
            for (i, w) in workers.iter().enumerate() {
                let id = s(&w["id"]);
                let name = s(&w["agent"]);
                let state = s(&w["status"]);
                if !matches!(
                    state,
                    "pending" | "running" | "completed" | "failed" | "aborted"
                ) {
                    continue;
                }
                let Some(token) = agent_token(id) else {
                    continue;
                };
                if !seen.insert(id.to_owned()) {
                    continue;
                }
                let Some(score) = rank(id, q).into_iter().chain(rank(name, q)).min() else {
                    continue;
                };
                result.push((
                    score,
                    i,
                    Choice {
                        insertion: token.clone(),
                        label: format!("{name} · {id}"),
                        detail: format!(
                            "{token} · 原生状态 {state} · 引用进度/产出，不直接发送消息"
                        ),
                        owner: Some((
                            s(&w["parentToolCallId"]).into(),
                            s(&w["sessionFile"]).into(),
                        )),
                    },
                ));
            }
        }
        Trigger::Mention { quoted: true, .. } => {}
    }
    result.sort_by(|(a, i, x), (b, j, y)| a.cmp(b).then(i.cmp(j)).then(x.label.cmp(&y.label)));
    result.into_iter().take(MAX).map(|(_, _, c)| c).collect()
}
pub(crate) fn validate_choice(
    current: &Context,
    expected: &Context,
    choice: &Choice,
    commands: &[V],
    workers: &[V],
) -> bool {
    current == expected && choices(&current.trigger, commands, workers).contains(choice)
}
/// GPUI's EntityInputHandler expects UTF-16 positions. Preserve all text
/// outside the exact token, including following arguments and punctuation.
pub(crate) fn replacement(
    text: &str,
    c: &Context,
    insertion: &str,
) -> Option<(Range<usize>, String)> {
    let range = c.range.clone();
    if text.get(range.clone())? != c.original || insertion.is_empty() {
        return None;
    }
    let utf16 =
        text[..range.start].encode_utf16().count()..text[..range.end].encode_utf16().count();
    let next = text[range.end..].chars().next();
    let mut v = insertion.to_owned();
    if next.is_none()
        || next.is_some_and(|c| {
            !c.is_whitespace() && !matches!(c, ')' | ']' | '}' | '>' | ',' | '.' | ';' | ':')
        })
    {
        v.push(' ');
    }
    Some((utf16, v))
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn catalog() -> Vec<V> {
        vec![
            json!({"name":"compact","aliases":["cmp"],"description":"summary","source":"builtin","subcommands":[{"name":"spotlight","description":"mode"}]}),
            json!({"name":"move","aliases":["go"],"source":"builtin"}),
            json!({"name":"skill:verify","source":"skill"}),
        ]
    }
    #[test]
    fn slash_catalog_and_aliases_preserve_arguments() {
        let text = "/compXYZ foo";
        let c = at(text, 5).unwrap();
        let picks = choices(&c.trigger, &catalog(), &[]);
        assert_eq!(picks[0].insertion, "/compact");
        assert_eq!(
            replacement(text, &c, &picks[0].insertion).unwrap(),
            (0..8, "/compact".into())
        );
        assert!(
            choices(&at("/cm", 3).unwrap().trigger, &catalog(), &[])
                .iter()
                .any(|c| c.insertion == "/cmp")
        );
        let sub = at("/compact sp final", 11).unwrap();
        assert_eq!(
            choices(&sub.trigger, &catalog(), &[])[0].insertion,
            "spotlight"
        );
        assert!(blocked_command("/go", &catalog()));
        assert!(blocked_command("/cd", &[]));
        assert!(blocked_command("/worktree", &[]));
        assert!(choices(&at("/move", 5).unwrap().trigger, &catalog(), &[]).is_empty());
        assert!(at("look /compact", 13).is_none());
    }
    #[test]
    fn exact_native_agent_id_and_owner_fence() {
        let text = "你好🙂 @Rev trailing";
        let caret = text.find(" trailing").unwrap();
        let c = at(text, caret).unwrap();
        let workers = vec![
            json!({"id":"Review.Build","agent":"reviewer","status":"running","parentToolCallId":"callA"}),
            json!({"id":"all","agent":"reviewer","status":"running"}),
            json!({"id":"123","agent":"reviewer","status":"completed"}),
        ];
        let picks = choices(&c.trigger, &[], &workers);
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].insertion, "agent://Review.Build");
        assert_eq!(
            replacement(text, &c, &picks[0].insertion).unwrap(),
            (5..9, "agent://Review.Build".into())
        );
        let mut changed = workers.clone();
        changed[0]["parentToolCallId"] = json!("callB");
        assert!(!validate_choice(&c, &c, &picks[0], &[], &changed));
        assert!(at("user@example.com", 16).is_none());
    }
    #[test]
    fn file_tokens_keep_surrounding_text_and_quoted_paths() {
        let text = "请看 @\"a b\" 然后修复";
        let c = at(text, text.find("b\"").unwrap() + 1).unwrap();
        assert!(matches!(c.trigger, Trigger::Mention { quoted: true, .. }));
        assert_eq!(
            replacement(text, &c, "@\"./hello world.txt\"").unwrap().1,
            "@\"./hello world.txt\""
        );
        assert!(at(text, text.find("\" 然后").unwrap() + 1).is_none());
    }
}
