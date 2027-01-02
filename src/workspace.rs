pub mod worktrees;
use crate::rpc::command;
#[cfg(any(windows, test))]
#[path = "workspace/conpty_probe.rs"]
mod conpty_probe;
use anyhow::{Context as _, Result, ensure};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
#[cfg(not(windows))]
use std::io::Write;
use std::{
    collections::{BinaryHeap, HashMap, HashSet},
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::mpsc::{Receiver, sync_channel},
    thread,
};

const FILE_LIMIT: usize = 500;
const HIT_LIMIT: usize = 150;
const SCAN_LIMIT: usize = 100_000;
const SEARCH_BYTE_BUDGET: u64 = 128 * 1024 * 1024;

#[derive(Default, PartialEq, Eq)]
pub struct FileList {
    pub paths: Vec<PathBuf>,
    pub directories: HashSet<PathBuf>,
    pub truncated: bool,
    // One-level scans set this when ordering cannot be established for the
    // complete eligible range. Search results do not use this flag.
    pub scan_incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct DirectoryCursor {
    is_file: bool, // Directories sort before files.
    path: PathBuf,
}
impl DirectoryCursor {
    pub(crate) fn new(path: PathBuf, directory: bool) -> Self {
        Self {
            is_file: !directory,
            path,
        }
    }
}

#[derive(Default)]
pub struct SearchResults {
    pub hits: Vec<(PathBuf, usize, String)>,
    pub truncated: bool,
}

fn walk(start: &Path, depth: Option<usize>) -> ignore::Walk {
    ignore::WalkBuilder::new(start)
        .hidden(false)
        .require_git(false)
        .max_depth(depth)
        .follow_links(false)
        .filter_entry(|e| {
            e.depth() == 0
                || !matches!(
                    e.file_name().to_str(),
                    Some(".git" | "target" | "node_modules" | ".venv")
                )
        })
        .build()
}

fn inside_directory(root: &Path, relative: &Path) -> Result<(PathBuf, PathBuf)> {
    let root = root.canonicalize()?;
    ensure!(
        relative
            .components()
            .all(|part| matches!(part, Component::Normal(_))),
        "目录必须是项目内的相对路径"
    );
    let path = root.join(relative);
    let target = path.canonicalize()?;
    ensure!(
        target.starts_with(&root) && target.is_dir() && target == path,
        "只能访问项目内的真实目录"
    );
    Ok((root, target))
}

/// Scan one real directory only. Keep at most FILE_LIMIT + one transient key,
/// in a heap ordered by the same (directory first, native path) key on every
/// scan. Filesystem iteration order is not a stable pagination cursor.
/// A scan that reaches the budget or has walk errors is explicitly incomplete;
/// its bounded partial result must not be used to advance to another page.
pub(crate) fn directory_page(
    root: &Path,
    relative: &Path,
    after: Option<&DirectoryCursor>,
) -> Result<FileList> {
    directory_page_with_budget(root, relative, after, SCAN_LIMIT)
}

fn directory_page_with_budget(
    root: &Path,
    relative: &Path,
    after: Option<&DirectoryCursor>,
    scan_budget: usize,
) -> Result<FileList> {
    let (root, target) = inside_directory(root, relative)?;
    ensure!(
        after.is_none_or(|key| key.path.parent() == Some(relative)
            && key
                .path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))),
        "分页游标不在所选目录中"
    );
    let mut result = FileList::default();
    let mut page = BinaryHeap::with_capacity(FILE_LIMIT);
    for (n, entry) in walk(&target, Some(1)).enumerate() {
        if n >= scan_budget {
            result.scan_incomplete = true;
            break;
        }
        let Ok(entry) = entry else {
            result.scan_incomplete = true;
            continue;
        };
        if entry.error().is_some() {
            result.scan_incomplete = true;
        }
        if entry.depth() == 0 {
            continue;
        }
        let Some(kind) = entry.file_type() else {
            result.scan_incomplete = true;
            continue;
        };
        if !kind.is_dir() && !kind.is_file() {
            continue;
        }
        let Ok(path) = entry.path().strip_prefix(&root) else {
            continue;
        };
        if path.parent() != Some(relative) {
            continue;
        }
        let key = DirectoryCursor::new(path.to_owned(), kind.is_dir());
        if after.is_some_and(|cursor| &key <= cursor) {
            continue;
        }
        if page.len() < FILE_LIMIT {
            page.push(key);
        } else {
            result.truncated = true;
            if page.peek().is_some_and(|max| &key < max) {
                *page.peek_mut().expect("nonempty bounded page") = key;
            }
        }
    }
    // Recheck the real canonical directory path before accepting the scan.
    // A disappeared or redirected directory is not a page.
    ensure!(
        inside_directory(&root, relative)?.1 == target,
        "目录读取期间发生变化，请刷新"
    );
    for key in page.into_sorted_vec() {
        if !key.is_file {
            result.directories.insert(key.path.clone());
        }
        result.paths.push(key.path);
    }
    Ok(result)
}

#[cfg(test)]
pub(crate) fn directory(root: &Path, relative: &Path) -> Result<FileList> {
    directory_page(root, relative, None)
}

/// 文件名搜索遍历完整的忽略规则树，而不是当前视图或前 500 个文件。
pub fn find_files(root: &Path, query: &str) -> Result<FileList> {
    let root = root.canonicalize()?;
    let q = query.trim().to_lowercase();
    let mut result = FileList::default();
    for (n, entry) in walk(&root, None).enumerate() {
        if n >= SCAN_LIMIT {
            result.truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(path) = entry.path().strip_prefix(&root) else {
            continue;
        };
        if !path.to_string_lossy().to_lowercase().contains(&q) {
            continue;
        }
        if result.paths.len() >= FILE_LIMIT {
            result.truncated = true;
            break;
        }
        result.paths.push(path.to_owned());
    }
    result.paths.sort();
    Ok(result)
}

pub fn search_content(root: &Path, q: &str) -> Result<SearchResults> {
    let root = root.canonicalize()?;
    let mut result = SearchResults::default();
    if q.is_empty() {
        return Ok(result);
    }
    let query = q.to_lowercase();
    let mut bytes = 0u64;
    for (n, entry) in walk(&root, None).enumerate() {
        if n >= SCAN_LIMIT || bytes >= SEARCH_BYTE_BUDGET {
            result.truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(path) = entry.path().strip_prefix(&root) else {
            continue;
        };
        let Ok(target) = entry.path().canonicalize() else {
            continue;
        };
        if !target.starts_with(&root) || target != entry.path() {
            continue;
        }
        if !target
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 1_000_000)
        {
            continue;
        }
        let Ok(file) = fs::File::open(target) else {
            continue;
        };
        let mut buffer = Vec::new();
        if file.take(1_000_001).read_to_end(&mut buffer).is_err() {
            continue;
        }
        bytes += buffer.len() as u64;
        if buffer.len() > 1_000_000 || buffer.contains(&0) {
            continue;
        }
        let Ok(text) = String::from_utf8(buffer) else {
            continue;
        };
        for (line, value) in text.lines().enumerate() {
            let lower = value.to_lowercase();
            if !lower.contains(&query) {
                continue;
            }
            if result.hits.len() == HIT_LIMIT {
                result.truncated = true;
                return Ok(result);
            }
            // 保留命中附近的上下文，而不是只截取超长行的开头。
            let summary = match lower.find(&query) {
                Some(offset) if offset > 50 => {
                    let start =
                        value.floor_char_boundary(offset.min(value.len()).saturating_sub(40));
                    format!("…{}", value[start..].chars().take(160).collect::<String>())
                }
                _ => value.trim().chars().take(160).collect(),
            };
            result.hits.push((path.to_owned(), line + 1, summary));
        }
    }
    Ok(result)
}

/// 新建仅允许一个文件名，不跟随目录链接、不覆盖已存在的文件。
pub fn create_entry(
    root: &Path,
    relative: &Path,
    name: &str,
    is_directory: bool,
) -> Result<PathBuf> {
    let (root, target) = inside_directory(root, relative)?;
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    // Windows 设备名即使带后缀也不是普通文件名；跨平台统一拒绝。
    let reserved = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    ensure!(
        !name.trim().is_empty()
            && name != "."
            && name != ".."
            && !name.contains(['/', '\\', ':', '\0'])
            && !name.ends_with(['.', ' '])
            && !name.eq_ignore_ascii_case(".git")
            && !name.chars().any(char::is_control)
            && !reserved,
        "请输入一个有效的文件名，不包含目录分隔符"
    );
    let path = target.join(name);
    if is_directory {
        fs::create_dir(&path)?;
    } else {
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
    }
    Ok(path.strip_prefix(root)?.to_owned())
}

fn git_raw(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = command("git")
        .current_dir(root)
        .args(["--no-pager", "--literal-pathspecs", "-c", "color.ui=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        if output.stderr.is_empty() {
            String::from_utf8_lossy(&output.stdout)
        } else {
            String::from_utf8_lossy(&output.stderr)
        }
    );
    Ok(output.stdout)
}

pub fn git(root: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&git_raw(root, args)?).into_owned())
}

