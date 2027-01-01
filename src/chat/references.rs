//! Project references are native OMP @path tokens, not RPC-embedded file contents.
//! This module only lists metadata, never reads source bytes.
use anyhow::{Context, Result, ensure};
use regex::Regex;
use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

const SCAN_LIMIT: usize = 100_000;
const RESULT_LIMIT: usize = 120;

#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub directory: bool,
    pub bytes: Option<u64>,
}
#[derive(Default)]
pub struct SearchResult {
    pub entries: Vec<Candidate>,
    pub truncated: bool,
}
pub struct Reference {
    pub token: String,
    pub relative: PathBuf,
    pub directory: bool,
}

fn blocked_component(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        ".git"
            | ".ssh"
            | ".aws"
            | ".gnupg"
            | ".npmrc"
            | ".pypirc"
            | ".netrc"
            | "credentials.json"
            | "secrets.json"
            | "id_rsa"
            | "id_ed25519"
    ) || (lower == ".env" || lower.starts_with(".env."))
        && !lower.ends_with(".example")
        && !lower.ends_with(".sample")
        && !lower.ends_with(".template")
        || [".key", ".p12", ".pfx"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
}
fn safe_relative(relative: &Path) -> Result<()> {
    ensure!(
        !relative.as_os_str().is_empty(),
        "请选择项目内的文件或文件夹，不要引用整个根目录"
    );
    for component in relative.components() {
        let Component::Normal(name) = component else {
            anyhow::bail!("只允许项目内相对路径")
        };
        let name = name.to_str().context("路径不是 UTF-8")?;
        ensure!(
            !blocked_component(name),
            "此路径可能包含凭证或仓库内部数据，不可自动引用；请检查内容后使用明确的附件"
        );
        ensure!(
            !name
                .chars()
                .any(|c| c.is_control() || (c.is_whitespace() && c != ' ')),
            "文件名含无法安全引用的特殊空白字符"
        );
    }
    Ok(())
}

fn quote(relative: &Path, directory: bool) -> Result<String> {
    safe_relative(relative)?;
    let s = relative.to_str().context("路径不是 UTF-8")?;
    // Prefix './' so paths beginning with '@', '~', ':' or a protocol-like
    // component cannot acquire other meaning in OMP's mention resolver.
    let normalized = if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.to_owned()
    };
    let path = if directory {
        format!("./{normalized}/")
    } else {
        format!("./{normalized}")
    };
    ensure!(path.trim() == path, "文件名末尾的空白无法安全引用");
    if !path.contains('"') {
        return Ok(format!("@\"{path}\""));
    }
    ensure!(!path.contains('\''), "文件名同时含有单双引号，无法安全引用");
    Ok(format!("@'{path}'"))
}

/// Convert either a user-picked absolute path or a project-relative path into
/// a verified project-relative OMP token. The resulting path is rechecked at send time.
pub fn project_reference(root: &Path, input: &Path) -> Result<Reference> {
    let root = root.canonicalize().context("项目目录不存在")?;
    ensure!(root.is_dir(), "项目目录不存在");
    let target = root
        .join(input)
        .canonicalize()
        .context("项目文件或文件夹不存在")?;
    let relative = target
        .strip_prefix(&root)
        .context("只能引用项目内的文件或文件夹")?
        .to_owned();
    safe_relative(&relative)?;
    let meta = target.metadata()?;
    ensure!(meta.is_file() || meta.is_dir(), "请选择普通文件或文件夹");
    let directory = meta.is_dir();
    Ok(Reference {
        token: quote(&relative, directory)?,
        relative,
        directory,
    })
}

