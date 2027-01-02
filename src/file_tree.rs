//! Bounded lazy expansion state shared by the file page and chat sidebar.
use crate::workspace::{DirectoryCursor, FileList};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const MAX_BRANCHES: usize = 32;
const MAX_DEPTH: usize = 24;
const MAX_ROWS: usize = 2000;
const POLL_BATCH: usize = 3;
const MAX_PAGE_HISTORY: usize = 200;

#[derive(Debug, Clone)]
pub struct Request {
    pub path: PathBuf,
    pub ticket: u64,
    pub after: Option<DirectoryCursor>,
}

#[derive(Default)]
struct Branch {
    ticket: u64,
    loading: bool,
    list: Option<FileList>,
    error: Option<String>,
    starts: Vec<DirectoryCursor>,
}

#[derive(Default)]
pub struct FileTree {
    branches: BTreeMap<PathBuf, Branch>,
    next_ticket: u64,
    poll_cursor: usize,
}

pub enum Expand {
    Request(Request),
    AlreadyOpen,
    Hidden,
    Limit,
}

pub enum Reveal {
    Request(Request),
    Waiting,
    Done(PathBuf),
}

pub struct Pager {
    pub ticket: u64,
    pub page: usize,
    pub previous: bool,
    pub next: bool,
    pub loading: bool,
}

pub struct Row {
    pub path: PathBuf,
    pub depth: usize,
    pub directory: bool,
    pub expanded: bool,
    pub detail: Option<String>,
}

impl FileTree {
    pub fn reset(&mut self) {
        // Keep the monotonic ticket: a removed project's late result must never
        // attach to a reopened directory, even if it has the same relative path.
        self.branches.clear();
        self.poll_cursor = 0;
    }

    pub fn expanded(&self, path: &Path) -> bool {
        self.branches.contains_key(path)
    }

    fn visible_directory(&self, path: &Path) -> bool {
        if path.as_os_str().is_empty() {
            return true;
        }
        path.parent()
            .and_then(|parent| self.branches.get(parent))
            .and_then(|branch| branch.list.as_ref())
            .is_some_and(|list| list.directories.contains(path))
    }

    fn request(&mut self, path: PathBuf, retain_error: bool) -> Request {
        self.next_ticket = self.next_ticket.wrapping_add(1);
        let branch = self.branches.entry(path.clone()).or_default();
        branch.ticket = self.next_ticket;
        branch.loading = true;
        if !retain_error {
            branch.error = None;
        }
        Request {
            path,
            ticket: self.next_ticket,
            after: branch.starts.last().cloned(),
        }
    }

    pub fn expand(&mut self, path: &Path) -> Expand {
        if self.expanded(path) {
            return Expand::AlreadyOpen;
        }
        if !self.visible_directory(path) {
            return Expand::Hidden;
        }
        if self.branches.len() >= MAX_BRANCHES || path.components().count() >= MAX_DEPTH {
            return Expand::Limit;
        }
        Expand::Request(self.request(path.to_owned(), false))
    }

    /// Reveal only known, project-relative ancestors, one lazy request at a time.
    /// An ignored or removed path stops at the nearest displayed ancestor.
    pub fn reveal(&mut self, target: &Path) -> Reveal {
        for path in target.ancestors().collect::<Vec<_>>().into_iter().rev() {
            if self.expanded(path) {
                continue;
            }
            match self.expand(path) {
                Expand::Request(request) => return Reveal::Request(request),
                Expand::AlreadyOpen => continue,
                Expand::Hidden
                    if path
                        .parent()
                        .and_then(|parent| self.branches.get(parent))
                        .is_some_and(|b| b.loading) =>
                {
                    return Reveal::Waiting;
                }
                Expand::Hidden | Expand::Limit => return Reveal::Done(self.closest_open(path)),
            }
        }
        Reveal::Done(self.closest_open(target))
    }

    pub fn collapse(&mut self, path: &Path) {
        if path.as_os_str().is_empty() {
            return;
        }
        self.branches.retain(|key, _| !key.starts_with(path));
    }

    /// The visible page's navigation controls. No next cursor is issued from a
    /// partial scan; its ordering is not trustworthy. Use explicit refresh to
    /// retry, and previous to leave an empty or failed later page.
    pub fn pager(&self, path: &Path) -> Option<Pager> {
        let branch = self.branches.get(path)?;
        let wide = !branch.starts.is_empty()
            || branch
                .list
                .as_ref()
                .is_some_and(|list| list.truncated || list.scan_incomplete);
        if !wide {
            return None;
        }
        Some(Pager {
            ticket: branch.ticket,
            page: branch.starts.len() + 1,
            previous: !branch.loading && !branch.starts.is_empty(),
            next: !branch.loading
                && branch.starts.len() < MAX_PAGE_HISTORY
                && branch.list.as_ref().is_some_and(|list| {
                    list.truncated && !list.scan_incomplete && !list.paths.is_empty()
                }),
            loading: branch.loading,
        })
    }

