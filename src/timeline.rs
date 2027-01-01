// Optional checkpoints only cover small tracked text files. Restores open as
// editor drafts so the normal conflict detection and backup path still apply.
use super::*;
use serde::{Deserialize, Serialize};
use std::fs;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    project: PathBuf,
    entries: Vec<(PathBuf, String)>,
}
impl Snapshot {
    pub fn capture(root: &Path, dir: &Path) -> Result<String> {
        let paths = workspace::git(root, &["ls-files", "-z", "--cached", "--", "."])?;
        let mut entries = vec![];
        let mut bytes = 0;
        for raw in paths.split_terminator('\0') {
            let path = Path::new(raw);
            if path
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            {
                continue;
            }
            let full = root.join(path);
            if !full
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= 2_000_000)
            {
                continue;
            }
            let Ok(doc) = Document::open(root, path) else {
                continue;
            };
            if doc.path != full {
                continue;
            }
            bytes += doc.original.len();
            ensure!(
                bytes <= 32_000_000 && entries.len() < 5000,
                "快照超出 32 MB 或 5000 个文件限制。可在设置中关闭快照。"
            );
            entries.push((path.to_owned(), doc.original));
        }
        let snap = Self {
            project: root.to_owned(),
            entries,
        };
        fs::create_dir_all(dir)?;
        let id = Uuid::new_v4().to_string();
        data::atomic(&dir.join(&id), &serde_json::to_vec(&snap)?)?;
        Ok(id)
    }
    pub fn load(root: &Path, dir: &Path, id: &str) -> Result<Self> {
        let snap: Self =
            serde_json::from_slice(&fs::read(dir.join(Uuid::parse_str(id)?.to_string()))?)?;
        ensure!(snap.project == root, "快照不属于当前项目");
        Ok(snap)
    }
    pub fn changes(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|(path, original)| {
                !Document::open(&self.project, path).is_ok_and(|d| d.original == *original)
            })
            .map(|(p, _)| p.clone())
            .collect()
    }
}
impl Studio {
    pub fn show_snapshot(&mut self, i: usize, j: usize) -> Result<()> {
        let id = self.store.sessions[i].messages[j]
            .snapshot
            .clone()
            .context("没有快照")?;
        let root = self.project.clone();
        self.snapshot = None;
        self.page = Timeline;
        self.job(
            move || {
                let snap = Snapshot::load(&root, &home().join("snapshots"), &id)?;
                let changes = snap.changes();
                Ok((snap, changes))
            },
            |s, (snap, changes)| {
                if snap.project == s.project {
                    s.snapshot = Some((snap, changes));
                }
            },
        );
        Ok(())
    }
    pub fn timeline(&self, cx: &C) -> Stateful<Div> {
        let mut d = scroll_list("timeline").child(
            row()
                .child(title("发送任务前的版本"))
                .child(spacer())
                .child(jump(cx, "返回对话", I::ArrowLeft, Chat)),
        );
        let Some((snapshot, changes)) = &self.snapshot else {
            return d.child(hint("在对话中点击消息旁的「代码快照」查看。"));
        };
        d = d.child(hint(format!(
            "已记录 {} 个文件，其中 {} 个与磁盘不同。载入后请在编辑器检查并保存。",
            snapshot.entries.len(),
            changes.len()
        )));
        for (n, p) in changes.iter().enumerate() {
            let path = p.clone();
            let file = snapshot.project.join(p);
            d = d.child(
                card().p_3().child(
                    row()
                        .child(icon(I::File))
                        .child(text(p.display().to_string()).truncate())
                        .child(spacer())
                        .child(
                            click(cx, format!("restore-{n}"), move |s, w, cx| {
                                let old = s
                                    .snapshot
                                    .as_ref()
                                    .unwrap()
                                    .0
                                    .entries
                                    .iter()
                                    .find(|(p, _)| p == &path)
                                    .context("找不到文件")?
                                    .1
                                    .clone();
                                if !file.is_file() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(old));
                                    s.info("原文件已不存在，历史内容已复制");
                                    return Ok(());
                                }
                                s.open_file(&path, 0, w, cx)?;
                                s.set("editor", old, w, cx);
                                s.info("已载入历史版本。检查后点击保存，或放弃修改。");
                                Ok(())
                            })
                            .text_color(rgb(BLUE))
                            .child("查看历史内容")
                            .child(icon(I::ArrowRight)),
                        ),
                ),
            );
        }
        d
    }
}
#[cfg(test)]
mod tests {
    use super::Snapshot;
    use std::fs;
    #[test]
    fn checkpoint_scope_and_conflicts() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        crate::workspace::git(&root, &["init"]).unwrap();
        fs::write(root.join("saved"), "old").unwrap();
        fs::write(root.join("untracked"), "private").unwrap();
        crate::workspace::git(&root, &["add", "saved"]).unwrap();
        let id = Snapshot::capture(&root, &root).unwrap();
        let snap = Snapshot::load(&root, &root, &id).unwrap();
        assert_eq!(snap.entries.len(), 1);
        assert!(snap.changes().is_empty());
        fs::write(root.join("saved"), "new").unwrap();
        assert_eq!(snap.changes().len(), 1);
        assert_eq!(snap.entries[0].1, "old");
        assert!(Snapshot::load(&root, &root, "../bad").is_err());
    }
}