/// Guard local mentions immediately before submitting. RPC transports literal
/// path hints; OMP may expand bounded file previews, including in no-tools mode. Validate these
/// paths before submitting so a stale symlink, external path or credential
/// reference is not inadvertently suggested. Non-file @names remain prose.
pub fn validate_prompt_mentions(root: &Path, text: &str) -> Result<()> {
    static MENTIONS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"@(?:"([^"]+)"|'([^']+)'|([^\s@]+))"#).unwrap());
    let root = root.canonicalize().context("项目目录不存在")?;
    for m in MENTIONS.captures_iter(text) {
        let whole = m.get(0).unwrap();
        if text[..whole.start()].chars().next_back().is_some_and(|c| {
            !c.is_whitespace() && !matches!(c, '(' | '[' | '{' | '<' | '"' | '\'' | '`')
        }) {
            continue;
        }
        let quoted = m.get(1).is_some() || m.get(2).is_some();
        let raw = m
            .get(1)
            .or_else(|| m.get(2))
            .or_else(|| m.get(3))
            .unwrap()
            .as_str();
        let raw = if quoted {
            raw.trim()
        } else {
            raw.trim_start_matches(['`', '"', '\'', '(', '[', '{', '<'])
                .trim_end_matches([
                    ')', ']', '}', '>', '.', ',', ';', ':', '!', '?', '"', '\'', '`',
                ])
                .trim()
        };
        if raw.is_empty() || raw.starts_with("s:") {
            continue;
        }
        let lower = raw.to_ascii_lowercase();
        ensure!(
            !raw.starts_with(['@', ':'])
                && !raw
                    .chars()
                    .any(|c| c.is_control() || (c.is_whitespace() && c != ' ')),
            "本地 @ 引用含有不安全的路径前缀或特殊空白"
        );
        // Remote and registered internal OMP URI schemes are not local files.
        if lower.contains("://") && !lower.starts_with("file://") {
            continue;
        }
        let drive = raw.as_bytes().get(1) == Some(&b':')
            && raw.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
        let external = raw.starts_with(['/', '\\', '~'])
            || drive
            || lower.starts_with("file://")
            || raw.starts_with(":/")
            || raw.starts_with(":~")
            || raw.starts_with(":\\");
        ensure!(
            !external,
            "本地 @ 引用仅限项目相对路径；外部文件请明确选择附件"
        );
        let path = Path::new(raw);
        ensure!(
            !path.components().any(|c| matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )),
            "本地 @ 引用不能向上遍历项目目录"
        );
        let candidate = root.join(path);
        let explicit = raw.starts_with("./") || raw.starts_with(".\\");
        match candidate.canonicalize() {
            Ok(canonical) => {
                let r = project_reference(&root, &candidate)?;
                // Reject symlink aliases, including changes after the picker
                // generated a canonical token. No stale reference is rewritten.
                ensure!(
                    canonical == candidate,
                    "引用路径发生变化或包含链接；请重新选择项目文件"
                );
                if explicit && quoted {
                    ensure!(
                        whole.as_str() == r.token,
                        "引用路径或类型发生变化，请重新选择"
                    );
                }
            }
            Err(_) if explicit => anyhow::bail!("引用的项目文件或文件夹不存在，请重新选择"),
            Err(_) => {} // Non-resolving @names are ordinary prose in OMP.
        }
    }
    Ok(())
}

