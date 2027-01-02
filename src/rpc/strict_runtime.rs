//! Dedicated experimental managed strict runtime. No stock Agent fallback,
//! no UI capture before exact native status and explicit consent. The reviewed
//! unsigned Phase14 Windows x64 artifact supports independently verified
//! data-only installation and optional restricted GUI sessions.
//! All I/O methods are worker operations.
#![allow(dead_code)]
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

#[path = "strict_wire.rs"]
mod wire;
#[allow(unused_imports)]
pub(crate) use wire::{Approval, EditPreview, Event, StrictSession};

const PROFILE_ENV: &str = "OMP_STUDIO_STRICT_PROFILE_ID";
const ROOT_NAME: &str = "strict-managed-v1";
const ROOT_NAME_V2: &str = "strict-managed-v2";
const ROOT_NAME_V3: &str = "strict-managed-v3";
#[cfg(windows)]
#[path = "strict_acl.rs"]
mod strict_acl;
#[cfg(windows)]
#[path = "strict_lease.rs"]
mod strict_lease;
#[path = "strict_profile_chooser.rs"]
mod strict_profile_chooser;
#[allow(unused_imports)]
pub(crate) use strict_profile_chooser::{ProfileChoiceReview, ProfileChooser, ProfileSummary};
const MAX_OUTPUT: usize = 8192;
const MAX_SECRET: usize = 8192;
const MAX_IMPORT: usize = 16384;
const TIMEOUT: Duration = Duration::from_secs(45);
const BOOT_OK_V1: &[u8] =
    b"Fresh empty encrypted-ready credential database initialized; no vault key was changed.";
const BOOT_OK_V2: &[u8] =
    b"Fresh dedicated encrypted-ready credential database and OS vault slot initialized; no stock vault key was changed.";
const IMPORT_OK: &[u8] = b"Encrypted API key imported; no credential migration was performed.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Disabled,
    Identity,
    Profile,
    Input,
    RouteContainsSecret,
    Capability,
    Refused,
    Launch,
    Unconfirmed,
    Protocol,
}
impl Failure {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Disabled => "此平台或 GUI 尚未通过严格运行时门禁，未启用密钥录入或运行。",
            Self::Identity => "严格运行时文件身份或固定指纹不一致；未使用其他运行时。",
            Self::Profile => "专用配置目录、项目或身份未通过核验；没有迁移或回退。",
            Self::Input => "输入不符合严格字面密钥或模型标识限制。",
            Self::RouteContainsSecret => {
                "拒绝导入：密钥与已审查的公开模型、服务商或地址重合。请清除误填字段并重新创建专用配置；未发送密钥，也未删除原配置。如果密钥已经暴露，请考虑轮换。"
            }
            Self::Capability => "严格能力或已存在的 OS vault 未核验；未发送密钥或提示。",
            Self::Refused => "严格运行时拒绝请求；不会自动重试或回退。",
            Self::Launch => "无法安全启动或约束严格运行时。",
            Self::Unconfirmed => "操作结果未确认；请检查专用配置后决定，不自动重试。",
            Self::Protocol => "严格 RPC 身份或能力不匹配，已停止连接。",
        }
    }
}
type Result<T> = std::result::Result<T, Failure>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VaultProtocol {
    ExistingStockV1,
    DedicatedV2,
}
impl VaultProtocol {
    fn root_name(self) -> &'static str {
        match self {
            Self::ExistingStockV1 => ROOT_NAME,
            Self::DedicatedV2 => ROOT_NAME_V2,
        }
    }
    fn capability_version(self) -> u8 {
        match self {
            Self::ExistingStockV1 => 1,
            Self::DedicatedV2 => 2,
        }
    }
    fn key_storage(self) -> &'static str {
        match self {
            Self::ExistingStockV1 => "existing_os_vault_verified",
            Self::DedicatedV2 => "dedicated_os_vault_verified",
        }
    }
    fn manifest_schema(self) -> u8 {
        match self {
            Self::ExistingStockV1 => 2,
            Self::DedicatedV2 => 3,
        }
    }
    fn boot_ok(self) -> &'static [u8] {
        match self {
            Self::ExistingStockV1 => BOOT_OK_V1,
            Self::DedicatedV2 => BOOT_OK_V2,
        }
    }
    fn bootstrap_args(self, id: &str) -> Vec<OsString> {
        let mut args = vec![
            "auth".into(),
            "bootstrap".into(),
            "--require-encryption".into(),
            "--studio-strict-id".into(),
            id.into(),
        ];
        if self == Self::DedicatedV2 {
            args.push("--create-dedicated-vault".into());
        }
        args
    }
}
/// Separate host session/storage scope. Native vault status remains v2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuntimeMode {
    ReadWrite,
    ExactEditV3,
}
impl RuntimeMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ReadWrite => "v2 文件读写",
            Self::ExactEditV3 => "v3 精确编辑",
        }
    }
}
#[derive(Clone, Copy)]
struct ReleasePin {
    mode: RuntimeMode,
    release: &'static str,
    source_commit: &'static str,
    file_name: &'static str,
    asset_name: &'static str,
    release_url: &'static str,
    size: u64,
    sha256: [u8; 32],
    published_provenance_reviewed: bool,
    vault_lifecycle_reviewed: bool,
    protocol: VaultProtocol,
}
impl ReleasePin {
    fn scope_root(self) -> &'static str {
        match self.mode {
            RuntimeMode::ReadWrite => self.protocol.root_name(),
            RuntimeMode::ExactEditV3 => ROOT_NAME_V3,
        }
    }
    fn manifest_schema(self) -> u8 {
        match self.mode {
            RuntimeMode::ReadWrite => self.protocol.manifest_schema(),
            RuntimeMode::ExactEditV3 => 4,
        }
    }
}
// Deliberately reviewed experimental, UNSIGNED Phase14 prerelease.
// Native 53236226078 (both packaged OS), baseline host 53236828001,
// optimized host 53237516612, explicit promotion 53238037040.
// Only the dedicated-v2 Windows x64 release is selected. No v1/global/
// stock fallback, no migration, no config/env/debug/latest override.
const APPROVED_WINDOWS_X64: Option<ReleasePin> = Some(ReleasePin {
    mode: RuntimeMode::ReadWrite,
    release: "experimental-omp-v19.9.2-strict-phase14",
    source_commit: "11a7a7ea65c56281d63f6ec72007992420fcb251",
    file_name: "omp-dedicated-v2-windows-x64.exe",
    asset_name: "omp-windows-x64.exe",
    release_url: "https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase14",
    size: 394700800,
    sha256: [
        0x8c, 0x37, 0xb4, 0xc3, 0x88, 0x6e, 0x40, 0x28, 0xfd, 0x36, 0xd5, 0x27, 0x36, 0x34, 0x58,
        0x4b, 0x4e, 0x98, 0x91, 0x24, 0x48, 0x00, 0x94, 0x28, 0xdb, 0x07, 0x02, 0x55, 0x4e, 0xa8,
        0x17, 0x4f,
    ],
    published_provenance_reviewed: true,
    vault_lifecycle_reviewed: true,
    protocol: VaultProtocol::DedicatedV2,
});
// Exact marker27 nonlatest experimental release, asset identity only.
// Its app install and run gates below remain deliberately false.
const V3_WINDOWS_PIN: ReleasePin = ReleasePin {
    mode: RuntimeMode::ExactEditV3,
    release: "experimental-omp-v19.9.2-strict-phase17",
    source_commit: "36ccb299434ee461fa3a13d80471ec1be97802bd",
    file_name: "omp-dedicated-v3-windows-x64.exe",
    asset_name: "omp-windows-x64.exe",
    release_url: "https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase17",
    size: 394761216,
    sha256: [
        0x04, 0x3b, 0x83, 0xe2, 0x56, 0x39, 0x72, 0xde, 0xb9, 0x10, 0x6b, 0x0a, 0xb3, 0x64, 0xf3,
        0xc0, 0xf2, 0x39, 0xde, 0x25, 0x89, 0x90, 0x1e, 0x51, 0xef, 0x8b, 0x7d, 0xcf, 0xef, 0x72,
        0x20, 0xae,
    ],
    published_provenance_reviewed: true,
    vault_lifecycle_reviewed: true,
    protocol: VaultProtocol::DedicatedV2,
};
#[cfg(all(test, windows))]
const V3_WINDOWS_FIXTURE_PIN: ReleasePin = V3_WINDOWS_PIN;
// Exact Phase14 Windows x64 release plus integrated native GUI review:
// source 5c2b8ed935bc564287666bbb5542d62778d5fc06, actual hosted
// run 53239803159. This is a compile-time release decision, not a user,
// environment, debug, or moving release override. Test binaries remain
// fixture-only, and every real use still verifies the fixed pin and vault.
const fn reviewed_gui_build(reviewed: bool, windows_x64: bool, test_fixture: bool) -> bool {
    reviewed && windows_x64 && !test_fixture
}
const REVIEWED_GUI_PLATFORM: bool = cfg!(all(windows, target_arch = "x86_64"));
const GUI_ENABLE: bool = reviewed_gui_build(true, REVIEWED_GUI_PLATFORM, cfg!(test));
// Independently reviewed marker27 exact edit candidate; non-test Windows x64 only.
// Installation and launch remain distinct compile-time decisions.
const V3_INSTALL_ENABLE: bool = reviewed_gui_build(true, REVIEWED_GUI_PLATFORM, cfg!(test));
const V3_GUI_ENABLE: bool = reviewed_gui_build(true, REVIEWED_GUI_PLATFORM, cfg!(test));
// Reviewed asset identity alone does not enable application entry.
const REVIEWED_WINDOWS_X64_V3: Option<ReleasePin> = Some(V3_WINDOWS_PIN);
fn reviewed_pin() -> Result<ReleasePin> {
    reviewed_pin_for(RuntimeMode::ReadWrite)
}
fn reviewed_pin_for(mode: RuntimeMode) -> Result<ReleasePin> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err(Failure::Disabled);
    }
    let pin = match mode {
        RuntimeMode::ReadWrite => APPROVED_WINDOWS_X64,
        RuntimeMode::ExactEditV3 => REVIEWED_WINDOWS_X64_V3,
    };
    pin.filter(|r| {
        r.published_provenance_reviewed
            && r.vault_lifecycle_reviewed
            && r.protocol == VaultProtocol::DedicatedV2
            && r.mode == mode
    })
    .ok_or(Failure::Disabled)
}
fn install_pin_for(mode: RuntimeMode) -> Result<ReleasePin> {
    if mode == RuntimeMode::ExactEditV3 && !V3_INSTALL_ENABLE {
        return Err(Failure::Disabled);
    }
    reviewed_pin_for(mode)
}
fn approved_release() -> Result<ReleasePin> {
    approved_release_for(RuntimeMode::ReadWrite)
}
fn approved_release_for(mode: RuntimeMode) -> Result<ReleasePin> {
    let enabled = match mode {
        RuntimeMode::ReadWrite => GUI_ENABLE,
        RuntimeMode::ExactEditV3 => V3_GUI_ENABLE,
    };
    if !enabled {
        return Err(Failure::Disabled);
    }
    install_pin_for(mode)
}
#[derive(Clone, Copy)]
pub(crate) struct RuntimeRelease(ReleasePin);
impl RuntimeRelease {
    pub(crate) fn mode(self) -> RuntimeMode {
        self.0.mode
    }
    pub(crate) fn tag(self) -> &'static str {
        self.0.release
    }
    pub(crate) fn file_name(self) -> &'static str {
        self.0.asset_name
    }
    pub(crate) fn installed_file_name(self) -> &'static str {
        self.0.file_name
    }
    pub(crate) fn managed_destination_label(self) -> String {
        format!("{}/runtime/{}", self.0.scope_root(), self.0.file_name)
    }
    pub(crate) fn size(self) -> u64 {
        self.0.size
    }
    pub(crate) fn sha256(self) -> String {
        self.0
            .sha256
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join("")
    }
    pub(crate) fn source_commit(self) -> &'static str {
        self.0.source_commit
    }
    pub(crate) fn release_url(self) -> &'static str {
        self.0.release_url
    }
}
pub(crate) fn reviewed_runtime_release() -> Option<RuntimeRelease> {
    reviewed_runtime_release_for(RuntimeMode::ReadWrite)
}
pub(crate) fn reviewed_runtime_release_for(mode: RuntimeMode) -> Option<RuntimeRelease> {
    install_pin_for(mode).ok().map(RuntimeRelease)
}
#[cfg(test)]
pub(crate) fn exact_v3_release_for_unit_test() -> RuntimeRelease {
    RuntimeRelease(V3_WINDOWS_PIN)
}
pub(crate) fn production_available() -> bool {
    production_available_for(RuntimeMode::ReadWrite)
}
pub(crate) fn production_available_for(mode: RuntimeMode) -> bool {
    approved_release_for(mode).is_ok()
}
pub(crate) fn availability_text() -> &'static str {
    if production_available() {
        "Windows x64 可选实验严格运行时与 GUI 已通过审核；每次仍须核验已安装固定指纹、专用配置和 OS vault。"
    } else if reviewed_runtime_release().is_some() {
        "Windows 专用实验运行时已有审核过的固定指纹（未签名），可验证安装；密钥录入及运行仍未启用。"
    } else {
        "此平台未获准使用专用严格运行时；不会采集密钥或改用普通 OMP。"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuntimeInstallState {
    Missing,
    Verified,
    Rejected,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuntimeInstallOutcome {
    Installed,
    AlreadyVerified,
}

fn plain(path: &Path, directory: bool) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|_| Failure::Profile)?;
    if meta.file_type().is_symlink()
        || if directory {
            !meta.is_dir()
        } else {
            !meta.is_file()
        }
    {
        return Err(Failure::Profile);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(Failure::Profile);
        } // reparse point
    }
    Ok(meta)
}
fn canonical_dir(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(Failure::Profile);
    }
    plain(path, true)?;
    let c = path.canonicalize().map_err(|_| Failure::Profile)?;
    plain(&c, true)?;
    // A canonical input or plain drive path is required. Refuse path traversal,
    // alias chains and network/device roots; never resolve to an unknown profile.
    if child_path(&c)? != child_path(path)? {
        return Err(Failure::Profile);
    }
    Ok(c)
}
fn child_path(path: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    {
        // std canonicalizes to an extended-length drive path, whereas OMP's
        // Node/Bun path.resolve/realpath comparisons use normal drive paths.
        let text = path.to_str().ok_or(Failure::Profile)?;
        let text = text.strip_prefix(r"\\?\").unwrap_or(text);
        let bytes = text.as_bytes();
        if bytes.len() < 3
            || !bytes[0].is_ascii_alphabetic()
            || bytes[1] != b':'
            || !matches!(bytes[2], b'\\' | b'/')
        {
            return Err(Failure::Profile);
        }
        Ok(PathBuf::from(text))
    }
    #[cfg(not(windows))]
    {
        if !path.is_absolute() {
            return Err(Failure::Profile);
        }
        Ok(path.to_owned())
    }
}
fn private_new(path: &Path) -> Result<()> {
    #[allow(unused_mut)]
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path).map_err(|_| Failure::Profile)?;
    private_existing(path)
}
fn private_existing(path: &Path) -> Result<()> {
    let meta = plain(path, true)?;
    if child_path(&path.canonicalize().map_err(|_| Failure::Profile)?)? != child_path(path)? {
        return Err(Failure::Profile);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(Failure::Profile);
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    Ok(())
}
fn private_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => private_existing(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => private_new(path),
        Err(_) => Err(Failure::Profile),
    }
}
// Only newly scoped v2 paths receive the new protected Windows DACL.
// Existing v1 or user-created directories are never repaired or rewritten.
fn private_new_for(path: &Path, protocol: VaultProtocol) -> Result<()> {
    #[cfg(windows)]
    if protocol == VaultProtocol::DedicatedV2 {
        strict_acl::create_private_directory(path)?;
        return private_existing(path);
    }
    let _ = protocol;
    private_new(path)
}
fn private_existing_for(path: &Path, protocol: VaultProtocol, host_created: bool) -> Result<()> {
    private_existing(path)?;
    #[cfg(windows)]
    if protocol == VaultProtocol::DedicatedV2 {
        strict_acl::verify_directory(path, host_created)?;
    }
    let _ = (protocol, host_created);
    Ok(())
}
fn private_dir_for(path: &Path, protocol: VaultProtocol) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => private_existing_for(path, protocol, true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => private_new_for(path, protocol),
        Err(_) => Err(Failure::Profile),
    }
}
fn sensitive_if_exists(path: &Path, protocol: VaultProtocol) -> Result<()> {
    #[cfg(windows)]
    if protocol == VaultProtocol::DedicatedV2 {
        match fs::symlink_metadata(path) {
            Ok(_) => strict_acl::verify_file(path)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(Failure::Profile),
        }
    }
    let _ = (path, protocol);
    Ok(())
}
fn under_private_dir(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().to_lowercase())
            .starts_with(PathBuf::from(root.to_string_lossy().to_lowercase()))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}
