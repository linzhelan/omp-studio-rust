//! Windows ACL helpers for the *new* dedicated-v2 profile tree only.
//! Never edit a pre-existing security descriptor; reject unexpected ACLs.
//! No same-user/administrator/OS sandbox claim.
use super::{Failure, Result};
use std::{
    ffi::c_void,
    fs::OpenOptions,
    mem::{offset_of, size_of},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
        },
        CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, GetAce, GetLengthSid,
        GetSecurityDescriptorControl, GetTokenInformation, INHERITED_ACE, IsValidAcl, IsValidSid,
        OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        SE_DACL_PRESENT, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    Storage::FileSystem::{
        CreateDirectoryW, FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

const LOCAL_SYSTEM: &str = "S-1-5-18";
const ALLOWED_ACE_TYPE: u8 = 0; // ACCESS_ALLOWED_ACE_TYPE
const INHERIT: u8 = (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE) as u8;
const INHERITED: u8 = INHERITED_ACE as u8;

struct Token(HANDLE);
impl Drop for Token {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                LocalFree(self.0);
            }
        }
    }
}
fn sid_string(sid: PSID) -> Result<String> {
    if sid.is_null() || unsafe { IsValidSid(sid) } == 0 {
        return Err(Failure::Profile);
    }
    let mut raw = null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut raw) } == 0 || raw.is_null() {
        return Err(Failure::Profile);
    }
    let _alloc = Local(raw.cast());
    let mut units = 0;
    while units < 256 && unsafe { *raw.add(units) } != 0 {
        units += 1;
    }
    if units == 256 {
        return Err(Failure::Profile);
    }
    String::from_utf16(unsafe { std::slice::from_raw_parts(raw, units) })
        .map_err(|_| Failure::Profile)
}
fn current_user_sid() -> Result<String> {
    // Primary process token, not username, HOME or a thread impersonation token.
    let mut raw = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) } == 0 || raw.is_null()
    {
        return Err(Failure::Profile);
    }
    let token = Token(raw);
    let mut len = 0u32;
    unsafe {
        GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut len);
    }
    if len < size_of::<TOKEN_USER>() as u32 || len > 65536 {
        return Err(Failure::Profile);
    }
    let mut buffer = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            len,
            &mut len,
        )
    } == 0
    {
        return Err(Failure::Profile);
    }
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let sid = sid_string(user.User.Sid)?;
    // System-service processes aren't a normal user Studio session.
    if sid == LOCAL_SYSTEM {
        return Err(Failure::Profile);
    }
    Ok(sid)
}
fn wide_path(path: &Path) -> Result<Vec<u16>> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if !path.is_absolute() || wide.contains(&0) {
        return Err(Failure::Profile);
    }
    wide.push(0);
    Ok(wide)
}
fn create_sddl(path: &Path, sddl: &str) -> Result<()> {
    let w: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
        || sd.is_null()
    {
        return Err(Failure::Profile);
    }
    let _alloc = Local(sd.cast());
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    let path = wide_path(path)?;
    // With the security descriptor at creation, no broad-inheritance window.
    // CreateDirectory fails if already present; never SetSecurityInfo.
    if unsafe { CreateDirectoryW(path.as_ptr(), &sa) } == 0 {
        return Err(Failure::Profile);
    }
    Ok(())
}
pub(super) fn create_private_directory(path: &Path) -> Result<()> {
    let user = current_user_sid()?;
    // Protected DACL, two inheritable full-control ACEs. Both apply to the
    // directory itself and descendant files/dirs. Explicit owner token SID.
    create_sddl(
        path,
        &format!("O:{user}D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)"),
    )?;
    verify_directory(path, true)
}
pub(super) fn verify_directory(path: &Path, host_created: bool) -> Result<()> {
    verify(path, true, host_created)
}
pub(super) fn verify_file(path: &Path) -> Result<()> {
    verify(path, false, false)
}
fn verify(path: &Path, directory: bool, host_created: bool) -> Result<()> {
    let user = current_user_sid()?;
    let handle = OpenOptions::new()
        .read(true)
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        // Don't permit path rename/delete while inspecting its open handle.
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| Failure::Profile)?;
    let meta = handle.metadata().map_err(|_| Failure::Profile)?;
    if (if directory {
        !meta.is_dir()
    } else {
        !meta.is_file()
    }) || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(Failure::Profile);
    }
    let mut owner: PSID = null_mut();
    let mut acl: *mut ACL = null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    let code = unsafe {
        GetSecurityInfo(
            handle.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut sd,
        )
    };
    let _alloc = Local(sd.cast());
    if code != 0
        || sd.is_null()
        || acl.is_null()
        || owner.is_null()
        || unsafe { IsValidAcl(acl) } == 0
    {
        return Err(Failure::Profile);
    }
    // The usual user-token owner is required for our atomically created roots.
    // Native inherited descendants may be owned by LocalSystem or the user's
    // built-in Administrators group on elevated Windows (both already highly
    // privileged); no other owner is accepted.
    let owner_sid = sid_string(owner)?;
    if owner_sid != user
        && (host_created || !matches!(owner_sid.as_str(), LOCAL_SYSTEM | "S-1-5-32-544"))
    {
        return Err(Failure::Profile);
    }
    let mut control = 0u16;
    let mut rev = 0u32;
    if unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut rev) } == 0
        || control & SE_DACL_PRESENT == 0
        || (host_created && control & SE_DACL_PROTECTED == 0)
    {
        return Err(Failure::Profile);
    }
    if unsafe { (*acl).AceCount } != 2 {
        return Err(Failure::Profile);
    }
    let mut saw_user = false;
    let mut saw_system = false;
    for i in 0..2 {
        let mut raw = null_mut();
        if unsafe { GetAce(acl, i, &mut raw) } == 0 || raw.is_null() {
            return Err(Failure::Profile);
        }
        let h = unsafe { &*raw.cast::<ACE_HEADER>() };
        let prefix = offset_of!(ACCESS_ALLOWED_ACE, SidStart);
        if h.AceType != ALLOWED_ACE_TYPE || (h.AceSize as usize) < prefix + 8 {
            return Err(Failure::Profile);
        }
        let expected = if directory { INHERIT } else { 0 };
        if h.AceFlags != expected && (host_created || h.AceFlags != (expected | INHERITED)) {
            return Err(Failure::Profile);
        }
        let ace = unsafe { &*raw.cast::<ACCESS_ALLOWED_ACE>() };
        if ace.Mask != FILE_ALL_ACCESS {
            return Err(Failure::Profile);
        }
        let sid_bytes = unsafe { raw.cast::<u8>().add(prefix) };
        let sub_count = unsafe { *sid_bytes.add(1) } as usize;
        let sid_len = 8 + 4 * sub_count;
        if sid_len > h.AceSize as usize - prefix {
            return Err(Failure::Profile);
        }
        let sid = sid_bytes.cast();
        if unsafe { IsValidSid(sid) } == 0 || (unsafe { GetLengthSid(sid) } as usize) != sid_len {
            return Err(Failure::Profile);
        }
        let value = sid_string(sid)?;
        if value == user && !saw_user {
            saw_user = true;
        } else if value == LOCAL_SYSTEM && !saw_system {
            saw_system = true;
        } else {
            return Err(Failure::Profile);
        }
    }
    if !saw_user || !saw_system {
        return Err(Failure::Profile);
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn create_broad_test_directory(path: &Path) -> Result<()> {
    let user = current_user_sid()?;
    // Only disposable synthetic test paths; do not rewrite any existing DACL.
    create_sddl(
        path,
        &format!("O:{user}D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;FA;;;WD)"),
    )
}