fn skip_entry(e: &ignore::DirEntry) -> bool {
    if e.depth() == 0 {
        return false;
    }
    let name = e.file_name().to_string_lossy();
    blocked_component(&name)
        || matches!(
            name.as_ref(),
            "target" | "node_modules" | ".venv" | ".cache"
        )
}
fn score(candidate: &Candidate, q: &str) -> Option<(u8, String)> {
    let path = candidate.path.to_str()?.replace('\\', "/").to_lowercase();
    let base = candidate.path.file_name()?.to_str()?.to_lowercase();
    let rank = if q.is_empty() {
        if candidate.directory { 0 } else { 1 }
    } else if base == q || path == q {
        0
    } else if base.starts_with(q) {
        1
    } else if path.starts_with(q) {
        2
    } else if base.contains(q) {
        3
    } else if path.contains(q) {
        4
    } else if q.split_whitespace().all(|term| path.contains(term)) {
        5
    } else {
        return None;
    };
    Some((rank, path))
}
pub fn search(root: &Path, query: &str) -> Result<SearchResult> {
    let root = root.canonicalize().context("项目目录不存在")?;
    ensure!(root.is_dir(), "项目目录不存在");
    let q = query
        .trim()
        .trim_start_matches('@')
        .trim_matches(['"', '\''])
        .trim_start_matches("./")
        .trim_end_matches('/')
        .replace('\\', "/")
        .to_lowercase();
    let mut result = SearchResult::default();
    // Empty query only opens the root-level list; typed query searches the
    // whole ignored-rule tree, with bounded results and work on a worker thread.
    let walker = ignore::WalkBuilder::new(&root)
        .hidden(false)
        .require_git(false)
        .max_depth(q.is_empty().then_some(1))
        .follow_links(false)
        .filter_entry(|e| !skip_entry(e))
        .build();
    let mut ranked = vec![];
    for (n, entry) in walker.enumerate() {
        if n >= SCAN_LIMIT {
            result.truncated = true;
            break;
        }
        let Ok(entry) = entry else { continue };
        if entry.depth() == 0 {
            continue;
        }
        let Some(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_file() && !kind.is_dir() {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(&root) else {
            continue;
        };
        if safe_relative(relative).is_err() || quote(relative, kind.is_dir()).is_err() {
            continue;
        }
        let candidate = Candidate {
            path: relative.to_owned(),
            directory: kind.is_dir(),
            bytes: None,
        };
        if let Some(key) = score(&candidate, &q) {
            ranked.push((key, candidate));
        }
        if ranked.len() >= RESULT_LIMIT * 4 {
            ranked.sort_by(|a, b| a.0.cmp(&b.0));
            ranked.truncate(RESULT_LIMIT);
            result.truncated = true;
        }
    }
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    if ranked.len() > RESULT_LIMIT {
        result.truncated = true;
    }
    for (_, mut candidate) in ranked.into_iter().take(RESULT_LIMIT) {
        // Recheck actual filesystem type and containment after walking.
        let candidate_path = root.join(&candidate.path);
        let Ok(canonical) = candidate_path.canonicalize() else {
            continue;
        };
        if canonical != candidate_path {
            continue;
        }
        if !candidate.directory {
            candidate.bytes = fs::metadata(&candidate_path)
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len());
        }
        result.entries.push(candidate);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_file_and_directory_use_native_tokens() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("src folder")).unwrap();
        let file = d.path().join("src folder/@large.txt");
        fs::File::create(&file).unwrap().set_len(8_000_000).unwrap();
        let r = project_reference(d.path(), &file).unwrap();
        assert_eq!(r.token, "@\"./src folder/@large.txt\"");
        assert!(!r.directory);
        let r = project_reference(d.path(), Path::new("src folder")).unwrap();
        assert_eq!(r.token, "@\"./src folder/\"");
        assert!(r.directory);
        validate_prompt_mentions(d.path(), &format!("查看 {0}", r.token)).unwrap();
    }
    #[test]
    fn search_matches_directories_and_later_paths_without_contents() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("src")).unwrap();
        fs::create_dir(d.path().join("src/deep-components")).unwrap();
        fs::create_dir(d.path().join("node_modules")).unwrap();
        fs::write(d.path().join("node_modules/component.js"), "not indexed").unwrap();
        fs::write(d.path().join(".env"), "secret").unwrap();
        fs::write(d.path().join(".env.example"), "placeholder").unwrap();
        for i in 0..650 {
            fs::File::create(d.path().join(format!("src/{i}.txt"))).unwrap();
        }
        fs::write(d.path().join("src/deep-components/Widget.rs"), "").unwrap();
        assert!(
            search(d.path(), "component")
                .unwrap()
                .entries
                .iter()
                .any(|p| p.directory)
        );
        assert!(
            search(d.path(), "widget")
                .unwrap()
                .entries
                .iter()
                .any(|p| p.path.ends_with("Widget.rs"))
        );
        assert!(
            !search(d.path(), "component")
                .unwrap()
                .entries
                .iter()
                .any(|p| p.path.starts_with("node_modules"))
        );
        assert!(project_reference(d.path(), Path::new(".env")).is_err());
        assert!(project_reference(d.path(), Path::new(".env.example")).is_ok());
    }
    #[test]
    fn stale_or_external_references_do_not_send() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("hello.txt"), "hello").unwrap();
        let other = tempfile::NamedTempFile::new().unwrap();
        assert!(project_reference(d.path(), other.path()).is_err());
        let token = project_reference(d.path(), Path::new("hello.txt"))
            .unwrap()
            .token;
        validate_prompt_mentions(d.path(), &token).unwrap();
        fs::remove_file(d.path().join("hello.txt")).unwrap();
        assert!(validate_prompt_mentions(d.path(), &token).is_err());
        assert!(validate_prompt_mentions(d.path(), "@../other").is_err());
        assert!(validate_prompt_mentions(d.path(), "@~/secret").is_err());
        validate_prompt_mentions(d.path(), "mail a@example.com @agent @s:API_KEY").unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn symlink_replaced_after_selection_is_rejected() {
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("hello");
        fs::write(&path, "safe").unwrap();
        let token = project_reference(d.path(), &path).unwrap().token;
        fs::remove_file(&path).unwrap();
        let external = tempfile::NamedTempFile::new().unwrap();
        symlink(external.path(), &path).unwrap();
        assert!(validate_prompt_mentions(d.path(), &token).is_err());
    }
}
