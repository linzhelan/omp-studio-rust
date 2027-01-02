//! Bounded, local-only Markdown export. No runtime, network, attachment bytes,
//! input drafts, native journal, credential store, or project paths are read.
use crate::data::{Message, Session};
use anyhow::{Context as _, Result, bail, ensure};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
};

pub(super) const MAX_MESSAGES: usize = 150_000;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_RECORD: usize = 2_000_000;
const CHUNK_BYTES: usize = 512 * 1024;
const CHUNK_ROWS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub id: String,
    pub title: String,
    pub project: PathBuf,
    pub archived: bool,
    pub count: usize,
    updated: String,
    history_revision: u64,
}
impl Stamp {
    pub fn of(session: &Session) -> Result<Self> {
        ensure!(!session.deleted, "会话已删除");
        ensure!(
            session.title.len() <= 1024
                && session.id.len() <= 128
                && session.updated.len() <= 256
                && session.project.as_os_str().len() <= 32768,
            "会话元数据超出导出限制"
        );
        Ok(Self {
            id: session.id.clone(),
            title: session.title.clone(),
            project: session.project.clone(),
            archived: session.archived,
            count: session.messages.len(),
            updated: session.updated.clone(),
            history_revision: session.messages.revision(),
        })
    }
    pub fn activity(&self) -> &str {
        if self.updated.is_empty() {
            "时间未知"
        } else {
            &self.updated
        }
    }
    pub fn matches(&self, session: &Session) -> bool {
        !session.deleted
            && self.id == session.id
            && self.title == session.title
            && self.project == session.project
            && self.archived == session.archived
            && self.count == session.messages.len()
            && self.updated == session.updated
            && self.history_revision == session.messages.revision()
    }
}

struct Record {
    role: String,
    time: String,
    text: String,
    images: usize,
    omitted: usize,
}
impl Record {
    fn from_message(message: &Message) -> Result<Self> {
        ensure!(
            message.role.len() <= 512
                && message.time.len() <= 256
                && message.text.len() <= MAX_RECORD
                && !message.text.contains('\0'),
            "单条历史记录超出安全导出限制，未生成文件"
        );
        Ok(Self {
            role: message.role.clone(),
            time: message.time.clone(),
            text: message.text.clone(),
            images: message.images.len(),
            omitted: message.images_omitted,
        })
    }
    fn budget_of(message: &Message) -> usize {
        message
            .role
            .len()
            .saturating_add(message.time.len())
            .saturating_add(message.text.len())
            .saturating_add(256)
    }
}

pub(super) struct Payload {
    stamp: Stamp,
    records: Vec<Record>,
    budget: usize,
}
impl Payload {
    pub fn new(stamp: Stamp) -> Result<Self> {
        ensure!(
            stamp.count <= MAX_MESSAGES,
            "历史超过 150000 条记录上限，未生成不完整的文件"
        );
        Ok(Self {
            budget: stamp.title.len().saturating_add(512),
            stamp,
            records: Vec::new(),
        })
    }
    pub fn count(&self) -> usize {
        self.records.len()
    }
    pub fn pull(&mut self, session: &Session) -> Result<bool> {
        ensure!(
            self.stamp.matches(session),
            "会话记录已变化，请刷新并重新确认"
        );
        let start = self.records.len();
        let begin_bytes = self.budget;
        while self.records.len() < self.stamp.count
            && self.records.len() - start < CHUNK_ROWS
            && (self.records.len() == start || self.budget - begin_bytes < CHUNK_BYTES)
        {
            let message = &session.messages[self.records.len()];
            let next = self.budget.saturating_add(Record::budget_of(message));
            ensure!(
                next <= MAX_BYTES,
                "Markdown 导出超过 32 MiB 安全上限；未创建文件"
            );
            self.records.push(Record::from_message(message)?);
            self.budget = next;
        }
        Ok(self.records.len() == self.stamp.count)
    }
    fn write_markdown(&self, file: &mut File) -> Result<()> {
        ensure!(self.records.len() == self.stamp.count, "记录尚未完整读取");
        writeln!(file, "# {}\n", header(&self.stamp.title))?;
        writeln!(
            file,
            "> OMP Studio 本地对话文本 · {} 条记录。不附加图片数据、未发送草稿或附件文件；保留原有消息文字。\n",
            self.stamp.count
        )?;
        for record in &self.records {
            writeln!(
                file,
                "### {} · {}\n",
                header(&record.role),
                header(&record.time)
            )?;
            file.write_all(record.text.as_bytes())?;
            if record.images > 0 || record.omitted > 0 {
                write!(
                    file,
                    "\n[{} 张本地图片，{} 张未显示；导出文本不包含图片数据]",
                    record.images, record.omitted
                )?;
            }
            file.write_all(b"\n\n")?;
        }
        Ok(())
    }
}
fn header(value: &str) -> String {
    // A title/role/time is a heading label, not an additional Markdown block.
    // Preserve all actual recorded message text separately, byte-for-byte.
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
fn dir_identity(path: &Path) -> Result<(u64, u64)> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        options.custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK);
        let file = options.open(path)?;
        let meta = file.metadata()?;
        ensure!(meta.is_dir() && !is_link(&meta), "保存目录不是普通目录");
        Ok((meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            GetFileInformationByHandle,
        };
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        let file = options.open(path)?;
        let meta = file.metadata()?;
        ensure!(meta.is_dir() && !is_link(&meta), "保存目录不是普通目录");
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
        // SAFETY: file owns the valid directory handle and output is only read
        // when the Win32 API reports success.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, info.as_mut_ptr()) } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let info = unsafe { info.assume_init() };
        Ok((
            info.dwVolumeSerialNumber as u64,
            ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        ))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, options);
        bail!("当前平台无法安全核验保存目录")
    }
}

