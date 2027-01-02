//! Exact, read-only navigation from a historical diff to the current file.
//! No writes/recovery. Use the ordinary editor's secure Document::open path.
use crate::data::Document;
use anyhow::{Result, ensure};
use std::path::Path;

pub(crate) fn verified_document(
    root: &Path,
    path: &Path,
    expected: &str,
    line: usize,
) -> Result<Document> {
    ensure!(line > 0 && line <= expected.lines().count(), "快照行号无效");
    let doc = Document::open(root, path)?;
    ensure!(
        doc.original == expected,
        "当前磁盘内容与差异的新版本不一致，不能按历史行号定位；可打开当前文件"
    );
    Ok(doc)
}

/// Do not move a cursor in a dirty or stale editor tab; keep its buffer and
/// independent undo state. A separate ordinary file-open action is available.
pub(crate) fn verify_editor(original: &str, draft: &str, snapshot: &str) -> Result<()> {
    ensure!(
        original == snapshot && draft == original,
        "此文件的编辑标签有未保存草稿或旧版本，请先处理，再定位差异行"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn exact_line_accepts_real_file_without_git_and_rejects_external_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("note.txt");
        let expected = "first\r\nchanged\r\nlast";
        fs::write(&p, expected).unwrap();
        let doc = verified_document(tmp.path(), Path::new("note.txt"), expected, 2).unwrap();
        assert_eq!(doc.original, expected);
        assert!(verified_document(tmp.path(), Path::new("note.txt"), expected, 0).is_err());
        assert!(verified_document(tmp.path(), Path::new("note.txt"), expected, 4).is_err());
        fs::write(&p, format!("extra\r\n{expected}")).unwrap();
        assert!(verified_document(tmp.path(), Path::new("note.txt"), expected, 2).is_err());
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            format!("extra\r\n{expected}")
        );
        fs::remove_file(&p).unwrap();
        assert!(verified_document(tmp.path(), Path::new("note.txt"), expected, 2).is_err());
    }

    #[test]
    fn real_ordinary_snapshot_patch_jumps_to_second_hunk_and_rejects_new_ignore() {
        use super::super::{
            diff::DiffPreview,
            snapshot::{self, ReviewData, Snapshot},
        };
        // Some development sandboxes put fake Git metadata in TMPDIR's
        // ancestry. Use the same positively proved ordinary-folder fixture
        // as the snapshot engine rather than weakening production checks.
        let (_tmp, root, store, id) = {
            #[allow(unused_mut)]
            let mut candidates = vec![std::env::temp_dir()];
            #[cfg(target_os = "linux")]
            candidates.push(std::path::PathBuf::from("/dev/shm"));
            let mut fixture = None;
            for candidate in candidates {
                let Ok(tmp) = tempfile::tempdir_in(candidate) else {
                    continue;
                };
                let root = tmp.path().join("project");
                fs::create_dir(&root).unwrap();
                let root = root.canonicalize().unwrap();
                let store = tmp.path().join("snapshots");
                let before = (1..=50).map(|n| format!("line {n}\n")).collect::<String>();
                fs::write(root.join("note.txt"), before).unwrap();
                if let Ok(id) = Snapshot::capture(&root, &store) {
                    fixture = Some((tmp, root, store, id));
                    break;
                }
            }
            fixture.expect("ordinary snapshot fixture")
        };
        let after = (1..=50)
            .map(|n| {
                if n == 5 || n == 40 {
                    format!("changed {n}\n")
                } else {
                    format!("line {n}\n")
                }
            })
            .collect::<String>();
        let path = Path::new("note.txt");
        fs::write(root.join(path), &after).unwrap();
        Snapshot::finish(&root, &store, &id).unwrap();
        let review = ReviewData::load(&root, &store, &id).unwrap();
        let change = review.changes.iter().find(|c| c.path == path).unwrap();
        assert!(review.can_locate(path));
        let preview = DiffPreview::new(snapshot::patch(change).unwrap());
        let split_index = (0..preview.rows.len())
            .find(|&i| preview.new_line_at(true, i) == Some(40))
            .unwrap();
        let unified_index = (0..preview.unified.lines().count())
            .find(|&i| preview.new_line_at(false, i) == Some(40))
            .unwrap();
        for (split, index) in [(true, split_index), (false, unified_index)] {
            let line = preview.new_line_at(split, index).unwrap();
            let doc = verified_document(&root, path, review.navigation_text(path).unwrap(), line)
                .unwrap();
            assert_eq!(doc.original.lines().nth(line - 1), Some("changed 40"));
        }
        // No snapshot recovery or writes during navigation. A new ignore
        // policy must stop even a previously valid historical link.
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), after);
        fs::write(root.join(".gitignore"), "note.txt\n").unwrap();
        assert!(review.navigation_text(path).is_err());
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), after);
    }

    #[test]
    fn dirty_and_stale_editor_buffers_fail_closed() {
        assert!(verify_editor("after", "after", "after").is_ok());
        assert!(verify_editor("after", "unsaved", "after").is_err());
        assert!(verify_editor("before", "before", "after").is_err());
        assert!(verify_editor("before", "after", "after").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_outside_project_and_parent_traversal_are_rejected() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("outside.txt"), "same text").unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("outside.txt"),
            project.path().join("link.txt"),
        )
        .unwrap();
        assert!(verified_document(project.path(), Path::new("link.txt"), "same text", 1).is_err());
        assert!(
            verified_document(project.path(), Path::new("../outside.txt"), "same text", 1).is_err()
        );
        assert_eq!(
            fs::read_to_string(outside.path().join("outside.txt")).unwrap(),
            "same text"
        );
    }
}
