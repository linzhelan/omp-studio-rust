//! Structured, fail-closed management of Git-registered local worktrees.
//! No Git branch or filesystem path is deleted by hand.
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

// The project path, not an inherited alternate index/GIT_DIR, controls
// this operation. Disable fsmonitor (a repo-configured executable) even
// for read-only probes. No network action is used by this module.
fn git_raw(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut command = crate::rpc::command("git");
    command
        .current_dir(root)
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "color.ui=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_PREFIX",
        "GIT_NAMESPACE",
        "GIT_QUARANTINE_PATH",
    ] {
        command.env_remove(key);
    }
    let output = command.output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        })
    );
    Ok(output.stdout)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub primary: bool,
    pub bare: bool,
    pub detached: bool,
    pub locked: Option<String>,
    pub prunable: Option<String>,
}

pub fn display(value: &str) -> String {
    value
        .chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

/// -z disables C quoting and separates fields with NUL; an empty field
/// terminates a complete record. Never split paths/reasons on whitespace.
pub fn parse(raw: &[u8]) -> Result<Vec<Worktree>> {
    ensure!(raw.len() <= 4 * 1024 * 1024, "工作树列表超过安全限制");
    let text = std::str::from_utf8(raw).context("工作树列表含非 UTF-8 字段；请用系统 Git 查看")?;
    ensure!(
        !text.is_empty() && text.ends_with("\0\0"),
        "工作树列表格式不完整"
    );
    let mut rows = Vec::new();
    let mut paths = HashSet::new();
    let mut fields = text.split_terminator('\0');
    while let Some(first) = fields.next() {
        let value = first
            .strip_prefix("worktree ")
            .context("Git 工作树记录缺少路径")?;
        let path = PathBuf::from(value);
        ensure!(
            path.is_absolute() && paths.insert(path.clone()),
            "Git 返回相对或重复工作树路径"
        );
        let mut row = Worktree {
            path,
            head: None,
            branch: None,
            primary: rows.is_empty(),
            bare: false,
            detached: false,
            locked: None,
            prunable: None,
        };
        let mut keys = HashSet::new();
        loop {
            let field = fields.next().context("工作树记录缺少结束符")?;
            if field.is_empty() {
                break;
            }
            let (key, value) = field.split_once(' ').unwrap_or((field, ""));
            ensure!(keys.insert(key), "重复 Git 工作树字段");
            match key {
                "HEAD"
                    if matches!(value.len(), 40 | 64)
                        && value.bytes().all(|b| b.is_ascii_hexdigit()) =>
                {
                    row.head = Some(value.to_owned())
                }
                "branch" if value.starts_with("refs/heads/") && value.len() > 11 => {
                    row.branch = Some(value.to_owned())
                }
                "bare" if value.is_empty() => row.bare = true,
                "detached" if value.is_empty() => row.detached = true,
                "locked" => row.locked = Some(value.to_owned()),
                "prunable" => row.prunable = Some(value.to_owned()),
                _ => anyhow::bail!("未知或无效的工作树字段；请使用系统 Git"),
            }
        }
        ensure!(
            if row.bare {
                row.primary && row.head.is_none() && row.branch.is_none() && !row.detached
            } else {
                row.head.is_some() && (row.branch.is_some() != row.detached)
            },
            "Git 工作树 HEAD/branch/状态不完整"
        );
        ensure!(rows.len() < 4096, "工作树数量超过安全限制");
        rows.push(row);
    }
    ensure!(!rows.is_empty(), "没有 Git 注册工作树");
    Ok(rows)
}

pub fn list(root: &Path) -> Result<Vec<Worktree>> {
    parse(&git_raw(root, &["worktree", "list", "--porcelain", "-z"])?)
}

fn safe_directory(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.is_absolute()
            && path
                .to_str()
                .is_some_and(|s| !s.chars().any(char::is_control)),
        "工作树路径包含控制字符或无法无损表示"
    );
    // Fail closed: don't traverse a swapped symlink/reparse directory for
    // destructive operations. A Windows junction is also a reparse point.
    for component in path.ancestors() {
        let meta = fs::symlink_metadata(component).context("工作树目录缺失或不可访问")?;
        ensure!(
            meta.is_dir() && !meta.file_type().is_symlink(),
            "工作树路径包含链接或非目录"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(meta.file_attributes() & 0x400 == 0, "工作树路径含重解析点");
        }
    }
    path.canonicalize().context("不能核验工作树目录")
}