fn safe_name(path: &Path) -> Result<&str> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("请输入 UTF-8 文件名")?;
    ensure!(
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md")),
        "请输入以 .md 结尾的新 Markdown 文件完整路径"
    );
    ensure!(
        name.len() <= 240
            && name.trim_end_matches(['.', ' ']) == name
            && !name.chars().any(|c| c.is_control()
                || matches!(c, ':' | '/' | '\\' | '<' | '>' | '"' | '|' | '?' | '*')),
        "文件名不安全"
    );
    #[cfg(windows)]
    {
        let stem = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(' ')
            .to_ascii_lowercase();
        ensure!(
            !matches!(
                stem.as_str(),
                "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
            ) && !stem
                .strip_prefix("com")
                .or_else(|| stem.strip_prefix("lpt"))
                .is_some_and(|n| matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )),
            "Windows 设备文件名不能用于导出"
        );
    }
    Ok(name)
}

fn reject_network_prefix(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if let Some(Component::Prefix(prefix)) = path.components().next() {
            ensure!(
                matches!(prefix.kind(), Prefix::Disk(..) | Prefix::VerbatimDisk(..)),
                "请选择本机文件夹，不能导出到 UNC 网络路径或设备"
            );
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}
fn missing(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => bail!("目标已存在，不会覆盖。请选择新的文件名"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[derive(Clone, Debug)]
pub(super) struct Destination {
    chosen: PathBuf,
    parent: PathBuf,
    pub path: PathBuf,
    identity: (u64, u64),
}
impl Destination {
    pub fn inspect(chosen: PathBuf) -> Result<Self> {
        ensure!(
            chosen.is_absolute()
                && chosen.to_str().is_some()
                && !chosen
                    .components()
                    .any(|c| matches!(c, Component::ParentDir)),
            "请选择现有文件夹内的 UTF-8 绝对路径"
        );
        reject_network_prefix(&chosen)?;
        let name = safe_name(&chosen)?;
        let parent = chosen
            .parent()
            .context("请选择保存目录")?
            .canonicalize()
            .context("保存目录不存在或不可访问")?;
        reject_network_prefix(&parent)?;
        let path = parent.join(name);
        let identity = dir_identity(&parent)?;
        missing(&path)?;
        Ok(Self {
            chosen,
            parent,
            path,
            identity,
        })
    }
    fn recheck(&self) -> Result<()> {
        ensure!(
            self.chosen
                .parent()
                .context("保存目录丢失")?
                .canonicalize()?
                == self.parent
                && self.parent.canonicalize()? == self.parent
                && dir_identity(&self.parent)? == self.identity,
            "保存目录已改变，请重新核对"
        );
        missing(&self.path)
    }
}

pub(super) struct Receipt {
    pub path: PathBuf,
    pub messages: usize,
    pub bytes: u64,
}
/// Publish a new local file only after explicit review; no existing path is
/// replaced. The temporary file is dropped on any failure.
pub(super) fn write_new(destination: Destination, payload: Payload) -> Result<Receipt> {
    destination.recheck()?;
    let mut temporary = tempfile::NamedTempFile::new_in(&destination.parent)?;
    payload.write_markdown(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    let bytes = temporary.as_file().metadata()?.len();
    ensure!(bytes <= MAX_BYTES as u64, "实际导出超过 32 MiB 上限");
    destination.recheck()?;
    temporary
        .persist_noclobber(&destination.path)
        .map_err(|e| e.error)
        .context("无法确认新文件已保存（可能已有同名文件）；未强制覆盖")?;
    Ok(Receipt {
        path: destination.path,
        messages: payload.count(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Message;
    use serde_json::json;
    fn fixture() -> Session {
        Session {
            id: "synthetic-export-session".into(),
            title: "本地记录".into(),
            project: PathBuf::from("UNEXPORTED_PROJECT_PATH"),
            draft: "UNEXPORTED_MAIN_DRAFT".into(),
            popout_draft: "UNEXPORTED_POPOUT_DRAFT".into(),
            native_session_file: Some(PathBuf::from("UNEXPORTED_JOURNAL")),
            archived: true,
            messages: vec![Message {
                role: "你".into(),
                text: "准确文字\n\n```rust\nlet a = 1;\n```".into(),
                original_prompt: Some("UNEXPORTED_ORIGINAL_PROMPT".into()),
                snapshot: Some("UNEXPORTED_SNAPSHOT".into()),
                images: vec![
                    serde_json::from_value(
                        json!({"mime_type":"image/png","data":"UNEXPORTED_IMAGE_BYTES"}),
                    )
                    .unwrap(),
                ],
                images_omitted: 2,
                time: "synthetic-time".into(),
                ..Default::default()
            }]
            .into(),
            ..Default::default()
        }
    }
    fn captured(s: &Session) -> Payload {
        let mut payload = Payload::new(Stamp::of(s).unwrap()).unwrap();
        while !payload.pull(s).unwrap() {}
        payload
    }
    #[test]
    fn export_new_markdown_contains_only_recorded_text_and_counts() {
        let d = tempfile::tempdir().unwrap();
        let s = fixture();
        let path = d.path().canonicalize().unwrap().join("会话.md");
        let receipt = write_new(Destination::inspect(path.clone()).unwrap(), captured(&s)).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(receipt.messages, 1);
        assert_eq!(receipt.bytes, text.len() as u64);
        assert!(text.contains("# 本地记录"));
        assert!(text.contains(&s.messages[0].text));
        assert!(text.contains("1 张本地图片，2 张未显示"));
        assert!(!text.contains("UNEXPORTED_"));
        assert!(Destination::inspect(path.clone()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), text);
        assert_eq!(s.messages.len(), 1);
        assert!(s.archived && s.draft == "UNEXPORTED_MAIN_DRAFT");
    }
    #[test]
    fn export_collision_after_review_and_replaced_directory_refuse() {
        let d = tempfile::tempdir().unwrap();
        let folder = d.path().join("save");
        fs::create_dir(&folder).unwrap();
        let path = folder.canonicalize().unwrap().join("new.md");
        let dest = Destination::inspect(path.clone()).unwrap();
        fs::write(&path, "later user file").unwrap();
        assert!(write_new(dest, captured(&fixture())).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "later user file");
        fs::remove_file(&path).unwrap();
        let dest = Destination::inspect(path.clone()).unwrap();
        fs::rename(&folder, d.path().join("original")).unwrap();
        fs::create_dir(&folder).unwrap();
        assert!(write_new(dest, captured(&fixture())).is_err());
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert!(Destination::inspect(PathBuf::from("relative.md")).is_err());
        assert!(Destination::inspect(folder.canonicalize().unwrap().join("script.exe")).is_err());
    }
    #[test]
    fn export_capture_is_bounded_and_rejects_changed_session() {
        let mut s = fixture();
        // More than one UI chunk; no cloning of media data or drafts.
        for _ in 0..300 {
            s.messages.push(Message {
                role: "AI".into(),
                text: "x".repeat(4096),
                ..Default::default()
            });
        }
        let mut p = Payload::new(Stamp::of(&s).unwrap()).unwrap();
        assert!(!p.pull(&s).unwrap());
        assert!(p.count() <= CHUNK_ROWS);
        s.messages.push(Message::default());
        assert!(p.pull(&s).is_err());
        s.messages.clear();
        s.messages.push(Message {
            text: "x".repeat(MAX_RECORD + 1),
            ..Default::default()
        });
        let mut p = Payload::new(Stamp::of(&s).unwrap()).unwrap();
        assert!(p.pull(&s).is_err());
        let mut stamp = Stamp::of(&s).unwrap();
        stamp.count = MAX_MESSAGES + 1;
        assert!(Payload::new(stamp).is_err());
        let s = fixture();
        let mut p = Payload::new(Stamp::of(&s).unwrap()).unwrap();
        p.budget = MAX_BYTES - 10;
        assert!(p.pull(&s).is_err());
        assert_eq!(p.count(), 0);
    }
    #[test]
    fn capture_rejects_same_timestamp_and_count_text_or_image_count_mutation() {
        let mut session = fixture();
        for _ in 0..300 {
            session.messages.push(Message {
                role: "OMP".into(),
                text: "record".into(),
                ..Default::default()
            });
        }
        let count = session.messages.len();
        let updated = session.updated.clone();
        let stamp = Stamp::of(&session).unwrap();
        let mut payload = Payload::new(stamp.clone()).unwrap();
        assert!(!payload.pull(&session).unwrap());
        assert!(payload.count() > 0);
        // This is the original gap: an already-copied earlier record edits
        // its text without a new message or a change to updated timestamp.
        session.messages[0].text.push_str(" later change");
        assert_eq!(session.messages.len(), count);
        assert_eq!(session.updated, updated);
        assert!(!stamp.matches(&session));
        assert!(payload.pull(&session).is_err());

        let stamp = Stamp::of(&session).unwrap();
        let mut payload = Payload::new(stamp.clone()).unwrap();
        assert!(!payload.pull(&session).unwrap());
        // Image bytes are not copied, but the exported omission note must be
        // part of the same coherent recorded history.
        session.messages[0].images.clear();
        session.messages[0].images_omitted += 1;
        assert_eq!(session.messages.len(), count);
        assert_eq!(session.updated, updated);
        assert!(!stamp.matches(&session));
        assert!(payload.pull(&session).is_err());
    }

    #[test]
    fn actual_failed_media_prune_invalidates_only_changed_archived_history() {
        use crate::{data::Store, media};
        use std::time::{Duration, Instant};
        let mut session = fixture();
        session.messages[0].images.clear();
        let bad = media::InlineImage::from_block(
            &json!({"type":"image","mimeType":"image/png","data":"not-valid-base64!"}),
            &mut media::Budget::default(),
        )
        .unwrap();
        session.messages[0].images.push(bad.clone());
        for _ in 0..300 {
            session.messages.push(Message {
                text: "record".into(),
                ..Default::default()
            });
        }
        let mut store = Store::default();
        store.sessions.push(session);
        store.sessions.push(fixture());
        let sending = Stamp::of(&store.sessions[0]).unwrap();
        let unaffected = Stamp::of(&store.sessions[1]).unwrap();
        let mut payload = Payload::new(sending.clone()).unwrap();
        assert!(!payload.pull(&store.sessions[0]).unwrap());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !bad.failed() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(bad.failed(), "actual invalid-image decoder did not finish");
        // Decoder status alone does not change the exportable count.
        assert!(sending.matches(&store.sessions[0]));
        assert!(store.prune_failed_media());
        assert_eq!(store.sessions[0].messages.len(), sending.count);
        assert_eq!(store.sessions[0].updated, sending.updated);
        assert!(store.sessions[0].archived);
        assert!(store.sessions[0].messages[0].images.is_empty());
        assert_eq!(store.sessions[0].messages[0].images_omitted, 3);
        assert!(!sending.matches(&store.sessions[0]));
        assert!(payload.pull(&store.sessions[0]).is_err());
        assert!(unaffected.matches(&store.sessions[1]));
        let after_prune = Stamp::of(&store.sessions[0]).unwrap();
        assert!(!store.prune_failed_media());
        assert!(after_prune.matches(&store.sessions[0]));
        assert!(unaffected.matches(&store.sessions[1]));
    }

    #[cfg(unix)]
    #[test]
    fn export_refuses_symlink_destination_without_touching_other_file() {
        let d = tempfile::tempdir().unwrap();
        let other = d.path().join("other");
        fs::write(&other, "unchanged").unwrap();
        let path = d.path().canonicalize().unwrap().join("link.md");
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(Destination::inspect(path).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "unchanged");
    }
}
