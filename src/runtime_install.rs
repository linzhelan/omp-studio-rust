//! Explicitly selected, checksum-verified native Runtime installation.
//! The downloaded file is never executed or chmod'ed. A fresh private managed
//! slot receives verified bytes; previous slots and the bundled binary remain
//! untouched. A separate explicit selection re-verifies before diagnosis.
use super::{
    Asset, Target, append_stream, cancelled, download_dir, native_asset, regular_metadata,
    runtime_version, stable_version, validate_download_asset,
};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::sync_channel,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub(in super::super) struct InstalledRuntime {
    asset: Asset,
    path: PathBuf,
}
impl InstalledRuntime {
    pub(in super::super) fn path(&self) -> &Path {
        &self.path
    }
    pub(in super::super) fn tag(&self) -> &str {
        &self.asset.tag
    }
    pub(in super::super) fn digest(&self) -> &str {
        &self.asset.digest
    }
    pub(in super::super) fn size(&self) -> u64 {
        self.asset.size
    }
}

fn executable_name() -> &'static str {
    if cfg!(windows) { "omp.exe" } else { "omp" }
}
fn assert_native(asset: &Asset) -> Result<()> {
    validate_download_asset(asset)?;
    ensure!(
        asset.target == Target::RuntimeStable
            && native_asset() == Some(asset.name.as_str())
            && stable_version(&asset.tag).is_some(),
        "只允许安装已经验证的本机 OMP 官方稳定发行资产"
    );
    Ok(())
}
fn plain_handle(file: &File) -> Result<fs::Metadata> {
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && !meta.file_type().is_symlink(),
        "Runtime 文件句柄不是普通文件"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Runtime 文件句柄为 Windows 重解析点"
        );
    }
    Ok(meta)
}
fn open_no_follow(path: &Path) -> Result<File> {
    regular_metadata(path, false)?;
    ensure!(
        path.is_absolute() && path.canonicalize()? == path,
        "Runtime 文件路径被重定向"
    );
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Even if the final component is swapped after metadata inspection,
        // refuse to dereference a symlink or block on a newly created FIFO.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        // Open the component itself (not its reparse target); deny concurrent
        // write/delete sharing while verification or version check holds this handle.
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path).context("无法安全打开 Runtime 文件")?;
    plain_handle(&file)?;
    Ok(file)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity(u64, u64);