// Dedicated downloader staging is outside the managed executable tree.
// Only fresh, precisely named children of the canonical Studio directory
// may use these helpers; no caller can change an existing ACL.
pub(crate) fn canonical_download_home(studio: &Path) -> Result<PathBuf> {
    canonical_dir(studio)
}
fn download_private_name(path: &Path) -> Result<()> {
    let parent = path.parent().ok_or(Failure::Profile)?;
    let canonical = canonical_dir(parent)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Failure::Profile)?;
    let suffix = name
        .strip_prefix(".strict-download-")
        .ok_or(Failure::Profile)?;
    let id = uuid::Uuid::parse_str(suffix).map_err(|_| Failure::Profile)?;
    if id.to_string() != suffix || child_path(&canonical.join(name))? != child_path(path)? {
        return Err(Failure::Profile);
    }
    Ok(())
}
pub(crate) fn create_download_private_directory(path: &Path) -> Result<()> {
    download_private_name(path)?;
    #[cfg(windows)]
    strict_acl::create_private_directory(path)?;
    #[cfg(unix)]
    private_new(path)?;
    #[cfg(not(any(windows, unix)))]
    return Err(Failure::Disabled);
    verify_download_private_directory(path)
}
pub(crate) fn verify_download_private_directory(path: &Path) -> Result<()> {
    download_private_name(path)?;
    private_existing(path)?;
    #[cfg(windows)]
    strict_acl::verify_directory(path, true)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = plain(path, true)?;
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o777 != 0o700 {
            return Err(Failure::Profile);
        }
    }
    #[cfg(not(any(windows, unix)))]
    return Err(Failure::Disabled);
    Ok(())
}
pub(crate) fn verify_download_private_file(path: &Path) -> Result<()> {
    if path.file_name().and_then(|x| x.to_str()) != Some("runtime.download") {
        return Err(Failure::Profile);
    }
    verify_download_private_directory(path.parent().ok_or(Failure::Profile)?)?;
    let meta = plain(path, false)?;
    if child_path(&path.canonicalize().map_err(|_| Failure::Profile)?)? != child_path(path)? {
        return Err(Failure::Profile);
    }
    #[cfg(windows)]
    strict_acl::verify_file(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != unsafe { libc::geteuid() }
            || meta.mode() & 0o777 != 0o600
            || meta.nlink() != 1
        {
            return Err(Failure::Profile);
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    #[cfg(not(any(windows, unix)))]
    return Err(Failure::Disabled);
    Ok(())
}

fn overlaps(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let a = PathBuf::from(a.to_string_lossy().to_lowercase());
        let b = PathBuf::from(b.to_string_lossy().to_lowercase());
        a.starts_with(&b) || b.starts_with(&a)
    }
    #[cfg(not(windows))]
    {
        a.starts_with(b) || b.starts_with(a)
    }
}
fn scoped_file(file: &Path) -> Result<File> {
    plain(file, false)?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(1);
    }
    opts.open(file).map_err(|_| Failure::Identity)
}
fn hash_file(file: &mut File, size: u64) -> Result<[u8; 32]> {
    if file.metadata().map_err(|_| Failure::Identity)?.len() != size {
        return Err(Failure::Identity);
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| Failure::Identity)?;
    let mut hash = Sha256::new();
    let mut count = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|_| Failure::Identity)?;
        if n == 0 {
            break;
        }
        count = count.checked_add(n as u64).ok_or(Failure::Identity)?;
        if count > size {
            return Err(Failure::Identity);
        }
        hash.update(&buf[..n]);
    }
    if count != size {
        return Err(Failure::Identity);
    }
    Ok(hash.finalize().into())
}
struct Runtime {
    pin: ReleasePin,
    path: PathBuf,
    lock: File,
    #[cfg(windows)]
    lease: Option<strict_lease::ImmutableLease>,
}
impl Runtime {
    fn verify(base: &Path, pin: ReleasePin) -> Result<Self> {
        if pin.file_name.is_empty()
            || !Path::new(pin.file_name)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
            || Path::new(pin.file_name).components().count() != 1
            || pin.size == 0
            || pin.sha256 == [0; 32]
            || pin.source_commit.len() != 40
            || !pin.source_commit.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Failure::Identity);
        }
        private_existing_for(base, pin.protocol, true)?;
        let dir = base.join("runtime");
        private_existing_for(&dir, pin.protocol, true)?;
        let path = dir.join(pin.file_name);
        sensitive_if_exists(&path, pin.protocol)?;
        #[cfg(windows)]
        let mut lock = if pin.protocol == VaultProtocol::DedicatedV2 {
            strict_lease::open_executable(&path)?
        } else {
            scoped_file(&path)?
        };
        #[cfg(not(windows))]
        let mut lock = scoped_file(&path)?;
        if hash_file(&mut lock, pin.size)? != pin.sha256 {
            return Err(Failure::Identity);
        }
        #[cfg(windows)]
        let lease = if pin.protocol == VaultProtocol::DedicatedV2 {
            Some(strict_lease::ImmutableLease::capture(
                base, &path, &lock, pin.size,
            )?)
        } else {
            None
        };
        Ok(Self {
            pin,
            path,
            lock,
            #[cfg(windows)]
            lease,
        })
    }
    fn recheck(&mut self) -> Result<()> {
        let parent = self.path.parent().ok_or(Failure::Identity)?;
        let base = parent.parent().ok_or(Failure::Identity)?;
        private_existing_for(base, self.pin.protocol, true)?;
        private_existing_for(parent, self.pin.protocol, true)?;
        sensitive_if_exists(&self.path, self.pin.protocol)?;
        #[cfg(windows)]
        if let Some(lease) = &self.lease {
            return lease.recheck(&self.path, &self.lock);
        }
        let mut current = scoped_file(&self.path)?;
        if hash_file(&mut current, self.pin.size)? != self.pin.sha256
            || hash_file(&mut self.lock, self.pin.size)? != self.pin.sha256
        {
            return Err(Failure::Identity);
        }
        Ok(())
    }
}
// Read-only install status; no profile access, no subprocess or vault access.
fn installed_with_pin(studio_home: &Path, pin: ReleasePin) -> RuntimeInstallState {
    let result = (|| -> Result<RuntimeInstallState> {
        let studio = canonical_dir(studio_home)?;
        let base = studio.join(pin.scope_root());
        let dir = base.join("runtime");
        for p in [&base, &dir] {
            match fs::symlink_metadata(p) {
                Ok(_) => private_existing_for(p, pin.protocol, true)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(RuntimeInstallState::Missing);
                }
                Err(_) => return Err(Failure::Identity),
            }
        }
        match fs::symlink_metadata(dir.join(pin.file_name)) {
            Ok(_) => Runtime::verify(&base, pin).map(|_| RuntimeInstallState::Verified),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(RuntimeInstallState::Missing),
            Err(_) => Err(Failure::Identity),
        }
    })();
    result.unwrap_or(RuntimeInstallState::Rejected)
}

