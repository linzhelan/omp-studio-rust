//! Explicit, bounded, read-only dedicated-v2 profile chooser.
//! No executable access, subprocess, vault/status, profile lock, DB bytes,
//! project traversal, migration, or permission repair. UI calls on click only.
use super::{
    Failure, Manifest, ReleasePin, Result, RouteFiles, RuntimeMode, Selection, VaultProtocol,
    canonical_dir, child_path, install_pin_for, overlaps, plain, private_existing_for,
    sensitive_if_exists, valid_id,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, Zeroizing};

const MAX_SCAN: usize = 256;
const MAX_ROWS: usize = 64;
const MAX_PUBLIC_BYTES: u64 = 8192;
const MAX_OVERLAY_NAMES: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
struct ObjectId {
    volume: u64,
    id: [u8; 16],
}
#[cfg(windows)]
fn identity(file: &File) -> Result<ObjectId> {
    use std::{mem::size_of, os::windows::io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
    };
    let mut info = FILE_ID_INFO::default();
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
        || info.FileId.Identifier == [0; 16]
    {
        return Err(Failure::Profile);
    }
    Ok(ObjectId {
        volume: info.VolumeSerialNumber,
        id: info.FileId.Identifier,
    })
}
#[cfg(unix)]
fn identity(file: &File) -> Result<ObjectId> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata().map_err(|_| Failure::Profile)?;
    let mut id = [0; 16];
    id[..8].copy_from_slice(&m.ino().to_le_bytes());
    Ok(ObjectId {
        volume: m.dev(),
        id,
    })
}
#[cfg(not(any(windows, unix)))]
fn identity(_: &File) -> Result<ObjectId> {
    Err(Failure::Profile)
}

fn open_plain(path: &Path, directory: bool) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
        };
        // Directory handles disallow delete/rename during this short read
        // operation; ordinary public files disallow writes and deletes.
        if directory {
            opts.access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        } else {
            opts.share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | if directory { libc::O_DIRECTORY } else { 0 });
    }
    let file = opts.open(path).map_err(|_| Failure::Profile)?;
    let m = file.metadata().map_err(|_| Failure::Profile)?;
    if (if directory { !m.is_dir() } else { !m.is_file() }) || m.file_type().is_symlink() {
        return Err(Failure::Profile);
    }
    #[cfg(windows)]
    {
        use std::{
            mem::size_of,
            os::windows::{fs::MetadataExt, io::AsRawHandle},
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_STANDARD_INFO, FileStandardInfo,
            GetFileInformationByHandleEx,
        };
        if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(Failure::Profile);
        }
        // A public manifest/route with external hard links is not a scoped
        // file. No content read until the handle confirms one link.
        if !directory {
            let mut info = FILE_STANDARD_INFO::default();
            if unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileStandardInfo,
                    (&mut info as *mut FILE_STANDARD_INFO).cast(),
                    size_of::<FILE_STANDARD_INFO>() as u32,
                )
            } == 0
                || info.NumberOfLinks != 1
                || info.DeletePending
                || info.Directory
            {
                return Err(Failure::Profile);
            }
        }
    }
    #[cfg(unix)]
    if !directory {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 || m.mode() & 0o022 != 0 {
            return Err(Failure::Profile);
        }
    }
    Ok(file)
}