#[cfg(unix)]
fn identity(file: &File) -> Result<Identity> {
    use std::os::unix::fs::MetadataExt;
    let meta = plain_handle(file)?;
    Ok(Identity(meta.dev(), meta.ino()))
}
#[cfg(windows)]
fn identity(file: &File) -> Result<Identity> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    // SAFETY: valid open file handle and writable structure; Windows fills it.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(Identity(
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}
#[cfg(not(any(unix, windows)))]
fn identity(_: &File) -> Result<Identity> {
    bail!("此平台不支持安全 Runtime 文件身份核验")
}
fn assert_same_path(file: &File, path: &Path) -> Result<()> {
    ensure!(path.canonicalize()? == path, "Runtime 文件路径已改变");
    let current = open_no_follow(path)?;
    ensure!(
        identity(file)? == identity(&current)?,
        "Runtime 文件身份已改变"
    );
    Ok(())
}
fn require_size(file: &File, asset: &Asset) -> Result<()> {
    ensure!(
        plain_handle(file)?.len() == asset.size,
        "Runtime 文件大小与官方资产不一致"
    );
    Ok(())
}
fn hash_handle(file: &mut File, asset: &Asset, flag: &AtomicBool) -> Result<()> {
    cancelled(flag)?;
    require_size(file, asset)?;
    file.seek(SeekFrom::Start(0))?;
    let mut size = 0;
    let mut hash = Sha256::new();
    append_stream(
        file,
        &mut std::io::sink(),
        asset,
        flag,
        &AtomicU64::new(0),
        &mut size,
        &mut hash,
        Instant::now(),
    )?;
    ensure!(
        size == asset.size && format!("{:x}", hash.finalize()) == asset.digest,
        "Runtime SHA-256 或大小不一致"
    );
    require_size(file, asset)?;
    cancelled(flag)
}
fn ensure_child_dir(parent: &Path, name: &str, create: bool) -> Result<PathBuf> {
    let path = parent.join(name);
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            regular_metadata(&path, true)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => {
            // Another writer winning the race is fine only if the result is
            // rechecked below as a plain, canonical directory.
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(e) => return Err(e.into()),
    }
    regular_metadata(&path, true)?;
    ensure!(
        path.canonicalize()? == path && path.parent() == Some(parent),
        "Runtime 管理目录被重定向"
    );
    Ok(path)
}
fn managed_version(root: &Path, asset: &Asset, create: bool) -> Result<PathBuf> {
    assert_native(asset)?;
    regular_metadata(root, true)?;
    let canonical = root.canonicalize()?;
    regular_metadata(&canonical, true)?;
    let managed = ensure_child_dir(&canonical, "runtime-managed", create)?;
    ensure_child_dir(&managed, &asset.tag, create)
}
fn installed_path(root: &Path, installed: &InstalledRuntime) -> Result<PathBuf> {
    let version = managed_version(root, &installed.asset, false)?;
    let slot = installed.path.parent().context("Runtime 安装位置无效")?;
    let name = slot
        .file_name()
        .and_then(|value| value.to_str())
        .context("Runtime slot 名称无效")?;
    ensure!(
        name.starts_with("slot-")
            && name.len() <= 100
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
        "Runtime 不在 Studio 新建的独立目录中"
    );
    ensure!(
        slot.parent() == Some(version.as_path()) && installed.path == slot.join(executable_name()),
        "Runtime 安装路径与管理版号不符"
    );
    regular_metadata(slot, true)?;
    ensure!(slot.canonicalize()? == slot, "Runtime slot 已被重定向");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            regular_metadata(slot, true)?.permissions().mode() & 0o077 == 0,
            "Runtime slot 不是私有目录"
        );
    }
    Ok(installed.path.clone())
}
fn verify_installed(root: &Path, installed: &InstalledRuntime, flag: &AtomicBool) -> Result<File> {
    let path = installed_path(root, installed)?;
    let mut file = open_no_follow(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = plain_handle(&file)?.permissions().mode();
        ensure!(
            mode & 0o100 != 0 && mode & 0o222 == 0,
            "Runtime 执行权限或只读权限发生改变，请重新安装"
        );
    }
    hash_handle(&mut file, &installed.asset, flag)?;
    assert_same_path(&file, &path)?;
    installed_path(root, installed)?;
    Ok(file)
}

