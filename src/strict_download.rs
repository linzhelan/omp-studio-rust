//! Explicit, data-only download of the exact currently reviewed strict Runtime.
//! No release discovery, arbitrary URL, proxy credentials, executable staging,
//! ordinary Runtime fallback, or implicit installation. The separate settings
//! confirmation may consume the verified artifact; Drop cleans only owned paths.
#![allow(dead_code)] // settings integration follows reviewed Runtime promotion.
use crate::rpc::strict_runtime::{
    self as strict, Manager, RuntimeInstallOutcome, RuntimeMode, RuntimeRelease,
};
use anyhow::{Context, Result, anyhow, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
use update_http::{
    blocking::{Client, Response},
    redirect::Policy,
};
use url::Url;

const REPO: &str = "linzhelan/omp-studio-rust";
const MAX_ASSET_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const ATTEMPTS: usize = 3;
const FILE_NAME: &str = "runtime.download";
const BUF: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Spec {
    mode: RuntimeMode,
    tag: String,
    name: String,
    source: String,
    release_page: String,
    size: u64,
    digest: String,
}
impl Spec {
    fn from_release(release: RuntimeRelease) -> Result<Self> {
        let spec = Self {
            mode: release.mode(),
            tag: release.tag().into(),
            name: release.file_name().into(),
            source: release.source_commit().into(),
            release_page: release.release_url().into(),
            size: release.size(),
            digest: release.sha256(),
        };
        spec.validate()?;
        Ok(spec)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            safe_component(&self.tag) && safe_component(&self.name),
            "专用 Runtime 发行标识无效"
        );
        ensure!(
            self.name.ends_with(".exe"),
            "当前专用 Runtime 审核资产必须为 Windows 原生二进制"
        );
        ensure!(
            hex(&self.source, 40) && hex(&self.digest, 64),
            "专用 Runtime 固定指纹无效"
        );
        ensure!(
            self.size > 0 && self.size <= MAX_ASSET_BYTES,
            "专用 Runtime 固定大小无效"
        );
        ensure!(
            self.release_page == format!("https://github.com/{REPO}/releases/tag/{}", self.tag),
            "专用 Runtime 发行来源不符"
        );
        Ok(())
    }
    fn exact_url(&self) -> Result<Url> {
        self.validate()?;
        let raw = format!(
            "https://github.com/{REPO}/releases/download/{}/{}",
            self.tag, self.name
        );
        let url = Url::parse(&raw).map_err(|_| anyhow!("发行地址无效"))?;
        ensure!(
            url.as_str() == raw && permitted_redirect(&url, &url),
            "拒绝非精确审核的发行地址"
        );
        Ok(url)
    }
    fn still_reviewed(&self) -> Result<()> {
        let current = strict::reviewed_runtime_release_for(self.mode)
            .ok_or_else(|| anyhow!("此平台尚无审核的专用 Runtime"))?;
        ensure!(
            *self == Self::from_release(current)?,
            "专用 Runtime 审核指纹已变更，请重新确认"
        );
        Ok(())
    }
}
fn safe_component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !s.ends_with('.')
        && !s.contains("..")
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn permitted_redirect(candidate: &Url, exact: &Url) -> bool {
    candidate.scheme() == "https"
        && candidate.username().is_empty()
        && candidate.password().is_none()
        && candidate.port().is_none_or(|p| p == 443)
        && candidate.fragment().is_none()
        && match candidate.host_str() {
            Some("github.com") => candidate == exact,
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com") => true,
            _ => false,
        }
}
fn network_client(exact: Url) -> Result<Client> {
    // No ambient proxy, cookies, authorization or referer; the only request
    // destination is the exact immutable reviewed asset and GitHub's CDN.
    Client::builder()
        .https_only(true)
        .no_proxy()
        .referer(false)
        .user_agent(concat!("OMP-Studio-Rust/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(IO_TIMEOUT)
        .redirect(Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 || !permitted_redirect(attempt.url(), &exact) {
                attempt.error("unexpected strict runtime redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|_| anyhow!("无法初始化专用 Runtime HTTPS 下载"))
}
fn cancelled(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Acquire), "已取消专用 Runtime 下载");
    Ok(())
}
fn bounded(cancel: &AtomicBool, started: Instant) -> Result<()> {
    cancelled(cancel)?;
    ensure!(
        started.elapsed() < TOTAL_TIMEOUT,
        "专用 Runtime 下载或校验超时"
    );
    Ok(())
}
fn strict_result<T>(r: std::result::Result<T, strict::Failure>) -> Result<T> {
    r.map_err(|e| anyhow!(e.label()))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    volume: u64,
    index: u64,
    links: u64,
}
fn identity(file: &File) -> Result<Identity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata()?;
        Ok(Identity {
            volume: m.dev(),
            index: m.ino(),
            links: m.nlink(),
        })
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        ensure!(
            unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0,
            "无法核验临时文件身份"
        );
        Ok(Identity {
            volume: u64::from(info.dwVolumeSerialNumber),
            index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
            links: u64::from(info.nNumberOfLinks),
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = file;
        anyhow::bail!("此平台未实现私有下载临时文件")
    }
}
fn open_dir(path: &Path) -> Result<File> {
    strict_result(strict::verify_download_private_directory(path))?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        opts.access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = opts.open(path).context("无法锁定下载临时目录")?;
    ensure!(f.metadata()?.is_dir(), "下载临时目录身份不符");
    Ok(f)
}
fn create_file(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        opts.share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = opts.open(path).context("无法独占创建临时下载文件")?;
    ensure!(
        f.metadata()?.is_file() && identity(&f)?.links == 1,
        "临时下载文件身份不符"
    );
    Ok(f)
}
fn read_file(path: &Path) -> Result<File> {
    strict_result(strict::verify_download_private_file(path))?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        opts.share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = opts.open(path).context("无法锁定已下载文件")?;
    ensure!(
        f.metadata()?.is_file() && identity(&f)?.links == 1,
        "已下载文件身份不符"
    );
    Ok(f)
}

/// Unique, privately created inert directory/file. Windows keeps a directory
/// handle without FILE_SHARE_DELETE and then a read-only file lease while the
/// user reviews; Unix verifies device/inode and permissions at every boundary.
/// Same-user/admin compromise is not an OS sand-box claim.
struct Staging {
    home: PathBuf,
    dir: PathBuf,
    path: PathBuf,
    dir_handle: Option<File>,
    dir_id: Option<Identity>,
    file: Option<File>,
    file_id: Option<Identity>,
}
impl Staging {
    fn new(home: &Path) -> Result<Self> {
        let home = strict_result(strict::canonical_download_home(home))?;
        let dir = home.join(format!(".strict-download-{}", uuid::Uuid::new_v4()));
        strict_result(strict::create_download_private_directory(&dir))?;
        let path = dir.join(FILE_NAME);
        let mut stage = Self {
            home,
            dir,
            path,
            dir_handle: None,
            dir_id: None,
            file: None,
            file_id: None,
        };
        let opened = open_dir(&stage.dir)?;
        stage.dir_id = Some(identity(&opened)?);
        stage.dir_handle = Some(opened);
        let file = create_file(&stage.path)?;
        stage.file_id = Some(identity(&file)?);
        stage.file = Some(file);
        // Verify inherited ACL/0600 and identity before the first network byte.
        strict_result(strict::verify_download_private_file(&stage.path))?;
        stage.verify_dir()?;
        Ok(stage)
    }
    fn verify_dir(&self) -> Result<()> {
        ensure!(
            self.dir.parent() == Some(self.home.as_path()),
            "下载临时目录离开 Studio 数据目录"
        );
        let live = open_dir(&self.dir)?;
        let id = self.dir_id.context("临时目录身份未记录")?;
        ensure!(
            identity(&live)? == id
                && self
                    .dir_handle
                    .as_ref()
                    .is_some_and(|d| identity(d).ok() == Some(id)),
            "下载临时目录已改变"
        );
        Ok(())
    }
    fn writer(&mut self) -> Result<&mut File> {
        self.file.as_mut().context("下载临时文件未打开")
    }
    fn finish(&mut self, spec: &Spec, cancel: &AtomicBool, started: Instant) -> Result<()> {
        bounded(cancel, started)?;
        self.verify_dir()?;
        let mut writer = self.file.take().context("下载临时文件未打开")?;
        writer.flush().context("写入下载临时文件失败")?;
        writer.sync_all().context("同步下载临时文件失败")?;
        bounded(cancel, started)?;
        ensure!(
            writer.metadata()?.len() == spec.size && Some(identity(&writer)?) == self.file_id,
            "下载临时文件身份或大小已改变"
        );
        // Reopen as a read-only share lease. Confirm the digest under that
        // lease; a path swap between write/read handles does not pass.
        drop(writer);
        let mut reader = read_file(&self.path)?;
        ensure!(
            Some(identity(&reader)?) == self.file_id,
            "下载临时文件身份已改变"
        );
        verify_reader(&mut reader, spec, cancel, started)?;
        bounded(cancel, started)?;
        self.file = Some(reader);
        self.verify_dir()?;
        Ok(())
    }
    fn verify_ready(&mut self, spec: &Spec) -> Result<()> {
        self.verify_dir()?;
        let live = read_file(&self.path)?;
        let actual = identity(&live)?;
        ensure!(
            Some(actual) == self.file_id
                && self
                    .file
                    .as_ref()
                    .is_some_and(|f| identity(f).ok() == Some(actual)),
            "已下载文件身份已变化"
        );
        let mut file = live;
        verify_reader(&mut file, spec, &AtomicBool::new(false), Instant::now())?;
        Ok(())
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        // Do not recurse, remove unknown children, or follow a replacement
        // path. If permissions/ownership/identity changed, fail closed rather
        // than delete anything that is no longer demonstrably ours.
        if self.verify_dir().is_ok() {
            self.file.take();
            if let Some(id) = self.file_id {
                if let Ok(probe) = read_file(&self.path) {
                    if identity(&probe).ok() == Some(id) {
                        drop(probe);
                        let _ = fs::remove_file(&self.path);
                    }
                }
            }
            if self.verify_dir().is_ok() {
                self.dir_handle.take();
                // remove_dir only succeeds if still empty. Never remove_dir_all.
                let _ = fs::remove_dir(&self.dir);
            }
        }
    }
}

/// Ownership stays in settings state until its separate confirmation or
/// cancellation. No public raw filesystem path or execution capability.
// The only alternate authority is a disposable Windows test-only fixture.
// A verified download carries its authority until separate install consent;
// no production gate, alternate URL or arbitrary path can be substituted.
enum DownloadAuthority {
    Production,
    #[cfg(all(test, windows))]
    HostedV3(std::sync::Arc<strict::WindowsGuiFixture>),
}
impl DownloadAuthority {
    fn revalidate(&self, spec: &Spec, home: &Path) -> Result<()> {
        match self {
            Self::Production => spec.still_reviewed(),
            #[cfg(all(test, windows))]
            Self::HostedV3(fixture) => {
                let release = strict_result(fixture.authorize_direct_download())?;
                ensure!(
                    *spec == Spec::from_release(release)?
                        && strict_result(strict::canonical_download_home(home))?
                            == fixture.studio(),
                    "fixture download identity changed"
                );
                Ok(())
            }
        }
    }
    fn install(&self, stage: &Staging, spec: &Spec) -> Result<RuntimeInstallOutcome> {
        match self {
            Self::Production => strict_result(Manager::install_verified_for(
                &stage.home,
                &stage.path,
                spec.mode,
            )),
            #[cfg(all(test, windows))]
            Self::HostedV3(fixture) => strict_result(fixture.install_downloaded(&stage.path)),
        }
    }
}
pub(crate) struct VerifiedDownload {
    spec: Spec,
    stage: Staging,
    authority: DownloadAuthority,
}
impl VerifiedDownload {
    pub(crate) fn size(&self) -> u64 {
        self.spec.size
    }
    pub(crate) fn sha256(&self) -> &str {
        &self.spec.digest
    }
    pub(crate) fn file_name(&self) -> &str {
        &self.spec.name
    }
    pub(crate) fn tag(&self) -> &str {
        &self.spec.tag
    }
    /// Call only in the user's explicit verified-install confirmation worker.
    /// Revalidates the exact still-reviewed pin, source identity and SHA, then
    /// delegates to the existing no-execution/no-overwrite strict manager.
    /// Consumes/cleans staging even on failure; no automatic install/retry.
    pub(crate) fn install_after_confirmation(mut self) -> Result<RuntimeInstallOutcome> {
        self.authority.revalidate(&self.spec, &self.stage.home)?;
        self.stage.verify_ready(&self.spec)?;
        self.authority.install(&self.stage, &self.spec)
    }
}

enum FetchError {
    Transport,
    Rejected(&'static str),
}
struct Transfer {
    start: u64,
    reader: Box<dyn Read>,
}
fn expected_range(raw: &str, offset: u64, size: u64) -> bool {
    offset < size && raw == format!("bytes {offset}-{}/{size}", size - 1)
}
fn validate_response(
    response: &Response,
    exact: &Url,
    offset: u64,
    size: u64,
) -> std::result::Result<u64, FetchError> {
    if !permitted_redirect(response.url(), exact) {
        return Err(FetchError::Rejected("发行资产被重定向至非审核来源"));
    }
    if !response
        .headers()
        .get_all("content-encoding")
        .iter()
        .all(|v| v.to_str().is_ok_and(|s| s.eq_ignore_ascii_case("identity")))
    {
        return Err(FetchError::Rejected("不支持发行资产内容编码"));
    }
    let ranges = response.headers().get_all("content-range");
    let range_count = ranges.iter().count();
    if range_count > 1 || response.headers().get_all("content-length").iter().count() > 1 {
        return Err(FetchError::Rejected("发行服务器返回重复的大小或范围声明"));
    }
    let start = match response.status().as_u16() {
        200 if range_count == 0 => 0,
        206 if offset > 0
            && range_count == 1
            && response
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| expected_range(v, offset, size)) =>
        {
            offset
        }
        408 | 429 | 500 | 502 | 503 | 504 => return Err(FetchError::Transport),
        _ => return Err(FetchError::Rejected("发行服务器响应或续传范围不符")),
    };
    if response
        .content_length()
        .is_some_and(|len| len != size - start)
    {
        return Err(FetchError::Rejected("发行服务器文件大小与审核大小不符"));
    }
    Ok(start)
}
fn fetch(
    client: &Client,
    exact: &Url,
    offset: u64,
    size: u64,
) -> std::result::Result<Transfer, FetchError> {
    let mut request = client
        .get(exact.clone())
        .header("Accept", "application/octet-stream")
        .header("Accept-Encoding", "identity");
    if offset > 0 {
        request = request.header("Range", format!("bytes={offset}-"));
    }
    let response = request.send().map_err(|e| {
        if e.is_redirect() {
            FetchError::Rejected("发行下载重定向被拒绝")
        } else {
            FetchError::Transport
        }
    })?;
    let start = validate_response(&response, exact, offset, size)?;
    Ok(Transfer {
        start,
        reader: Box::new(response),
    })
}
fn verify_reader(
    reader: &mut File,
    spec: &Spec,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<()> {
    ensure!(
        reader.metadata()?.len() == spec.size,
        "已下载文件大小与审核不符"
    );
    reader
        .seek(SeekFrom::Start(0))
        .context("无法读取已下载文件")?;
    let mut hasher = Sha256::new();
    let mut count = 0u64;
    let mut buf = [0u8; BUF];
    loop {
        bounded(cancel, started)?;
        let n = reader.read(&mut buf).context("无法读取已下载文件")?;
        if n == 0 {
            break;
        }
        count = count.checked_add(n as u64).context("已下载文件大小溢出")?;
        ensure!(count <= spec.size, "已下载文件超过审核大小");
        hasher.update(&buf[..n]);
    }
    bounded(cancel, started)?;
    ensure!(
        count == spec.size && format!("{:x}", hasher.finalize()) == spec.digest,
        "已下载文件 SHA-256 或大小与审核不符"
    );
    reader
        .seek(SeekFrom::Start(0))
        .context("无法定位已下载文件")?;
    Ok(())
}
fn retry_delay(attempt: usize, cancel: &AtomicBool, started: Instant) -> Result<()> {
    for _ in 0..(if attempt == 0 { 3 } else { 8 }) {
        bounded(cancel, started)?;
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
fn stream_with(
    stage: &mut Staging,
    spec: &Spec,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    started: Instant,
    mut source: impl FnMut(u64) -> std::result::Result<Transfer, FetchError>,
) -> Result<()> {
    spec.validate()?;
    let mut total = 0u64;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; BUF];
    progress.store(0, Ordering::Release);
    for attempt in 0..ATTEMPTS {
        bounded(cancel, started)?;
        let mut transfer = match source(total) {
            Ok(t) => t,
            Err(FetchError::Rejected(e)) => anyhow::bail!("{e}"),
            Err(FetchError::Transport) if attempt + 1 < ATTEMPTS => {
                retry_delay(attempt, cancel, started)?;
                continue;
            }
            Err(FetchError::Transport) => {
                anyhow::bail!("发行下载网络错误；本次部分文件不会用于后续续传")
            }
        };
        bounded(cancel, started)?;
        ensure!(
            transfer.start == total || transfer.start == 0,
            "续传起点与已下载字节不符"
        );
        if transfer.start == 0 && total > 0 {
            let writer = stage.writer()?;
            writer.set_len(0).context("无法重置本次临时下载")?;
            writer.seek(SeekFrom::Start(0))?;
            total = 0;
            hash = Sha256::new();
            progress.store(0, Ordering::Release);
        }
        let finished = loop {
            bounded(cancel, started)?;
            match transfer.reader.read(&mut buffer) {
                Ok(0) => break total == spec.size,
                Ok(n) => {
                    bounded(cancel, started)?;
                    let next = total.checked_add(n as u64).context("下载大小溢出")?;
                    ensure!(next <= spec.size, "下载超过审核文件大小，拒绝");
                    stage
                        .writer()?
                        .write_all(&buffer[..n])
                        .context("无法写入本次私有临时文件")?;
                    hash.update(&buffer[..n]);
                    total = next;
                    progress.store(total, Ordering::Release);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break false,
            }
        };
        bounded(cancel, started)?;
        if finished {
            ensure!(
                format!("{:x}", hash.finalize()) == spec.digest,
                "下载 SHA-256 与审核指纹不符，拒绝安装"
            );
            return Ok(());
        }
        // Only within this explicitly approved operation; never retain a
        // partial across failure/cancel/restart. A response missing final EOF
        // after the exact byte count is not usable.
        if total >= spec.size || attempt + 1 >= ATTEMPTS {
            anyhow::bail!("下载不完整；已停止，不会保留可继续下载的部分");
        }
        retry_delay(attempt, cancel, started)?;
    }
    anyhow::bail!("专用 Runtime 下载未完成")
}

/// Worker entry for an explicit user-click download. The only valid pin is
/// the one returned by the current strict Runtime's reviewed release API.
pub(crate) fn download(
    studio_home: &Path,
    release: RuntimeRelease,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<VerifiedDownload> {
    download_authorized(
        studio_home,
        release,
        DownloadAuthority::Production,
        cancel,
        progress,
    )
}
#[cfg(all(test, windows))]
pub(crate) fn download_v3_fixture(
    fixture: std::sync::Arc<strict::WindowsGuiFixture>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<VerifiedDownload> {
    let release = strict_result(fixture.authorize_direct_download())?;
    let home = fixture.studio().to_path_buf();
    download_authorized(
        &home,
        release,
        DownloadAuthority::HostedV3(fixture),
        cancel,
        progress,
    )
}
fn download_authorized(
    studio_home: &Path,
    release: RuntimeRelease,
    authority: DownloadAuthority,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<VerifiedDownload> {
    let spec = Spec::from_release(release)?;
    authority.revalidate(&spec, studio_home)?;
    cancelled(cancel)?;
    let exact = spec.exact_url()?;
    let mut stage = Staging::new(studio_home)?;
    let client = network_client(exact.clone())?;
    let started = Instant::now();
    stream_with(&mut stage, &spec, cancel, progress, started, |offset| {
        fetch(&client, &exact, offset, spec.size)
    })?;
    stage.finish(&spec, cancel, started)?;
    bounded(cancel, started)?;
    authority.revalidate(&spec, &stage.home)?;
    Ok(VerifiedDownload {
        spec,
        stage,
        authority,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Cursor};
    fn spec(bytes: &[u8]) -> Spec {
        let tag = "experimental-omp-fixture";
        Spec {
            mode: RuntimeMode::ReadWrite,
            tag: tag.into(),
            name: "omp-windows-x64.exe".into(),
            source: "a".repeat(40),
            release_page: format!("https://github.com/{REPO}/releases/tag/{tag}"),
            size: bytes.len() as u64,
            digest: format!("{:x}", Sha256::digest(bytes)),
        }
    }
    fn fresh_home() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        (temp, home)
    }
    fn transfer(start: u64, bytes: &[u8]) -> Transfer {
        Transfer {
            start,
            reader: Box::new(Cursor::new(bytes.to_vec())),
        }
    }
    #[test]
    fn strict_download_exact_public_v3_still_denies_production_before_staging() {
        let (_temp, home) = fresh_home();
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let release = strict::exact_v3_release_for_unit_test();
        assert_eq!(release.mode(), RuntimeMode::ExactEditV3);
        assert!(download(&home, release, &cancel, &progress).is_err());
        assert_eq!(progress.load(Ordering::Acquire), 0);
        assert_eq!(fs::read_dir(home).unwrap().count(), 0);
    }
    #[test]
    fn strict_download_exact_pin_and_redirect_fence() {
        let s = spec(b"fixture");
        let u = s.exact_url().unwrap();
        assert_eq!(
            u.as_str(),
            "https://github.com/linzhelan/omp-studio-rust/releases/download/experimental-omp-fixture/omp-windows-x64.exe"
        );
        for host in [
            "release-assets.githubusercontent.com",
            "objects.githubusercontent.com",
        ] {
            let redirect =
                Url::parse(&format!("https://{host}/signed/path?signature=opaque")).unwrap();
            assert!(permitted_redirect(&redirect, &u));
        }
        for raw in [
            "http://release-assets.githubusercontent.com/signed",
            "https://user@release-assets.githubusercontent.com/signed",
            "https://user:password@objects.githubusercontent.com/signed",
            "https://release-assets.githubusercontent.com:444/signed",
            "https://release-assets.githubusercontent.com.attacker.invalid/signed",
            "https://api.github.com/repos/linzhelan/omp-studio-rust",
            "https://github.com/other/project/releases/download/v1/file.exe",
            "https://objects.githubusercontent.com/signed#fragment",
        ] {
            assert!(
                !permitted_redirect(&Url::parse(raw).unwrap(), &u),
                "unexpected redirect accepted: {raw}"
            );
        }
        for tag in ["../other", "x/y", "x%2f", "x?fake", "x#fake", "..", "x..y"] {
            let mut rejected = s.clone();
            rejected.tag = tag.into();
            assert!(rejected.exact_url().is_err());
        }
        let mut bad = s.clone();
        bad.digest = "invalid".into();
        assert!(bad.exact_url().is_err());
        bad = s.clone();
        bad.release_page =
            "https://github.com/other/repo/releases/tag/experimental-omp-fixture".into();
        assert!(bad.exact_url().is_err());
        assert!(expected_range("bytes 3-7/8", 3, 8));
        assert!(!expected_range("bytes 2-7/8", 3, 8));
        assert!(!expected_range("bytes 3-7/9", 3, 8));
        assert!(!expected_range("bytes 8-7/8", 8, 8));
        let mut future = s.clone();
        future.name = "omp-studio-reviewed-v2-x64.exe".into();
        assert!(future.exact_url().is_ok());
        assert!(future.still_reviewed().is_err());
        future.name = "unsafe.zip".into();
        assert!(future.exact_url().is_err());
        // An ordinary synthetic spec cannot become a production download.
        assert!(s.still_reviewed().is_err());
    }
    #[test]
    fn strict_download_verified_partial_retry_and_range_restart() {
        let (_tmp, home) = fresh_home();
        for restart in [false, true] {
            let content = b"fixture runtime bytes";
            let s = spec(content);
            let cancel = AtomicBool::new(false);
            let progress = AtomicU64::new(0);
            let mut stage = Staging::new(&home).unwrap();
            let dir = stage.dir.clone();
            assert_eq!(stage.path.file_name().unwrap(), FILE_NAME);
            let mut offsets = vec![];
            stream_with(
                &mut stage,
                &s,
                &cancel,
                &progress,
                Instant::now(),
                |offset| {
                    offsets.push(offset);
                    if offset == 0 {
                        Ok(transfer(0, &content[..7]))
                    } else if restart {
                        Ok(transfer(0, content))
                    } else {
                        Ok(transfer(offset, &content[offset as usize..]))
                    }
                },
            )
            .unwrap();
            assert_eq!(offsets, vec![0, 7]);
            assert_eq!(progress.load(Ordering::Acquire), content.len() as u64);
            stage.finish(&s, &cancel, Instant::now()).unwrap();
            stage.verify_ready(&s).unwrap();
            assert_eq!(fs::read(&stage.path).unwrap(), content);
            strict_result(strict::verify_download_private_directory(&stage.dir)).unwrap();
            strict_result(strict::verify_download_private_file(&stage.path)).unwrap();
            drop(stage);
            assert!(!dir.exists());
        }
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
    }
    struct CancelReader<'a> {
        flag: &'a AtomicBool,
    }
    impl Read for CancelReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            buf[..1].copy_from_slice(b"x");
            self.flag.store(true, Ordering::Release);
            Ok(1)
        }
    }
    #[test]
    fn strict_download_invalid_and_cancel_cleanup_owned_only() {
        let (_tmp, home) = fresh_home();
        let content = b"abc";
        let s = spec(content);
        for mode in [
            "digest",
            "oversize",
            "wrong-start",
            "short",
            "rejected",
            "network",
        ] {
            let flag = AtomicBool::new(false);
            let progress = AtomicU64::new(0);
            let mut stage = Staging::new(&home).unwrap();
            let dir = stage.dir.clone();
            let res = stream_with(
                &mut stage,
                &s,
                &flag,
                &progress,
                Instant::now(),
                |_offset| match mode {
                    "digest" => Ok(transfer(0, b"abd")),
                    "oversize" => Ok(transfer(0, b"abcd")),
                    "wrong-start" => Ok(transfer(1, b"bc")),
                    "short" => Ok(transfer(0, b"a")),
                    "rejected" => Err(FetchError::Rejected("synthetic rejection")),
                    _ => Err(FetchError::Transport),
                },
            );
            assert!(res.is_err(), "{mode}");
            drop(stage);
            assert!(!dir.exists(), "{mode} left owned partial");
        }
        let flag = AtomicBool::new(true);
        let progress = AtomicU64::new(0);
        let mut stage = Staging::new(&home).unwrap();
        let dir = stage.dir.clone();
        assert!(
            stream_with(
                &mut stage,
                &s,
                &flag,
                &progress,
                Instant::now(),
                |_| panic!("cancelled before source")
            )
            .is_err()
        );
        drop(stage);
        assert!(!dir.exists());

        let flag = std::sync::Arc::new(AtomicBool::new(false));
        struct CancelOwned(std::sync::Arc<AtomicBool>);
        impl Read for CancelOwned {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                CancelReader { flag: &self.0 }.read(b)
            }
        }
        let mut stage = Staging::new(&home).unwrap();
        let dir = stage.dir.clone();
        assert!(
            stream_with(&mut stage, &s, &flag, &progress, Instant::now(), |_| Ok(
                Transfer {
                    start: 0,
                    reader: Box::new(CancelOwned(flag.clone()))
                }
            ))
            .is_err()
        );
        drop(stage);
        assert!(!dir.exists());
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
    }
    #[test]
    fn strict_download_never_removes_unknown_children_or_deletes_unapproved_path() {
        let (_tmp, home) = fresh_home();
        let outside = home.join("unknown");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"not owned").unwrap();
        assert!(strict::create_download_private_directory(&outside).is_err());
        assert!(strict::verify_download_private_file(&outside.join("keep")).is_err());
        let stage = Staging::new(&home).unwrap();
        let dir = stage.dir.clone();
        let unknown = dir.join("unknown");
        fs::write(&unknown, b"other child").unwrap();
        drop(stage);
        assert!(unknown.is_file() && outside.join("keep").is_file());
        assert!(!dir.join(FILE_NAME).exists());
        // Only the synthetic test owns these extra fixtures and may clean them.
        fs::remove_file(unknown).unwrap();
        fs::remove_dir(dir).unwrap();
        fs::remove_file(outside.join("keep")).unwrap();
        fs::remove_dir(outside).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn strict_download_rehash_refuses_same_inode_modification_and_symlink_swap() {
        use std::os::unix::fs::symlink;
        let (_tmp, home) = fresh_home();
        let s = spec(b"abc");
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let mut stage = Staging::new(&home).unwrap();
        stream_with(&mut stage, &s, &cancel, &progress, Instant::now(), |_| {
            Ok(transfer(0, b"abc"))
        })
        .unwrap();
        stage.finish(&s, &cancel, Instant::now()).unwrap();
        fs::write(&stage.path, b"abd").unwrap();
        assert!(stage.verify_ready(&s).is_err());
        let owned = stage.dir.clone();
        let moved = home.join("moved-owned");
        let outside = home.join("unrelated");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join(FILE_NAME), b"untouched").unwrap();
        fs::rename(&owned, &moved).unwrap();
        symlink(&outside, &owned).unwrap();
        drop(stage);
        assert_eq!(fs::read(outside.join(FILE_NAME)).unwrap(), b"untouched");
        fs::remove_file(owned).unwrap();
        fs::remove_dir_all(moved).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn strict_download_windows_read_lease_denies_external_write_and_reparse_safe_cleanup() {
        let (_tmp, home) = fresh_home();
        let s = spec(b"abc");
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let mut stage = Staging::new(&home).unwrap();
        stream_with(&mut stage, &s, &cancel, &progress, Instant::now(), |_| {
            Ok(transfer(0, b"abc"))
        })
        .unwrap();
        stage.finish(&s, &cancel, Instant::now()).unwrap();
        assert!(OpenOptions::new().write(true).open(&stage.path).is_err());
        assert!(fs::rename(&stage.dir, home.join("moved")).is_err());
        assert!(stage.verify_ready(&s).is_ok());
        let dir = stage.dir.clone();
        drop(stage);
        assert!(!dir.exists());
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    #[ignore = "explicit disposable GitHub hosted runner downloads exact reviewed release; no execution"]
    fn actual_hosted_reviewed_strict_download_and_confirmed_install() {
        assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        let runner = PathBuf::from(std::env::var_os("RUNNER_TEMP").expect("runner temp"))
            .canonicalize()
            .unwrap();
        let root = PathBuf::from(
            std::env::var_os("OMP_STRICT_DOWNLOAD_TEST_ROOT").expect("isolated test root"),
        )
        .canonicalize()
        .unwrap();
        assert!(
            root.starts_with(&runner)
                && root != runner
                && fs::read_dir(&root).unwrap().next().is_none()
        );
        let release = strict::reviewed_runtime_release().expect("currently reviewed release");
        // Actual HTTPS cancellation after bytes have arrived. Do not retain
        // partial data, auto-publish, or cross the user's install boundary.
        let canceled = std::sync::Arc::new(AtomicBool::new(false));
        let canceled_progress = std::sync::Arc::new(AtomicU64::new(0));
        let flag = canceled.clone();
        let count = canceled_progress.clone();
        let monitor = thread::spawn(move || {
            let start = Instant::now();
            while count.load(Ordering::Acquire) < 1024 * 1024
                && start.elapsed() < Duration::from_secs(60)
            {
                thread::sleep(Duration::from_millis(10));
            }
            flag.store(true, Ordering::Release);
            Instant::now()
        });
        let result = download(&root, release, &canceled, &canceled_progress);
        let signaled = monitor.join().expect("cancel monitor");
        assert!(
            result.is_err(),
            "actual canceled transfer produced verified artifact"
        );
        assert!(
            canceled_progress.load(Ordering::Acquire) >= 1024 * 1024,
            "actual transfer did not reach active cancellation"
        );
        assert!(
            fs::read_dir(&root).unwrap().next().is_none(),
            "canceled transfer left private stage"
        );
        assert_eq!(
            Manager::installed_state(&root),
            strict::RuntimeInstallState::Missing
        );
        println!(
            "Actual HTTPS canceled after {} bytes; owned stage cleaned, no install; cancel-to-return {} ms",
            canceled_progress.load(Ordering::Acquire),
            signaled.elapsed().as_millis()
        );
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let staged = download(&root, release, &cancel, &progress)
            .expect("reviewed download and verified private stage");
        assert_eq!(staged.size(), release.size());
        assert_eq!(staged.sha256(), release.sha256());
        assert_eq!(progress.load(Ordering::Acquire), release.size());
        assert_eq!(
            Manager::installed_state(&root),
            strict::RuntimeInstallState::Missing,
            "download alone must not install"
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        println!(
            "Verified exact reviewed Runtime bytes: {}, SHA-256 {}; not installed or executed",
            staged.size(),
            staged.sha256()
        );
        let dir = staged.stage.dir.clone();
        // Test-only, expressly separate confirmation: data-only install.
        let outcome = staged
            .install_after_confirmation()
            .expect("confirmed install from verified artifact");
        assert!(matches!(outcome, RuntimeInstallOutcome::Installed));
        assert_eq!(
            Manager::installed_state(&root),
            strict::RuntimeInstallState::Verified
        );
        assert!(
            !dir.exists(),
            "private staging not removed after confirmed handoff"
        );
        println!("Confirmed no-execution Manager install verified; private staging removed");
    }
}