// A locally selected PE is data here, never run. Fail before creating any
// directory unless the exact bytes match; re-hash the copied temp file and
// publish without overwrite (even if another process installs concurrently).
fn install_with_pin(
    studio_home: &Path,
    source: &Path,
    pin: ReleasePin,
) -> Result<RuntimeInstallOutcome> {
    let studio = canonical_dir(studio_home)?;
    let parent = source.parent().ok_or(Failure::Identity)?;
    canonical_dir(parent).map_err(|_| Failure::Identity)?;
    let mut input = scoped_file(source)?;
    if hash_file(&mut input, pin.size)? != pin.sha256 {
        return Err(Failure::Identity);
    }
    match installed_with_pin(&studio, pin) {
        RuntimeInstallState::Verified => return Ok(RuntimeInstallOutcome::AlreadyVerified),
        RuntimeInstallState::Rejected => return Err(Failure::Identity),
        RuntimeInstallState::Missing => {}
    }
    let base = studio.join(pin.scope_root());
    private_dir_for(&base, pin.protocol)?;
    let dir = base.join("runtime");
    private_dir_for(&dir, pin.protocol)?;
    let target = dir.join(pin.file_name);
    input
        .seek(SeekFrom::Start(0))
        .map_err(|_| Failure::Identity)?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".verified-install-")
        .tempfile_in(&dir)
        .map_err(|_| Failure::Identity)?;
    let copied = std::io::copy(
        &mut (&mut input).take(pin.size.saturating_add(1)),
        temporary.as_file_mut(),
    )
    .map_err(|_| Failure::Identity)?;
    if copied != pin.size || hash_file(temporary.as_file_mut(), pin.size)? != pin.sha256 {
        return Err(Failure::Identity);
    }
    temporary
        .as_file()
        .sync_all()
        .map_err(|_| Failure::Identity)?;
    private_existing_for(&base, pin.protocol, true)?;
    private_existing_for(&dir, pin.protocol, true)?;
    let outcome = match temporary.persist_noclobber(&target) {
        Ok(file) => {
            drop(file);
            RuntimeInstallOutcome::Installed
        }
        Err(error) => {
            drop(error);
            if installed_with_pin(&studio, pin) == RuntimeInstallState::Verified {
                return Ok(RuntimeInstallOutcome::AlreadyVerified);
            }
            return Err(Failure::Identity);
        }
    };
    // Installed bytes are always checked again through the same production
    // reader, including its regular-file and reparse-point checks.
    Runtime::verify(&base, pin)?;
    Ok(outcome)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    provider: String,
    model: String,
    endpoint: String,
    context_window: u32,
    max_tokens: u32,
}
fn provider_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn model_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}
/// Phase11's native origin fence accepts explicit OpenAI-completions routes,
/// HTTPS (or literal loopback HTTP), no userinfo/query/fragment. Host narrows
/// path syntax further so reviewed and observed routes cannot differ by URL
/// traversal, escapes or normalization. This is not a DNS/network sandbox.
pub(super) fn endpoint(raw: &str) -> Result<String> {
    if raw.is_empty()
        || raw.len() > 2048
        || !raw.bytes().all(|b| (33..=126).contains(&b))
        || raw.contains(['@', '?', '#', '%', '\\'])
    {
        return Err(Failure::Input);
    }
    let (http, rest) = if let Some(rest) = raw.strip_prefix("https://") {
        (false, rest)
    } else if let Some(rest) = raw.strip_prefix("http://") {
        (true, rest)
    } else {
        return Err(Failure::Input);
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() {
        return Err(Failure::Input);
    }
    if http {
        // Do not accept alternate IP spellings that become loopback only
        // after URL parsing. The explicit review displays the normalized URL.
        let explicit = ["127.0.0.1", "localhost", "[::1]"].into_iter().any(|host| {
            authority == host
                || authority
                    .strip_prefix(host)
                    .is_some_and(|tail| tail.starts_with(':'))
        });
        if !explicit {
            return Err(Failure::Input);
        }
    }
    let path = path.strip_suffix('/').unwrap_or(path);
    if !path.is_empty()
        && path.split('/').any(|part| {
            part.is_empty()
                || matches!(part, "." | "..")
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
        })
    {
        return Err(Failure::Input);
    }
    // A path of "/" after stripping the first slash would be a double
    // slash in the raw URL. Reject this ambiguous route too.
    if rest.contains("//") {
        return Err(Failure::Input);
    }
    let url = url::Url::parse(raw).map_err(|_| Failure::Input)?;
    let host = url.host_str().ok_or(Failure::Input)?;
    if url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || (http && !matches!(host, "127.0.0.1" | "localhost" | "[::1]"))
    {
        return Err(Failure::Input);
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}
impl Selection {
    pub(crate) fn new(
        provider: &str,
        model: &str,
        base_url: &str,
        context_window: u32,
        max_tokens: u32,
    ) -> Result<Self> {
        if !provider_ok(provider)
            || !model_ok(model)
            || !(1024..=4_000_000).contains(&context_window)
            || max_tokens == 0
            || max_tokens > context_window
            || max_tokens > 131_072
        {
            return Err(Failure::Input);
        }
        Ok(Self {
            provider: provider.into(),
            model: model.into(),
            endpoint: endpoint(base_url)?,
            context_window,
            max_tokens,
        })
    }
    fn wire(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }
    pub(crate) fn base_url(&self) -> &str {
        &self.endpoint
    }
    pub(crate) fn provider(&self) -> &str {
        &self.provider
    }
    pub(crate) fn model_id(&self) -> &str {
        &self.model
    }
    pub(crate) fn model_limits(&self) -> (u32, u32) {
        (self.context_window, self.max_tokens)
    }
    fn validate(&self) -> Result<()> {
        if Self::new(
            &self.provider,
            &self.model,
            &self.endpoint,
            self.context_window,
            self.max_tokens,
        )? != *self
        {
            return Err(Failure::Profile);
        }
        Ok(())
    }
}
/// Defense in depth: detect the typed key if it already appears in an
/// explicitly reviewed public route. No copy/format/log of the secret.
/// URL normalization lowercases host names; compare ASCII case-insensitively
/// as well to catch accidental key text in the normalized public endpoint.
/// Unknown future keys cannot be recognized before they are entered.
fn public_route_contains_secret(selection: &Selection, key: &[u8]) -> bool {
    if key.len() < 8 {
        return false;
    }
    for value in [&selection.provider, &selection.model, &selection.endpoint] {
        if value
            .as_bytes()
            .windows(key.len())
            .any(|window| window.eq_ignore_ascii_case(key))
        {
            return true;
        }
    }
    // modelRoles.default serializes provider/model. Check the virtual wire
    // string too without allocating another copy of possibly mistaken text.
    let provider = selection.provider.as_bytes();
    let model = selection.model.as_bytes();
    let total = provider.len() + 1 + model.len();
    if key.len() > total {
        return false;
    }
    (0..=total - key.len()).any(|start| {
        key.iter().enumerate().all(|(offset, want)| {
            let i = start + offset;
            let actual = if i < provider.len() {
                provider[i]
            } else if i == provider.len() {
                b'/'
            } else {
                model[i - provider.len() - 1]
            };
            actual.eq_ignore_ascii_case(want)
        })
    })
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteFingerprint {
    models: [u8; 32],
    config: [u8; 32],
}
struct RouteFiles {
    models: Vec<u8>,
    config: Vec<u8>,
    fingerprint: RouteFingerprint,
}
impl RouteFiles {
    fn new(selection: &Selection) -> Result<Self> {
        selection.validate()?;
        // Only the explicitly reviewed provider/model/endpoint. No headers,
        // credential literals, env references, broker, OAuth or discovery.
        let models = serde_json::to_vec(&serde_json::json!({
            "providers": { (selection.provider.clone()): {
                "baseUrl": selection.endpoint, "api": "openai-completions", "auth": "apiKey",
                "models": [{"id": selection.model, "name": selection.model, "reasoning": false,
                    "input": ["text"], "contextWindow": selection.context_window,
                    "maxTokens": selection.max_tokens}]
            }}
        }))
        .map_err(|_| Failure::Profile)?;
        // No cost invented by the host: the strict adapter has no usage/billing
        // integration. Native --approval-mode always-ask remains mandatory.
        let config = serde_json::to_vec(&serde_json::json!({
            "modelRoles": {"default":selection.wire()},
            "retry":{"enabled":false},"compaction":{"enabled":false},
            "marketplace":{"autoUpdate":"off"}
        }))
        .map_err(|_| Failure::Profile)?;
        if models.len() > 8192 || config.len() > 8192 {
            return Err(Failure::Profile);
        }
        let fingerprint = RouteFingerprint {
            models: Sha256::digest(&models).into(),
            config: Sha256::digest(&config).into(),
        };
        Ok(Self {
            models,
            config,
            fingerprint,
        })
    }
    fn create(&self, dir: &Path) -> Result<()> {
        for (name, bytes) in [("models.yml", &self.models), ("config.yml", &self.config)] {
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(name))
                .map_err(|_| Failure::Profile)?;
            out.write_all(bytes).map_err(|_| Failure::Profile)?;
            out.sync_all().map_err(|_| Failure::Profile)?;
        }
        self.fingerprint.verify(dir)
    }
}
impl RouteFingerprint {
    fn verify(&self, dir: &Path) -> Result<()> {
        for (name, expected) in [("models.yml", self.models), ("config.yml", self.config)] {
            let path = dir.join(name);
            let meta = plain(&path, false)?;
            if meta.len() > 8192 {
                return Err(Failure::Profile);
            }
            let mut file = File::open(path).map_err(|_| Failure::Profile)?;
            if hash_file(&mut file, meta.len())? != expected {
                return Err(Failure::Profile);
            }
        }
        Ok(())
    }
}
fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn fresh_id() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u8,
    id: String,
    release: String,
    source_commit: String,
    digest: [u8; 32],
    selection: Selection,
    route: RouteFingerprint,
    project: PathBuf,
}
struct Layout {
    protocol: VaultProtocol,
    session_journal: Option<PathBuf>,
    root: PathBuf,
    agent: PathBuf,
    home: PathBuf,
    config: PathBuf,
    cache: PathBuf,
    data: PathBuf,
    tmp: PathBuf,
    natives: PathBuf,
    sterile: PathBuf,
    route: Option<RouteFingerprint>,
    #[cfg(all(test, windows))]
    fixture_proxy_port: Option<u16>,
}
impl Layout {
    fn at(root: PathBuf, protocol: VaultProtocol) -> Self {
        Self {
            protocol,
            session_journal: None,
            agent: root.join("agent"),
            home: root.join("home"),
            config: root.join("config"),
            cache: root.join("cache"),
            data: root.join("data"),
            tmp: root.join("tmp"),
            natives: root.join("natives"),
            sterile: root.join("sterile"),
            route: None,
            #[cfg(all(test, windows))]
            fixture_proxy_port: None,
            root,
        }
    }
    fn verify_dirs(&self) -> Result<()> {
        for path in [
            &self.root,
            &self.agent,
            &self.home,
            &self.config,
            &self.cache,
            &self.data,
            &self.tmp,
            &self.natives,
            &self.sterile,
        ] {
            private_existing_for(path, self.protocol, true)?;
        }
        // The native get_state validated the exact new journal destination.
        // Recheck its known directory ancestor chain/DACL without traversing
        // unrelated history or reading any journal bytes.
        if self.protocol == VaultProtocol::DedicatedV2 {
            if let Some(file) = &self.session_journal {
                let sessions = child_path(
                    &self
                        .agent
                        .join("sessions")
                        .canonicalize()
                        .map_err(|_| Failure::Profile)?,
                )?;
                let mut current = child_path(
                    &file
                        .parent()
                        .ok_or(Failure::Profile)?
                        .canonicalize()
                        .map_err(|_| Failure::Profile)?,
                )?;
                if !under_private_dir(&current, &sessions) {
                    return Err(Failure::Profile);
                }
                loop {
                    private_existing_for(&current, self.protocol, false)?;
                    if under_private_dir(&sessions, &current) {
                        break;
                    }
                    current = current.parent().ok_or(Failure::Profile)?.to_owned();
                }
                sensitive_if_exists(file, self.protocol)?;
            }
        }
        // Database and mutable sidecars are native-created under the protected
        // agent directory. Verify their actual DACL before sensitive operations.
        for file in [
            self.agent.join("agent.db"),
            self.agent.join("agent.db-wal"),
            self.agent.join("agent.db-shm"),
            self.agent.join("models.yml"),
            self.agent.join("config.yml"),
            self.root.join("manifest.json"),
            self.root.join("studio.lock"),
        ] {
            sensitive_if_exists(&file, self.protocol)?;
        }
        Ok(())
    }
    fn verify(&self) -> Result<()> {
        self.verify_dirs()?;
        // Only the deterministic model/config files for the explicitly
        // reviewed route are allowed. No dotenv, alternate model definitions,
        // brokers, arbitrary settings or extension overlays.
        for path in [&self.agent, &self.home, &self.config, &self.sterile] {
            if path == &self.agent {
                if let Some(route) = &self.route {
                    route.verify(path)?;
                    no_overlay_with(path, true, |_, name| {
                        Ok(matches!(name, "models.yml" | "config.yml"))
                    })?;
                    continue;
                }
            }
            no_overlay(path, true)?;
        }
        // Native global config root is HOME/.omp for this isolated HOME.
        if self
            .home
            .join(".omp")
            .try_exists()
            .map_err(|_| Failure::Profile)?
        {
            let config = self.home.join(".omp");
            private_existing_for(&config, self.protocol, false)?;
            no_overlay(&config, true)?;
        }
        Ok(())
    }
    fn create(&self) -> Result<()> {
        private_new_for(&self.root, self.protocol)?;
        for path in [
            &self.agent,
            &self.home,
            &self.config,
            &self.cache,
            &self.data,
            &self.tmp,
            &self.natives,
            &self.sterile,
        ] {
            private_new_for(path, self.protocol)?;
        }
        Ok(())
    }
}
fn no_overlay(path: &Path, managed: bool) -> Result<()> {
    no_overlay_with(path, managed, |_, _| Ok(false))
}
fn no_overlay_with(
    path: &Path,
    managed: bool,
    allow_managed_route: impl Fn(&Path, &str) -> Result<bool>,
) -> Result<()> {
    // Inspect names only, never user .env contents. Conservative denial of
    // project/profile config sources known to influence OMP at launch.
    for (index, entry) in fs::read_dir(path)
        .map_err(|_| Failure::Profile)?
        .enumerate()
    {
        if index >= 100_000 {
            return Err(Failure::Profile);
        }
        let name = entry.map_err(|_| Failure::Profile)?.file_name();
        let Some(name) = name.to_str() else {
            return Err(Failure::Profile);
        };
        let n = name.to_ascii_lowercase();
        if n == ".env"
            || n.starts_with(".env.")
            || n == ".mcp.json"
            || n == "mcp.json"
            || (!managed && matches!(n.as_str(), ".omp" | ".pi" | ".mcp"))
            || (managed
                && matches!(
                    n.as_str(),
                    "models.yml"
                        | "models.yaml"
                        | "models.json"
                        | "config.yml"
                        | "config.yaml"
                        | "settings.json"
                        | "extensions"
                        | "skills"
                ))
        {
            if !allow_managed_route(path, name)? {
                return Err(Failure::Profile);
            }
        }
    }
    Ok(())
}
fn check_project(project: &Path, studio: &Path) -> Result<PathBuf> {
    let p = canonical_dir(project)?;
    if overlaps(&p, studio) {
        return Err(Failure::Profile);
    }
    no_overlay(&p, false)?;
    Ok(p)
}
fn acquire_lock(path: &Path) -> Result<File> {
    let lock_path = path.join("studio.lock");
    let mut o = OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.custom_flags(0x00200000);
    } // OPEN_REPARSE_POINT
    let f = o.open(&lock_path).map_err(|_| Failure::Profile)?;
    plain(&lock_path, false)?;
    if !f.metadata().map_err(|_| Failure::Profile)?.is_file() {
        return Err(Failure::Profile);
    }
    f.try_lock().map_err(|_| Failure::Profile)?;
    Ok(f)
}
pub(crate) struct Manager {
    studio: PathBuf,
    base: PathBuf,
    runtime: Runtime,
}
impl Manager {
    /// Independent install-only gate. No credential or process execution.
    pub(crate) fn installed_state(studio_home: &Path) -> RuntimeInstallState {
        Self::installed_state_for(studio_home, RuntimeMode::ReadWrite)
    }
    pub(crate) fn installed_state_for(
        studio_home: &Path,
        mode: RuntimeMode,
    ) -> RuntimeInstallState {
        install_pin_for(mode)
            .map(|pin| installed_with_pin(studio_home, pin))
            .unwrap_or(RuntimeInstallState::Rejected)
    }
    /// Copy an explicitly chosen, already downloaded release file into the
    /// dedicated runtime directory. Never changes the ordinary OMP binary.
    pub(crate) fn install_verified(
        studio_home: &Path,
        source_exe: &Path,
    ) -> Result<RuntimeInstallOutcome> {
        Self::install_verified_for(studio_home, source_exe, RuntimeMode::ReadWrite)
    }
    pub(crate) fn install_verified_for(
        studio_home: &Path,
        source_exe: &Path,
        mode: RuntimeMode,
    ) -> Result<RuntimeInstallOutcome> {
        install_with_pin(studio_home, source_exe, install_pin_for(mode)?)
    }
    /// The user-facing runtime option stays unavailable until an approved pin
    /// exists. No path/profile side effects or subprocess before this gate.
    pub(crate) fn production(studio_home: &Path) -> Result<Self> {
        Self::production_for(studio_home, RuntimeMode::ReadWrite)
    }
    pub(crate) fn production_for(studio_home: &Path, mode: RuntimeMode) -> Result<Self> {
        Self::at(studio_home, approved_release_for(mode)?)
    }
    fn at(studio_home: &Path, pin: ReleasePin) -> Result<Self> {
        if pin.mode == RuntimeMode::ExactEditV3 && pin.protocol != VaultProtocol::DedicatedV2 {
            return Err(Failure::Disabled);
        }
        let studio = canonical_dir(studio_home)?;
        let base = studio.join(pin.scope_root());
        private_existing_for(&base, pin.protocol, true)?;
        let runtime = Runtime::verify(&base, pin)?;
        Ok(Self {
            studio,
            base,
            runtime,
        })
    }
    /// Review-only operation; does not create a profile or read credentials.
    pub(crate) fn plan_fresh(
        self,
        project: &Path,
        selection: Selection,
    ) -> Result<BootstrapReview> {
        let p = check_project(project, &self.studio)?;
        let route = RouteFiles::new(&selection)?.fingerprint;
        let id = fresh_id();
        let schema = self.runtime.pin.manifest_schema();
        Ok(BootstrapReview {
            manager: self,
            manifest: Manifest {
                schema,
                id,
                release: String::new(),
                source_commit: String::new(),
                digest: [0; 32],
                selection,
                route,
                project: p,
            },
        })
    }
    /// Only a dedicated previously bootstrapped ID, explicitly reviewed
    /// current project and endpoint/model selection. Never silently reinterpret
    /// a changed manifest as consent to a different credential destination.
    pub(crate) fn open_existing(
        self,
        id: &str,
        project: &Path,
        reviewed: &Selection,
    ) -> Result<Profile> {
        if !valid_id(id) {
            return Err(Failure::Profile);
        }
        reviewed.validate()?;
        let project = check_project(project, &self.studio)?;
        let profiles = self.base.join("profiles");
        private_existing_for(&profiles, self.runtime.pin.protocol, true)?;
        let mut layout = Layout::at(profiles.join(id), self.runtime.pin.protocol);
        layout.verify_dirs()?;
        let lock = acquire_lock(&layout.root)?;
        let path = layout.root.join("manifest.json");
        plain(&path, false)?;
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(|_| Failure::Profile)?
            .take(8193)
            .read_to_end(&mut bytes)
            .map_err(|_| Failure::Profile)?;
        if bytes.len() > 8192 {
            return Err(Failure::Profile);
        }
        let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|_| Failure::Profile)?;
        if manifest.schema != self.runtime.pin.manifest_schema()
            || manifest.id != id
            || manifest.release != self.runtime.pin.release
            || manifest.source_commit != self.runtime.pin.source_commit
            || manifest.digest != self.runtime.pin.sha256
            || manifest.selection != *reviewed
            || manifest.project != project
            || RouteFiles::new(&manifest.selection)?.fingerprint != manifest.route
        {
            return Err(Failure::Profile);
        }
        layout.route = Some(manifest.route.clone());
        layout.verify()?;
        let mut profile = Profile {
            manager: self,
            layout,
            manifest,
            _lock: lock,
        };
        profile.verify_status()?;
        Ok(profile)
    }
}
pub(crate) struct BootstrapReview {
    manager: Manager,
    manifest: Manifest,
}
impl BootstrapReview {
    pub(crate) fn project(&self) -> &Path {
        &self.manifest.project
    }
    pub(crate) fn profile_id(&self) -> &str {
        &self.manifest.id
    }
    pub(crate) fn creates_dedicated_vault(&self) -> bool {
        self.manager.runtime.pin.protocol == VaultProtocol::DedicatedV2
    }
    pub(crate) fn model(&self) -> String {
        self.manifest.selection.wire()
    }
    pub(crate) fn endpoint(&self) -> &str {
        self.manifest.selection.base_url()
    }
    pub(crate) fn model_limits(&self) -> (u32, u32) {
        self.manifest.selection.model_limits()
    }
    /// Explicit confirmation. Fresh private directories only, never migrate or
    /// overwrite an existing profile. Ambiguous failures retain the directory.
    pub(crate) fn confirm_bootstrap(mut self) -> Result<Profile> {
        self.manager.runtime.recheck()?;
        check_project(&self.manifest.project, &self.manager.studio)?;
        let profiles = self.manager.base.join("profiles");
        private_existing_for(&self.manager.base, self.manager.runtime.pin.protocol, true)?;
        private_dir_for(&profiles, self.manager.runtime.pin.protocol)?;
        let layout = Layout::at(
            profiles.join(&self.manifest.id),
            self.manager.runtime.pin.protocol,
        );
        layout.create()?;
        let lock = acquire_lock(&layout.root)?;
        let mut profile = Profile {
            manager: self.manager,
            layout,
            manifest: self.manifest,
            _lock: lock,
        };
        let protocol = profile.manager.runtime.pin.protocol;
        let args = protocol.bootstrap_args(&profile.manifest.id);
        let result = profile.one_shot(&args, false, None)?;
        if !result.success
            || !result.stdout.is_empty()
            || strip_line(&result.stderr) != protocol.boot_ok()
        {
            return Err(Failure::Unconfirmed);
        }
        let route = RouteFiles::new(&profile.manifest.selection)?;
        if route.fingerprint != profile.manifest.route {
            return Err(Failure::Profile);
        }
        route.create(&profile.layout.agent)?;
        profile.layout.route = Some(route.fingerprint);
        profile.verify_status()?;
        profile.manifest.release = profile.manager.runtime.pin.release.into();
        profile.manifest.source_commit = profile.manager.runtime.pin.source_commit.into();
        profile.manifest.digest = profile.manager.runtime.pin.sha256;
        let file = profile.layout.root.join("manifest.json");
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file)
            .map_err(|_| Failure::Profile)?;
        serde_json::to_writer(&mut out, &profile.manifest).map_err(|_| Failure::Profile)?;
        out.sync_all().map_err(|_| Failure::Profile)?;
        Ok(profile)
    }
}
pub(crate) struct Profile {
    manager: Manager,
    layout: Layout,
    manifest: Manifest,
    _lock: File,
}
impl Profile {
    fn verify_paths(&mut self) -> Result<()> {
        self.manager.runtime.recheck()?;
        self.layout.verify()?;
        if check_project(&self.manifest.project, &self.manager.studio)? != self.manifest.project {
            return Err(Failure::Profile);
        }
        Ok(())
    }
    fn verify_status(&mut self) -> Result<()> {
        // Native strict status contract. Positive artifact provenance and the
        // reviewed production pin remain an independent gate.
        let args = [
            "auth".into(),
            "studio-strict-status".into(),
            "--require-encryption".into(),
        ];
        plain(&self.layout.agent.join("agent.db"), false)?;
        let res = self.one_shot(&args, true, None)?;
        if !res.success || !res.stderr.is_empty() {
            return Err(Failure::Capability);
        }
        verify_status(
            &res.stdout,
            &self.manifest.id,
            self.manager.runtime.pin.protocol,
        )
    }
    pub(crate) fn review_import(mut self) -> Result<ImportReview> {
        self.verify_status()?;
        Ok(ImportReview { profile: self })
    }
    /// New distinct strict UUID, no automatic restored prompt or session
    /// fallback. Ordinary Studio Agent is never given this profile directory.
    pub(crate) fn start_new_session(self) -> Result<StrictSession> {
        self.start_new_session_for(RuntimeMode::ReadWrite)
    }
    pub(crate) fn start_new_session_for(mut self, mode: RuntimeMode) -> Result<StrictSession> {
        if self.manager.runtime.pin.mode != mode {
            return Err(Failure::Disabled);
        }
        if mode == RuntimeMode::ExactEditV3 {
            let pin = approved_release_for(mode)?;
            if self.manager.runtime.pin.sha256 != pin.sha256 {
                return Err(Failure::Identity);
            }
        }
        self.verify_status()?;
        #[cfg(all(test, windows))]
        if self.layout.fixture_proxy_port.is_some() {
            println!("hosted strict session final native vault status verified");
        }
        match mode {
            RuntimeMode::ReadWrite => wire::launch(self),
            RuntimeMode::ExactEditV3 => wire::launch_edit_production(self),
        }
    }
    fn one_shot(
        &mut self,
        args: &[OsString],
        strict: bool,
        payload: Option<KeyDocument>,
    ) -> Result<Execution> {
        let cmd = self.command(args, strict, false)?;
        invoke(cmd, payload)
    }
    fn command(&mut self, args: &[OsString], strict: bool, rpc: bool) -> Result<Command> {
        self.verify_paths()?;
        let mut cmd = Command::new(child_path(&self.manager.runtime.path)?);
        cmd.args(args).env_clear();
        cmd.current_dir(child_path(if rpc {
            &self.manifest.project
        } else {
            &self.layout.sterile
        })?);
        os_paths(&mut cmd)?;
        for (key, path) in [
            ("HOME", &self.layout.home),
            ("USERPROFILE", &self.layout.home),
            ("APPDATA", &self.layout.config),
            ("LOCALAPPDATA", &self.layout.data),
            ("XDG_CONFIG_HOME", &self.layout.config),
            ("XDG_DATA_HOME", &self.layout.data),
            ("XDG_CACHE_HOME", &self.layout.cache),
            ("TMPDIR", &self.layout.tmp),
            ("TEMP", &self.layout.tmp),
            ("TMP", &self.layout.tmp),
            ("PI_CODING_AGENT_DIR", &self.layout.agent),
            ("PI_NATIVES_DIR", &self.layout.natives),
        ] {
            cmd.env(key, child_path(path)?);
        }
        if strict {
            cmd.env(PROFILE_ENV, &self.manifest.id);
        }
        #[cfg(all(test, windows))]
        if rpc {
            if let Some(port) = self.layout.fixture_proxy_port {
                let proxy = format!("http://127.0.0.1:{port}");
                for key in [
                    "HTTP_PROXY",
                    "HTTPS_PROXY",
                    "ALL_PROXY",
                    "http_proxy",
                    "https_proxy",
                    "all_proxy",
                    "PI_PROXY",
                ] {
                    cmd.env(key, &proxy);
                }
                cmd.env("NO_PROXY", "127.0.0.1,localhost")
                    .env("no_proxy", "127.0.0.1,localhost");
            }
        }
        if !rpc {
            // Operational network denial proxy, NOT an OS network sandbox.
            for k in [
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
                "http_proxy",
                "https_proxy",
                "all_proxy",
            ] {
                cmd.env(k, "http://127.0.0.1:9");
            }
            cmd.env("NO_PROXY", "").env("no_proxy", "");
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
            // Child-only permissions for native-created profile directories on Unix.
            unsafe {
                cmd.pre_exec(|| {
                    libc::umask(0o077);
                    Ok(())
                });
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        Ok(cmd)
    }
}
// Hosted-only proxy for the actual bundled E2E. Model route files now
// come from the real explicitly selected managed route writer, not a special
// fixture overlay exception. No production code inherits these proxy values.
#[cfg(all(test, windows))]
fn disposable_hosted() -> bool {
    std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
        && std::env::var("RUNNER_OS").as_deref() == Ok("Windows")
        && std::env::var("STUDIO_DISPOSABLE_HOSTED_PROBE").as_deref() == Ok("1")
}
#[cfg(all(test, windows))]
impl Profile {
    fn install_bundled_fixture_proxy(&mut self, port: u16, proxy_port: u16) -> Result<()> {
        if !disposable_hosted()
            || port == 0
            || proxy_port == 0
            || port == proxy_port
            || self.manifest.selection
                != Selection::new(
                    "studio",
                    "test",
                    &format!("http://127.0.0.1:{port}/v1"),
                    131072,
                    1024,
                )?
        {
            return Err(Failure::Disabled);
        }
        self.layout.verify()?;
        self.layout.fixture_proxy_port = Some(proxy_port);
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Status {
    #[serde(rename = "type")]
    kind: String,
    capability_version: u8,
    profile_id: String,
    status: String,
    key_storage: String,
    capabilities: Capabilities,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Capabilities {
    strict_import: bool,
    rpc_modes: Vec<String>,
}
fn strip_line(bytes: &[u8]) -> &[u8] {
    bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes)
}
fn verify_status(bytes: &[u8], id: &str, protocol: VaultProtocol) -> Result<()> {
    let line = strip_line(bytes);
    if !bytes.ends_with(b"\n")
        || line.len() > MAX_OUTPUT
        || line.contains(&b'\n')
        || line.contains(&b'\r')
    {
        return Err(Failure::Capability);
    }
    let s: Status = serde_json::from_slice(line).map_err(|_| Failure::Capability)?;
    if s.kind != "studio_strict_status"
        || s.capability_version != protocol.capability_version()
        || s.profile_id != id
        || s.status != "ready_for_encrypted_import"
        || s.key_storage != protocol.key_storage()
        || !s.capabilities.strict_import
        || s.capabilities.rpc_modes != ["readonly_text", "approved_file_read_write"]
    {
        return Err(Failure::Capability);
    }
    Ok(())
}
pub(crate) struct ImportReview {
    profile: Profile,
}
impl ImportReview {
    pub(crate) fn uses_dedicated_vault(&self) -> bool {
        self.profile.manager.runtime.pin.protocol == VaultProtocol::DedicatedV2
    }
    pub(crate) fn provider(&self) -> &str {
        &self.profile.manifest.selection.provider
    }
    pub(crate) fn endpoint(&self) -> &str {
        self.profile.manifest.selection.base_url()
    }
    pub(crate) fn model(&self) -> String {
        self.profile.manifest.selection.wire()
    }
    pub(crate) fn profile_id(&self) -> &str {
        &self.profile.manifest.id
    }
    pub(crate) fn project(&self) -> &Path {
        &self.profile.manifest.project
    }
    /// Only allocated after explicit review of dedicated profile and provider.
    /// This is not an ordinary GPUI InputState, no clipboard/undo/Debug.
    pub(crate) fn confirm(self) -> ImportEntry {
        ImportEntry {
            profile: self.profile,
            key: Zeroizing::new(vec![0; MAX_SECRET].into_boxed_slice()),
            len: 0,
        }
    }
}
pub(crate) struct ImportEntry {
    profile: Profile,
    key: Zeroizing<Box<[u8]>>,
    len: usize,
}
impl ImportEntry {
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    pub(crate) fn push(&mut self, text: &str) -> bool {
        if text.is_empty()
            || !text.bytes().all(|b| (32..=126).contains(&b))
            || text.len() > MAX_SECRET - self.len
        {
            return false;
        }
        self.key[self.len..self.len + text.len()].copy_from_slice(text.as_bytes());
        self.len += text.len();
        true
    }
    pub(crate) fn erase(&mut self) {
        if self.len > 0 {
            self.len -= 1;
            self.key[self.len].zeroize();
        }
    }
    pub(crate) fn clear(&mut self) {
        self.key.zeroize();
        self.len = 0;
    }
    /// Single-use; failure never retries. Preflight immediately before the
    /// secret enters a pipe; no key in argv, env, state, manifest or errors.
    pub(crate) fn submit(mut self) -> Result<Profile> {
        if public_route_contains_secret(&self.profile.manifest.selection, &self.key[..self.len]) {
            self.clear();
            return Err(Failure::RouteContainsSecret);
        }
        self.profile.verify_status()?;
        let key = std::str::from_utf8(&self.key[..self.len]).map_err(|_| Failure::Input)?;
        let document = KeyDocument::encode(&self.profile.manifest.selection.provider, key)?;
        self.clear();
        let args = [
            "auth".into(),
            "import".into(),
            "--require-encryption".into(),
            "-".into(),
        ];
        let res = self.profile.one_shot(&args, true, Some(document))?;
        if !res.success
            || !res.stdin_ok
            || !res.stdout.is_empty()
            || strip_line(&res.stderr) != IMPORT_OK
        {
            return Err(Failure::Unconfirmed);
        }
        Ok(self.profile)
    }
}
struct KeyDocument {
    bytes: Zeroizing<Box<[u8]>>,
    len: usize,
}
impl KeyDocument {
    fn encode(provider: &str, key: &str) -> Result<Self> {
        if !provider_ok(provider)
            || key.len() < 8
            || key.len() > MAX_SECRET
            || key.starts_with('!')
            || key.trim() != key
            || provider.contains(key)
        {
            return Err(Failure::Input);
        }
        #[derive(Serialize)]
        struct Credential<'a> {
            r#type: &'static str,
            key: &'a str,
        }
        #[derive(Serialize)]
        struct Entry<'a> {
            provider: &'a str,
            credential: Credential<'a>,
        }
        #[derive(Serialize)]
        struct Envelope<'a> {
            version: u8,
            credentials: [Entry<'a>; 1],
        }
        let mut d = Self {
            bytes: Zeroizing::new(vec![0; MAX_IMPORT].into_boxed_slice()),
            len: 0,
        };
        serde_json::to_writer(
            &mut d,
            &Envelope {
                version: 1,
                credentials: [Entry {
                    provider,
                    credential: Credential {
                        r#type: "api_key",
                        key,
                    },
                }],
            },
        )
        .map_err(|_| Failure::Input)?;
        Ok(d)
    }
    fn data(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
impl Write for KeyDocument {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if data.len() > MAX_IMPORT - self.len {
            return Err(std::io::Error::other("bounded key document"));
        }
        self.bytes[self.len..self.len + data.len()].copy_from_slice(data);
        self.len += data.len();
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn os_paths(cmd: &mut Command) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::System::SystemInformation::{
            GetSystemDirectoryW, GetWindowsDirectoryW,
        };
        let mut buf = [0u16; 32768];
        let n = unsafe { GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return Err(Failure::Launch);
        }
        let root = PathBuf::from(OsString::from_wide(&buf[..n]));
        let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return Err(Failure::Launch);
        }
        let sys = PathBuf::from(OsString::from_wide(&buf[..n]));
        if !root.is_absolute() || !sys.is_absolute() || !root.is_dir() || !sys.is_dir() {
            return Err(Failure::Launch);
        }
        cmd.env("SystemRoot", &root)
            .env("WINDIR", &root)
            .env("ComSpec", sys.join("cmd.exe"))
            .env(
                "PATH",
                std::env::join_paths([sys, root]).map_err(|_| Failure::Launch)?,
            );
    }
    #[cfg(not(windows))]
    {
        cmd.env("PATH", "/usr/bin:/bin");
    }
    Ok(())
}
#[cfg(windows)]
struct Containment(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl Containment {
    fn assign(child: &Child) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(Failure::Launch);
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(job, child.as_raw_handle().cast()) == 0
            {
                CloseHandle(job);
                return Err(Failure::Launch);
            }
            Ok(Self(job))
        }
    }
    fn stop(&self) {
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1);
        }
    }
}
#[cfg(windows)]
impl Drop for Containment {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
#[cfg(unix)]
struct Containment(u32);
#[cfg(unix)]
impl Containment {
    fn assign(c: &Child) -> Result<Self> {
        Ok(Self(c.id()))
    }
    fn stop(&self) {
        if let Ok(pid) = i32::try_from(self.0) {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}
#[cfg(not(any(unix, windows)))]
struct Containment;
#[cfg(not(any(unix, windows)))]
impl Containment {
    fn assign(_: &Child) -> Result<Self> {
        Err(Failure::Launch)
    }
    fn stop(&self) {}
}
struct Process {
    child: Child,
    job: Containment,
}
impl Process {
    fn start(mut cmd: Command) -> Result<Self> {
        let mut child = cmd.spawn().map_err(|_| Failure::Launch)?;
        let job = match Containment::assign(&child) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        Ok(Self { child, job })
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            self.job.stop();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
struct Execution {
    success: bool,
    stdin_ok: bool,
    stdout: Zeroizing<Vec<u8>>,
    stderr: Zeroizing<Vec<u8>>,
}
fn read_bounded(input: impl Read) -> Result<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_OUTPUT + 1));
    input
        .take((MAX_OUTPUT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Unconfirmed)?;
    if bytes.len() > MAX_OUTPUT {
        return Err(Failure::Unconfirmed);
    }
    Ok(bytes)
}
fn invoke(cmd: Command, payload: Option<KeyDocument>) -> Result<Execution> {
    let mut p = Process::start(cmd)?;
    let mut stdin = p.child.stdin.take().ok_or(Failure::Launch)?;
    let stdout = p.child.stdout.take().ok_or(Failure::Launch)?;
    let stderr = p.child.stderr.take().ok_or(Failure::Launch)?;
    let (out_tx, out_rx) = mpsc::sync_channel(1);
    let (err_tx, err_rx) = mpsc::sync_channel(1);
    let (write_tx, write_rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let _ = out_tx.send(read_bounded(stdout));
        })
        .map_err(|_| Failure::Launch)?;
    thread::Builder::new()
        .spawn(move || {
            let _ = err_tx.send(read_bounded(stderr));
        })
        .map_err(|_| Failure::Launch)?;
    thread::Builder::new()
        .spawn(move || {
            let ok = payload.as_ref().is_none_or(|d| {
                stdin
                    .write_all(d.data())
                    .and_then(|_| stdin.flush())
                    .is_ok()
            });
            drop(payload);
            drop(stdin);
            let _ = write_tx.send(ok);
        })
        .map_err(|_| Failure::Launch)?;
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        if let Some(s) = p.child.try_wait().map_err(|_| Failure::Unconfirmed)? {
            break s;
        }
        if Instant::now() >= deadline {
            return Err(Failure::Unconfirmed);
        }
        thread::sleep(Duration::from_millis(20));
    };
    let wait = || deadline.saturating_duration_since(Instant::now());
    let stdout = out_rx
        .recv_timeout(wait())
        .map_err(|_| Failure::Unconfirmed)??;
    let stderr = err_rx
        .recv_timeout(wait())
        .map_err(|_| Failure::Unconfirmed)??;
    let stdin_ok = write_rx
        .recv_timeout(wait())
        .map_err(|_| Failure::Unconfirmed)?;
    Ok(Execution {
        success: status.success(),
        stdin_ok,
        stdout,
        stderr,
    })
}
#[cfg(test)]
#[path = "strict_runtime_tests.rs"]
mod tests;

// Native GUI fixture capability is compiled only into Unix unit-test binaries.
// The pin and fake subprocess stay inside the existing synthetic test profile;
// there is no environment/production path to this constructor.
#[cfg(all(test, unix))]
pub(crate) struct GuiFixture {
    _root: tempfile::TempDir,
    studio: PathBuf,
    project: PathBuf,
    pin: ReleasePin,
}
#[cfg(all(test, unix))]
impl GuiFixture {
    pub(crate) fn new() -> Self {
        let (root, studio, project, pin) = tests::fixture();
        Self {
            _root: root,
            studio,
            project,
            pin,
        }
    }
    pub(crate) fn project(&self) -> &Path {
        &self.project
    }
    pub(crate) fn manager(&self) -> Result<Manager> {
        Manager::at(&self.studio, self.pin)
    }
    pub(crate) fn imported_once(&self) -> bool {
        let Ok(profiles) = fs::read_dir(self.studio.join(ROOT_NAME).join("profiles")) else {
            return false;
        };
        let mut imported = 0;
        for row in profiles.flatten() {
            let root = row.path();
            let Some(id) = root.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            let layout = Layout::at(root.clone(), self.pin.protocol);
            let Ok(db) = fs::read_to_string(layout.agent.join("agent.db")) else {
                return false;
            };
            if db == format!("{id} imported") {
                imported += 1;
            }
            for path in [
                root.join("manifest.json"),
                layout.agent.join("models.yml"),
                layout.agent.join("config.yml"),
                layout.agent.join("agent.db"),
            ] {
                let Ok(text) = fs::read_to_string(path) else {
                    return false;
                };
                if text.contains("synthetic-fixture-KEY-not-real") {
                    return false;
                }
            }
        }
        imported == 1
    }
}

// Test-only real bundled Windows GUI target. The hosted wrapper provisions
// an initially empty synthetic official vault slot and removes only its
// owned value. This constructor does not load a secret or enable production.
#[cfg(all(test, windows))]
static GUI_CONTROL_CONTEXT: std::sync::OnceLock<(PathBuf, std::sync::Mutex<String>)> =
    std::sync::OnceLock::new();

#[cfg(all(test, windows))]
pub(crate) fn record_windows_gui_session_phase(phase: &'static str, failure: Option<Failure>) {
    if let Some((root, _)) = GUI_CONTROL_CONTEXT.get() {
        let failure = failure.map(|e| format!("{e:?}"));
        let marker = serde_json::json!({"phase":phase,"failure":failure}).to_string();
        println!("hosted strict session phase: {marker}");
        let _ = fs::write(root.join("gui-session-state.json"), marker);
    }
}

/// Native UI test geometry only: actual GPUI prepainted label centers in
/// client pixels. The hosted wrapper still uses real OS mouse/keyboard events;
/// these non-secret markers only avoid coordinate assumptions across DPI.
#[cfg(all(test, windows))]
pub(crate) fn record_windows_gui_control(id: &str, x: f32, y: f32) {
    let Some((root, stage)) = GUI_CONTROL_CONTEXT.get() else {
        return;
    };
    let chooser_button = id
        .strip_prefix("strict-profile-pick-")
        .is_some_and(|suffix| {
            suffix
                .parse::<usize>()
                .is_ok_and(|index| index < 64 && suffix == index.to_string())
        });
    if !(id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') || chooser_button)
        || !x.is_finite()
        || !y.is_finite()
        || !(0.0..=8192.0).contains(&x)
        || !(0.0..=8192.0).contains(&y)
    {
        return;
    }
    let stage = stage.lock().unwrap().clone();
    let path = root.join("gui-controls").join(format!("{id}.json"));
    let bytes =
        serde_json::to_vec(&serde_json::json!({"stage":stage,"id":id,"x":x.round(),"y":y.round()}))
            .unwrap();
    if fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        fs::write(path, bytes).unwrap();
    }
}
#[cfg(all(test, windows))]
pub(crate) struct WindowsGuiFixture {
    studio: PathBuf,
    project: PathBuf,
    root: PathBuf,
    selected: PathBuf,
    pin: ReleasePin,
    port: u16,
    proxy_port: u16,
    last: std::sync::Mutex<Option<String>>,
    imported: std::sync::atomic::AtomicBool,
    denied: std::sync::atomic::AtomicBool,
    session_flow: bool,
    edit_flow: bool,
    session_verified: std::sync::atomic::AtomicBool,
}
#[cfg(all(test, windows))]
impl WindowsGuiFixture {
    pub(crate) fn new() -> Self {
        Self::new_inner(false, false)
    }
    pub(crate) fn new_for_session() -> Self {
        Self::new_inner(true, false)
    }
    pub(crate) fn new_for_edit_session() -> Self {
        Self::new_inner(true, true)
    }
    fn new_inner(session_flow: bool, edit_flow: bool) -> Self {
        assert!(
            disposable_hosted(),
            "disposable hosted Windows runner required"
        );
        assert!(
            !production_available() && !production_available_for(RuntimeMode::ExactEditV3),
            "actual fixture cannot enable production"
        );
        let temp = PathBuf::from(std::env::var("RUNNER_TEMP").unwrap())
            .canonicalize()
            .unwrap();
        let root = PathBuf::from(std::env::var("OMP_STRICT_FIXTURE_ROOT").unwrap())
            .canonicalize()
            .unwrap();
        assert!(
            root.starts_with(&temp) && root != temp,
            "runner-local fixture required"
        );
        let studio = canonical_dir(&root.join("studio")).unwrap();
        let project = canonical_dir(&root.join("project")).unwrap();
        let selected = PathBuf::from(std::env::var("OMP_STRICT_FIXTURE_RELEASE_FILE").unwrap())
            .canonicalize()
            .unwrap();
        assert!(selected.starts_with(&temp));
        let pin = if edit_flow {
            V3_WINDOWS_FIXTURE_PIN
        } else {
            reviewed_pin().expect("exact reviewed experimental release")
        };
        let release = RuntimeRelease(pin);
        assert_eq!(
            std::env::var("OMP_STRICT_FIXTURE_SHA").unwrap(),
            release.sha256()
        );
        assert_eq!(
            std::env::var("OMP_STRICT_FIXTURE_BYTES")
                .unwrap()
                .parse::<u64>()
                .unwrap(),
            pin.size
        );
        let port = std::env::var("OMP_STRICT_FIXTURE_PORT")
            .unwrap()
            .parse::<u16>()
            .unwrap();
        let proxy_port = std::env::var("OMP_STRICT_FIXTURE_PROXY_PORT")
            .unwrap()
            .parse::<u16>()
            .unwrap();
        assert!(port != 0 && proxy_port != 0 && port != proxy_port);
        assert_eq!(
            installed_with_pin(&studio, pin),
            RuntimeInstallState::Missing
        );
        // Synthetic stock sentinel proves the dedicated installation never
        // changes ordinary runtime files, even though the test starts empty.
        let stock = studio.join("omp.exe");
        assert!(!stock.exists());
        fs::write(stock, b"synthetic ordinary runtime untouched").unwrap();
        fs::create_dir(root.join("gui-controls")).unwrap();
        assert!(
            GUI_CONTROL_CONTEXT
                .set((root.clone(), std::sync::Mutex::new(String::new())))
                .is_ok()
        );
        Self {
            studio,
            project,
            root,
            selected,
            pin,
            port,
            proxy_port,
            last: std::sync::Mutex::new(None),
            imported: std::sync::atomic::AtomicBool::new(false),
            denied: std::sync::atomic::AtomicBool::new(false),
            session_flow,
            edit_flow,
            session_verified: std::sync::atomic::AtomicBool::new(false),
        }
    }
    pub(crate) fn project(&self) -> &Path {
        &self.project
    }
    pub(crate) fn studio(&self) -> &Path {
        &self.studio
    }
    pub(crate) fn selected_file(&self) -> &Path {
        &self.selected
    }
    pub(crate) fn release(&self) -> RuntimeRelease {
        RuntimeRelease(self.pin)
    }
    pub(crate) fn installed_state(&self) -> RuntimeInstallState {
        installed_with_pin(&self.studio, self.pin)
    }
    pub(crate) fn install_selected(&self, path: &Path) -> Result<RuntimeInstallOutcome> {
        if !disposable_hosted()
            || path.canonicalize().map_err(|_| Failure::Identity)? != self.selected
        {
            return Err(Failure::Identity);
        }
        install_with_pin(&self.studio, &self.selected, self.pin)
    }
    /// The hosted v3 direct-download test may use only this verified public
    /// pin and its own canonical disposable Studio root. App gates stay false.
    pub(crate) fn authorize_direct_download(&self) -> Result<RuntimeRelease> {
        if !disposable_hosted()
            || !self.edit_flow
            || production_available_for(RuntimeMode::ExactEditV3)
            || reviewed_runtime_release_for(RuntimeMode::ExactEditV3).is_some()
            || self.pin.mode != RuntimeMode::ExactEditV3
            || self.pin.sha256 != V3_WINDOWS_PIN.sha256
            || canonical_dir(&self.studio)? != self.studio
            || !self.studio.starts_with(&self.root)
        {
            return Err(Failure::Disabled);
        }
        Ok(RuntimeRelease(self.pin))
    }
    pub(crate) fn install_downloaded(&self, path: &Path) -> Result<RuntimeInstallOutcome> {
        self.authorize_direct_download()?;
        let parent = path.parent().ok_or(Failure::Identity)?;
        if parent.parent() != Some(self.studio.as_path())
            || !parent
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(".strict-download-"))
            || path.file_name().and_then(|n| n.to_str()) != Some("runtime.download")
            || canonical_dir(parent)? != parent
            || path.canonicalize().map_err(|_| Failure::Identity)? != path
        {
            return Err(Failure::Identity);
        }
        install_with_pin(&self.studio, path, self.pin)
    }
    pub(crate) fn choose_profiles(&self) -> Result<ProfileChooser> {
        ProfileChooser::with_pin(&self.studio, self.pin)
    }
    pub(crate) fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }
    pub(crate) fn manager(&self) -> Result<Manager> {
        Manager::at(&self.studio, self.pin)
    }
    pub(crate) fn start_session(
        &self,
        id: &str,
        project: &Path,
        selection: &Selection,
    ) -> Result<StrictSession> {
        let start = Instant::now();
        if !valid_id(id) {
            return Err(Failure::Profile);
        }
        // A completed import must have released its exclusive lease before
        // the next worker tries to reopen the reviewed profile.
        let profile_root = self
            .studio
            .join(self.pin.scope_root())
            .join("profiles")
            .join(id);
        plain(&profile_root.join("studio.lock"), false)?;
        drop(acquire_lock(&profile_root)?);
        println!("hosted strict session previous lease released");
        let manager = self.manager()?;
        println!(
            "hosted strict session runtime fingerprint verified at {}ms",
            start.elapsed().as_millis()
        );
        let mut profile = manager.open_existing(id, project, selection)?;
        println!(
            "hosted strict session profile/status verified at {}ms",
            start.elapsed().as_millis()
        );
        profile.install_bundled_fixture_proxy(self.port, self.proxy_port)?;
        println!("hosted strict session isolated fixture proxy verified");
        let session = if self.edit_flow {
            profile.verify_status()?;
            wire::launch_edit_fixture(profile)?
        } else {
            profile.start_new_session()?
        };
        println!(
            "hosted strict session ready at {}ms",
            start.elapsed().as_millis()
        );
        Ok(session)
    }
    /// Non-secret stage markers used exclusively by the hosted test's
    /// native mouse/keyboard automation. No key content, auth DB or buffers.
    pub(crate) fn record(&self, stage: &str, key_len: usize) {
        let text = serde_json::json!({"stage":stage,"key_len":key_len}).to_string();
        let mut last = self.last.lock().unwrap();
        if last.as_ref() == Some(&text) {
            return;
        }
        if let Some((_, current)) = GUI_CONTROL_CONTEXT.get() {
            *current.lock().unwrap() = stage.to_owned();
        }
        fs::write(self.root.join("gui-state.json"), text.as_bytes()).unwrap();
        *last = Some(text);
        if stage == "config_complete" {
            self.imported
                .store(true, std::sync::atomic::Ordering::Release);
        }
        if stage == "config_vault_denied" {
            self.denied
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }
    pub(crate) fn expect_dedicated_profile(&self, id: &str) -> Result<()> {
        if self.pin.protocol != VaultProtocol::DedicatedV2
            || id.len() != 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(Failure::Capability);
        }
        self.signal_dedicated_fixture("/fixture/expect-profile", id)
    }
    pub(crate) fn verify_dedicated_master(&self) -> Result<()> {
        if self.pin.protocol != VaultProtocol::DedicatedV2 {
            return Err(Failure::Capability);
        }
        self.signal_dedicated_fixture("/fixture/verify-master", "")
    }
    fn signal_dedicated_fixture(&self, route: &str, body: &str) -> Result<()> {
        if !disposable_hosted() {
            return Err(Failure::Disabled);
        }
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(3))
            .map_err(|_| Failure::Capability)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|_| Failure::Capability)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|_| Failure::Capability)?;
        write!(
            stream,
            "POST {route} HTTP/1.0\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .map_err(|_| Failure::Capability)?;
        let mut response = String::new();
        stream
            .take(4096)
            .read_to_string(&mut response)
            .map_err(|_| Failure::Capability)?;
        if !(response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200")) {
            return Err(Failure::Capability);
        }
        Ok(())
    }
    pub(crate) fn session_flow(&self) -> bool {
        self.session_flow
    }
    pub(crate) fn edit_flow(&self) -> bool {
        self.edit_flow
    }
    pub(crate) fn uses_dedicated_vault(&self) -> bool {
        self.pin.protocol == VaultProtocol::DedicatedV2
    }
    pub(crate) fn revoke_fixture_vault(&self) -> anyhow::Result<()> {
        anyhow::ensure!(disposable_hosted() && self.session_flow);
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(3))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            stream,
            "POST /fixture/revoke HTTP/1.0\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n"
        )?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        anyhow::ensure!(
            response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200"),
            "synthetic hosted revoke failed"
        );
        Ok(())
    }
    pub(crate) fn mark_session_verified(&self) {
        self.session_verified
            .store(true, std::sync::atomic::Ordering::Release);
        self.record("session_verified", 0);
    }
    pub(crate) fn import_and_session_verified(&self) -> bool {
        self.imported.load(std::sync::atomic::Ordering::Acquire)
            && self
                .session_verified
                .load(std::sync::atomic::Ordering::Acquire)
            && installed_with_pin(&self.studio, self.pin) == RuntimeInstallState::Verified
            && (!self.edit_flow
                || fs::read_to_string(self.project.join("edit.txt"))
                    .ok()
                    .as_deref()
                    == Some("\u{feff}phase16 new\r\nsecond\r\n"))
            && fs::read(self.studio.join("omp.exe")).ok().as_deref()
                == Some(b"synthetic ordinary runtime untouched")
            && !self.project.join("lost.txt").exists()
            && !self.project.join("denied.txt").exists()
            && fs::read_to_string(self.project.join("written.txt"))
                .ok()
                .as_deref()
                == Some("Bundled adapter write.\n")
            && fs::read_to_string(self.project.join("source.txt"))
                .ok()
                .as_deref()
                == Some("Bundled fixture source.")
    }
    pub(crate) fn import_and_denial_verified(&self) -> bool {
        self.imported.load(std::sync::atomic::Ordering::Acquire)
            && self.denied.load(std::sync::atomic::Ordering::Acquire)
            && Manager::installed_state(&self.studio) == RuntimeInstallState::Verified
            && fs::read(self.studio.join("omp.exe")).ok().as_deref()
                == Some(b"synthetic ordinary runtime untouched")
    }
}