#[derive(Clone)]
pub struct Commit {
    pub oid: String,
    pub abbreviated: String,
    pub date: String,
    pub author: String,
    pub subject: String,
}

#[derive(Default)]
pub struct Repo {
    pub branch: String,
    pub branch_name: String,
    pub upstream: String,
    pub changes: Vec<(String, String)>,
    pub stats: HashMap<String, ChangeStats>,
    pub log: String,
    pub commits: Vec<Commit>,
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
    pub trees: Vec<worktrees::Worktree>,
    pub tree_error: Option<String>,
    pub current_tree: Option<PathBuf>,
}

/// Git numstat counts are optional for files not cost-effectively inspectable (e.g. very large untracked files).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub struct LineCount {
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub struct ChangeStats {
    pub staged: Option<LineCount>,
    pub working: Option<LineCount>,
}
impl ChangeStats {
    pub fn label(&self) -> String {
        let values = [self.staged, self.working];
        if values.iter().all(Option::is_none) {
            return "—".into();
        }
        let binary = values.iter().flatten().any(|v| v.binary);
        let added: usize = values.iter().flatten().map(|v| v.added).sum();
        let removed: usize = values.iter().flatten().map(|v| v.removed).sum();
        if binary && added == 0 && removed == 0 {
            "二进制".into()
        } else if binary {
            format!("+{added} -{removed} · 二进制")
        } else {
            format!("+{added} -{removed}")
        }
    }
    pub fn staged_label(&self) -> Option<String> {
        self.staged.map(|v| {
            if v.binary {
                "二进制".into()
            } else {
                format!("+{} -{}", v.added, v.removed)
            }
        })
    }
    pub fn working_label(&self) -> Option<String> {
        self.working.map(|v| {
            if v.binary {
                "二进制".into()
            } else {
                format!("+{} -{}", v.added, v.removed)
            }
        })
    }
}
fn parse_numstat(bytes: &[u8]) -> Result<HashMap<String, LineCount>> {
    let mut result = HashMap::new();
    for entry in std::str::from_utf8(bytes)?
        .split('\0')
        .filter(|s| !s.is_empty())
    {
        // --no-renames 和 -z 保证每项仅一个路径；路径本身可以包含 tab 或换行。
        let mut fields = entry.splitn(3, '\t');
        let a = fields.next().context("缺少新增行数")?;
        let b = fields.next().context("缺少删除行数")?;
        let path = fields.next().context("缺少文件路径")?;
        let count = if a == "-" && b == "-" {
            LineCount {
                binary: true,
                ..Default::default()
            }
        } else {
            LineCount {
                added: a.parse()?,
                removed: b.parse()?,
                binary: false,
            }
        };
        result.insert(path.into(), count);
    }
    Ok(result)
}
fn change_stats(root: &Path, changes: &[(String, String)]) -> HashMap<String, ChangeStats> {
    let mut result = HashMap::<String, ChangeStats>::new();
    for staged in [true, false] {
        let mut args = vec![
            "diff",
            "--numstat",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
        ];
        if staged {
            args.push("--cached");
        }
        args.push("--");
        if let Ok(counts) = git_raw(root, &args).and_then(|bytes| parse_numstat(&bytes)) {
            for (file, count) in counts {
                let stats = result.entry(file).or_default();
                if staged {
                    stats.staged = Some(count);
                } else {
                    stats.working = Some(count);
                }
            }
        }
    }
    // 未跟踪文件不在 git diff 中。仅扫描小型普通文件，且不跟随符号链接。
    let Ok(canonical_root) = root.canonicalize() else {
        return result;
    };
    let mut budget = 8 * 1024 * 1024;
    for (_, file) in changes
        .iter()
        .filter(|(status, _)| status == "??")
        .take(100)
    {
        let target = canonical_root.join(file);
        if target.canonicalize().ok().as_ref() != Some(&target)
            || !target.starts_with(&canonical_root)
        {
            continue;
        }
        let Ok(meta) = target.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() > 512 * 1024 || meta.len() > budget {
            continue;
        }
        let Ok(file_reader) = fs::File::open(&target) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file_reader
            .take(512 * 1024 + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() > 512 * 1024
        {
            continue;
        }
        budget = budget.saturating_sub(bytes.len() as u64);
        if target.canonicalize().ok().as_ref() != Some(&target) {
            continue;
        }
        let binary = bytes.contains(&0) || std::str::from_utf8(&bytes).is_err();
        let added = if binary {
            0
        } else {
            std::str::from_utf8(&bytes)
                .unwrap_or_default()
                .lines()
                .count()
        };
        result.entry(file.clone()).or_default().working = Some(LineCount {
            added,
            removed: 0,
            binary,
        });
    }
    result
}

fn parse_status(raw: &str) -> Result<(String, Vec<(String, String)>)> {
    let mut lines = raw.split('\0');
    let branch = lines
        .next()
        .unwrap_or("")
        .trim_start_matches("## ")
        .to_owned();
    let mut changes = Vec::new();
    for line in lines.filter(|line| !line.is_empty()) {
        ensure!(
            line.as_bytes().get(2) == Some(&b' '),
            "无法解析 Git 文件状态"
        );
        let code = line.get(..2).context("无效的 Git 状态")?;
        let path = line.get(3..).context("无效的 Git 路径")?;
        if !path.is_empty() {
            changes.push((code.into(), path.into()));
        }
    }
    Ok((branch, changes))
}

impl Repo {
    pub fn read(root: &Path) -> Result<Self> {
        ensure!(
            git(root, &["rev-parse", "--show-prefix"])?
                .trim()
                .is_empty(),
            "请打开 Git 仓库根目录以查看变更"
        );
        let raw = git_raw(
            root,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "-b",
                "--no-renames",
                "--untracked-files=all",
            ],
        )?;
        // 路径不能有损转换。若有无法表示的文件名，提示使用系统 Git 处理。
        let (branch, changes) = parse_status(
            std::str::from_utf8(&raw).context("存在非 UTF-8 文件名，请用系统 Git 处理")?,
        )?;
        let branch_name = git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .unwrap_or_default()
            .trim()
            .to_owned();
        let upstream = git(
            root,
            &[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ],
        )
        .unwrap_or_default()
        .trim()
        .to_owned();
        let branches = git(
            root,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads/"],
        )?
        .lines()
        .map(str::to_owned)
        .collect();
        let remotes = git(root, &["remote"])?.lines().map(str::to_owned).collect();
        let raw_log = git(
            root,
            &[
                "log",
                "-50",
                "-z",
                "--format=%H%x00%h%x00%ad%x00%an%x00%s",
                "--date=short",
            ],
        )
        .unwrap_or_default();
        let fields: Vec<_> = raw_log.split_terminator('\0').collect();
        let commits: Vec<_> = fields
            .chunks_exact(5)
            .map(|f| Commit {
                oid: f[0].into(),
                abbreviated: f[1].into(),
                date: f[2].into(),
                author: f[3].into(),
                subject: f[4].into(),
            })
            .collect();
        let log = commits
            .iter()
            .map(|c| {
                format!(
                    "{}   {}    {}  ·  {}",
                    c.abbreviated, c.date, c.subject, c.author
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let (trees, tree_error) = match worktrees::list(root) {
            Ok(rows) => (rows, None),
            Err(err) => (Vec::new(), Some(format!("{err:#}"))),
        };
        let current_tree = git_raw(root, &["rev-parse", "--show-toplevel"])
            .ok()
            .and_then(|raw| String::from_utf8(raw).ok())
            .and_then(|value| {
                value
                    .strip_suffix('\n')
                    .map(|p| PathBuf::from(p.trim_end_matches('\r')))
            });
        let stats = change_stats(root, &changes);
        Ok(Self {
            branch,
            branch_name,
            upstream,
            changes,
            stats,
            log,
            commits,
            branches,
            remotes,
            trees,
            tree_error,
            current_tree,
        })
    }

    pub fn staged(&self) -> usize {
        self.changes
            .iter()
            .filter(|(status, _)| !matches!(status.as_bytes().first().copied(), Some(b' ' | b'?')))
            .count()
    }
}

pub fn validate_branch(root: &Path, name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && !name.starts_with('-') && !name.contains("@{"),
        "请输入有效的分支名"
    );
    git(root, &["check-ref-format", "--branch", name])?;
    Ok(())
}

/// 普通 push 仅发送当前分支到它的上游；新分支则由用户明确选择远程名称。
pub fn push_current(root: &Path, publish_remote: Option<&str>) -> Result<String> {
    let branch = git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .context("当前为分离 HEAD，不能直接推送")?;
    let branch = branch.trim();
    validate_branch(root, branch)?;
    let (remote, target, publish) = if let Some(remote) = publish_remote {
        ensure!(
            git(root, &["remote"])?.lines().any(|r| r == remote),
            "远程仓库不存在"
        );
        (remote.to_owned(), format!("refs/heads/{branch}"), true)
    } else {
        let remote_key = format!("branch.{branch}.remote");
        let merge_key = format!("branch.{branch}.merge");
        let remote = git(root, &["config", "--get", &remote_key]).context("此分支尚未设置上游")?;
        let target = git(root, &["config", "--get", &merge_key]).context("此分支尚未设置上游")?;
        (remote.trim().into(), target.trim().into(), false)
    };
    ensure!(
        !remote.is_empty()
            && !remote.starts_with('-')
            && target.starts_with("refs/heads/")
            && !target.contains(char::is_whitespace),
        "上游分支配置无效"
    );
    let spec = format!("HEAD:{target}");
    let mut args = vec!["push"];
    if publish {
        args.push("--set-upstream");
    }
    args.extend(["--", remote.as_str(), spec.as_str()]);
    git(root, &args)
}

fn bounded_patch(mut patch: String) -> String {
    if patch.len() > 400_000 {
        patch.truncate(patch.floor_char_boundary(400_000));
        patch.push_str("\n… 差异已截短，请使用系统 Git 查看完整内容");
    }
    patch
}

pub fn diff(root: &Path, file: &str, status: &str) -> Result<String> {
    if status == "??" {
        return Ok(bounded_patch(
            crate::data::Document::open(root, Path::new(file))?.original,
        ));
    }
    let mut body = String::new();
    for (i, title) in ["已暂存", "工作区"].iter().enumerate() {
        let mut args = vec!["diff", "--no-ext-diff", "--no-textconv"];
        if i == 0 {
            args.push("--cached");
        }
        args.extend(["--", file]);
        let patch = git(root, &args)?;
        if !patch.is_empty() {
            body.push_str(&format!("── {title} ──\n{patch}\n"));
        }
    }
    Ok(bounded_patch(body))
}

pub fn commit_detail(root: &Path, oid: &str) -> Result<String> {
    ensure!(
        (oid.len() == 40 || oid.len() == 64) && oid.bytes().all(|b| b.is_ascii_hexdigit()),
        "无效的提交 ID"
    );
    Ok(bounded_patch(git(
        root,
        &[
            "show",
            "--format=fuller",
            "--stat",
            "--patch",
            "--no-ext-diff",
            "--no-textconv",
            oid,
            "--",
        ],
    )?))
}

/// 将任意用户输入先解析为提交对象 ID，再交给 diff，避免参数解释为 Git 选项。
fn resolve_commit(root: &Path, reference: &str) -> Result<String> {
    let reference = reference.trim();
    ensure!(
        !reference.is_empty() && reference.len() <= 256 && !reference.chars().any(char::is_control),
        "请输入有效的提交、标签或分支"
    );
    let expression = format!("{reference}^{{commit}}");
    let oid = git(
        root,
        &["rev-parse", "--verify", "--end-of-options", &expression],
    )?;
    let oid = oid.trim().to_owned();
    ensure!(
        (oid.len() == 40 || oid.len() == 64) && oid.bytes().all(|b| b.is_ascii_hexdigit()),
        "无法解析提交 ID"
    );
    Ok(oid)
}
/// 比较两次提交，或比较提交与当前工作区（含已暂存改动，不含未跟踪文件）。
pub fn compare_refs(root: &Path, left: &str, right: &str) -> Result<String> {
    let a = resolve_commit(root, left)?;
    let b = if right.trim().is_empty() {
        None
    } else {
        Some(resolve_commit(root, right)?)
    };
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--stat",
        "--patch",
        &a,
    ];
    if let Some(ref b) = b {
        args.push(b);
    }
    args.push("--");
    let patch = git(root, &args)?;
    let heading = format!(
        "── {} → {} ──\n",
        left.trim(),
        if b.is_some() {
            right.trim()
        } else {
            "工作区（不含未跟踪文件）"
        }
    );
    if patch.trim().is_empty() {
        Ok(format!("{heading}没有差异"))
    } else {
        Ok(bounded_patch(format!("{heading}{patch}")))
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct TextComparison {
    pub added: usize,
    pub removed: usize,
    pub approximate: bool,
    pub patch: String,
}
fn patch_line(output: &mut String, prefix: char, line: &str) {
    output.push(prefix);
    output.push_str(line.trim_end_matches('\n').trim_end_matches('\r'));
    output.push('\n');
    if !line.ends_with('\n') {
        output.push_str("\\ No newline at end of file\n");
    }
}
/// 内存中的草稿对比。一般使用 LCS 精确行差异，超大矩阵明确降级为变更区块。
pub fn compare_text(before: &str, after: &str) -> TextComparison {
    if before == after {
        return TextComparison {
            added: 0,
            removed: 0,
            approximate: false,
            patch: "没有差异".into(),
        };
    }
    let a: Vec<&str> = before.split_inclusive('\n').collect();
    let b: Vec<&str> = after.split_inclusive('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let old = &a[prefix..a.len() - suffix];
    let new = &b[prefix..b.len() - suffix];
    let mut patch = format!(
        "@@ -{},{} +{},{} @@\n",
        prefix + 1,
        old.len(),
        prefix + 1,
        new.len()
    );
    for line in &a[prefix.saturating_sub(3)..prefix] {
        patch_line(&mut patch, ' ', line);
    }
    let (mut added, mut removed) = (0, 0);
    let cols = new.len() + 1;
    let cells = (old.len() + 1).saturating_mul(cols);
    let approximate = cells > 1_000_000 && !old.is_empty() && !new.is_empty();
    if approximate || old.is_empty() || new.is_empty() {
        for line in old {
            patch_line(&mut patch, '-', line);
            removed += 1;
        }
        for line in new {
            patch_line(&mut patch, '+', line);
            added += 1;
        }
    } else {
        let mut lcs = vec![0u32; cells];
        for i in (0..old.len()).rev() {
            for j in (0..new.len()).rev() {
                lcs[i * cols + j] = if old[i] == new[j] {
                    1 + lcs[(i + 1) * cols + j + 1]
                } else {
                    lcs[(i + 1) * cols + j].max(lcs[i * cols + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < old.len() || j < new.len() {
            if i < old.len() && j < new.len() && old[i] == new[j] {
                patch_line(&mut patch, ' ', old[i]);
                i += 1;
                j += 1;
            } else if i < old.len()
                && (j == new.len() || lcs[(i + 1) * cols + j] >= lcs[i * cols + j + 1])
            {
                patch_line(&mut patch, '-', old[i]);
                i += 1;
                removed += 1;
            } else {
                patch_line(&mut patch, '+', new[j]);
                j += 1;
                added += 1;
            }
        }
    }
    for line in &a[a.len() - suffix..a.len() - suffix + suffix.min(3)] {
        patch_line(&mut patch, ' ', line);
    }
    let label = if approximate {
        "大型变更区块（行数为估计）"
    } else {
        "行差异"
    };
    let mut output = format!("{label} · +{added} -{removed}\n{patch}");
    if output.len() > 400_000 {
        output.truncate(output.floor_char_boundary(400_000));
        output.push_str("\n… 草稿差异已截短，原始草稿仍完整保留");
    }
    TextComparison {
        added,
        removed,
        approximate,
        patch: output,
    }
}

#[derive(Clone)]
enum Launch {
    Shell(String),
    Omp {
        runtime: String,
        label: String,
        args: Vec<String>,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct TerminalStyle {
    pub fg: u32,
    pub bg: u32,
    pub bold: bool,
}

pub struct TerminalSpan {
    pub text: String,
    pub width: u16,
    pub style: TerminalStyle,
}

const TERM_FG: u32 = 0xd9e2ec;
pub const TERM_BG: u32 = 0x131722;
const ANSI: [u32; 16] = [
    0x252936, 0xd76d79, 0x8acb88, 0xe8c37a, 0x7d9ee8, 0xcb92da, 0x82ced2, 0xd5d9e1, 0x70788a,
    0xff8b96, 0xa9e5a1, 0xffdc91, 0x9db8ff, 0xe8b4f1, 0xb3e7ea, 0xffffff,
];
fn color(value: vt100::Color, default: u32) -> u32 {
    match value {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        vt100::Color::Idx(n) if n < 16 => ANSI[n as usize],
        vt100::Color::Idx(n) if n < 232 => {
            let n = n - 16;
            let level = |c: u8| if c == 0 { 0u32 } else { 55 + u32::from(c) * 40 };
            (level(n / 36) << 16) | (level(n / 6 % 6) << 8) | level(n % 6)
        }
        vt100::Color::Idx(n) => {
            let v = 8 + u32::from(n - 232) * 10;
            (v << 16) | (v << 8) | v
        }
    }
}

/// 独立可测的按键编码：兼容应用光标模式、Ctrl 组合键和 Unicode 字符。
pub fn terminal_key(
    key: &str,
    text: Option<&str>,
    ctrl: bool,
    alt: bool,
    shift: bool,
    app_cursor: bool,
) -> String {
    if ctrl && alt && text.is_some_and(|s| !s.is_empty() && s.chars().all(|c| !c.is_control())) {
        // Windows AltGr（常用于输入多语言字符）不应被误判为 Ctrl 控制码。
        return text.unwrap_or_default().to_owned();
    }
    if ctrl {
        let control = match key {
            "space" | "@" => Some(0),
            "[" => Some(27),
            "\\" => Some(28),
            "]" => Some(29),
            "^" => Some(30),
            "_" => Some(31),
            "?" => Some(127),
            _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => {
                Some(key.as_bytes()[0] & 31)
            }
            _ => None,
        };
        if let Some(byte) = control {
            return (byte as char).to_string();
        }
    }
    let cursor_prefix = if app_cursor { "\x1bO" } else { "\x1b[" };
    let special = match key {
        "enter" => "\r",
        "space" => " ",
        "backspace" => "\x7f",
        "escape" => "\x1b",
        "up" => return format!("{cursor_prefix}A"),
        "down" => return format!("{cursor_prefix}B"),
        "right" => return format!("{cursor_prefix}C"),
        "left" => return format!("{cursor_prefix}D"),
        "tab" if shift => "\x1b[Z",
        "tab" => "\t",
        "delete" => "\x1b[3~",
        "insert" => "\x1b[2~",
        "home" => "\x1b[H",
        "end" => "\x1b[F",
        "pageup" => "\x1b[5~",
        "pagedown" => "\x1b[6~",
        "f1" => "\x1bOP",
        "f2" => "\x1bOQ",
        "f3" => "\x1bOR",
        "f4" => "\x1bOS",
        "f5" => "\x1b[15~",
        "f6" => "\x1b[17~",
        "f7" => "\x1b[18~",
        "f8" => "\x1b[19~",
        "f9" => "\x1b[20~",
        "f10" => "\x1b[21~",
        "f11" => "\x1b[23~",
        "f12" => "\x1b[24~",
        _ if ctrl => "",
        _ => text.unwrap_or_else(|| if key.chars().count() == 1 { key } else { "" }),
    };
    if alt && !special.is_empty() && !special.starts_with('\x1b') {
        format!("\x1b{special}")
    } else {
        special.to_owned()
    }
}

pub struct Terminal {
    pub id: uuid::Uuid,
    pub project: PathBuf,
    pub label: String,
    launch: Launch,
    master: Box<dyn MasterPty + Send>,
    child: Option<Box<dyn Child + Send + Sync>>,
    writer: std::sync::mpsc::SyncSender<Vec<u8>>,
    rx: Receiver<Vec<u8>>,
    parser: vt100::Parser,
    selection: Option<((u16, u16), (u16, u16))>,
    pub closed: bool,
    pub exit: String,
}
impl Terminal {
    pub(crate) fn is_omp_session(&self) -> bool {
        matches!(self.launch, Launch::Omp { .. })
    }
    pub fn start(project: &Path, host: &str) -> Result<Self> {
        let mut c = if host == "WSL" {
            ensure!(cfg!(windows), "WSL 仅适用于 Windows");
            CommandBuilder::new("wsl.exe")
        } else if !host.is_empty() {
            ensure!(
                !host.starts_with('-')
                    && !host.contains(char::is_whitespace)
                    && !host.chars().any(char::is_control),
                "请填写 SSH 主机名，例如 me@example.org"
            );
            let mut c = CommandBuilder::new("ssh");
            // 用户输入仅作为 host 单一参数，而不是一条 shell 命令。
            c.arg(host);
            c
        } else if cfg!(windows) {
            CommandBuilder::new("powershell.exe")
        } else {
            CommandBuilder::new(std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()))
        };
        c.cwd(project);
        Self::spawn(project, host, Launch::Shell(host.into()), c)
    }
    pub fn omp(project: &Path, runtime: &str, label: &str, args: &[&str]) -> Result<Self> {
        let mut c = CommandBuilder::new(crate::rpc::resolve_binary(runtime)?);
        c.args(args);
        c.cwd(if project.is_dir() && args != ["login"] {
            project.to_owned()
        } else {
            dirs::home_dir().unwrap_or_else(std::env::temp_dir)
        });
        Self::spawn(
            project,
            label,
            Launch::Omp {
                runtime: runtime.into(),
                label: label.into(),
                args: args.iter().map(|a| (*a).to_owned()).collect(),
            },
            c,
        )
    }
    fn spawn(project: &Path, host: &str, launch: Launch, mut c: CommandBuilder) -> Result<Self> {
        let pair = native_pty_system().openpty(PtySize {
            rows: 28,
            cols: 90,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        c.env("TERM", "xterm-256color");
        // On Windows portable-pty enables cursor inheritance. Establish the
        // asynchronous pipe handlers BEFORE starting the console child; a
        // ConPTY cursor query must not wait for the UI to poll/render.
        #[cfg(not(windows))]
        let child = pair.slave.spawn_command(c)?;
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let (tx, rx) = sync_channel(100);
        // 大段粘贴或慢速 SSH 写入不能阻塞 GPUI 事件循环。
        let (input_tx, input_rx) = sync_channel::<Vec<u8>>(32);
        #[cfg(windows)]
        let (probe_tx, probe_rx) = sync_channel::<bool>(1);
        #[cfg(windows)]
        thread::spawn(move || conpty_probe::write_input(writer, input_rx, probe_rx));
        #[cfg(not(windows))]
        thread::spawn(move || {
            let mut writer = writer;
            for bytes in input_rx {
                if writer
                    .write_all(&bytes)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut buf = [0; 8192];
            #[cfg(windows)]
            let mut probe = conpty_probe::StartupCursorProbe::default();
            #[cfg(windows)]
            let mut probe_tx = Some(probe_tx);
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                #[cfg(windows)]
                if probe_tx.is_some() {
                    let reply = probe.feed(&buf[..n]);
                    if probe.finished() {
                        // Separate one-shot control channel prevents a delayed
                        // user paste queue from taking precedence.
                        if let Some(sender) = probe_tx.take() {
                            let _ = sender.try_send(reply);
                        }
                    }
                }
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        #[cfg(windows)]
        let child = pair.slave.spawn_command(c)?;
        Ok(Self {
            id: uuid::Uuid::new_v4(),
            project: project.into(),
            label: if host.is_empty() {
                "本地".into()
            } else {
                host.into()
            },
            launch,
            master: pair.master,
            child: Some(child),
            writer: input_tx,
            rx,
            parser: vt100::Parser::new(28, 90, 3000),
            selection: None,
            closed: false,
            exit: String::new(),
        })
    }
    pub fn size(&self) -> (u16, u16) {
        self.parser.screen().size()
    }
    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<bool> {
        let rows = rows.clamp(4, 100);
        let cols = cols.clamp(20, 240);
        if self.size() == (rows, cols) {
            return Ok(false);
        }
        if !self.closed {
            self.master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })?;
        }
        let old = self.parser.screen().size();
        let cuts_wide = cols < old.1
            && (0..old.0).any(|row| {
                self.parser
                    .screen()
                    .cell(row, cols - 1)
                    .is_some_and(|cell| cell.is_wide())
            });
        // vt100 0.16.2 在截断宽字符的后续写入中可能 panic；该边缘情况重新解析当前屏幕。
        if cuts_wide {
            let current = self.parser.screen().contents_formatted();
            self.parser = vt100::Parser::new(rows, cols, 3000);
            self.process(&current);
        } else if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.parser.screen_mut().set_size(rows, cols);
        }))
        .is_err()
        {
            self.parser = vt100::Parser::new(rows, cols, 3000);
        }
        self.selection = None;
        Ok(true)
    }
    fn process(&mut self, bytes: &[u8]) {
        // 终端输出来自任意子进程；解析器异常仅重置当前屏幕，不使工作台崩溃。
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.parser.process(bytes)))
            .is_err()
        {
            let (rows, cols) = self.size();
            self.parser = vt100::Parser::new(rows, cols, 3000);
            self.parser.process(b"\r\n[terminal parser recovered]\r\n");
        }
    }
    pub fn poll(&mut self) -> bool {
        let mut dirty = false;
        for bytes in self.rx.try_iter().take(50).collect::<Vec<_>>() {
            self.process(&bytes);
            self.selection = None;
            dirty = true;
        }
        if !self.closed {
            if let Some(child) = self.child.as_mut() {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        self.closed = true;
                        self.exit = format!("进程已退出 · {status}");
                        dirty = true;
                    }
                    Err(err) => {
                        self.closed = true;
                        self.exit = format!("进程状态读取失败 · {err}");
                        dirty = true;
                    }
                    Ok(None) => {}
                }
            }
        }
        dirty
    }
    pub fn restart(&mut self) -> Result<()> {
        ensure!(self.closed, "请先关闭正在运行的进程");
        let mut next = match &self.launch {
            Launch::Shell(host) => Self::start(&self.project, host)?,
            Launch::Omp {
                runtime,
                label,
                args,
            } => {
                let args = args.iter().map(String::as_str).collect::<Vec<_>>();
                Self::omp(&self.project, runtime, label, &args)?
            }
        };
        let (rows, cols) = self.size();
        next.resize(rows, cols)?;
        *self = next;
        Ok(())
    }
    pub fn application_cursor(&self) -> bool {
        self.parser.screen().application_cursor()
    }
    pub fn input(&mut self, text: &str) -> Result<()> {
        ensure!(!self.closed, "终端进程已退出，请重启");
        if text.is_empty() {
            return Ok(());
        }
        ensure!(text.len() <= 65_536, "单次输入不能超过 64 KB");
        self.parser.screen_mut().set_scrollback(0);
        self.selection = None;
        self.writer
            .try_send(text.as_bytes().to_vec())
            .context("终端输入队列已满或进程已退出")?;
        Ok(())
    }
    pub fn paste(&mut self, text: &str) -> Result<()> {
        // 防止剪贴板中的 ESC 提前结束 bracketed-paste 模式。
        let value = text.replace("\r\n", "\n").replace('\x1b', "");
        if self.parser.screen().bracketed_paste() {
            self.input(&format!("\x1b[200~{value}\x1b[201~"))
        } else {
            self.input(&value.replace('\n', "\r"))
        }
    }
    pub fn scroll(&mut self, delta: isize) {
        let n = self
            .parser
            .screen()
            .scrollback()
            .saturating_add_signed(delta);
        self.parser.screen_mut().set_scrollback(n);
        self.selection = None;
    }
    pub fn scrollback(&self) -> usize {
        self.parser.screen().scrollback()
    }
    pub fn select_start(&mut self, row: u16, col: u16, whole_line: bool) {
        if whole_line {
            self.selection = Some(((row, 0), (row, self.size().1 - 1)));
        } else {
            self.selection = Some(((row, col), (row, col)));
        }
    }
    pub fn select_end(&mut self, row: u16, col: u16) {
        if let Some((_, end)) = &mut self.selection {
            *end = (row, col);
        }
    }
    fn selected_range(&self) -> Option<((u16, u16), (u16, u16))> {
        let (a, b) = self.selection?;
        if a == b {
            return None;
        }
        Some((a.min(b), a.max(b)))
    }
    /// Query selection state without collecting text on every render.
    pub fn has_selection(&self) -> bool {
        self.selected_range().is_some()
    }
    pub fn selected_text(&self) -> Option<String> {
        let (mut start, mut end) = self.selected_range()?;
        let screen = self.parser.screen();
        if screen
            .cell(start.0, start.1)
            .is_some_and(|c| c.is_wide_continuation())
        {
            start.1 = start.1.saturating_sub(1);
        }
        let step = if screen.cell(end.0, end.1).is_some_and(|c| c.is_wide()) {
            2
        } else {
            1
        };
        end.1 = end.1.saturating_add(step).min(self.size().1);
        Some(screen.contents_between(start.0, start.1, end.0, end.1))
    }
    pub fn contents(&self) -> String {
        self.parser.screen().contents()
    }
    /// 按相同颜色/粗体属性合并连续字符，避免为每个单元创建一个 UI 节点。
    pub fn spans(&self) -> Vec<Vec<TerminalSpan>> {
        let screen = self.parser.screen();
        let (rows, cols) = self.size();
        let cursor = screen.cursor_position();
        let selection = self.selected_range();
        (0..rows)
            .map(|row| {
                let mut spans: Vec<TerminalSpan> = Vec::new();
                for col in 0..cols {
                    let Some(cell) = screen.cell(row, col) else {
                        continue;
                    };
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    let width = if cell.is_wide() && col + 1 < cols {
                        2
                    } else {
                        1
                    };
                    let mut fg = color(cell.fgcolor(), TERM_FG);
                    let mut bg = color(cell.bgcolor(), TERM_BG);
                    if cell.inverse() {
                        std::mem::swap(&mut fg, &mut bg);
                    }
                    let selected = selection.is_some_and(|(start, end)| {
                        (row, col) <= end && (row, col + width - 1) >= start
                    });
                    if selected {
                        fg = 0xffffff;
                        bg = 0x315ca9;
                    } else if !screen.hide_cursor()
                        && screen.scrollback() == 0
                        && cursor == (row, col)
                    {
                        std::mem::swap(&mut fg, &mut bg);
                    }
                    let style = TerminalStyle {
                        fg,
                        bg,
                        bold: cell.bold(),
                    };
                    let text = if cell.has_contents() {
                        cell.contents()
                    } else {
                        " "
                    };
                    if let Some(last) = spans.last_mut().filter(|last| last.style == style) {
                        last.text.push_str(text);
                        last.width += width;
                    } else {
                        spans.push(TerminalSpan {
                            text: text.into(),
                            width,
                            style,
                        });
                    }
                }
                spans
            })
            .collect()
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        // Drop 不等待子进程，以免关闭一个终端时卡死整个窗口。
        if let Some(mut child) = self.child.take() {
            thread::spawn(move || {
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn git_review_and_branch_history() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        git(p, &["init"]).unwrap();
        git(p, &["config", "user.name", "Studio Test"]).unwrap();
        git(p, &["config", "user.email", "studio@example.invalid"]).unwrap();
        std::fs::write(p.join("a b"), "hello").unwrap();
        assert_eq!(Repo::read(p).unwrap().changes[0].1, "a b");
        git(p, &["add", "--", "a b"]).unwrap();
        assert!(diff(p, "a b", "A ").unwrap().contains("+hello"));
        assert_eq!(Repo::read(p).unwrap().staged(), 1);
        git(p, &["reset", "--", "a b"]).unwrap();
        assert_eq!(Repo::read(p).unwrap().changes[0].0, "??");
        git(p, &["add", "--", "a b"]).unwrap();
        git(p, &["commit", "-m", "first"]).unwrap();
        let repo = Repo::read(p).unwrap();
        assert_eq!(repo.commits[0].subject, "first");
        assert!(
            commit_detail(p, &repo.commits[0].oid)
                .unwrap()
                .contains("hello")
        );
        validate_branch(p, "feature/test").unwrap();
        assert!(validate_branch(p, "-invalid").is_err());
        git(p, &["switch", "-c", "feature/test"]).unwrap();
        assert_eq!(Repo::read(p).unwrap().branch_name, "feature/test");
    }
    #[test]
    fn lazy_directory_and_full_search() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        fs::create_dir(p.join("src")).unwrap();
        fs::write(p.join("root.txt"), "root").unwrap();
        fs::write(p.join("src/b.rs"), "hello\nWorld").unwrap();
        fs::create_dir(p.join("node_modules")).unwrap();
        fs::write(p.join("node_modules/b.rs"), "world").unwrap();
        let root = directory(p, Path::new("")).unwrap();
        assert!(root.directories.contains(Path::new("src")));
        assert!(!root.paths.contains(&PathBuf::from("src/b.rs")));
        assert!(!root.paths.contains(&PathBuf::from("node_modules")));
        assert_eq!(
            directory(p, Path::new("src")).unwrap().paths,
            [PathBuf::from("src/b.rs")]
        );
        assert_eq!(
            find_files(p, "b.rs").unwrap().paths,
            [PathBuf::from("src/b.rs")]
        );
        assert_eq!(search_content(p, "world").unwrap().hits[0].1, 2);
        assert!(create_entry(p, Path::new("src"), "../escape", false).is_err());
        assert!(create_entry(p, Path::new("src"), "CON.txt", false).is_err());
        assert!(create_entry(p, Path::new("src"), "bad\nname", false).is_err());
        let path = create_entry(p, Path::new("src"), "new.rs", false).unwrap();
        assert_eq!(path, PathBuf::from("src/new.rs"));
        assert!(create_entry(p, Path::new("src"), "new.rs", false).is_err());
    }
    #[test]
    fn wide_directory_stable_pages_include_later_empty_dirs_and_files() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        for n in (0..510).rev() {
            fs::create_dir(root.join(format!("d{n:04}"))).unwrap();
        }
        for name in ["a.txt", "z.txt", "skipme"] {
            fs::write(root.join(name), "fixture").unwrap();
        }
        fs::write(root.join(".ignore"), "skipme\n").unwrap();
        fs::create_dir(root.join("node_modules")).unwrap();
        fs::write(root.join("d0000/deeper.txt"), "fixture").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("d0000"), root.join("link")).unwrap();

        let first = directory_page(root, Path::new(""), None).unwrap();
        assert_eq!(first.paths.len(), FILE_LIMIT);
        assert!(first.truncated && !first.scan_incomplete);
        assert_eq!(first.paths.first(), Some(&PathBuf::from("d0000")));
        assert_eq!(first.paths.last(), Some(&PathBuf::from("d0499")));
        assert!(first.paths.iter().all(|p| first.directories.contains(p)));
        assert!(first == directory_page(root, Path::new(""), None).unwrap());

        let last = first.paths.last().unwrap().clone();
        let after = DirectoryCursor::new(last, true);
        let second = directory_page(root, Path::new(""), Some(&after)).unwrap();
        assert!(!second.truncated && !second.scan_incomplete);
        assert_eq!(second.directories.len(), 10);
        assert_eq!(second.paths.first(), Some(&PathBuf::from("d0500")));
        assert_eq!(second.paths.last(), Some(&PathBuf::from("z.txt")));
        assert!(second.paths.contains(&PathBuf::from("a.txt")));
        assert!(second.paths.iter().all(|p| !first.paths.contains(p)));
        for excluded in ["skipme", "node_modules", "link", "d0000/deeper.txt"] {
            assert!(!second.paths.contains(&PathBuf::from(excluded)));
        }
        assert!(directory_page(root, Path::new("d0000"), Some(&after)).is_err());
        let unsafe_cursor = DirectoryCursor::new(PathBuf::from("../outside"), true);
        assert!(directory_page(root, Path::new(""), Some(&unsafe_cursor)).is_err());

        let incomplete = directory_page_with_budget(root, Path::new(""), None, 12).unwrap();
        assert!(incomplete.scan_incomplete);
        assert!(incomplete.paths.len() < 12);
    }

    #[test]
    fn search_is_not_limited_to_first_five_hundred_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        for n in 0..520 {
            fs::write(p.join(format!("a{n:04}.txt")), "nothing").unwrap();
        }
        fs::write(p.join("needle.rs"), "unique_match").unwrap();
        assert_eq!(
            search_content(p, "unique_match").unwrap().hits[0].0,
            PathBuf::from("needle.rs")
        );
    }
    #[test]
    fn keyboard_sequences_and_unicode() {
        assert_eq!(
            terminal_key("你", Some("你"), false, false, false, false),
            "你"
        );
        assert_eq!(terminal_key("c", None, true, false, false, false), "\x03");
        assert_eq!(
            terminal_key("up", None, false, false, false, true),
            "\x1bOA"
        );
        assert_eq!(
            terminal_key("tab", None, false, false, true, false),
            "\x1b[Z"
        );
        assert_eq!(terminal_key("e", Some("€"), true, true, false, false), "€");
    }
    #[test]
    fn isolated_push_only_current_branch() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("local");
        let remote = d.path().join("remote");
        fs::create_dir(&p).unwrap();
        fs::create_dir(&remote).unwrap();
        git(&remote, &["init", "--bare"]).unwrap();
        git(&p, &["init"]).unwrap();
        git(&p, &["config", "user.name", "Studio Test"]).unwrap();
        git(&p, &["config", "user.email", "studio@example.invalid"]).unwrap();
        fs::write(p.join("text"), "hi").unwrap();
        git(&p, &["add", "--", "text"]).unwrap();
        git(&p, &["commit", "-m", "test"]).unwrap();
        git(&p, &["switch", "-c", "test-branch"]).unwrap();
        git(&p, &["remote", "add", "origin", remote.to_str().unwrap()]).unwrap();
        push_current(&p, Some("origin")).unwrap();
        assert!(git(&remote, &["show-ref", "--verify", "refs/heads/test-branch"]).is_ok());
        push_current(&p, None).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn native_pty_selected_output_quote_is_bounded_and_tab_scoped() {
        use crate::terminal_quote::{Destination, Offer};
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        fn fixture(project: &Path) -> Terminal {
            let mut cmd = CommandBuilder::new("/bin/sh");
            cmd.env_clear();
            cmd.env("PATH", "/usr/bin:/bin");
            cmd.cwd(project);
            cmd.args([
                "-c",
                "printf 'UNSELECTED_BEFORE\nSELECTED_FIXTURE @./example.txt\nUNSELECTED_AFTER\n'",
            ]);
            let mut t = Terminal::spawn(project, "", Launch::Shell(String::new()), cmd).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline {
                t.poll();
                if t.closed && t.contents().contains("UNSELECTED_AFTER") {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(t.closed && t.contents().contains("SELECTED_FIXTURE"));
            t
        }
        let mut first = fixture(root.path());
        let second = fixture(other.path());
        assert!(!first.has_selection());
        assert!(first.selected_text().is_none());
        assert!(second.selected_text().is_none());
        let line = "SELECTED_FIXTURE @./example.txt";
        let row = first
            .parser
            .screen()
            .rows(0, first.size().1)
            .position(|text| text.trim() == line)
            .unwrap() as u16;
        first.select_start(row, 0, false);
        first.select_end(row, line.len() as u16 - 1);
        assert!(first.has_selection());
        assert_eq!(first.selected_text().as_deref(), Some(line));
        let destination = Destination {
            project: root.path().to_owned(),
            terminal: first.id,
            session_index: 1,
            session_id: "synthetic-session".to_owned(),
        };
        let offer = Offer::new(destination.clone(), first.selected_text().unwrap(), false).unwrap();
        let next = offer.append(&destination, "latest user draft").unwrap();
        assert!(next.starts_with("latest user draft\n\n"));
        assert!(next.contains("SELECTED_FIXTURE \\u{0040}./example.txt"));
        assert!(!next.contains("UNSELECTED_BEFORE") && !next.contains("UNSELECTED_AFTER"));
        let other_destination = Destination {
            terminal: second.id,
            ..destination.clone()
        };
        assert!(
            offer
                .append(&other_destination, "latest user draft")
                .is_err()
        );
        let other_project = Destination {
            project: second.project.clone(),
            ..destination.clone()
        };
        assert!(offer.append(&other_project, "latest user draft").is_err());
        first.scroll(1);
        assert!(!first.has_selection());
        assert!(first.selected_text().is_none());
        assert_eq!(
            offer.append(&destination, "latest user draft").unwrap(),
            next
        );
    }
    #[cfg(unix)]
    #[test]
    fn native_pty_resize_unicode_colors_selection_and_restart() {
        let d = tempfile::tempdir().unwrap();
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.env("PS1", "");
        cmd.env("PS2", "");
        cmd.cwd(d.path());
        let mut terminal =
            Terminal::spawn(d.path(), "", Launch::Shell(String::new()), cmd).unwrap();
        assert!(terminal.resize(12, 70).unwrap());
        assert_eq!(terminal.size(), (12, 70));
        terminal
            .input("stty size; printf '\\033[31m中文\\033[0m\\n'; exit\r")
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            terminal.poll();
            let text = terminal.contents();
            if terminal.closed && text.lines().any(|line| line.trim() == "中文") {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(terminal.closed, "PTY did not exit");
        let text = terminal.contents();
        assert!(text.lines().any(|line| line.trim() == "12 70"), "{text}");
        assert!(text.lines().any(|line| line.trim() == "中文"), "{text}");
        let row = terminal
            .parser
            .screen()
            .rows(0, 70)
            .position(|line| line.starts_with("中文"))
            .unwrap() as u16;
        assert!(
            terminal.spans()[row as usize]
                .iter()
                .any(|span| span.text.contains("中文") && span.style.fg == ANSI[1])
        );
        terminal.select_start(row, 0, false);
        terminal.select_end(row, 3);
        assert_eq!(terminal.selected_text().as_deref(), Some("中文"));
        terminal.restart().unwrap();
        assert_eq!(terminal.size(), (12, 70));
        assert!(!terminal.closed);
    }

    #[cfg(windows)]
    #[test]
    fn native_pty_windows_conpty_resize_unicode_colors_selection_and_restart() {
        use std::time::{Duration, Instant};

        // Build a tiny native console-subsystem child in a temporary
        // directory using our existing Rust toolchain. No shell profile,
        // PowerShell/.NET initialization, external binary, or model call.
        // The direct Win32 child proves real ReadConsoleW/WriteConsoleW
        // and GetConsoleScreenBufferInfo behavior rather than pipe I/O.
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("conpty-fixture.rs");
        let executable = root.path().join("conpty-fixture.exe");
        fs::write(&source, include_str!("workspace/conpty_child.rs")).unwrap();
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let compiled = crate::rpc::command(rustc)
            .args([
                "--edition=2024",
                "--crate-type",
                "bin",
                "--crate-name",
                "studio_conpty_fixture",
                "-C",
                "debuginfo=0",
            ])
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("could not run the installed Rust compiler");
        assert!(
            compiled.status.success(),
            "could not compile native console fixture: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        assert!(executable.is_file());

        // The app's explicit executable/args terminal entry point has the
        // normal ConPTY process, resize, input, parser, selection and exact
        // restart behavior without loading the user's regular shell profile.
        let mut terminal = Terminal::omp(
            root.path(),
            executable.to_str().unwrap(),
            "ConPTY fixture",
            &[],
        )
        .unwrap();

        fn wait_marker(terminal: &mut Terminal, marker: &str) {
            let deadline = Instant::now() + Duration::from_secs(25);
            loop {
                terminal.poll();
                if terminal.contents().contains(marker) {
                    return;
                }
                if terminal.closed || Instant::now() >= deadline {
                    panic!(
                        "ConPTY missing {marker}; exit={}; contents={:?}",
                        terminal.exit,
                        terminal.contents()
                    );
                }
                thread::sleep(Duration::from_millis(20));
            }
        }

        fn probe_round(terminal: &mut Terminal, resize: bool) {
            wait_marker(terminal, "STUDIO_PTY_READY");
            if resize {
                assert!(terminal.resize(12, 70).unwrap());
            } else {
                assert_eq!(terminal.size(), (12, 70));
            }
            assert_eq!(terminal.size(), (12, 70));
            let actual = terminal.master.get_size().unwrap();
            assert_eq!((actual.rows, actual.cols), (12, 70));
            terminal.input("probe中文\r").unwrap();
            wait_marker(terminal, "STUDIO_PTY_COLOR_READY");
            let text = terminal.contents();
            assert!(text.contains("STUDIO_PTY_INPUT_OK"), "{text:?}");
            // This value comes from the *child's* console WindowHeight/Width,
            // not the app's vt100 parser or portable-pty's cached size.
            assert!(text.contains("STUDIO_PTY_SIZE=12x70"), "{text:?}");
            assert!(!terminal.closed);
            fn is_red(fg: u32) -> bool {
                let red = (fg >> 16) & 255;
                let green = (fg >> 8) & 255;
                let blue = fg & 255;
                red > green + 30 && red > blue + 30
            }
            let screen = terminal.parser.screen();
            let (_, cols) = terminal.size();
            let row = screen
                .rows(0, cols)
                .position(|line| line.trim() == "中文")
                .expect("missing standalone CJK output (not merely the input echo)")
                as u16;
            let col = (0..cols.saturating_sub(3))
                .find(|&col| {
                    screen
                        .cell(row, col)
                        .is_some_and(|cell| cell.contents() == "中")
                        && screen
                            .cell(row, col + 2)
                            .is_some_and(|cell| cell.contents() == "文")
                        && screen
                            .cell(row, col)
                            .is_some_and(|cell| is_red(color(cell.fgcolor(), TERM_FG)))
                })
                .expect("missing colored wide CJK cell");
            // ConPTY may re-encode a console color as an RGB value rather
            // than preserving the exact ANSI index. Verify actual rendered
            // red foreground on the two Chinese characters via app spans.
            assert!(
                terminal.spans()[usize::from(row)]
                    .iter()
                    .any(|span| span.text.contains("中文") && is_red(span.style.fg)),
                "{text:?}"
            );
            terminal.select_start(row, col, false);
            terminal.select_end(row, col + 3);
            assert_eq!(terminal.selected_text().as_deref(), Some("中文"));
            terminal.input("quit\r").unwrap();
            let deadline = Instant::now() + Duration::from_secs(15);
            while !terminal.closed && Instant::now() < deadline {
                terminal.poll();
                thread::sleep(Duration::from_millis(20));
            }
            assert!(terminal.closed, "ConPTY fixture did not exit");
            assert!(terminal.exit.contains("Success"), "{}", terminal.exit);
            println!(
                "ConPTY round passed: actual child resize=12x70, Unicode input/output, red ANSI cell, selection, clean exit"
            );
        }

        probe_round(&mut terminal, true);
        let old_id = terminal.id;
        terminal.restart().unwrap();
        assert_ne!(terminal.id, old_id);
        assert_eq!(terminal.size(), (12, 70));
        assert!(!terminal.closed);
        probe_round(&mut terminal, false);
        println!("ConPTY restart passed: identical controlled command and preserved size");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_external_tree_is_not_read_or_created() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), "external_unique").unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).unwrap();
        assert!(
            !directory(root.path(), Path::new(""))
                .unwrap()
                .paths
                .contains(&PathBuf::from("linked"))
        );
        assert!(directory(root.path(), Path::new("linked")).is_err());
        assert!(
            search_content(root.path(), "external_unique")
                .unwrap()
                .hits
                .is_empty()
        );
        assert!(create_entry(root.path(), Path::new("linked"), "new.txt", false).is_err());
        assert!(!outside.path().join("new.txt").exists());
    }
    #[test]
    fn git_numstat_tracks_staged_worktree_and_untracked() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        git(p, &["init"]).unwrap();
        git(p, &["config", "user.name", "Studio Test"]).unwrap();
        git(p, &["config", "user.email", "studio@example.invalid"]).unwrap();
        fs::write(p.join("space file"), "first\n").unwrap();
        git(p, &["add", "--", "space file"]).unwrap();
        git(p, &["commit", "-m", "base"]).unwrap();
        fs::write(p.join("space file"), "first\nsecond\n").unwrap();
        git(p, &["add", "--", "space file"]).unwrap();
        fs::write(p.join("space file"), "first\nsecond\nthird\n").unwrap();
        fs::write(p.join("new.txt"), "1\n2").unwrap();
        fs::write(p.join("bin"), [0, 1, 2]).unwrap();
        let repo = Repo::read(p).unwrap();
        assert_eq!(repo.stats["space file"].staged.unwrap().added, 1);
        assert_eq!(repo.stats["space file"].working.unwrap().added, 1);
        assert_eq!(repo.stats["new.txt"].working.unwrap().added, 2);
        assert!(repo.stats["bin"].working.unwrap().binary);
        let patch = compare_refs(p, "HEAD", "").unwrap();
        assert!(patch.contains("+second") && patch.contains("+third"));
        assert!(compare_refs(p, "--help", "").is_err());
        assert!(
            compare_refs(p, "HEAD", "HEAD")
                .unwrap()
                .contains("没有差异")
        );
        assert_eq!(
            parse_numstat(b"2\t3\twith\ttab\0").unwrap()["with\ttab"],
            LineCount {
                added: 2,
                removed: 3,
                binary: false
            }
        );
    }
    #[test]
    fn compare_draft_exact_and_bounded_large() {
        let diff = compare_text("a\nb\nc\n", "a\nx\nc\ny\n");
        assert_eq!((diff.added, diff.removed, diff.approximate), (2, 1, false));
        assert!(diff.patch.contains("+x\n") && diff.patch.contains("-b\n"));
        assert_eq!(compare_text("a", "a").added, 0);
        assert_eq!(compare_text("a", "a\n").removed, 1);
        let before = "a\n".repeat(1500);
        let after = "b\n".repeat(1500);
        assert!(compare_text(&before, &after).approximate);
    }
}