/// Data-only install. Source bytes are copied through a verified open handle
/// into a brand-new private slot, never overwritten or made executable in
/// the downloads directory. A second hash of the copied file precedes chmod.
pub(super) fn install(
    root: &Path,
    asset: &Asset,
    download: &Path,
    flag: &AtomicBool,
    progress: &AtomicU64,
) -> Result<InstalledRuntime> {
    assert_native(asset)?;
    cancelled(flag)?;
    regular_metadata(root, true)?;
    let source_dir = download_dir(root, asset, false)?;
    let expected = source_dir.join(&asset.name);
    ensure!(
        download == expected,
        "下载文件并非本次已验证的官方 Runtime 资产路径"
    );
    let mut source = open_no_follow(&expected)?;
    require_size(&source, asset)?;
    assert_same_path(&source, &expected)?;
    let version = managed_version(root, asset, true)?;
    let slot = tempfile::Builder::new()
        .prefix("slot-")
        .tempdir_in(&version)?;
    let slot_path = slot.path().to_owned();
    regular_metadata(&slot_path, true)?;
    ensure!(
        slot_path.parent() == Some(version.as_path()) && slot_path.canonicalize()? == slot_path,
        "Runtime 安装目录发生变化"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&slot_path, fs::Permissions::from_mode(0o700))?;
    }
    let mut staged = tempfile::NamedTempFile::new_in(&slot_path)?;
    let mut size = 0;
    let mut hash = Sha256::new();
    append_stream(
        &mut source,
        staged.as_file_mut(),
        asset,
        flag,
        progress,
        &mut size,
        &mut hash,
        Instant::now(),
    )?;
    ensure!(
        size == asset.size && format!("{:x}", hash.finalize()) == asset.digest,
        "Runtime 下载源不再符合官方 SHA-256 或大小"
    );
    require_size(&source, asset)?;
    assert_same_path(&source, &expected)?;
    ensure!(
        source_dir.canonicalize()? == source_dir,
        "Runtime 下载目录发生变化"
    );
    staged.as_file().sync_all()?;
    hash_handle(staged.as_file_mut(), asset, flag)?;
    cancelled(flag)?;
    // Never alter the downloaded file's mode (important even when it is a
    // hard link). Only the new verified private copy gets execute permission.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o500))?;
    }
    staged.as_file().sync_all()?;
    ensure!(
        slot_path.canonicalize()? == slot_path && version.canonicalize()? == version,
        "Runtime 安装目录发生变化"
    );
    let new_path = slot_path.join(executable_name());
    ensure!(!new_path.try_exists()?, "拒绝覆盖已有 Runtime");
    let file = staged
        .persist_noclobber(&new_path)
        .map_err(|e| anyhow::anyhow!("无法无覆盖地发布 Runtime 文件：{}", e.error))?;
    let published_identity = identity(&file)?;
    // Close the write-capable temporary handle before the Windows read-only
    // share mode is used to lock and re-verify the published path.
    drop(file);
    let installed = InstalledRuntime {
        asset: asset.clone(),
        path: new_path,
    };
    let installed_file = verify_installed(root, &installed, flag)?;
    ensure!(
        identity(&installed_file)? == published_identity,
        "已安装 Runtime 文件身份发生变化"
    );
    #[cfg(unix)]
    File::open(&slot_path)?.sync_all()?;
    cancelled(flag)?;
    drop(installed_file);
    let kept = slot.keep();
    ensure!(kept == slot_path, "Runtime 安装目录不一致");
    Ok(installed)
}

fn isolated_version_command(path: &Path, profile: &Path) -> std::process::Command {
    let mut cmd = crate::rpc::command(path);
    cmd.arg("--version")
        .current_dir(profile)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for variable in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "PI_CODING_AGENT_DIR",
        "OMP_CODING_AGENT_DIR",
        "TMP",
        "TEMP",
        "TMPDIR",
    ] {
        cmd.env(variable, profile);
    }
    #[cfg(unix)]
    {
        cmd.env("PATH", "/usr/bin:/bin").env("LANG", "C.UTF-8");
    }
    #[cfg(windows)]
    if let Some(system_root) = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
    {
        if let Ok(path) = std::env::join_paths([system_root.join("System32"), system_root.clone()])
        {
            cmd.env("PATH", path);
        }
        cmd.env("SystemRoot", &system_root)
            .env("WINDIR", &system_root);
    }
    cmd
}
fn read_version_output(
    stream: impl Read + Send + 'static,
) -> std::sync::mpsc::Receiver<std::io::Result<String>> {
    let (tx, rx) = sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stream
            .take(32_768)
            .read_to_end(&mut bytes)
            .map(|_| String::from_utf8_lossy(&bytes).trim().to_owned());
        let _ = tx.send(result);
    });
    rx
}

