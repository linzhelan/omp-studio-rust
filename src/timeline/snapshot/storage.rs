//! Metadata-only inventory and narrowly scoped, explicit storage housekeeping.
//! No snapshot contents, project files, ordinary backups or credentials are
//! read or written. Automatic retention in the existing engine is unchanged.
use super::{
    BACKUP_BUDGET, MAX_STORE_COUNT, PENDING_LIFETIME, SNAPSHOT_BUDGET, is_link, store_lock,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, Metadata},
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

const MAX_SCAN: usize = 5000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Identity(u64, u64);
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    identity: Identity,
    len: u64,
    modified: SystemTime,
    readonly: bool,
    links: u64,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(windows)]
    created: SystemTime,
}

// On Windows use metadata-only access, including OPEN_REPARSE_POINT for the
// leaf, rather than opening the contents. On Unix lstat supplies the identity.
fn named_metadata(path: &Path, raw: Metadata) -> Result<(Metadata, Identity, u64)> {
    ensure!(!is_link(&raw), "存储路径包含链接或重解析点");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let id = Identity(raw.dev(), raw.ino());
        let links = raw.nlink();
        Ok((raw, id, links))
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            GetFileInformationByHandle,
        };
        let file = fs::OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let meta = file.metadata()?;
        ensure!(
            !is_link(&meta) && raw.is_dir() == meta.is_dir(),
            "存储路径已改变"
        );
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
        ensure!(
            unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), info.as_mut_ptr()) }
                != 0,
            "无法确认存储路径身份"
        );
        let info = unsafe { info.assume_init() };
        Ok((
            meta,
            Identity(
                info.dwVolumeSerialNumber as u64,
                ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
            ),
            info.nNumberOfLinks as u64,
        ))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, raw);
        anyhow::bail!("当前平台无法确认存储身份")
    }
}