    /// Accept only the currently rendered branch revision. The page replaces
    /// rather than appends rows, and changing pages collapses all descendants.
    /// Previously visible context menus therefore cannot act on hidden rows.
    pub fn switch_page(&mut self, path: &Path, ticket: u64, next: bool) -> Option<Request> {
        let pager = self.pager(path)?;
        if pager.ticket != ticket || (next && !pager.next) || (!next && !pager.previous) {
            return None;
        }
        let branch = self.branches.get_mut(path)?;
        if next {
            let list = branch.list.as_ref()?;
            let last = list.paths.last()?;
            branch.starts.push(DirectoryCursor::new(
                last.clone(),
                list.directories.contains(last),
            ));
        } else {
            branch.starts.pop()?;
        }
        branch.list = None;
        self.branches
            .retain(|p, _| p == path || !p.starts_with(path));
        Some(self.request(path.to_owned(), false))
    }

    /// Explicit refresh of all expanded branches, or one small round-robin
    /// batch for periodic background polling. Never list unopened descendants.
    pub fn refresh(&mut self, all: bool) -> Vec<Request> {
        if self.branches.is_empty() {
            return vec![self.request(PathBuf::new(), false)];
        }
        let paths = self
            .branches
            .iter()
            .filter(|(_, b)| {
                !b.loading
                    && (all
                        || (b.starts.is_empty()
                            && !b
                                .list
                                .as_ref()
                                .is_some_and(|list| list.truncated || list.scan_incomplete)))
            })
            .map(|(p, _)| p.clone())
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return vec![];
        }
        let selected = if all {
            paths
        } else {
            let start = self.poll_cursor % paths.len();
            let count = paths.len().min(POLL_BATCH);
            self.poll_cursor = (start + count) % paths.len();
            (0..count)
                .map(|i| paths[(start + i) % paths.len()].clone())
                .collect()
        };
        selected
            .into_iter()
            .map(|path| self.request(path, !all))
            .collect()
    }

    /// Only a currently open branch may accept its latest request. Invalidate
    /// expanded subtrees no longer present in a parent's real one-level scan.
    /// Returns true only if this completion changed the visible listing or status.
    pub fn complete(&mut self, request: Request, result: Result<FileList, String>) -> bool {
        let Some(branch) = self.branches.get_mut(&request.path) else {
            return false;
        };
        if branch.ticket != request.ticket
            || !branch.loading
            || request.after.as_ref() != branch.starts.last()
        {
            return false;
        }
        // Pagers render a busy state during explicit refresh, unlike narrow
        // branches whose existing rows remain unchanged. Even identical wide
        // results must redraw to re-enable the navigation controls.
        let pager_was_busy = !branch.starts.is_empty()
            || branch
                .list
                .as_ref()
                .is_some_and(|list| list.truncated || list.scan_incomplete);
        branch.loading = false;
        let changed = pager_was_busy
            || match &result {
                Ok(list) => branch.error.is_some() || branch.list.as_ref() != Some(list),
                Err(error) => branch.list.is_some() || branch.error.as_ref() != Some(error),
            };
        match result {
            Ok(list) => {
                branch.error = None;
                branch.list = Some(list);
            }
            Err(message) => {
                branch.error = Some(message);
                branch.list = None;
            }
        }
        let visible = branch
            .list
            .as_ref()
            .map(|list| list.directories.clone())
            .unwrap_or_default();
        let path = request.path;
        let before = self.branches.len();
        self.branches.retain(|p, _| {
            if !p.starts_with(&path) || *p == path {
                return true;
            }
            let Ok(relative) = p.strip_prefix(&path) else {
                return false;
            };
            let Some(first) = relative.components().next() else {
                return false;
            };
            visible.contains(&path.join(first.as_os_str()))
        });
        changed || before != self.branches.len()
    }

    pub fn closest_open(&self, selected: &Path) -> PathBuf {
        selected
            .ancestors()
            .find(|parent| self.expanded(parent))
            .unwrap_or(Path::new(""))
            .to_owned()
    }

    fn detail(branch: Option<&Branch>) -> Option<String> {
        let branch = branch?;
        if let Some(error) = &branch.error {
            return Some(format!("读取失败：{}", error.lines().next().unwrap_or("")));
        }
        if branch.list.is_none() && branch.loading {
            return Some("加载中…".into());
        }
        if let Some(list) = &branch.list {
            if list.scan_incomplete {
                return Some("目录扫描未完成，结果不完整；请刷新或搜索".into());
            }
            if list.truncated && branch.starts.len() >= MAX_PAGE_HISTORY {
                return Some("已达分页上限，请搜索文件".into());
            }
            if list.paths.is_empty() && !branch.starts.is_empty() {
                return Some("当前页已无结果，请返回上一页".into());
            }
            if list.paths.is_empty() {
                return Some("空目录".into());
            }
        }
        None
    }

    pub fn root_detail(&self) -> Option<String> {
        if !self.expanded(Path::new("")) {
            return Some("等待加载…".into());
        }
        Self::detail(self.branches.get(Path::new("")))
    }

    /// Preorder traversal, bounded even for very large projects.
    pub fn rows(&self) -> (Vec<Row>, bool) {
        let mut rows = Vec::new();
        let truncated = self.walk(Path::new(""), 0, &mut rows);
        (rows, truncated)
    }

    fn walk(&self, dir: &Path, depth: usize, rows: &mut Vec<Row>) -> bool {
        let Some(list) = self
            .branches
            .get(dir)
            .and_then(|branch| branch.list.as_ref())
        else {
            return false;
        };
        for path in &list.paths {
            if rows.len() >= MAX_ROWS {
                return true;
            }
            let directory = list.directories.contains(path);
            let branch = if directory {
                self.branches.get(path)
            } else {
                None
            };
            rows.push(Row {
                path: path.clone(),
                depth,
                directory,
                expanded: branch.is_some(),
                detail: Self::detail(branch),
            });
            if branch.is_some() && self.walk(path, depth + 1, rows) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::directory;
    use std::fs;
    fn request(expanded: Expand) -> Request {
        match expanded {
            Expand::Request(r) => r,
            _ => panic!("expected directory request"),
        }
    }
    fn names(tree: &FileTree) -> Vec<(String, usize)> {
        tree.rows()
            .0
            .into_iter()
            .map(|r| (r.path.to_string_lossy().replace('\\', "/"), r.depth))
            .collect()
    }
    #[test]
    fn lazy_preorder_and_collapse_never_accepts_late_result() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("a/b")).unwrap();
        fs::create_dir_all(d.path().join("c")).unwrap();
        fs::write(d.path().join("a/file"), "one").unwrap();
        fs::write(d.path().join("a/b/deep"), "two").unwrap();
        let mut tree = FileTree::default();
        let root = request(tree.expand(Path::new("")));
        tree.complete(
            root,
            directory(d.path(), Path::new("")).map_err(|e| e.to_string()),
        );
        assert_eq!(names(&tree), vec![("a".into(), 0), ("c".into(), 0)]);
        assert!(matches!(tree.expand(Path::new("a/b")), Expand::Hidden));
        let a = request(tree.expand(Path::new("a")));
        tree.complete(
            a,
            directory(d.path(), Path::new("a")).map_err(|e| e.to_string()),
        );
        assert_eq!(
            names(&tree),
            vec![
                ("a".into(), 0),
                ("a/b".into(), 1),
                ("a/file".into(), 1),
                ("c".into(), 0)
            ]
        );
        let old = request(tree.expand(Path::new("a/b")));
        tree.collapse(Path::new("a"));
        let fresh_a = request(tree.expand(Path::new("a")));
        tree.complete(
            fresh_a,
            directory(d.path(), Path::new("a")).map_err(|e| e.to_string()),
        );
        let fresh_b = request(tree.expand(Path::new("a/b")));
        tree.complete(
            old,
            directory(d.path(), Path::new("a/b")).map_err(|e| e.to_string()),
        );
        assert!(!names(&tree).iter().any(|(n, _)| n.ends_with("deep")));
        tree.complete(
            fresh_b,
            directory(d.path(), Path::new("a/b")).map_err(|e| e.to_string()),
        );
        assert!(names(&tree).contains(&("a/b/deep".into(), 2)));
    }
    #[test]
    fn unchanged_periodic_listing_and_error_do_not_invalidate_ui() {
        let root = Path::new("");
        let mut tree = FileTree::default();
        let initial = request(tree.expand(root));
        assert!(tree.complete(initial, Ok(FileList::default())));
        let poll = tree.refresh(false).pop().unwrap();
        assert!(!tree.complete(poll, Ok(FileList::default())));
        let poll = tree.refresh(false).pop().unwrap();
        assert!(tree.complete(poll, Err("inaccessible".into())));
        let poll = tree.refresh(false).pop().unwrap();
        assert!(tree.root_detail().unwrap().contains("inaccessible"));
        assert!(!tree.complete(poll, Err("inaccessible".into())));
        let poll = tree.refresh(false).pop().unwrap();
        assert!(tree.complete(poll, Ok(FileList::default())));
    }
    #[test]
    fn refresh_prunes_removed_subtrees_and_reset_rejects_old_tickets() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("a/b")).unwrap();
        let mut tree = FileTree::default();
        let root = request(tree.expand(Path::new("")));
        tree.complete(
            root,
            directory(d.path(), Path::new("")).map_err(|e| e.to_string()),
        );
        let a = request(tree.expand(Path::new("a")));
        tree.complete(
            a,
            directory(d.path(), Path::new("a")).map_err(|e| e.to_string()),
        );
        let b = request(tree.expand(Path::new("a/b")));
        fs::remove_dir_all(d.path().join("a")).unwrap();
        let root = tree
            .refresh(true)
            .into_iter()
            .find(|r| r.path.as_os_str().is_empty())
            .unwrap();
        tree.complete(
            root,
            directory(d.path(), Path::new("")).map_err(|e| e.to_string()),
        );
        tree.complete(b, Err("late".into()));
        assert_eq!(tree.closest_open(Path::new("a/b")), Path::new(""));
        assert!(!tree.expanded(Path::new("a")));
        let old_root = tree.refresh(true).pop().unwrap();
        tree.reset();
        let new_root = request(tree.expand(Path::new("")));
        tree.complete(old_root, Err("old project".into()));
        assert_eq!(tree.root_detail().as_deref(), Some("加载中…"));
        tree.complete(
            new_root,
            directory(d.path(), Path::new("")).map_err(|e| e.to_string()),
        );
        assert_eq!(tree.root_detail().as_deref(), Some("空目录"));
    }

    #[test]
    fn reveal_opens_ancestors_in_order_and_never_reads_hidden_path() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("a/b")).unwrap();
        let mut tree = FileTree::default();
        let target = Path::new("a/b");
        for expected in ["", "a", "a/b"] {
            let Reveal::Request(req) = tree.reveal(target) else {
                panic!("expected request")
            };
            assert_eq!(req.path, Path::new(expected));
            if expected != "a/b" {
                assert!(matches!(tree.reveal(target), Reveal::Waiting));
            }
            let result = directory(d.path(), &req.path).map_err(|e| e.to_string());
            tree.complete(req, result);
        }
        assert!(matches!(tree.reveal(target),Reveal::Done(path) if path==target));
        assert!(matches!(tree.reveal(Path::new("a/b/missing")),Reveal::Done(path) if path==target));
    }
    #[cfg(unix)]
    #[test]
    fn symlink_directory_is_never_disclosed_or_read() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret"), "private").unwrap();
        std::os::unix::fs::symlink(outside.path(), project.path().join("escape")).unwrap();
        let mut tree = FileTree::default();
        let root = request(tree.expand(Path::new("")));
        tree.complete(
            root,
            directory(project.path(), Path::new("")).map_err(|e| e.to_string()),
        );
        assert!(tree.rows().0.is_empty());
        assert!(matches!(tree.expand(Path::new("escape")), Expand::Hidden));
        assert!(directory(project.path(), Path::new("escape")).is_err());
        assert!(directory(project.path(), Path::new("..")).is_err());
    }

    #[test]
    fn expansion_and_render_limits_are_enforced() {
        let mut tree = FileTree::default();
        let paths: Vec<_> = (0..MAX_BRANCHES + 2)
            .map(|n| PathBuf::from(format!("d{n:02}")))
            .collect();
        let root = request(tree.expand(Path::new("")));
        tree.complete(
            root,
            Ok(FileList {
                directories: paths.iter().cloned().collect(),
                paths: paths.clone(),
                truncated: false,
                scan_incomplete: false,
            }),
        );
        for path in paths.iter().take(MAX_BRANCHES - 1) {
            let req = request(tree.expand(path));
            let listing = (0..100).map(|n| path.join(format!("file{n:03}"))).collect();
            tree.complete(
                req,
                Ok(FileList {
                    directories: Default::default(),
                    paths: listing,
                    truncated: false,
                    scan_incomplete: false,
                }),
            );
        }
        assert!(matches!(
            tree.expand(&paths[MAX_BRANCHES - 1]),
            Expand::Limit
        ));
        let (rows, truncated) = tree.rows();
        assert_eq!(rows.len(), MAX_ROWS);
        assert!(truncated);
        assert!(rows[0].directory && rows[0].expanded);
        tree.collapse(&paths[0]);
        assert!(matches!(
            tree.expand(&paths[MAX_BRANCHES - 1]),
            Expand::Request(_)
        ));
    }

    #[test]
    fn wide_page_switch_replaces_rows_and_rejects_stale_clicks_and_children() {
        let d = tempfile::tempdir().unwrap();
        for n in (0..505).rev() {
            fs::create_dir(d.path().join(format!("d{n:04}"))).unwrap();
        }
        let root = Path::new("");
        let mut tree = FileTree::default();
        let first = request(tree.expand(root));
        tree.complete(first, Ok(directory(d.path(), root).unwrap()));
        assert_eq!(tree.rows().0.len(), 500);
        let pager = tree.pager(root).unwrap();
        assert_eq!(pager.page, 1);
        assert!(pager.next && !pager.previous);
        assert!(tree.refresh(false).is_empty()); // Wide branches refresh on demand.
        let child = request(tree.expand(Path::new("d0000")));
        let next = tree.switch_page(root, pager.ticket, true).unwrap();
        assert!(tree.rows().0.is_empty());
        assert!(!tree.expanded(Path::new("d0000")));
        assert!(!tree.complete(child, Ok(FileList::default())));
        assert!(tree.switch_page(root, pager.ticket, true).is_none());
        let second = crate::workspace::directory_page(d.path(), root, next.after.as_ref()).unwrap();
        tree.complete(next, Ok(second));
        assert_eq!(tree.rows().0.len(), 5);
        assert_eq!(tree.rows().0[0].path, PathBuf::from("d0500"));
        assert!(matches!(tree.reveal(Path::new("d0000")), Reveal::Done(path) if path == root));

        let pager = tree.pager(root).unwrap();
        assert_eq!(pager.page, 2);
        assert!(pager.previous && !pager.next);
        assert!(tree.refresh(false).is_empty());
        let poll = tree.refresh(true).pop().unwrap();
        assert!(poll.after.is_some());
        assert!(tree.switch_page(root, pager.ticket, false).is_none());
        let fresh = crate::workspace::directory_page(d.path(), root, poll.after.as_ref()).unwrap();
        assert!(tree.complete(poll, Ok(fresh))); // Same page still redraws after refresh.
        let previous = tree
            .switch_page(root, tree.pager(root).unwrap().ticket, false)
            .unwrap();
        assert!(previous.after.is_none());
        tree.complete(previous, Ok(directory(d.path(), root).unwrap()));
        assert_eq!(tree.rows().0.len(), 500);
        assert_eq!(tree.pager(root).unwrap().page, 1);
    }

    #[test]
    fn incomplete_page_has_no_next_cursor_and_does_not_poll() {
        let mut tree = FileTree::default();
        let root = Path::new("");
        let request = request(tree.expand(root));
        tree.complete(
            request,
            Ok(FileList {
                paths: vec![PathBuf::from("partial.txt")],
                directories: Default::default(),
                truncated: true,
                scan_incomplete: true,
            }),
        );
        let pager = tree.pager(root).unwrap();
        assert!(!pager.next && !pager.previous);
        assert!(tree.root_detail().unwrap().contains("结果不完整"));
        assert!(tree.switch_page(root, pager.ticket, true).is_none());
        assert!(tree.refresh(false).is_empty());
    }

    #[test]
    fn periodic_refresh_is_bounded_and_rotates_open_branches() {
        let d = tempfile::tempdir().unwrap();
        for n in 0..6 {
            fs::create_dir(d.path().join(format!("d{n}"))).unwrap();
        }
        let mut tree = FileTree::default();
        let root = request(tree.expand(Path::new("")));
        tree.complete(
            root,
            directory(d.path(), Path::new("")).map_err(|e| e.to_string()),
        );
        for n in 0..6 {
            let p = PathBuf::from(format!("d{n}"));
            let req = request(tree.expand(&p));
            tree.complete(req, directory(d.path(), &p).map_err(|e| e.to_string()));
        }
        let mut seen = std::collections::HashSet::new();
        for _ in 0..3 {
            let batch = tree.refresh(false);
            assert!(batch.len() <= POLL_BATCH);
            for req in batch {
                seen.insert(req.path.clone());
                let result = directory(d.path(), &req.path).map_err(|e| e.to_string());
                tree.complete(req, result);
            }
        }
        assert_eq!(seen.len(), 7);
    }
}