fn path_output(root: &Path, args: &[&str]) -> Result<PathBuf> {
    let raw = git_raw(root, args)?;
    let text = std::str::from_utf8(&raw).context("Git 路径无法无损表示")?;
    let value = text.strip_suffix('\n').context("Git 路径输出不完整")?;
    #[cfg(windows)]
    let value = value.strip_suffix('\r').unwrap_or(value);
    ensure!(!value.chars().any(char::is_control), "Git 路径含控制字符");
    safe_directory(&PathBuf::from(value))
}

fn top(root: &Path) -> Result<PathBuf> {
    path_output(
        root,
        &["rev-parse", "--path-format=absolute", "--show-toplevel"],
    )
}

fn common(root: &Path) -> Result<PathBuf> {
    path_output(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
}

fn registered(root: &Path, expected: &Worktree) -> Result<(Worktree, PathBuf)> {
    let source = safe_directory(root)?;
    ensure!(top(&source)? == source, "必须从已打开的仓库根目录操作");
    let rows = list(&source)?;
    let row = rows
        .into_iter()
        .find(|r| r.path == expected.path)
        .context("工作树已不在 Git 注册列表；请刷新")?;
    ensure!(row == *expected, "工作树状态已变化；请刷新后重试");
    ensure!(
        !row.bare && row.prunable.is_none(),
        "裸仓库或可清理记录不是可打开的本地工作树"
    );
    let target = safe_directory(&row.path)?;
    ensure!(target == top(&target)?, "目标不是工作树根目录");
    ensure!(
        common(&source)? == common(&target)?,
        "目标不是当前 Git 仓库的工作树"
    );
    Ok((row, target))
}

pub fn open(root: &Path, expected: &Worktree) -> Result<PathBuf> {
    Ok(registered(root, expected)?.1)
}

/// Reject paths, hidden Git index flags, submodules and hidden ignored data
/// which a normal clean-worktree check might miss. Git's own non-force
/// removal is the final authority; this does not claim atomicity against
/// external processes modifying the repository concurrently.
pub fn remove(root: &Path, expected: &Worktree, expected_target: &Path) -> Result<()> {
    let (row, target) = registered(root, expected)?;
    ensure!(target == expected_target, "目标工作树路径变化；请重新选择");
    let source = safe_directory(root)?;
    ensure!(!row.primary, "不能删除主工作树");
    ensure!(
        !row.detached,
        "分离 HEAD 可能保留未被分支引用的提交，请使用系统 Git 检查"
    );
    ensure!(row.locked.is_none(), "锁定的工作树不能移除");
    ensure!(
        !target.starts_with(&source) && !source.starts_with(&target),
        "不能移除当前或与当前项目重叠的工作树"
    );
    ensure!(
        row.head
            .as_ref()
            .is_some_and(|h| !h.bytes().all(|b| b == b'0')),
        "工作树没有已提交的 HEAD"
    );
    for other in list(&source)?.into_iter().filter(|r| r.path != row.path) {
        // Any nested registered worktree must be managed separately. Compare
        // canonical paths when available, otherwise the reported paths.
        let p = other.path.canonicalize().unwrap_or(other.path);
        ensure!(
            !p.starts_with(&target) && !target.starts_with(&p),
            "工作树与其他 Git 工作树重叠；请用系统 Git 检查"
        );
    }
    // Skip-worktree / assume-unchanged can conceal local modifications.
    let flags = git_raw(&target, &["ls-files", "-v", "-z"])?;
    for line in flags.split(|b| *b == 0).filter(|l| !l.is_empty()) {
        ensure!(
            line.len() > 2 && line[1] == b' ' && line[0] == b'H',
            "索引含隐藏、冲突或特殊状态；请使用系统 Git 检查"
        );
    }
    let stages = git_raw(&target, &["ls-files", "--stage", "-z"])?;
    ensure!(
        !stages.split(|b| *b == 0).any(|l| l.starts_with(b"160000 ")),
        "含子模块的工作树请使用系统 Git 检查"
    );
    // Re-read identity and state immediately before using Git. No --force,
    // no prune, no recursive filesystem deletion and no branch deletion.
    let (_, current) = registered(root, expected)?;
    ensure!(current == target, "工作树路径发生变化");
    let changes = git_raw(
        &target,
        &[
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignored=matching",
            "--ignore-submodules=none",
            "--no-renames",
        ],
    )?;
    ensure!(
        changes.is_empty(),
        "工作树含未提交、未跟踪或被忽略的文件；不要丢失这些数据"
    );
    let argument = row.path.to_str().context("工作树路径无法无损表示")?;
    git_raw(
        &source,
        &[
            "-c",
            "core.fsmonitor=false",
            "worktree",
            "remove",
            "--",
            argument,
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn git(root: &Path, args: &[&str]) {
        git_raw(root, args).unwrap();
    }
    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repository");
        let linked = dir.path().join("working tree with space");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root, &["config", "user.name", "Synthetic fixture"]);
        git(&root, &["config", "user.email", "fixture@example.invalid"]);
        fs::write(root.join("tracked.txt"), "baseline\n").unwrap();
        fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
        git(&root, &["add", "tracked.txt", ".gitignore"]);
        git(&root, &["commit", "-qm", "seed"]);
        git(
            &root,
            &[
                "worktree",
                "add",
                "-qb",
                "linked",
                "--",
                linked.to_str().unwrap(),
            ],
        );
        (dir, root, linked)
    }
    #[test]
    fn parses_special_paths_and_reasons_without_whitespace_splitting() {
        let base = std::env::temp_dir();
        let p = base.join("space and line\nname");
        let q = base.join("second");
        let raw = format!(
            "worktree {}\0HEAD {}\0branch refs/heads/main\0\0worktree {}\0HEAD {}\0detached\0locked manual lock reason\nsecond line\0prunable stale\0\0",
            p.display(),
            "a".repeat(40),
            q.display(),
            "b".repeat(64)
        );
        let rows = parse(raw.as_bytes()).unwrap();
        assert_eq!(rows[0].path, p);
        assert_eq!(
            rows[1].locked.as_deref(),
            Some("manual lock reason\nsecond line")
        );
        assert!(rows[0].primary && rows[1].detached);
        assert!(parse(&raw.as_bytes()[..raw.len() - 1]).is_err());
        assert!(parse(raw.replace("detached", "unexpected").as_bytes()).is_err());
        assert!(parse(b"\xff").is_err());
    }
    #[test]
    fn actual_git_open_remove_clean_and_keep_branch() {
        let (_dir, root, linked) = fixture();
        let rows = list(&root).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            open(&root, &rows[1]).unwrap(),
            linked.canonicalize().unwrap()
        );
        assert!(remove(&root, &rows[0], &linked.canonicalize().unwrap()).is_err());
        assert!(remove(&linked, &rows[1], &linked.canonicalize().unwrap()).is_err());
        remove(&root, &rows[1], &linked.canonicalize().unwrap()).unwrap();
        assert!(!linked.exists());
        assert_eq!(list(&root).unwrap().len(), 1);
        git(&root, &["show-ref", "--verify", "refs/heads/linked"]);
        assert_eq!(
            fs::read_to_string(root.join("tracked.txt")).unwrap(),
            "baseline\n"
        );
    }
    #[test]
    fn refuses_dirty_untracked_ignored_hidden_and_locked_or_stale() {
        let (_dir, root, linked) = fixture();
        let row = list(&root).unwrap().remove(1);
        for file in ["extra.txt", "ignored.txt"] {
            fs::write(linked.join(file), "precious\n").unwrap();
            assert!(remove(&root, &row, &linked.canonicalize().unwrap()).is_err());
            assert_eq!(fs::read_to_string(linked.join(file)).unwrap(), "precious\n");
            fs::remove_file(linked.join(file)).unwrap();
        }
        fs::write(linked.join("tracked.txt"), "modified\n").unwrap();
        assert!(remove(&root, &row, &linked.canonicalize().unwrap()).is_err());
        git(&linked, &["restore", "tracked.txt"]);
        git(
            &linked,
            &["update-index", "--assume-unchanged", "tracked.txt"],
        );
        assert!(remove(&root, &row, &linked.canonicalize().unwrap()).is_err());
        git(
            &linked,
            &["update-index", "--no-assume-unchanged", "tracked.txt"],
        );
        git(&linked, &["update-index", "--skip-worktree", "tracked.txt"]);
        assert!(remove(&root, &row, &linked.canonicalize().unwrap()).is_err());
        git(
            &linked,
            &["update-index", "--no-skip-worktree", "tracked.txt"],
        );
        git(
            &root,
            &[
                "worktree",
                "lock",
                "--reason",
                "keep",
                "--",
                linked.to_str().unwrap(),
            ],
        );
        assert!(remove(&root, &row, &linked.canonicalize().unwrap()).is_err());
        let locked = list(&root).unwrap().remove(1);
        assert_eq!(locked.locked.as_deref(), Some("keep"));
        assert!(remove(&root, &locked, &linked.canonicalize().unwrap()).is_err());
        assert!(open(&root, &locked).is_ok());
        git(
            &root,
            &["worktree", "unlock", "--", linked.to_str().unwrap()],
        );
        assert!(remove(&root, &locked, &linked.canonicalize().unwrap()).is_err());
        assert!(linked.is_dir());
    }
    #[test]
    fn refuses_unregistered_or_replaced_target() {
        let (_dir, root, linked) = fixture();
        let row = list(&root).unwrap().remove(1);
        let other = tempfile::tempdir().unwrap();
        git(other.path(), &["init", "-q"]);
        let mut unknown = row.clone();
        unknown.path = other.path().to_owned();
        assert!(open(&root, &unknown).is_err());
        assert!(remove(&root, &unknown, &linked.canonicalize().unwrap()).is_err());
        // Registered metadata must still be present and match the clicked row.
        git(&linked, &["checkout", "--detach", "HEAD"]);
        assert!(open(&root, &row).is_err());
        assert!(remove(&root, &row, &linked.canonicalize().unwrap()).is_err());
    }
    #[test]
    fn refuses_detached_head_and_prunable_metadata() {
        let (_dir, root, linked) = fixture();
        git(&linked, &["checkout", "--detach", "HEAD"]);
        let detached = list(&root).unwrap().remove(1);
        assert!(detached.detached);
        assert!(open(&root, &detached).is_ok());
        assert!(remove(&root, &detached, &linked.canonicalize().unwrap()).is_err());
        let canonical = linked.canonicalize().unwrap();
        fs::rename(&linked, linked.with_file_name("moved-worktree")).unwrap();
        let missing = list(&root).unwrap().remove(1);
        assert!(missing.prunable.is_some());
        assert!(open(&root, &missing).is_err());
        assert!(remove(&root, &missing, &canonical).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn refuses_symlink_replacement_even_when_pointing_to_original_worktree() {
        let (_dir, root, linked) = fixture();
        let row = list(&root).unwrap().remove(1);
        let canonical = linked.canonicalize().unwrap();
        let moved = linked.with_file_name("moved-original");
        fs::rename(&linked, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &linked).unwrap();
        assert!(open(&root, &row).is_err());
        assert!(remove(&root, &row, &canonical).is_err());
        assert!(moved.join("tracked.txt").is_file());
    }
}