fn metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn stamp(path: &Path, raw: Metadata) -> Result<Stamp> {
    let (meta, identity, links) = named_metadata(path, raw)?;
    ensure!(meta.is_file(), "存储条目不是普通文件");
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(Stamp {
        identity,
        len: meta.len(),
        modified: meta.modified()?,
        readonly: meta.permissions().readonly(),
        links,
        #[cfg(unix)]
        changed: (meta.ctime(), meta.ctime_nsec()),
        #[cfg(windows)]
        created: meta.created()?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Directory {
    path: PathBuf,
    identity: Identity,
}
fn directory(path: &Path) -> Result<Option<Directory>> {
    let Some(raw) = metadata(path)? else {
        return Ok(None);
    };
    ensure!(raw.is_dir() && !is_link(&raw), "存储目录不是普通目录");
    let (meta, identity, _) = named_metadata(path, raw)?;
    ensure!(meta.is_dir(), "存储目录已改变");
    let path = path.canonicalize()?;
    Ok(Some(Directory { path, identity }))
}
fn same_directory(dir: &Directory) -> Result<()> {
    ensure!(
        directory(&dir.path)?.as_ref() == Some(dir),
        "存储目录已改变"
    );
    Ok(())
}
fn child_dir(home: &Directory, name: &str) -> Result<Option<Directory>> {
    same_directory(home)?;
    let path = home.path.join(name);
    let value = directory(&path)?;
    if let Some(dir) = &value {
        ensure!(dir.path == path, "存储子目录路径已改变");
    }
    Ok(value)
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Count {
    pub(crate) files: usize,
    pub(crate) bytes: u64,
}
impl Count {
    fn add(&mut self, bytes: u64) {
        self.files = self.files.saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Completed,
    Pending,
    Invalid,
}
fn recognize(name: &str) -> Option<(Uuid, Kind)> {
    let (stem, kind) = if let Some(stem) = name.strip_suffix(".pending") {
        (stem, Kind::Pending)
    } else if let Some(stem) = name.strip_suffix(".invalid") {
        (stem, Kind::Invalid)
    } else {
        (name, Kind::Completed)
    };
    let id = Uuid::parse_str(stem).ok()?;
    // Only filenames written by the existing UUID-based writer.
    (id.to_string() == stem).then_some((id, kind))
}
fn eligible(dir: &Directory, id: Uuid, kind: Kind, s: &Stamp, now: SystemTime) -> Result<bool> {
    if kind == Kind::Completed
        || s.links != 1
        || s.readonly
        || !now
            .duration_since(s.modified)
            .is_ok_and(|age| age > PENDING_LIFETIME)
    {
        return Ok(false);
    }
    // Never remove a pending record associated with a completed record, or an
    // invalidation that still governs any record (including an unsafe link).
    let final_path = dir.path.join(id.to_string());
    if metadata(&final_path)?.is_some() {
        return Ok(false);
    }
    if kind == Kind::Invalid && metadata(&dir.path.join(format!("{id}.pending")))?.is_some() {
        return Ok(false);
    }
    Ok(true)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Candidate {
    name: String,
    stamp: Stamp,
}
pub(crate) struct Review {
    home: Option<Directory>,
    snapshots: Option<Directory>,
    candidates: Vec<Candidate>,
    pub(crate) completed: Count,
    pub(crate) incomplete: Count,
    pub(crate) invalidations: Count,
    pub(crate) recovery: Count,
    pub(crate) reclaimable: Count,
    pub(crate) eligible_files: usize,
    pub(crate) skipped: usize,
    pub(crate) snapshot_budget: u64,
    pub(crate) recovery_budget: u64,
    pub(crate) record_limit: usize,
}
impl Review {
    pub(crate) fn candidate_names(&self) -> impl Iterator<Item = &str> {
        self.candidates.iter().map(|c| c.name.as_str())
    }
}

fn inspect_locked(home_path: &Path, now: SystemTime) -> Result<Review> {
    let home = directory(home_path)?;
    let snapshots = home
        .as_ref()
        .map(|h| child_dir(h, "snapshots"))
        .transpose()?
        .flatten();
    let recovery = home
        .as_ref()
        .map(|h| child_dir(h, "snapshot-recovery"))
        .transpose()?
        .flatten();
    let mut result = Review {
        home,
        snapshots,
        candidates: Vec::new(),
        completed: Count::default(),
        incomplete: Count::default(),
        invalidations: Count::default(),
        recovery: Count::default(),
        reclaimable: Count::default(),
        eligible_files: 0,
        skipped: 0,
        snapshot_budget: SNAPSHOT_BUDGET,
        recovery_budget: BACKUP_BUDGET,
        record_limit: MAX_STORE_COUNT,
    };
    let dirs = [(result.snapshots.clone(), false), (recovery, true)];
    for (dir, backups) in dirs {
        let Some(dir) = dir else {
            continue;
        };
        same_directory(&dir)?;
        for (index, entry) in fs::read_dir(&dir.path)?.enumerate() {
            ensure!(index < MAX_SCAN, "存储目录条目过多；无法完整核验");
            let entry = entry?;
            let name = entry.file_name();
            let known = name.to_str().and_then(recognize);
            let Some((id, kind)) = known else {
                result.skipped += 1;
                continue;
            };
            if backups && kind != Kind::Completed {
                result.skipped += 1;
                continue;
            }
            let raw = fs::symlink_metadata(entry.path())?;
            if !raw.is_file() || is_link(&raw) {
                result.skipped += 1;
                continue;
            }
            // Metadata only; refuse rather than guess an unavailable identity.
            let s = stamp(&entry.path(), raw)?;
            if backups {
                result.recovery.add(s.len);
                continue;
            }
            match kind {
                Kind::Completed => result.completed.add(s.len),
                Kind::Pending => result.incomplete.add(s.len),
                Kind::Invalid => result.invalidations.add(s.len),
            }
            if eligible(&dir, id, kind, &s, now)? {
                result.candidates.push(Candidate {
                    name: name.to_string_lossy().into_owned(),
                    stamp: s,
                });
            }
        }
        same_directory(&dir)?;
    }
    if let Some(home) = &result.home {
        same_directory(home)?;
    }
    result.candidates.sort_by(|a, b| a.name.cmp(&b.name));
    result.eligible_files = result.candidates.len();
    result.candidates.truncate(MAX_STORE_COUNT);
    for candidate in &result.candidates {
        result.reclaimable.add(candidate.stamp.len);
    }
    Ok(result)
}

pub(crate) fn inspect(home: &Path) -> Result<Review> {
    let _guard = store_lock()?;
    inspect_locked(home, SystemTime::now())
}

pub(crate) struct Cleanup {
    pub(crate) removed: Count,
    pub(crate) stopped: Option<String>,
}

// This does not claim an OS transaction against hostile concurrent same-user
// renames. The application's own snapshot publications share STORE_LOCK and
// the GUI separately blocks active project jobs and new dispatch while here.
pub(crate) fn cleanup(home: &Path, reviewed: Review, projects: &[PathBuf]) -> Result<Cleanup> {
    let _guard = store_lock()?;
    let current = inspect_locked(home, SystemTime::now())?;
    ensure!(
        current.home == reviewed.home
            && current.snapshots == reviewed.snapshots
            && current.candidates == reviewed.candidates
            && !current.candidates.is_empty(),
        "存储审核范围已改变，请重新核对"
    );
    let home = current.home.context("缺少数据目录")?;
    let snapshots = current.snapshots.context("缺少快照目录")?;
    for project in projects {
        if project.as_os_str().is_empty() {
            continue;
        }
        let root = match project.canonicalize() {
            Ok(path) => path,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                ensure!(
                    !home.path.starts_with(project) && !project.starts_with(&home.path),
                    "数据目录与项目重叠；拒绝清理"
                );
                continue;
            }
            Err(err) => return Err(err.into()),
        };
        ensure!(
            !home.path.starts_with(&root) && !root.starts_with(&home.path),
            "数据目录与项目重叠；拒绝清理"
        );
    }
    let mut removed = Count::default();
    let mut stopped = None;
    for candidate in current.candidates {
        let step: Result<()> = (|| {
            same_directory(&home)?;
            ensure!(
                child_dir(&home, "snapshots")?.as_ref() == Some(&snapshots),
                "快照目录已改变"
            );
            let (id, kind) = recognize(&candidate.name).context("未知存储文件名")?;
            let path = snapshots.path.join(&candidate.name);
            let raw = metadata(&path)?.context("审核项已消失")?;
            let actual = stamp(&path, raw)?;
            ensure!(
                actual == candidate.stamp
                    && eligible(&snapshots, id, kind, &actual, SystemTime::now())?,
                "审核项身份或关联记录已改变，请重新核对"
            );
            // No traversal or wildcard; unlink only the checked direct child.
            fs::remove_file(&path)?;
            Ok(())
        })();
        match step {
            Ok(()) => removed.add(candidate.stamp.len),
            Err(error) => {
                stopped = Some(format!("{error:#}"));
                break;
            }
        }
    }
    Ok(Cleanup { removed, stopped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    // Old modification time without reading any file data. std::FileTimes
    // writes metadata only; the test uses synthetic scratch paths.
    fn fixture(dir: &Path, name: &str, old: bool) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, b"synthetic").unwrap();
        if old {
            let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_times(
                fs::FileTimes::new()
                    .set_modified(SystemTime::now() - Duration::from_secs(25 * 3600)),
            )
            .unwrap();
        }
        path
    }
    #[test]
    fn storage_review_is_read_only_and_cleanup_preserves_final_and_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        assert_eq!(inspect(&home).unwrap().completed.files, 0);
        assert!(!home.exists());
        let snapshots = home.join("snapshots");
        let backups = home.join("snapshot-recovery");
        fs::create_dir_all(&snapshots).unwrap();
        fs::create_dir_all(&backups).unwrap();
        let pending = fixture(&snapshots, &format!("{}.pending", Uuid::new_v4()), true);
        let orphan = fixture(&snapshots, &format!("{}.invalid", Uuid::new_v4()), true);
        let recent = fixture(&snapshots, &format!("{}.pending", Uuid::new_v4()), false);
        let id = Uuid::new_v4();
        let final_record = fixture(&snapshots, &id.to_string(), true);
        let companion = fixture(&snapshots, &format!("{id}.invalid"), true);
        let duplicate = fixture(&snapshots, &format!("{id}.pending"), true);
        let backup = fixture(&backups, &Uuid::new_v4().to_string(), true);
        let unknown = fixture(&snapshots, "notes.txt", true);
        let review = inspect(&home).unwrap();
        assert_eq!(review.completed.files, 1);
        assert_eq!(review.incomplete.files, 3);
        assert_eq!(review.invalidations.files, 2);
        assert_eq!(review.recovery.files, 1);
        assert_eq!(review.reclaimable.files, 2);
        assert!(pending.exists() && orphan.exists());
        // Changed content and identity invalidate the entire previously
        // approved set, even if the replacement is aged back >24h.
        fs::remove_file(&pending).unwrap();
        fixture(
            &snapshots,
            pending.file_name().unwrap().to_str().unwrap(),
            true,
        );
        fs::write(&pending, b"changed synthetic replacement").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&pending)
            .unwrap()
            .set_times(
                fs::FileTimes::new()
                    .set_modified(SystemTime::now() - Duration::from_secs(25 * 3600)),
            )
            .unwrap();
        assert!(cleanup(&home, review, &[]).is_err());
        assert!(pending.exists() && orphan.exists());
        let review = inspect(&home).unwrap();
        assert!(cleanup(&home, inspect(&home).unwrap(), &[tmp.path().to_owned()]).is_err());
        let result = cleanup(&home, review, &[]).unwrap();
        assert_eq!(result.removed.files, 2);
        assert!(result.stopped.is_none());
        assert!(!pending.exists() && !orphan.exists());
        assert!(
            recent.exists()
                && final_record.exists()
                && companion.exists()
                && duplicate.exists()
                && backup.exists()
                && unknown.exists()
        );
    }

    #[cfg(unix)]
    #[test]
    fn links_and_hardlinks_are_never_cleanup_candidates() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let snapshots = home.join("snapshots");
        fs::create_dir_all(&snapshots).unwrap();
        let original = fixture(tmp.path(), "outside.txt", true);
        let linked = snapshots.join(format!("{}.pending", Uuid::new_v4()));
        let hard = snapshots.join(format!("{}.pending", Uuid::new_v4()));
        symlink(&original, &linked).unwrap();
        fs::hard_link(&original, &hard).unwrap();
        let review = inspect(&home).unwrap();
        assert_eq!(review.reclaimable.files, 0);
        assert!(cleanup(&home, review, &[]).is_err());
        assert!(original.exists() && linked.exists() && hard.exists());
    }
}
