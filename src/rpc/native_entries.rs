//! Bounded, local views of authoritative OMP get_entries pages. These rows
//! are not Studio message indices and never contain raw tool arguments/images.
use super::*;
use sha2::{Digest, Sha256};

pub(super) const ENTRY_PAGE_LIMIT: usize = 24;
const MAX_ENTRY_PAGE_BYTES: usize = 1024 * 1024;
const MAX_VERIFY_PAGES: usize = 32;

#[derive(Clone, Debug)]
pub struct EntryChoice {
    pub id: String,
    pub role: String,
    pub timestamp: String,
    pub preview: String,
    entry_digest: [u8; 32],
    message_digest: [u8; 32],
    edit_text_digest: Option<[u8; 32]>,
    parent_id: Option<String>,
}
impl EntryChoice {
    /// Only complete plain-text user requests are eligible for native rewind.
    /// Image/other blocks stay available in the ordinary inclusive fork.
    pub fn can_edit_text(&self) -> bool {
        self.edit_text_digest.is_some()
    }
}
#[derive(Clone, Debug)]
pub struct EntrySelection {
    pub leaf_id: String,
    pub before: Option<String>,
    pub choice: EntryChoice,
}
#[derive(Clone, Debug)]
pub struct EntryPage {
    pub leaf_id: String,
    pub before: Option<String>,
    pub next_before: Option<String>,
    pub rows: Vec<EntryChoice>,
    pub total_records: usize,
    pub truncated: bool,
}
impl EntryPage {
    pub fn selection(&self, id: &str) -> Result<EntrySelection> {
        let choice = self
            .rows
            .iter()
            .find(|row| row.id == id)
            .context("请从本页选择真实的原生消息节点")?;
        Ok(EntrySelection {
            leaf_id: self.leaf_id.clone(),
            before: self.before.clone(),
            choice: choice.clone(),
        })
    }
}