struct VersionChild(std::process::Child);
impl Drop for VersionChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// The only execution in this module is explicitly confirmed --version in an
/// empty temporary profile and an allowlisted environment. The installed
/// file handle is retained (denying writes/deletes on Windows), its identity
/// is checked just before launch, and its hash is rechecked after the probe.
pub(super) fn diagnose(
    root: &Path,
    installed: &InstalledRuntime,
    flag: &AtomicBool,
) -> Result<crate::rpc::RuntimeInfo> {
    let mut file = verify_installed(root, installed, flag)?;
    let path = installed_path(root, installed)?;
    let profile = tempfile::Builder::new().prefix("omp-version-").tempdir()?;
    let location = profile.path().canonicalize()?;
    regular_metadata(&location, true)?;
    cancelled(flag)?;
    assert_same_path(&file, &path)?;
    let mut child = VersionChild(
        isolated_version_command(&path, &location)
            .spawn()
            .context("无法启动独立 Runtime 的版本检测")?,
    );
    let output = read_version_output(child.0.stdout.take().context("版本 stdout 不可用")?);
    let errors = read_version_output(child.0.stderr.take().context("版本 stderr 不可用")?);
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.0.try_wait()? {
            break status;
        }
        if flag.load(Ordering::Relaxed) || start.elapsed() >= Duration::from_secs(8) {
            let _ = child.0.kill();
            let _ = child.0.wait();
            bail!("版本检测已取消或超时；旧 Runtime 设置保持不变");
        }
        thread::sleep(Duration::from_millis(25));
    };
    let version = output
        .recv_timeout(Duration::from_secs(1))
        .context("版本输出未关闭")??;
    let error = errors
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or(Ok(String::new()))?;
    ensure!(
        status.success() && !version.is_empty(),
        "独立 Runtime 版本检测失败（{status}）：{}",
        error.chars().take(1000).collect::<String>()
    );
    ensure!(
        runtime_version(&version) == stable_version(&installed.asset.tag),
        "实际 Runtime 版本与官方发行标签不一致"
    );
    cancelled(flag)?;
    hash_handle(&mut file, &installed.asset, flag)?;
    assert_same_path(&file, &path)?;
    installed_path(root, installed)?;
    Ok(crate::rpc::RuntimeInfo {
        path,
        version: version.chars().take(500).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn asset(bytes: &[u8]) -> Asset {
        Asset {
            target: Target::RuntimeStable,
            tag: "v19.9.2".into(),
            name: native_asset().expect("native test asset").into(),
            size: bytes.len() as u64,
            digest: format!("{:x}", Sha256::digest(bytes)),
            url: super::super::asset_url(Target::RuntimeStable, "v19.9.2", native_asset().unwrap())
                .unwrap(),
        }
    }
    fn fixture(root: &Path, asset: &Asset, bytes: &[u8]) -> PathBuf {
        let path = super::super::safe_download_dir(root, asset)
            .unwrap()
            .join(&asset.name);
        fs::write(&path, bytes).unwrap();
        path
    }
    #[test]
    fn installing_preserves_source_and_never_overwrites_a_slot() {
        let root = tempfile::tempdir().unwrap();
        let bytes = b"fixture native executable bytes; installation must not run";
        let asset = asset(bytes);
        let source = fixture(root.path(), &asset, bytes);
        let before = source.metadata().unwrap().permissions();
        let flag = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let one = install(root.path(), &asset, &source, &flag, &progress).unwrap();
        let two = install(root.path(), &asset, &source, &flag, &progress).unwrap();
        assert_ne!(one.path(), two.path());
        assert_eq!(fs::read(one.path()).unwrap(), bytes);
        assert_eq!(fs::read(two.path()).unwrap(), bytes);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(source.metadata().unwrap().permissions(), before);
        assert!(
            one.path().starts_with(
                root.path()
                    .canonicalize()
                    .unwrap()
                    .join("runtime-managed/v19.9.2")
            )
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                one.path().metadata().unwrap().permissions().mode() & 0o777,
                0o500
            );
        }
        verify_installed(root.path(), &one, &flag).unwrap();
    }
    #[test]
    fn source_substitution_tampering_and_cancellation_are_rejected() {
        let root = tempfile::tempdir().unwrap();
        let bytes = b"expected official bytes";
        let asset = asset(bytes);
        let source = fixture(root.path(), &asset, bytes);
        let other = root.path().join("unexpected");
        fs::write(&other, bytes).unwrap();
        let flag = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        assert!(install(root.path(), &asset, &other, &flag, &progress).is_err());
        fs::write(&source, b"altered").unwrap();
        assert!(install(root.path(), &asset, &source, &flag, &progress).is_err());
        fs::write(&source, bytes).unwrap();
        let cancelled = AtomicBool::new(true);
        assert!(install(root.path(), &asset, &source, &cancelled, &progress).is_err());
        let installed = install(root.path(), &asset, &source, &flag, &progress).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(installed.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(installed.path(), b"tampered local installed bytes").unwrap();
        assert!(verify_installed(root.path(), &installed, &flag).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn symbolic_link_source_and_managed_root_are_rejected() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let asset = asset(b"checked");
        let source = fixture(root.path(), &asset, b"checked");
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("binary");
        fs::write(&target, b"checked").unwrap();
        fs::remove_file(&source).unwrap();
        symlink(&target, &source).unwrap();
        let flag = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        assert!(install(root.path(), &asset, &source, &flag, &progress).is_err());
        fs::remove_file(&source).unwrap();
        fs::write(&source, b"checked").unwrap();
        symlink(outside.path(), root.path().join("runtime-managed")).unwrap();
        assert!(install(root.path(), &asset, &source, &flag, &progress).is_err());
        assert!(!outside.path().join("v19.9.2").exists());
    }
    #[cfg(unix)]
    #[test]
    fn diagnosis_requires_explicit_call_and_checks_actual_version() {
        let root = tempfile::tempdir().unwrap();
        let marker = root.path().join("version-ran");
        let script = format!(
            "#!/bin/sh\nprintf 'executed' > '{}'\nprintf 'omp/19.9.2\\n'\n",
            marker.display()
        );
        let asset = asset(script.as_bytes());
        let source = fixture(root.path(), &asset, script.as_bytes());
        let flag = AtomicBool::new(false);
        let installed = install(root.path(), &asset, &source, &flag, &AtomicU64::new(0)).unwrap();
        assert!(!marker.exists(), "data-only installation executed fixture");
        let info = diagnose(root.path(), &installed, &flag).unwrap();
        assert!(marker.exists());
        assert_eq!(runtime_version(&info.version), stable_version("v19.9.2"));
        assert_eq!(&info.path, installed.path());
    }
    #[cfg(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", not(target_env = "musl")))
    ))]
    #[test]
    #[ignore = "requires the pinned official v19.9.2 native x64 binary and enough space for one verified copy"]
    fn official_native_fixture_install_and_diagnose() {
        let source = std::env::var_os("OMP_STUDIO_RUNTIME_TEST_BINARY")
            .expect("official pinned native x64 source");
        let parent = std::env::var_os("OMP_STUDIO_RUNTIME_TEST_ROOT")
            .expect("same-filesystem isolated test root");
        let root = tempfile::tempdir_in(parent).unwrap();
        let asset = Asset {
            target: Target::RuntimeStable,
            tag: "v19.9.2".into(),
            name: native_asset().expect("official native x64 name").into(),
            size: if cfg!(windows) { 394484480 } else { 394013200 },
            digest: if cfg!(windows) {
                "0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04"
            } else {
                "736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f"
            }
            .into(),
            url: super::super::asset_url(Target::RuntimeStable, "v19.9.2", native_asset().unwrap())
                .unwrap(),
        };
        let path = super::super::safe_download_dir(root.path(), &asset)
            .unwrap()
            .join(&asset.name);
        // A hard link in the isolated profile avoids duplicating the source;
        // the installer MUST NOT chmod or otherwise modify that inode.
        let original_mode = fs::metadata(&source).unwrap().permissions();
        fs::hard_link(&source, &path).unwrap();
        let flag = AtomicBool::new(false);
        let installed = install(root.path(), &asset, &path, &flag, &AtomicU64::new(0)).unwrap();
        assert_eq!(fs::metadata(&source).unwrap().permissions(), original_mode);
        assert_ne!(
            identity(&File::open(&source).unwrap()).unwrap(),
            identity(&File::open(installed.path()).unwrap()).unwrap()
        );
        let info = diagnose(root.path(), &installed, &flag).unwrap();
        assert_eq!(runtime_version(&info.version), stable_version("v19.9.2"));
        println!(
            "official native fixture verified and isolated --version returned {}",
            info.version
        );
        // Both the synthetic managed slot and source hard link are removed by
        // the owned tempdir; the original official binary is not touched.
    }
}