struct DirectoryRead {
    path: PathBuf,
    file: File,
    id: ObjectId,
    // Studio parent is canonical but not necessarily owner-only; all
    // managed descendant directories must be protected/host-created.
    protected: bool,
}
impl DirectoryRead {
    fn open(path: &Path, protected: bool, pin: ReleasePin) -> Result<Self> {
        if protected {
            private_existing_for(path, pin.protocol, true)?;
        } else {
            canonical_dir(path)?;
        }
        let file = open_plain(path, true)?;
        let id = identity(&file)?;
        let this = Self {
            path: path.to_owned(),
            file,
            id,
            protected,
        };
        this.recheck(pin)?;
        Ok(this)
    }
    fn recheck(&self, pin: ReleasePin) -> Result<()> {
        if self.protected {
            private_existing_for(&self.path, pin.protocol, true)?;
        } else {
            canonical_dir(&self.path)?;
        }
        let current = open_plain(&self.path, true)?;
        if identity(&self.file)? != self.id || identity(&current)? != self.id {
            return Err(Failure::Profile);
        }
        Ok(())
    }
}
struct Scope {
    studio: DirectoryRead,
    base: DirectoryRead,
    profiles: DirectoryRead,
}
fn exists_plain_dir(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Failure::Profile),
    }
}
impl Scope {
    fn open(studio: &Path, pin: ReleasePin) -> Result<Option<Self>> {
        let root = DirectoryRead::open(studio, false, pin)?;
        let base = studio.join(pin.scope_root());
        if !exists_plain_dir(&base)? {
            return Ok(None);
        }
        let base = DirectoryRead::open(&base, true, pin)?;
        let profiles = base.path.join("profiles");
        if !exists_plain_dir(&profiles)? {
            return Ok(None);
        }
        let profiles = DirectoryRead::open(&profiles, true, pin)?;
        let scope = Self {
            studio: root,
            base,
            profiles,
        };
        scope.recheck(pin)?;
        Ok(Some(scope))
    }
    fn ids(&self) -> [ObjectId; 3] {
        [self.studio.id, self.base.id, self.profiles.id]
    }
    fn recheck(&self, pin: ReleasePin) -> Result<()> {
        self.studio.recheck(pin)?;
        self.base.recheck(pin)?;
        self.profiles.recheck(pin)
    }
}
struct PublicRead {
    bytes: Zeroizing<Vec<u8>>,
    created_unix_seconds: Option<u64>,
}
fn public_read(path: &Path, pin: ReleasePin) -> Result<PublicRead> {
    // This verifies only the explicitly named public file's ACL, never DB.
    plain(path, false)?;
    sensitive_if_exists(path, pin.protocol)?;
    let mut file = open_plain(path, false)?;
    let id = identity(&file)?;
    let meta = file.metadata().map_err(|_| Failure::Profile)?;
    if meta.len() > MAX_PUBLIC_BYTES {
        return Err(Failure::Profile);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    (&mut file)
        .take(MAX_PUBLIC_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Profile)?;
    if bytes.len() as u64 != meta.len() || bytes.len() as u64 > MAX_PUBLIC_BYTES {
        return Err(Failure::Profile);
    }
    sensitive_if_exists(path, pin.protocol)?;
    let current = open_plain(path, false)?;
    if identity(&current)? != id
        || current.metadata().map_err(|_| Failure::Profile)?.len() != meta.len()
    {
        return Err(Failure::Profile);
    }
    // Filesystem reported creation time, optional and not trusted as proof
    // of when credentials were created. Never expose path or file contents.
    let created_unix_seconds = meta
        .created()
        .ok()
        .filter(|t| {
            *t <= SystemTime::now()
                .checked_add(Duration::from_secs(86400))
                .unwrap_or(SystemTime::now())
        })
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .filter(|n| *n > 0);
    Ok(PublicRead {
        bytes,
        created_unix_seconds,
    })
}
fn overlay_names(path: &Path, allow_route: bool) -> Result<()> {
    for (i, entry) in fs::read_dir(path)
        .map_err(|_| Failure::Profile)?
        .enumerate()
    {
        if i >= MAX_OVERLAY_NAMES {
            return Err(Failure::Profile);
        }
        let name = entry.map_err(|_| Failure::Profile)?.file_name();
        let name = name.to_str().ok_or(Failure::Profile)?;
        let n = name.to_ascii_lowercase();
        if n == ".env"
            || n.starts_with(".env.")
            || matches!(
                n.as_str(),
                ".mcp.json"
                    | "mcp.json"
                    | "models.yml"
                    | "models.yaml"
                    | "models.json"
                    | "config.yml"
                    | "config.yaml"
                    | "settings.json"
                    | "extensions"
                    | "skills"
            )
        {
            if !(allow_route && matches!(name, "models.yml" | "config.yml")) {
                return Err(Failure::Profile);
            }
        }
    }
    Ok(())
}
fn lexical_project(project: &Path, studio: &Path) -> Result<()> {
    // A malicious local manifest can point anywhere. Do not resolve or
    // enumerate the project in this chooser. The ordinary explicit
    // open_existing review will revalidate the physical project later.
    if !project.is_absolute()
        || project
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
        || overlaps(&child_path(project)?, &child_path(studio)?)
    {
        return Err(Failure::Profile);
    }
    Ok(())
}
struct Candidate {
    manifest: Manifest,
    manifest_hash: [u8; 32],
    root_id: ObjectId,
    agent_id: ObjectId,
    created_unix_seconds: Option<u64>,
}
fn read_candidate(scope: &Scope, id: &str, pin: ReleasePin) -> Result<Candidate> {
    if pin.protocol != VaultProtocol::DedicatedV2 || !valid_id(id) {
        return Err(Failure::Profile);
    }
    let root = DirectoryRead::open(&scope.profiles.path.join(id), true, pin)?;
    let agent = DirectoryRead::open(&root.path.join("agent"), true, pin)?;
    // All host-created directories must exist, be ordinary and protected.
    // Do not open their unknown files or the native agent.db contents.
    for name in [
        "home", "config", "cache", "data", "tmp", "natives", "sterile",
    ] {
        private_existing_for(&root.path.join(name), pin.protocol, true)?;
    }
    // Existence/type metadata ONLY; a missing/reparse DB cannot be a valid
    // profile. No read handle or content, status, OS vault or schema probe.
    plain(&agent.path.join("agent.db"), false)?;
    let raw = public_read(&root.path.join("manifest.json"), pin)?;
    let hash = Sha256::digest(raw.bytes.as_slice()).into();
    let manifest: Manifest = serde_json::from_slice(&raw.bytes).map_err(|_| Failure::Profile)?;
    if manifest.schema != pin.manifest_schema()
        || manifest.id != id
        || manifest.release != pin.release
        || manifest.source_commit != pin.source_commit
        || manifest.digest != pin.sha256
    {
        return Err(Failure::Profile);
    }
    lexical_project(&manifest.project, &scope.studio.path)?;
    manifest.selection.validate()?;
    let mut reconstructed = RouteFiles::new(&manifest.selection)?;
    let expected = reconstructed.fingerprint.clone();
    // Public route fields can accidentally contain key-like text. Do not
    // retain reconstructed bytes after validation or expose them in rows.
    reconstructed.models.zeroize();
    reconstructed.config.zeroize();
    if manifest.route != expected {
        return Err(Failure::Profile);
    }
    for (name, digest) in [
        ("models.yml", expected.models),
        ("config.yml", expected.config),
    ] {
        let data = public_read(&agent.path.join(name), pin)?;
        if <[u8; 32]>::from(Sha256::digest(data.bytes.as_slice())) != digest {
            return Err(Failure::Profile);
        }
    }
    overlay_names(&agent.path, true)?;
    for name in ["home", "config", "sterile"] {
        overlay_names(&root.path.join(name), false)?;
    }
    let native_home = root.path.join("home").join(".omp");
    if exists_plain_dir(&native_home)? {
        private_existing_for(&native_home, pin.protocol, false)?;
        overlay_names(&native_home, false)?;
    }
    root.recheck(pin)?;
    agent.recheck(pin)?;
    scope.recheck(pin)?;
    Ok(Candidate {
        manifest,
        manifest_hash: hash,
        root_id: root.id,
        agent_id: agent.id,
        created_unix_seconds: raw.created_unix_seconds,
    })
}

/// Only safe display fields are public. Full ID and digest remain opaque to
/// the list UI; no Debug/Serialize derives exposing raw route data.
pub(crate) struct ProfileSummary {
    suffix: String,
    created_unix_seconds: Option<u64>,
    profile_id: String,
    manifest_hash: [u8; 32],
    root_id: ObjectId,
    agent_id: ObjectId,
}
impl ProfileSummary {
    pub(crate) fn id_suffix(&self) -> &str {
        &self.suffix
    }
    pub(crate) fn created_unix_seconds(&self) -> Option<u64> {
        self.created_unix_seconds
    }
    pub(crate) fn status_text(&self) -> &'static str {
        "本地清单和公开路由已核验；系统凭据未检查"
    }
}
pub(crate) struct ProfileChooser {
    studio: PathBuf,
    pin: ReleasePin,
    scope_ids: Option<[ObjectId; 3]>,
    rows: Vec<ProfileSummary>,
    omitted: usize,
}
impl ProfileChooser {
    /// Explicit user click only, on a worker. Install-reviewed Windows v2
    /// metadata gate, independent of the disabled run/key GUI gate.
    pub(crate) fn enumerate_explicit(studio_home: &Path) -> Result<Self> {
        Self::enumerate_explicit_for(studio_home, RuntimeMode::ReadWrite)
    }
    pub(crate) fn enumerate_explicit_for(studio_home: &Path, mode: RuntimeMode) -> Result<Self> {
        Self::with_pin(studio_home, install_pin_for(mode)?)
    }
    pub(super) fn with_pin(studio_home: &Path, pin: ReleasePin) -> Result<Self> {
        if pin.protocol != VaultProtocol::DedicatedV2 {
            return Err(Failure::Disabled);
        }
        let studio = canonical_dir(studio_home)?;
        let Some(scope) = Scope::open(&studio, pin)? else {
            return Ok(Self {
                studio,
                pin,
                scope_ids: None,
                rows: Vec::new(),
                omitted: 0,
            });
        };
        let mut rows = Vec::new();
        let mut omitted = 0;
        for (index, entry) in fs::read_dir(&scope.profiles.path)
            .map_err(|_| Failure::Profile)?
            .enumerate()
        {
            if index >= MAX_SCAN {
                return Err(Failure::Profile);
            }
            let entry = entry.map_err(|_| Failure::Profile)?;
            let name = entry.file_name();
            let Some(id) = name.to_str().filter(|id| valid_id(id)) else {
                omitted += 1;
                continue;
            };
            let Ok(mut candidate) = read_candidate(&scope, id, pin) else {
                omitted += 1;
                continue;
            };
            if rows.len() >= MAX_ROWS {
                return Err(Failure::Profile);
            }
            candidate.manifest.selection.provider.zeroize();
            candidate.manifest.selection.model.zeroize();
            candidate.manifest.selection.endpoint.zeroize();
            rows.push(ProfileSummary {
                suffix: id[id.len() - 16..].to_owned(),
                created_unix_seconds: candidate.created_unix_seconds,
                profile_id: id.to_owned(),
                manifest_hash: candidate.manifest_hash,
                root_id: candidate.root_id,
                agent_id: candidate.agent_id,
            });
        }
        scope.recheck(pin)?;
        // A crafted identical display suffix must not make two rows
        // indistinguishable. Omit both rather than revealing the full ID.
        let mut counts = std::collections::HashMap::<String, usize>::new();
        for row in &rows {
            *counts.entry(row.suffix.clone()).or_default() += 1;
        }
        rows.retain(|row| {
            let unique = counts.get(&row.suffix) == Some(&1);
            if !unique {
                omitted += 1;
            }
            unique
        });
        rows.sort_by(|a, b| {
            b.created_unix_seconds
                .cmp(&a.created_unix_seconds)
                .then_with(|| a.suffix.cmp(&b.suffix))
        });
        Ok(Self {
            studio,
            pin,
            scope_ids: Some(scope.ids()),
            rows,
            omitted,
        })
    }
    pub(crate) fn rows(&self) -> &[ProfileSummary] {
        &self.rows
    }
    pub(crate) fn omitted_count(&self) -> usize {
        self.omitted
    }
    /// Explicit choice of an already displayed row, no auto-open. Re-read
    /// public files and revalidate the identities captured during listing.
    pub(crate) fn choose(&self, index: usize) -> Result<ProfileChoiceReview> {
        let row = self.rows.get(index).ok_or(Failure::Profile)?;
        let scope = Scope::open(&self.studio, self.pin)?.ok_or(Failure::Profile)?;
        if Some(scope.ids()) != self.scope_ids {
            return Err(Failure::Profile);
        }
        let candidate = read_candidate(&scope, &row.profile_id, self.pin)?;
        if candidate.root_id != row.root_id
            || candidate.agent_id != row.agent_id
            || candidate.manifest_hash != row.manifest_hash
        {
            return Err(Failure::Profile);
        }
        let Manifest {
            id,
            project,
            selection,
            ..
        } = candidate.manifest;
        Ok(ProfileChoiceReview {
            profile_id: id,
            project,
            selection,
        })
    }
}
/// Exact public route becomes available only following explicit selection
/// (may contain accidentally pasted text; review, never log). Caller must
/// ask for a separate explicit open_existing confirmation; no runtime/vault
/// operation occurs here.
pub(crate) struct ProfileChoiceReview {
    profile_id: String,
    project: PathBuf,
    selection: Selection,
}
impl ProfileChoiceReview {
    pub(crate) fn profile_id(&self) -> &str {
        &self.profile_id
    }
    pub(crate) fn project(&self) -> &Path {
        &self.project
    }
    pub(crate) fn selection(&self) -> &Selection {
        &self.selection
    }
    pub(crate) fn into_parts(self) -> (String, PathBuf, Selection) {
        (self.profile_id, self.project, self.selection)
    }
}

#[cfg(test)]
#[path = "strict_profile_chooser_tests.rs"]
mod tests;