pub(super) fn valid_entry_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn entry_id(value: &V) -> Result<&str> {
    value
        .as_str()
        .filter(|v| valid_entry_id(v))
        .context("OMP 原生节点 ID 无效")
}
fn digest(value: &V) -> Result<[u8; 32]> {
    Ok(Sha256::digest(serde_json::to_vec(value)?).into())
}
pub(super) struct RawPage {
    entries: Vec<V>,
    pub(super) leaf: String,
    pub(super) next: Option<String>,
    truncated: bool,
}
pub(super) fn raw_page(mut data: V, before: Option<&str>, leaf: Option<&str>) -> Result<RawPage> {
    ensure!(
        serde_json::to_vec(&data)?.len() <= MAX_ENTRY_PAGE_BYTES,
        "原生历史分页超过安全上限"
    );
    let current = entry_id(&data["leafId"])?.to_owned();
    ensure!(
        leaf.is_none_or(|expected| expected == current),
        "原生历史叶节点已变化；请重新读取最新历史"
    );
    let more = data["hasMore"]
        .as_bool()
        .context("OMP 未提供原生历史分页状态")?;
    ensure!(
        data["truncated"].is_null() || data["truncated"].is_boolean(),
        "OMP 原生历史截断标记无效"
    );
    let truncated = data["truncated"].as_bool().unwrap_or(false);
    let entries = match data["entries"].take() {
        V::Array(entries) => entries,
        _ => bail!("OMP 原生历史格式无效"),
    };
    ensure!(
        entries.len() <= ENTRY_PAGE_LIMIT
            && (!more || !entries.is_empty())
            && (!truncated || entries.len() == 1),
        "OMP 原生历史分页不完整"
    );
    let mut seen = HashSet::new();
    for entry in &entries {
        let id = entry_id(&entry["id"])?;
        ensure!(
            before != Some(id) && seen.insert(id),
            "OMP 原生分页游标未前进"
        );
        ensure!(entry["type"].is_string(), "OMP 原生节点类型缺失");
        if !entry["parentId"].is_null() {
            entry_id(&entry["parentId"])?;
        }
    }
    drop(seen);
    let next = if more {
        Some(entry_id(&entries[0]["id"])?.to_owned())
    } else {
        None
    };
    Ok(RawPage {
        entries,
        leaf: current,
        next,
        truncated,
    })
}
fn safe_preview(message: &V) -> String {
    const LIMIT: usize = 600;
    let fragments: Vec<&str> = match &message["content"] {
        V::String(value) => vec![value],
        V::Array(blocks) => blocks
            .iter()
            .filter(|block| block["type"] == "text")
            .filter_map(|block| block["text"].as_str())
            .take(64)
            .collect(),
        _ => vec![],
    };
    let mut text = String::new();
    let mut count = 0;
    for fragment in fragments {
        if !text.is_empty() && count < LIMIT {
            text.push('\n');
            count += 1;
        }
        for ch in fragment.chars() {
            if ch.is_control() && ch != '\n' && ch != '\t'
                || matches!(ch,'\u{061c}'|'\u{200b}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{2069}'|'\u{feff}')
            {
                continue;
            }
            if count >= LIMIT {
                text.push_str("…");
                return text;
            }
            text.push(ch);
            count += 1;
        }
    }
    if text.trim().is_empty() {
        "无可显示的文本（工具、图片等已隐藏）".into()
    } else {
        text
    }
}
// Match OMP v19.9.2 transcript-entry.ts textContent's concatenation for
// ordinary plain text; never guess at images, rich attachments or custom blocks.
fn editable_text(message: &V) -> Option<String> {
    if message["role"] != "user" {
        return None;
    }
    let text = match &message["content"] {
        V::String(value) => value.clone(),
        V::Array(blocks) if !blocks.is_empty() => {
            let mut result = String::new();
            for block in blocks {
                if block["type"] != "text" {
                    return None;
                }
                result.push_str(block["text"].as_str()?);
                if result.len() > 65_536 {
                    return None;
                }
            }
            result
        }
        _ => return None,
    };
    (!text.trim().is_empty()
        && text.len() <= 65_536
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
    .then_some(text)
}

fn choice(entry: &V) -> Result<Option<EntryChoice>> {
    if entry["type"] != "message" {
        return Ok(None);
    }
    let message = &entry["message"];
    let Some(role) = message["role"]
        .as_str()
        .filter(|r| matches!(*r, "user" | "assistant"))
    else {
        return Ok(None);
    };
    Ok(Some(EntryChoice {
        id: entry_id(&entry["id"])?.into(),
        role: role.into(),
        timestamp: entry["timestamp"]
            .as_str()
            .filter(|t| {
                t.len() <= 48
                    && t.bytes()
                        .all(|b| b.is_ascii_digit() || b"-:+.TZ ".contains(&b))
            })
            .unwrap_or("时间未知")
            .into(),
        preview: safe_preview(message),
        entry_digest: digest(entry)?,
        message_digest: digest(message)?,
        edit_text_digest: editable_text(message).map(|text| Sha256::digest(text.as_bytes()).into()),
        parent_id: if entry["parentId"].is_null() {
            None
        } else {
            Some(entry_id(&entry["parentId"])?.to_owned())
        },
    }))
}
pub(super) fn picker_page(raw: RawPage, before: Option<&str>) -> Result<EntryPage> {
    let count = raw.entries.len();
    let rows = if raw.truncated {
        // RPC may erase or cut the oversized entry's message payload. Do
        // not make partially represented content an actionable selection.
        vec![]
    } else {
        raw.entries
            .iter()
            .map(choice)
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect()
    };
    Ok(EntryPage {
        leaf_id: raw.leaf,
        before: before.map(str::to_owned),
        next_before: raw.next,
        rows,
        total_records: count,
        truncated: raw.truncated,
    })
}
pub(super) fn verify_selection(raw: &RawPage, selected: &EntrySelection) -> Result<()> {
    ensure!(
        !raw.truncated && raw.leaf == selected.leaf_id,
        "原生历史已变化，请重新选择"
    );
    let entry = raw
        .entries
        .iter()
        .find(|e| e["id"] == selected.choice.id)
        .context("原生节点已不在确认的分页")?;
    let current = choice(entry)?.context("原生节点不再是可分支消息")?;
    ensure!(
        current.role == selected.choice.role
            && current.entry_digest == selected.choice.entry_digest
            && current.message_digest == selected.choice.message_digest,
        "所选原生内容已变化，请重新确认"
    );
    Ok(())
}

/// The child was already validated as an inclusive native fork. OMP
/// navigate_tree (summarize=false) must return *exactly* the native draft and
/// land on this user's immediate parent. More complicated companion/prelude
/// rewinds are intentionally not guessed at. On failure the child is not
/// registered and the original session is never navigated.
pub(super) fn verify_edit_rewind(
    selected: &EntrySelection,
    navigation: &V,
    page: &V,
) -> Result<String> {
    let expected = selected
        .choice
        .edit_text_digest
        .context("只支持完整纯文本用户消息的分支修改")?;
    ensure!(
        navigation["cancelled"] == false && navigation["aborted"] != true,
        "OMP 已取消或中止回到问题之前"
    );
    let draft = navigation["editorText"]
        .as_str()
        .filter(|text| !text.trim().is_empty() && text.len() <= 65_536)
        .context("OMP 未提供完整原生问题文字")?;
    let actual: [u8; 32] = Sha256::digest(draft.as_bytes()).into();
    ensure!(actual == expected, "OMP 返回的问题文字与已核验消息不一致");
    let landing = page.get("leafId").context("OMP 未提供活动叶节点")?;
    match selected.choice.parent_id.as_deref() {
        Some(parent) => ensure!(
            landing.as_str() == Some(parent),
            "OMP 未回到选定问题的确切上文"
        ),
        None => ensure!(landing.is_null(), "OMP 未回到原生会话起点"),
    }
    ensure!(page["entries"].is_array(), "原生历史响应格式无效");
    Ok(draft.to_owned())
}

/// Scan the child's ACTIVE ancestry backward, rather than assuming its last
/// append-order row or final leaf is the selected message. Native OMP may
/// append activation metadata or extend an assistant tool-call to its results.
pub(super) fn verify_child_context(
    selected: &EntrySelection,
    mut read: impl FnMut(Option<&str>, Option<&str>) -> Result<RawPage>,
) -> Result<()> {
    let mut cursor: Option<String> = None;
    let mut leaf: Option<String> = None;
    let mut wanted: Option<String> = None;
    let mut trailing_tools = Vec::new();
    let mut seen = HashSet::new();
    for _ in 0..MAX_VERIFY_PAGES {
        let page = read(cursor.as_deref(), leaf.as_deref())?;
        if leaf.is_none() {
            wanted = Some(page.leaf.clone());
            leaf = Some(page.leaf.clone());
        }
        for entry in page.entries.iter().rev() {
            let id = entry_id(&entry["id"])?;
            if wanted.as_deref() != Some(id) {
                continue;
            }
            ensure!(seen.insert(id.to_owned()), "原生分支祖先链异常");
            if id == selected.choice.id {
                ensure!(
                    !page.truncated
                        && entry["type"] == "message"
                        && entry["message"]["role"] == selected.choice.role
                        && digest(&entry["message"])? == selected.choice.message_digest,
                    "新原生分支未保留选定消息"
                );
                if !trailing_tools.is_empty() {
                    ensure!(
                        selected.choice.role == "assistant",
                        "用户消息之后出现了额外工具结果"
                    );
                    let offered: HashSet<&str> = entry["message"]["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|block| block["type"] == "toolCall")
                        .filter_map(|block| block["id"].as_str())
                        .collect();
                    ensure!(
                        trailing_tools
                            .iter()
                            .all(|id: &String| offered.contains(id.as_str())),
                        "分支含不属于所选助手消息的工具结果"
                    );
                }
                return Ok(());
            }
            if entry["type"] == "message" {
                ensure!(
                    !page.truncated && entry["message"]["role"] == "toolResult",
                    "新原生分支含所选节点后的其他消息"
                );
                let tool_id = entry_id(&entry["message"]["toolCallId"])?;
                trailing_tools.push(tool_id.to_owned());
            }
            wanted = if entry["parentId"].is_null() {
                None
            } else {
                Some(entry_id(&entry["parentId"])?.to_owned())
            };
            ensure!(wanted.is_some(), "原生分支祖先链未包含所选节点");
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    bail!("无法在安全分页范围内核验新原生分支的选定节点")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn message(id: &str, parent: Option<&str>, role: &str, text: &str) -> V {
        json!({"id":id,"parentId":parent,"type":"message","timestamp":"2026-01-01T00:00:00Z",
            "message":{"role":role,"content":[{"type":"text","text":text},{"type":"toolCall","id":"call1","arguments":{"secret":"DO_NOT_SHOW"}}]}})
    }
    fn raw(items: Vec<V>, leaf: &str, more: bool, before: Option<&str>) -> RawPage {
        raw_page(
            json!({"leafId":leaf,"entries":items,"hasMore":more}),
            before,
            None,
        )
        .unwrap()
    }
    #[test]
    fn native_edit_requires_plain_text_exact_draft_and_parent_leaf() {
        let event = json!({"id":"user1","parentId":"previous","type":"message",
            "timestamp":"2026-01-01T00:00:00Z","message":{"role":"user",
            "content":[{"type":"text","text":"First "},{"type":"text","text":"question"}]}});
        let page = picker_page(raw(vec![event.clone()], "user1", false, None), None).unwrap();
        let selected = page.selection("user1").unwrap();
        assert!(selected.choice.can_edit_text());
        let nav = json!({"cancelled":false,"editorText":"First question"});
        let landed = json!({"leafId":"previous","entries":[]});
        assert_eq!(
            verify_edit_rewind(&selected, &nav, &landed).unwrap(),
            "First question"
        );
        assert!(
            verify_edit_rewind(
                &selected,
                &json!({"cancelled":false,"editorText":"Wrong"}),
                &landed
            )
            .is_err()
        );
        assert!(
            verify_edit_rewind(&selected, &nav, &json!({"leafId":"user1","entries":[]})).is_err()
        );
        assert!(
            verify_edit_rewind(
                &selected,
                &json!({"cancelled":true,"editorText":"First question"}),
                &landed
            )
            .is_err()
        );
        let mut image = event;
        image["message"]["content"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"image","data":"not copied"}));
        assert!(!choice(&image).unwrap().unwrap().can_edit_text());
        let mut first = image;
        first["parentId"] = V::Null;
        first["message"]["content"] = json!("First question");
        let selected = picker_page(raw(vec![first], "user1", false, None), None)
            .unwrap()
            .selection("user1")
            .unwrap();
        assert!(verify_edit_rewind(&selected, &nav, &json!({"leafId":null,"entries":[]})).is_ok());
        assert!(verify_edit_rewind(&selected, &nav, &json!({"entries":[]})).is_err());
    }

    #[test]
    fn entry_page_only_displays_messages_and_pages_with_raw_cursor() {
        let a = message("a", Some("meta"), "user", "before");
        let p = picker_page(
            raw(
                vec![
                    json!({"id":"meta","parentId":null,"type":"custom","data":"DO_NOT_SHOW"}),
                    a.clone(),
                    message("tool", Some("a"), "toolResult", "DO_NOT_SHOW"),
                ],
                "tool",
                true,
                None,
            ),
            None,
        )
        .unwrap();
        assert_eq!(p.rows.len(), 1);
        assert_eq!(p.next_before.as_deref(), Some("meta"));
        assert_eq!(p.rows[0].preview, "before");
        let selected = p.selection("a").unwrap();
        assert!(p.selection("tool").is_err());
        assert!(verify_selection(&raw(vec![a], "tool", false, None), &selected).is_ok());
        assert!(
            verify_selection(
                &raw(
                    vec![message("a", Some("meta"), "user", "changed")],
                    "tool",
                    false,
                    None
                ),
                &selected
            )
            .is_err()
        );
        assert!(
            verify_selection(
                &raw(
                    vec![message("a", Some("meta"), "user", "before")],
                    "newleaf",
                    false,
                    None
                ),
                &selected
            )
            .is_err()
        );
        let truncated=raw_page(json!({"leafId":"a","entries":[message("a",None,"user","x")],"hasMore":false,"truncated":true}),None,None).unwrap();
        assert!(picker_page(truncated, None).unwrap().rows.is_empty());
    }
    #[test]
    fn child_verification_follows_leaf_and_refuses_newer_message() {
        let target = message("target", Some("first"), "assistant", "only chosen");
        let selected = picker_page(raw(vec![target.clone()], "later", false, None), None)
            .unwrap()
            .selection("target")
            .unwrap();
        let metadata = json!({"type":"custom","id":"newleaf","parentId":"result"});
        let tool = json!({"type":"message","id":"result","parentId":"target","message":{"role":"toolResult","toolCallId":"call1","content":"secret"}});
        let pages = vec![
            raw(vec![tool, metadata], "newleaf", true, None),
            raw(vec![target.clone()], "newleaf", false, Some("result")),
        ];
        let mut iter = pages.into_iter();
        verify_child_context(&selected, |_, _| Ok(iter.next().unwrap())).unwrap();
        let later = message("later", Some("target"), "user", "later user");
        assert!(
            verify_child_context(&selected, |_, _| Ok(raw(
                vec![target.clone(), later.clone()],
                "later",
                false,
                None
            )))
            .is_err()
        );
        assert!(
            verify_child_context(&selected, |_, _| Ok(raw(
                vec![message("target", None, "assistant", "tampered")],
                "target",
                false,
                None
            )))
            .is_err()
        );
    }
}
