//! Experimental Windows-only verified immutable executable lease.
//! Not an OS sandbox; retain no-write/delete handles until the dedicated
//! runtime/profile/session drops, with live file/directory identity checks.
use super::{Failure, Result};
use std::{
    fs::{File, OpenOptions},
    mem::size_of,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_ID_INFO, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo,
    GetFileInformationByHandleEx, READ_CONTROL,
};
#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    volume: u64,
    id: [u8; 16],
}
fn identity(handle: &File) -> Result<Identity> {
    let mut info = FILE_ID_INFO::default();
    if unsafe {
        GetFileInformationByHandleEx(
            handle.as_raw_handle(),
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
        || info.FileId.Identifier == [0u8; 16]
    {
        return Err(Failure::Identity);
    }
    Ok(Identity {
        volume: info.VolumeSerialNumber,
        id: info.FileId.Identifier,
    })
}
fn check(handle: &File, directory: bool) -> Result<()> {
    let info = handle.metadata().map_err(|_| Failure::Identity)?;
    if (if directory {
        !info.is_dir()
    } else {
        !info.is_file()
    }) || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(Failure::Identity);
    }
    Ok(())
}
pub(super) fn open_executable(path: &Path) -> Result<File> {
    // FILE_SHARE_WRITE omitted: CreateFileW rejects existing writable
    // handles or write-access mappings, and denies future writes. No
    // FILE_SHARE_DELETE permits image execution but forbids file replacement.
    let handle = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| Failure::Identity)?;
    check(&handle, false)?;
    Ok(handle)
}
fn open_dir(path: &Path) -> Result<File> {
    // Permit normal child file creation but deny rename/delete of this
    // directory while its identity is retained. No reparse following.
    let handle = OpenOptions::new()
        .read(true)
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| Failure::Identity)?;
    check(&handle, true)?;
    Ok(handle)
}
struct DirectoryLease {
    path: PathBuf,
    handle: File,
    id: Identity,
}
pub(super) struct ImmutableLease {
    file_identity: Identity,
    size: u64,
    // The scoped Studio home / dedicated root / runtime directory handles
    // pin their objects. No changes to unrelated ancestor permissions.
    dirs: Vec<DirectoryLease>,
}
impl ImmutableLease {
    pub(super) fn capture(base: &Path, path: &Path, lock: &File, size: u64) -> Result<Self> {
        let studio = base.parent().ok_or(Failure::Identity)?;
        let runtime = path.parent().ok_or(Failure::Identity)?;
        let mut dirs = Vec::with_capacity(3);
        for scoped in [studio, base, runtime] {
            let handle = open_dir(scoped)?;
            let id = identity(&handle)?;
            dirs.push(DirectoryLease {
                path: scoped.to_owned(),
                handle,
                id,
            });
        }
        let this = Self {
            file_identity: identity(lock)?,
            size,
            dirs,
        };
        this.recheck(path, lock)?;
        Ok(this)
    }
    pub(super) fn recheck(&self, path: &Path, lock: &File) -> Result<()> {
        for dir in &self.dirs {
            check(&dir.handle, true)?;
            let current = open_dir(&dir.path)?;
            if identity(&dir.handle)? != dir.id || identity(&current)? != dir.id {
                return Err(Failure::Identity);
            }
        }
        check(lock, false)?;
        let current = open_executable(path)?;
        if identity(lock)? != self.file_identity
            || identity(&current)? != self.file_identity
            || lock.metadata().map_err(|_| Failure::Identity)?.len() != self.size
            || current.metadata().map_err(|_| Failure::Identity)?.len() != self.size
        {
            return Err(Failure::Identity);
        }
        Ok(())
    }
}
