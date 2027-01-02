//! Release integrity verification. Public GitHub API metadata and the checksum
//! manifest must agree; SHA-256 is not an Authenticode/signer trust decision.
//! Downloads are data only: no installer launch, extraction or binary replacement.
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant},
};
use update_http::{
    blocking::{Client, Response},
    redirect::Policy,
};
use url::Url;

#[path = "runtime_install.rs"]
mod runtime_install;
pub(super) use runtime_install::InstalledRuntime;
pub(super) fn install_runtime(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
    progress: &AtomicU64,
) -> Result<InstalledRuntime> {
    runtime_install::install(root, asset, path, flag, progress)
}
pub(super) fn diagnose_installed_runtime(
    root: &Path,
    installed: &InstalledRuntime,
    flag: &AtomicBool,
) -> Result<crate::rpc::RuntimeInfo> {
    runtime_install::diagnose(root, installed, flag)
}

const STUDIO_REPO: &str = "linzhelan/omp-studio-rust";
const RUNTIME_REPO: &str = "can1357/oh-my-pi";
const JSON_LIMIT: u64 = 4 * 1024 * 1024;
const MANIFEST_LIMIT: u64 = 128 * 1024;
const ASSET_LIMIT: u64 = 1536 * 1024 * 1024;
const DOWNLOAD_DEADLINE: Duration = Duration::from_secs(20 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Target {
    StudioStable,
    #[default]
    StudioPreview,
    RuntimeStable,
}
impl Target {
    fn repo(self) -> &'static str {
        if self == Self::RuntimeStable {
            RUNTIME_REPO
        } else {
            STUDIO_REPO
        }
    }
    fn directory(self) -> &'static str {
        if self == Self::RuntimeStable {
            "runtime"
        } else {
            "studio"
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::StudioStable => "Studio 稳定版",
            Self::StudioPreview => "Studio Windows 预览版",
            Self::RuntimeStable => "OMP 官方稳定发布",
        }
    }
    pub(super) fn page(self) -> String {
        format!("https://github.com/{}/releases", self.repo())
    }
    fn accepts_tag(self, tag: &str) -> bool {
        match self {
            Self::StudioPreview => preview_suffix(tag).is_some(),
            _ => stable_version(tag).is_some(),
        }
    }
    fn asset_names(self) -> Vec<&'static str> {
        if self == Self::RuntimeStable {
            native_asset().into_iter().collect()
        } else {
            vec!["OMP-Studio-Windows-x64.zip", "OMP-Studio-Windows-x64.msi"]
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Asset {
    target: Target,
    tag: String,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) digest: String,
    url: String,
}
impl Asset {
    pub(super) fn is_studio_package(&self) -> bool {
        matches!(self.target, Target::StudioStable | Target::StudioPreview)
            && matches!(
                self.name.as_str(),
                "OMP-Studio-Windows-x64.msi" | "OMP-Studio-Windows-x64.zip"
            )
    }
    pub(super) fn is_native_runtime(&self) -> bool {
        self.target == Target::RuntimeStable && native_asset() == Some(self.name.as_str())
    }
    pub(super) fn expected_path(&self, root: &Path) -> PathBuf {
        root.join("updates")
            .join(self.target.directory())
            .join(&self.tag)
            .join(&self.name)
    }
}
#[derive(Clone, Debug)]
pub(super) struct Release {
    pub(super) tag: String,
    pub(super) published: String,
    pub(super) commit: Option<String>,
    pub(super) assets: Vec<Asset>,
    pub(super) issues: Vec<String>,
    target: Target,
}
impl Release {
    pub(super) fn url(&self) -> String {
        format!("{}/tag/{}", self.target.page(), self.tag)
    }
    pub(super) fn version(&self) -> Option<Version> {
        stable_version(&self.tag)
    }
}

#[derive(Deserialize, Debug)]
struct ApiRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}
#[derive(Deserialize, Debug)]
struct ApiAsset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
    #[serde(default)]
    state: String,
}

fn native_asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("omp-windows-x64.exe"),
        ("windows", "aarch64") => Some("omp-windows-arm64.exe"),
        ("macos", "x86_64") => Some("omp-darwin-x64"),
        ("macos", "aarch64") => Some("omp-darwin-arm64"),
        ("linux", "x86_64") if cfg!(target_env = "musl") => Some("omp-linux-musl-x64"),
        ("linux", "aarch64") if cfg!(target_env = "musl") => Some("omp-linux-musl-arm64"),
        ("linux", "x86_64") => Some("omp-linux-x64"),
        ("linux", "aarch64") => Some("omp-linux-arm64"),
        _ => None,
    }
}
/// Build-time pinned official asset metadata. This is intentionally distinct
/// from the live release API and makes no assertion about the latest version.
/// Only platforms whose exact official artifact has been independently checked
/// are offered here. The ordinary download validator and hash check still apply.
pub(super) fn pinned_runtime_asset() -> Option<Asset> {
    let asset = pinned_runtime_for_name(native_asset()?)?;
    validate_download_asset(&asset).ok()?;
    Some(asset)
}
fn pinned_runtime_for_name(name: &str) -> Option<Asset> {
    let (name, size, digest) = match name {
        "omp-windows-x64.exe" => (
            "omp-windows-x64.exe",
            394484480,
            "0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04",
        ),
        "omp-linux-x64" => (
            "omp-linux-x64",
            394013200,
            "736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f",
        ),
        _ => return None,
    };
    let target = Target::RuntimeStable;
    let tag = "v19.9.2";
    Some(Asset {
        target,
        tag: tag.into(),
        name: name.into(),
        size,
        digest: digest.into(),
        url: format!("https://github.com/{RUNTIME_REPO}/releases/download/{tag}/{name}"),
    })
}
fn stable_version(tag: &str) -> Option<Version> {
    // Strict, path-safe semver tags only. No embedded URI syntax or path traversal.
    if tag.len() > 64
        || !tag
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'v' | b'.'))
    {
        return None;
    }
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    if version.pre.is_empty() && version.build.is_empty() {
        Some(version)
    } else {
        None
    }
}
fn valid_hex(s: &str, size: usize) -> bool {
    s.len() == size
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn preview_suffix(tag: &str) -> Option<&str> {
    let suffix = tag.strip_prefix("windows-preview-")?;
    if (8..=40).contains(&suffix.len()) && valid_hex(suffix, suffix.len()) {
        Some(suffix)
    } else {
        None
    }
}
pub(super) fn build_sha() -> Option<&'static str> {
    option_env!("OMP_STUDIO_BUILD_SHA").filter(|s| valid_hex(s, 40))
}
pub(super) fn runtime_version(raw: &str) -> Option<Version> {
    raw.split_whitespace().find_map(|part| {
        // Native OMP v19.9.2 reports the exact form `omp/19.9.2`.
        // Accept the existing bare semantic version and official prefix.
        let part = part.strip_prefix("omp/").unwrap_or(part);
        Version::parse(part.strip_prefix('v').unwrap_or(part)).ok()
    })
}
pub(super) fn bundled_runtime(runtime: &str) -> bool {
    let Ok(current) = std::env::current_exe() else {
        return false;
    };
    let name = if cfg!(windows) { "omp.exe" } else { "omp" };
    let Ok(bundled) = current.with_file_name(name).canonicalize() else {
        return false;
    };
    Path::new(runtime)
        .canonicalize()
        .is_ok_and(|p| p == bundled)
}
fn allowed_https(u: &Url) -> bool {
    u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none_or(|p| p == 443)
        && matches!(
            u.host_str(),
            Some(
                "api.github.com"
                    | "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
}
fn client() -> Result<Client> {
    Ok(Client::builder()
        .https_only(true)
        .user_agent(concat!("OMP-Studio-Rust/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 || !allowed_https(attempt.url()) {
                attempt.error("unexpected release download redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| anyhow::anyhow!("无法初始化 HTTPS：{}", e.without_url()))?)
}
fn get(http: &Client, url: &str, accept: &str) -> Result<Response> {
    let parsed = Url::parse(url).context("发行地址无效")?;
    ensure!(allowed_https(&parsed), "拒绝非官方 HTTPS 地址");
    http.get(parsed)
        .header("Accept", accept)
        .header("Accept-Encoding", "identity")
        .send()
        .map_err(|e| anyhow::anyhow!("HTTPS 请求失败：{}", e.without_url()))
}
fn read_bounded(mut response: Response, limit: u64, flag: &AtomicBool) -> Result<Vec<u8>> {
    check_cancelled(flag)?;
    ensure!(
        response.status().is_success(),
        "GitHub 返回 HTTP {}",
        response.status()
    );
    ensure!(
        response.content_length().is_none_or(|v| v <= limit),
        "发行元数据过大"
    );
    // Timeout bounds each read; also bound overall elapsed time against a trickle sender.
    let started = Instant::now();
    let mut out = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        check_cancelled(flag)?;
        ensure!(
            started.elapsed() < Duration::from_secs(60),
            "读取发行元数据超时"
        );
        let n = response.read(&mut buffer).context("读取发行元数据失败")?;
        if n == 0 {
            break;
        }
        ensure!(
            (out.len() as u64).saturating_add(n as u64) <= limit,
            "发行元数据超限"
        );
        out.extend_from_slice(&buffer[..n]);
    }
    check_cancelled(flag)?;
    Ok(out)
}
fn api_json(http: &Client, path: &str, flag: &AtomicBool) -> Result<serde_json::Value> {
    check_cancelled(flag)?;
    let url = format!("https://api.github.com/{path}");
    let bytes = read_bounded(
        get(http, &url, "application/vnd.github+json")?,
        JSON_LIMIT,
        flag,
    )?;
    Ok(serde_json::from_slice(&bytes).context("GitHub JSON 无效")?)
}
fn digest(s: &str) -> Result<String> {
    let val = s.to_ascii_lowercase();
    ensure!(valid_hex(&val, 64), "SHA-256 摘要无效");
    Ok(val)
}
fn hash_bytes(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn asset_url(target: Target, tag: &str, name: &str) -> Result<String> {
    ensure!(target.accepts_tag(tag), "发行标签无效");
    ensure!(
        name == "SHA256SUMS.txt" || target.asset_names().contains(&name),
        "不支持的发行资产"
    );
    Ok(format!(
        "https://github.com/{}/releases/download/{tag}/{name}",
        target.repo()
    ))
}
fn validated_asset(target: Target, tag: &str, raw: &ApiAsset) -> Result<Asset> {
    ensure!(raw.state == "uploaded", "资产尚未上传完成");
    let expected_url = asset_url(target, tag, &raw.name)?;
    ensure!(
        raw.browser_download_url == expected_url,
        "发行资产地址与官方路径不符"
    );
    let hash = raw
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .context("GitHub 发行资产缺少 SHA-256")?;
    let max = if raw.name == "SHA256SUMS.txt" {
        MANIFEST_LIMIT
    } else {
        ASSET_LIMIT
    };
    ensure!(raw.size > 0 && raw.size <= max, "发行资产超出大小限制");
    Ok(Asset {
        target,
        tag: tag.to_owned(),
        name: raw.name.clone(),
        size: raw.size,
        digest: digest(hash)?,
        url: expected_url,
    })
}
fn one_asset<'a>(assets: &'a [ApiAsset], name: &str) -> Result<&'a ApiAsset> {
    let mut matching = assets.iter().filter(|a| a.name == name);
    let a = matching.next().context("发行资产缺失")?;
    ensure!(matching.next().is_none(), "发行资产名称重复");
    Ok(a)
}
fn manifest_hash(manifest: &[u8], filename: &str) -> Result<String> {
    let text = std::str::from_utf8(manifest).context("SHA256SUMS 编码无效")?;
    let mut found = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        if name.trim_start_matches('*') != filename {
            continue;
        }
        ensure!(
            parts.next().is_none() && found.is_none(),
            "SHA256SUMS 资产条目重复或无效"
        );
        found = Some(digest(hash)?);
    }
    found.context("SHA256SUMS 未包含该资产")
}
fn verified_manifest(
    http: &Client,
    target: Target,
    r: &ApiRelease,
    flag: &AtomicBool,
) -> Result<Vec<u8>> {
    check_cancelled(flag)?;
    let raw = one_asset(&r.assets, "SHA256SUMS.txt")?;
    let a = validated_asset(target, &r.tag_name, raw)?;
    let bytes = read_bounded(
        get(http, &a.url, "application/octet-stream")?,
        MANIFEST_LIMIT,
        flag,
    )?;
    ensure!(
        bytes.len() as u64 == a.size && hash_bytes(&bytes) == a.digest,
        "SHA256SUMS 文件与 GitHub 摘要不一致"
    );
    Ok(bytes)
}
fn verified_commit(http: &Client, target: Target, tag: &str, flag: &AtomicBool) -> Result<String> {
    check_cancelled(flag)?;
    let suffix = preview_suffix(tag).context("无效预览发行标签")?;
    let mut object = api_json(
        http,
        &format!("repos/{}/git/ref/tags/{tag}", target.repo()),
        flag,
    )?
    .get("object")
    .cloned()
    .context("发行标签没有指向提交")?;
    // GitHub PRs may use annotated tags. Resolve only same-repo tag objects.
    if object["type"] == "tag" {
        let sha = object["sha"]
            .as_str()
            .filter(|s| valid_hex(s, 40))
            .context("标签对象无效")?;
        object = api_json(
            http,
            &format!("repos/{}/git/tags/{sha}", target.repo()),
            flag,
        )?
        .get("object")
        .cloned()
        .context("标签对象没有指向提交")?;
    }
    let sha = object["sha"]
        .as_str()
        .filter(|s| valid_hex(s, 40))
        .context("提交摘要无效")?;
    ensure!(
        object["type"] == "commit" && sha.starts_with(suffix),
        "预览标签与实际提交不符"
    );
    Ok(sha.to_owned())
}
fn published(r: &ApiRelease) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    r.published_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
}

pub(super) fn check(target: Target, flag: &AtomicBool) -> Result<Option<Release>> {
    check_cancelled(flag)?;
    let http = client()?;
    let repo = target.repo();
    let chosen = if target == Target::StudioPreview {
        let v = api_json(&http, &format!("repos/{repo}/releases?per_page=30"), flag)?;
        let rows: Vec<ApiRelease> = serde_json::from_value(v).context("发行列表格式无效")?;
        rows.into_iter()
            .filter(|r| {
                !r.draft
                    && r.prerelease
                    && target.accepts_tag(&r.tag_name)
                    && published(r).is_some()
            })
            .max_by_key(published)
    } else {
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let response = get(&http, &url, "application/vnd.github+json")?;
        check_cancelled(flag)?;
        // No public stable release is not the same as "already on the latest".
        if response.status().as_u16() == 404 {
            return Ok(None);
        }
        let r: ApiRelease = serde_json::from_slice(&read_bounded(response, JSON_LIMIT, flag)?)
            .context("稳定发行格式无效")?;
        ensure!(
            !r.draft && !r.prerelease && target.accepts_tag(&r.tag_name) && published(&r).is_some(),
            "稳定发行标签或发布时间无效"
        );
        Some(r)
    };
    check_cancelled(flag)?;
    let Some(r) = chosen else {
        return Ok(None);
    };
    let mut result = Release {
        tag: r.tag_name.clone(),
        published: r.published_at.clone().unwrap_or_default(),
        commit: None,
        assets: Vec::new(),
        issues: Vec::new(),
        target,
    };
    if target == Target::StudioPreview {
        match verified_commit(&http, target, &r.tag_name, flag) {
            Ok(commit) => result.commit = Some(commit),
            Err(e) => {
                check_cancelled(flag)?;
                result.issues.push(format!("预览提交无法验证：{e:#}"));
                return Ok(Some(result));
            }
        }
    }
    let manifest = match verified_manifest(&http, target, &r, flag) {
        Ok(m) => m,
        Err(e) => {
            check_cancelled(flag)?;
            result.issues.push(format!("无法校验发行清单：{e:#}"));
            return Ok(Some(result));
        }
    };
    let names = target.asset_names();
    if names.is_empty() {
        result
            .issues
            .push("当前系统尚无受支持的官方二进制资产。".into());
    }
    for name in names {
        check_cancelled(flag)?;
        let checked = (|| -> Result<Asset> {
            let raw = one_asset(&r.assets, name)?;
            let asset = validated_asset(target, &r.tag_name, raw)?;
            ensure!(
                manifest_hash(&manifest, name)? == asset.digest,
                "发行清单与 GitHub API 摘要不一致"
            );
            Ok(asset)
        })();
        match checked {
            Ok(asset) => result.assets.push(asset),
            Err(e) => result.issues.push(format!("{name}：{e:#}")),
        }
    }
    check_cancelled(flag)?;
    Ok(Some(result))
}
// Background checks intentionally use a different client and source from the
// verified asset workflow above. There is no manifest, CDN, archive, installer,
// credential, model or OMP access through this path.
struct WatchMetadataSource {
    http: Client,
}
fn metadata_client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .user_agent(concat!(
            "OMP-Studio-Rust/",
            env!("CARGO_PKG_VERSION"),
            " release-metadata"
        ))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| anyhow::anyhow!("无法初始化发行元数据 HTTPS：{}", e.without_url()))
}
#[derive(Deserialize)]
struct MetadataRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
}
impl MetadataRelease {
    fn published(&self) -> Option<chrono::DateTime<chrono::FixedOffset>> {
        self.published_at
            .as_deref()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
    }
}
impl crate::update_watch::MetadataSource for WatchMetadataSource {
    fn latest(
        &mut self,
        channel: crate::update_watch::Channel,
        cancel: &AtomicBool,
    ) -> Result<Option<crate::update_watch::Publication>> {
        use crate::update_watch::{Channel, Publication};
        check_cancelled(cancel)?;
        let target = match channel {
            Channel::Preview => Target::StudioPreview,
            Channel::Stable => Target::StudioStable,
        };
        // Never accept a repository or API address from configuration or release contents.
        let selected = if target == Target::StudioPreview {
            let value = api_json(
                &self.http,
                &format!("repos/{STUDIO_REPO}/releases?per_page=30"),
                cancel,
            )?;
            let rows: Vec<MetadataRelease> =
                serde_json::from_value(value).context("发行元数据格式无效")?;
            rows.into_iter()
                .filter(|r| {
                    !r.draft
                        && r.prerelease
                        && target.accepts_tag(&r.tag_name)
                        && r.published().is_some()
                })
                .max_by_key(MetadataRelease::published)
        } else {
            let response = get(
                &self.http,
                &format!("https://api.github.com/repos/{STUDIO_REPO}/releases/latest"),
                "application/vnd.github+json",
            )?;
            check_cancelled(cancel)?;
            if response.status().as_u16() == 404 {
                return Ok(None);
            }
            let r: MetadataRelease =
                serde_json::from_slice(&read_bounded(response, JSON_LIMIT, cancel)?)
                    .context("稳定发行元数据格式无效")?;
            ensure!(
                !r.draft
                    && !r.prerelease
                    && target.accepts_tag(&r.tag_name)
                    && r.published().is_some(),
                "稳定发行标签或发布时间无效"
            );
            Some(r)
        };
        check_cancelled(cancel)?;
        let Some(release) = selected else {
            return Ok(None);
        };
        let mut publication = Publication {
            tag: release.tag_name,
            published: release.published_at.unwrap_or_default(),
            commit: None,
            note: String::new(),
        };
        if target == Target::StudioPreview {
            match verified_commit(&self.http, target, &publication.tag, cancel) {
                Ok(commit) => publication.commit = Some(commit),
                Err(error) => {
                    check_cancelled(cancel)?;
                    publication.note = format!(
                        "预览发布存在，但标签指向的提交无法验证：{error:#}。不作升级提醒。"
                    );
                }
            }
        }
        check_cancelled(cancel)?;
        Ok(Some(publication))
    }
    fn compare(
        &mut self,
        base: &str,
        head: &str,
        cancel: &AtomicBool,
    ) -> Result<crate::update_watch::Relation> {
        check_cancelled(cancel)?;
        ensure!(
            valid_hex(base, 40) && valid_hex(head, 40),
            "无法比较不完整的提交摘要"
        );
        let value = api_json(
            &self.http,
            &format!("repos/{STUDIO_REPO}/compare/{base}...{head}?per_page=1"),
            cancel,
        )?;
        check_cancelled(cancel)?;
        Ok(parse_watch_relationship(&value, base, head))
    }
}
fn parse_watch_relationship(
    value: &serde_json::Value,
    base: &str,
    head: &str,
) -> crate::update_watch::Relation {
    use crate::update_watch::Relation;
    if !valid_hex(base, 40)
        || !valid_hex(head, 40)
        || value["base_commit"]["sha"].as_str() != Some(base)
    {
        return Relation::Unknown;
    }
    let Some(merge) = value["merge_base_commit"]["sha"]
        .as_str()
        .filter(|sha| valid_hex(sha, 40))
    else {
        return Relation::Unknown;
    };
    let (Some(ahead), Some(behind)) = (value["ahead_by"].as_u64(), value["behind_by"].as_u64())
    else {
        return Relation::Unknown;
    };
    match value["status"].as_str() {
        Some("ahead") if base != head && ahead > 0 && behind == 0 && merge == base => {
            Relation::Ahead
        }
        Some("behind") if base != head && behind > 0 && ahead == 0 && merge == head => {
            Relation::Behind
        }
        Some("diverged")
            if base != head && ahead > 0 && behind > 0 && merge != base && merge != head =>
        {
            Relation::Diverged
        }
        Some("identical") if base == head && ahead == 0 && behind == 0 && merge == base => {
            Relation::Identical
        }
        _ => Relation::Unknown,
    }
}
pub(super) fn watch_metadata(
    attempt: &crate::update_watch::Attempt,
    cancel: &AtomicBool,
) -> crate::update_watch::Outcome {
    use crate::update_watch::{Outcome, check_with};
    if cancel.load(Ordering::Acquire) {
        return Outcome::cancelled("取消了版本元数据检查。");
    }
    match metadata_client() {
        Ok(http) => check_with(&mut WatchMetadataSource { http }, attempt, cancel),
        Err(error) => Outcome::failed(&format!("{error:#}")),
    }
}

fn check_cancelled(flag: &AtomicBool) -> Result<()> {
    ensure!(!flag.load(Ordering::Relaxed), "发行检查已取消");
    Ok(())
}

fn cancelled(flag: &AtomicBool) -> Result<()> {
    ensure!(!flag.load(Ordering::Relaxed), "下载已取消");
    Ok(())
}
fn validate_download_asset(asset: &Asset) -> Result<()> {
    ensure!(
        asset.name != "SHA256SUMS.txt"
            && asset.url == asset_url(asset.target, &asset.tag, &asset.name)?,
        "拒绝非发行资产"
    );
    ensure!(
        valid_hex(&asset.digest, 64) && asset.size > 0 && asset.size <= ASSET_LIMIT,
        "发行资产校验信息无效"
    );
    Ok(())
}
fn regular_metadata(path: &Path, directory: bool) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        !meta.file_type().is_symlink()
            && if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            },
        "下载路径不是普通文件或目录"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "下载路径含 Windows 重解析点"
        );
    }
    Ok(meta)
}
fn download_dir(root: &Path, asset: &Asset, create: bool) -> Result<PathBuf> {
    validate_download_asset(asset)?;
    if create {
        fs::create_dir_all(root).context("无法创建 Studio 数据目录")?;
    }
    let root = root.canonicalize().context("无法解析 Studio 数据目录")?;
    let mut dir = root.clone();
    for component in ["updates", asset.target.directory(), &asset.tag] {
        dir.push(component);
        match fs::symlink_metadata(&dir) {
            Ok(_) => {
                regular_metadata(&dir, true)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => fs::create_dir(&dir)?,
            Err(e) => return Err(e.into()),
        }
        let actual = dir.canonicalize()?;
        ensure!(
            actual.starts_with(&root) && actual == dir,
            "下载目录离开 Studio 数据目录或发生重定向"
        );
    }
    Ok(dir)
}
fn safe_download_dir(root: &Path, asset: &Asset) -> Result<PathBuf> {
    download_dir(root, asset, true)
}
fn file_present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            regular_metadata(path, false)?;
            ensure!(path.canonicalize()? == path, "下载文件路径发生重定向");
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn hash_file_progress(
    path: &Path,
    asset: &Asset,
    flag: &AtomicBool,
    progress: &AtomicU64,
) -> Result<()> {
    ensure!(file_present(path)?, "已校验文件已不存在");
    let meta = regular_metadata(path, false)?;
    ensure!(meta.len() == asset.size, "文件大小与发行不符");
    let mut input = fs::File::open(path)?;
    let mut size = 0;
    let mut hasher = Sha256::new();
    append_stream(
        &mut input,
        &mut std::io::sink(),
        asset,
        flag,
        progress,
        &mut size,
        &mut hasher,
        Instant::now(),
    )?;
    ensure!(
        size == asset.size && format!("{:x}", hasher.finalize()) == asset.digest,
        "文件大小或 SHA-256 与发行不符"
    );
    ensure!(
        file_present(path)? && regular_metadata(path, false)?.len() == asset.size,
        "文件在校验期间发生变化"
    );
    Ok(())
}
fn append_stream(
    input: &mut impl Read,
    output: &mut impl Write,
    asset: &Asset,
    flag: &AtomicBool,
    progress: &AtomicU64,
    size: &mut u64,
    hasher: &mut Sha256,
    started: Instant,
) -> Result<()> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        cancelled(flag)?;
        ensure!(started.elapsed() < DOWNLOAD_DEADLINE, "下载或校验超时");
        let n = input.read(&mut buffer).context("读取资产字节失败")?;
        if n == 0 {
            break;
        }
        let next = size.checked_add(n as u64).context("文件大小溢出")?;
        ensure!(
            next <= asset.size && next <= ASSET_LIMIT,
            "下载字节数超过发行声明"
        );
        output
            .write_all(&buffer[..n])
            .context("写入临时下载文件失败")?;
        hasher.update(&buffer[..n]);
        *size = next;
        progress.store(next, Ordering::Relaxed);
    }
    cancelled(flag)?;
    Ok(())
}
#[cfg(test)]
fn stream_hash(
    input: &mut impl Read,
    output: &mut impl Write,
    asset: &Asset,
    flag: &AtomicBool,
) -> Result<(u64, String)> {
    let mut size = 0;
    let mut hash = Sha256::new();
    append_stream(
        input,
        output,
        asset,
        flag,
        &AtomicU64::new(0),
        &mut size,
        &mut hash,
        Instant::now(),
    )?;
    ensure!(size == asset.size, "下载不完整");
    Ok((size, format!("{:x}", hash.finalize())))
}
struct Transfer {
    start: u64,
    reader: Box<dyn Read>,
}
fn expected_range(value: &str, offset: u64, total: u64) -> bool {
    offset < total && value == format!("bytes {offset}-{}/{total}", total - 1)
}
fn fetch_transfer(asset: &Asset, offset: u64, flag: &AtomicBool) -> Result<Transfer> {
    cancelled(flag)?;
    let http = client()?;
    let parsed = Url::parse(&asset.url).context("发行地址无效")?;
    ensure!(allowed_https(&parsed), "拒绝非官方 HTTPS 地址");
    let mut request = http
        .get(parsed)
        .header("Accept", "application/octet-stream")
        .header("Accept-Encoding", "identity");
    if offset > 0 {
        request = request.header("Range", format!("bytes={offset}-"));
    }
    let response = request
        .send()
        .map_err(|e| anyhow::anyhow!("HTTPS 下载失败：{}", e.without_url()))?;
    cancelled(flag)?;
    ensure!(
        response
            .headers()
            .get("content-encoding")
            .is_none_or(|v| v.to_str().is_ok_and(|s| s.eq_ignore_ascii_case("identity"))),
        "发行资产使用了不受支持的内容编码"
    );
    let start = match response.status().as_u16() {
        200 => 0, // Server ignored Range: safely restart using the complete response.
        206 if offset > 0 => {
            let range = response
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            ensure!(
                expected_range(range, offset, asset.size),
                "服务器续传范围与发行声明不符；请从头重试"
            );
            offset
        }
        status => anyhow::bail!("资产下载 HTTP {status}"),
    };
    ensure!(
        response
            .content_length()
            .is_none_or(|n| n == asset.size - start),
        "服务器文件大小与发行声明不同"
    );
    Ok(Transfer {
        start,
        reader: Box::new(response),
    })
}
fn partial_path(dir: &Path, asset: &Asset) -> PathBuf {
    // Reserved, inert filename tied to an official digest. No filename ever
    // receives the MSI/ZIP executable extension before verification.
    dir.join(format!(".{}.{}.part", asset.name, asset.digest))
}
fn retain_partial(
    mut tmp: tempfile::NamedTempFile,
    dir: &Path,
    partial: &Path,
    asset: &Asset,
) -> Result<()> {
    let size = tmp.as_file().metadata()?.len();
    if size == 0 {
        return Ok(());
    }
    ensure!(
        size <= asset.size && dir.canonicalize()? == dir,
        "无法安全保留部分下载"
    );
    // Never write in place through a partial file (possibly linked/tampered).
    // The reserved path is replaced atomically with our own temporary file.
    let _ = file_present(partial)?;
    tmp.as_file_mut().flush()?;
    tmp.as_file_mut().sync_all()?;
    tmp.persist(partial)
        .context("无法保存继续下载所需的临时部分")?;
    Ok(())
}
fn cleanup_partial(partial: &Path) {
    if file_present(partial).unwrap_or(false) {
        let _ = fs::remove_file(partial);
    }
}
fn download_with(
    root: &Path,
    asset: &Asset,
    flag: &AtomicBool,
    progress: &AtomicU64,
    fresh: bool,
    fetch: impl FnOnce(u64) -> Result<Transfer>,
) -> Result<PathBuf> {
    cancelled(flag)?;
    validate_download_asset(asset)?;
    progress.store(0, Ordering::Relaxed);
    let dir = safe_download_dir(root, asset)?;
    let final_path = dir.join(&asset.name);
    if file_present(&final_path)? {
        hash_file_progress(&final_path, asset, flag, progress)
            .context("已有同名文件不是该发行资产；不会覆盖，请移出后重试")?;
        return Ok(final_path);
    }
    let part = partial_path(&dir, asset);
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).context("无法创建下载临时文件")?;
    let started = Instant::now();
    let mut size = 0;
    let mut hasher = Sha256::new();
    if !fresh && file_present(&part)? {
        let len = regular_metadata(&part, false)?.len();
        ensure!(len <= asset.size, "部分下载大小无效；请从头重试");
        let mut input = fs::File::open(&part)?;
        append_stream(
            &mut input,
            tmp.as_file_mut(),
            asset,
            flag,
            progress,
            &mut size,
            &mut hasher,
            started,
        )?;
        ensure!(size == len, "部分下载在读取期间已改变；请从头重试");
    }
    if size < asset.size {
        let mut transfer = fetch(size)?;
        ensure!(
            transfer.start == size || transfer.start == 0,
            "无法确认继续下载的起点"
        );
        if transfer.start == 0 && size > 0 {
            // Range unsupported: discard our private copy, start at byte zero.
            tmp = tempfile::NamedTempFile::new_in(&dir)?;
            size = 0;
            hasher = Sha256::new();
            progress.store(0, Ordering::Relaxed);
        }
        // On interruption retain only our own inert partial; it is always
        // rehashed from byte zero with the eventual complete file.
        let result = append_stream(
            &mut transfer.reader,
            tmp.as_file_mut(),
            asset,
            flag,
            progress,
            &mut size,
            &mut hasher,
            started,
        )
        .and_then(|_| {
            ensure!(
                size == asset.size,
                "下载不完整：期望 {} 字节，收到 {size}",
                asset.size
            );
            Ok(())
        });
        if let Err(error) = result {
            if let Err(keep) = retain_partial(tmp, &dir, &part, asset) {
                anyhow::bail!("{error:#}；未能保留部分下载：{keep:#}")
            }
            return Err(error).context("未完成下载；可继续或从头重试");
        }
    }
    let actual = format!("{:x}", hasher.finalize());
    ensure!(
        size == asset.size && actual == asset.digest,
        "SHA-256 或大小不匹配；未发布文件，请从头重试"
    );
    tmp.as_file_mut().flush()?;
    tmp.as_file_mut().sync_all()?;
    if flag.load(Ordering::Relaxed) {
        retain_partial(tmp, &dir, &part, asset)?;
        anyhow::bail!("下载已取消；部分文件保留，继续时会重新校验")
    }
    ensure!(dir.canonicalize()? == dir, "下载目录发生变化");
    tmp.persist_noclobber(&final_path)
        .context("无法保存已校验的下载（可能已有同名文件）")?;
    cleanup_partial(&part);
    Ok(final_path)
}
pub(super) fn download(
    root: &Path,
    asset: Asset,
    flag: &AtomicBool,
    progress: &AtomicU64,
    fresh: bool,
) -> Result<PathBuf> {
    download_with(root, &asset, flag, progress, fresh, |offset| {
        fetch_transfer(&asset, offset, flag)
    })
}

/// Verified local artifact -> directory only. Never shell-execute MSI/ZIP/EXE.
/// Re-hash at the user's confirmed request; do not trust a path or prior badge.
fn verified_directory(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
) -> Result<PathBuf> {
    validate_download_asset(asset)?;
    let dir = download_dir(root, asset, false)?;
    ensure!(
        path == dir.join(&asset.name),
        "下载文件路径与此次已验证资产不一致"
    );
    hash_file_progress(path, asset, flag, &AtomicU64::new(0))?;
    cancelled(flag)?;
    ensure!(dir.canonicalize()? == dir, "已验证文件所在目录发生变化");
    Ok(dir)
}
#[cfg(test)]
fn reveal_with(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
    opener: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let dir = verified_directory(root, asset, path, flag)?;
    opener(&dir)
}
/// No installer is executed. Exact official Studio ZIP/MSI path is
/// reverified from the downloaded asset record before a selection is requested.
fn locked_install_handoff(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
) -> Result<fs::File> {
    ensure!(
        asset.is_studio_package(),
        "只允许已核验的 Studio 官方 MSI / ZIP"
    );
    validate_download_asset(asset)?;
    let dir = download_dir(root, asset, false)?;
    ensure!(
        path == dir.join(&asset.name),
        "安装包路径与此次官方资产不符"
    );
    // The phase-six Runtime helper opens the component without following
    // links, locks write/delete sharing on Windows, and compares filesystem
    // identity against the expected canonical path.
    let mut file = runtime_install::open_no_follow(path)?;
    runtime_install::assert_same_path(&file, path)?;
    runtime_install::hash_handle(&mut file, asset, flag)?;
    runtime_install::assert_same_path(&file, path)?;
    ensure!(dir.canonicalize()? == dir, "安装包目录已改变");
    cancelled(flag)?;
    Ok(file)
}
pub(super) fn verify_install_handoff(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
) -> Result<()> {
    locked_install_handoff(root, asset, path, flag)?;
    Ok(())
}
fn select_verified_handoff_with(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
    selector: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let file = locked_install_handoff(root, asset, path, flag)?;
    cancelled(flag)?;
    // Retain the Windows verified read handle while Shell locates the file.
    // The handoff never executes it, and this lock cannot persist after exit.
    selector(path)?;
    runtime_install::assert_same_path(&file, path)?;
    cancelled(flag)
}
pub(super) fn select_verified_handoff(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
) -> Result<()> {
    select_verified_handoff_with(root, asset, path, flag, select_windows_package)
}
#[cfg(not(windows))]
fn select_windows_package(_: &Path) -> Result<()> {
    anyhow::bail!("仅 Windows 支持选择安装包，其他平台可以使用已校验目录交接")
}
#[cfg(windows)]
fn select_windows_package(path: &Path) -> Result<()> {
    // Native Shell selection, not a command line, ShellExecute, or file launch.
    // Microsoft SHOpenFolderAndSelectItems(cidl=0) accepts a fully qualified
    // item PIDL and opens its parent with this item selected.
    use std::{ffi::c_void, os::windows::ffi::OsStrExt};
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(pointer: *mut c_void);
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHParseDisplayName(
            name: *const u16,
            bind: *mut c_void,
            item: *mut *mut c_void,
            attributes: u32,
            found: *mut u32,
        ) -> i32;
        fn SHOpenFolderAndSelectItems(
            item: *const c_void,
            count: u32,
            items: *const *const c_void,
            flags: u32,
        ) -> i32;
    }
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    struct Pidl(*mut c_void);
    impl Drop for Pidl {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(self.0) }
            }
        }
    }
    regular_metadata(path, false)?;
    ensure!(
        path.is_absolute() && path.canonicalize()? == path,
        "安装包路径已改变"
    );
    ensure!(
        path.to_str().is_some(),
        "安装包路径无法精确表示为 Windows 文件路径"
    );
    let display = PathBuf::from(user_path(path));
    ensure!(display.is_absolute(), "安装包路径无效");
    let mut wide: Vec<u16> = display.as_os_str().encode_wide().collect();
    ensure!(!wide.contains(&0), "安装包路径包含无效字符");
    wide.push(0);
    // A fresh background worker owns its apartment, and both S_OK and S_FALSE
    // require one matching CoUninitialize. Failed initialization never proceeds.
    let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
    ensure!(
        hr >= 0,
        "无法初始化 Windows Shell（HRESULT 0x{:08x}）",
        hr as u32
    );
    let _com = Com;
    let mut item = Pidl(std::ptr::null_mut());
    let hr = unsafe {
        SHParseDisplayName(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut item.0,
            0,
            std::ptr::null_mut(),
        )
    };
    ensure!(
        hr >= 0 && !item.0.is_null(),
        "Windows 无法定位安装包（HRESULT 0x{:08x}）",
        hr as u32
    );
    // Recheck just before selecting; still never launches the selected file.
    regular_metadata(path, false)?;
    ensure!(path.canonicalize()? == path, "安装包路径已改变");
    let hr = unsafe { SHOpenFolderAndSelectItems(item.0, 0, std::ptr::null(), 0) };
    ensure!(
        hr >= 0,
        "Windows 无法选择安装包（HRESULT 0x{:08x}）；请手动打开已校验目录",
        hr as u32
    );
    Ok(())
}

pub(super) fn user_path(path: &Path) -> String {
    let s = path.display().to_string();
    #[cfg(windows)]
    {
        if let Some(p) = s.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{}", p);
        }
        if let Some(p) = s.strip_prefix(r"\\?\") {
            return p.to_owned();
        }
    }
    s
}
#[cfg(windows)]
fn open_file_manager(dir: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32;
    }
    let mut buffer = vec![0u16; 32768];
    // SAFETY: buffer is a writable UTF-16 buffer of the declared capacity.
    let n = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    ensure!(n > 0 && n < buffer.len(), "无法定位 Windows 系统文件管理器");
    let explorer = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..n])).join("explorer.exe");
    ensure!(explorer.is_absolute(), "Windows 文件管理器路径无效");
    regular_metadata(&explorer, false)?;
    // Explorer does not reliably accept the Win32 verbatim prefix produced by
    // canonicalize; only strip the prefix of the already-verified path.
    ensure!(dir.to_str().is_some(), "下载目录无法表示为 Windows 路径");
    let folder = PathBuf::from(user_path(dir));
    std::process::Command::new(explorer)
        .arg(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("无法打开 Windows 文件管理器")?;
    Ok(())
}
#[cfg(target_os = "macos")]
fn open_file_manager(dir: &Path) -> Result<()> {
    std::process::Command::new("/usr/bin/open")
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("无法请求 Finder 打开目录")?;
    Ok(())
}
#[cfg(all(unix, not(target_os = "macos")))]
fn open_file_manager(dir: &Path) -> Result<()> {
    let program = ["/usr/bin/xdg-open", "/bin/xdg-open"]
        .iter()
        .find(|p| Path::new(p).is_file())
        .context("系统没有 xdg-open；请复制文件路径")?;
    std::process::Command::new(program)
        .arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("无法请求系统文件管理器打开目录")?;
    Ok(())
}
#[cfg(not(any(unix, windows)))]
fn open_file_manager(_: &Path) -> Result<()> {
    anyhow::bail!("此系统不支持自动打开目录，请复制路径")
}
pub(super) fn reveal_download(
    root: &Path,
    asset: &Asset,
    path: &Path,
    flag: &AtomicBool,
) -> Result<Result<()>> {
    let dir = verified_directory(root, asset, path, flag)?;
    // Inner failure means bytes did verify but the OS could not launch a
    // directory handler. Keep the copy-path fallback rather than lie.
    Ok(open_file_manager(&dir))
}

#[cfg(test)]
mod tests {
    #[test]
    fn pinned_runtime_only_offers_exact_verified_native_platform() {
        let linux = super::pinned_runtime_for_name("omp-linux-x64").unwrap();
        let windows = super::pinned_runtime_for_name("omp-windows-x64.exe").unwrap();
        assert_eq!(linux.tag, "v19.9.2");
        assert_eq!(linux.size, 394013200);
        assert_eq!(
            linux.digest,
            "736190070275a4980d27e595ff63cb6a395e4ee938f8d2ab64dff0950708801f"
        );
        assert_eq!(windows.size, 394484480);
        assert_eq!(
            windows.digest,
            "0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04"
        );
        assert_eq!(
            windows.url,
            "https://github.com/can1357/oh-my-pi/releases/download/v19.9.2/omp-windows-x64.exe"
        );
        assert_eq!(
            linux.url,
            "https://github.com/can1357/oh-my-pi/releases/download/v19.9.2/omp-linux-x64"
        );
        for unverified in [
            "omp-windows-arm64.exe",
            "omp-linux-musl-x64",
            "omp-linux-arm64",
            "omp-darwin-arm64",
            "../omp-linux-x64",
        ] {
            assert!(super::pinned_runtime_for_name(unverified).is_none());
        }
        if let Some(asset) = super::pinned_runtime_asset() {
            assert!(asset.is_native_runtime());
            super::validate_download_asset(&asset).unwrap();
        } else {
            assert!(!matches!(
                super::native_asset(),
                Some("omp-windows-x64.exe" | "omp-linux-x64")
            ));
        }
    }

    use super::*;
    fn raw(target: Target, tag: &str, name: &str, bytes: &[u8]) -> ApiAsset {
        ApiAsset {
            name: name.into(),
            size: bytes.len() as u64,
            digest: Some(format!("sha256:{}", hash_bytes(bytes))),
            browser_download_url: asset_url(target, tag, name).unwrap(),
            state: "uploaded".into(),
        }
    }
    #[test]
    fn guarded_handoff_selects_only_exact_verified_studio_package() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"synthetic MSI bytes; never execute";
        let target = Target::StudioStable;
        let tag = "v0.1.4";
        let name = "OMP-Studio-Windows-x64.msi";
        let asset = validated_asset(target, tag, &raw(target, tag, name, bytes)).unwrap();
        let path = safe_download_dir(dir.path(), &asset).unwrap().join(name);
        fs::write(&path, bytes).unwrap();
        let flag = AtomicBool::new(false);
        let selected = std::cell::Cell::new(0);
        select_verified_handoff_with(dir.path(), &asset, &path, &flag, |item| {
            assert_eq!(item, path);
            assert_eq!(fs::read(item).unwrap(), bytes);
            #[cfg(windows)]
            {
                assert!(fs::OpenOptions::new().write(true).open(item).is_err());
                assert!(fs::remove_file(item).is_err());
            }
            selected.set(selected.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(selected.get(), 1);
        let other = path.with_file_name("other.msi");
        fs::write(&other, bytes).unwrap();
        assert!(
            select_verified_handoff_with(dir.path(), &asset, &other, &flag, |_| {
                panic!("wrong path must not be selected")
            })
            .is_err()
        );
        fs::write(&path, b"tampered").unwrap();
        assert!(
            select_verified_handoff_with(dir.path(), &asset, &path, &flag, |_| {
                panic!("tampered MSI must not be selected")
            })
            .is_err()
        );
        fs::write(&path, bytes).unwrap();
        flag.store(true, Ordering::Release);
        assert!(
            select_verified_handoff_with(dir.path(), &asset, &path, &flag, |_| {
                panic!("cancelled MSI must not be selected")
            })
            .is_err()
        );
        flag.store(false, Ordering::Release);
        if let Some(runtime) = pinned_runtime_asset() {
            assert!(verify_install_handoff(dir.path(), &runtime, &path, &flag).is_err());
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires an isolated interactive Windows desktop; requests file selection only"]
    fn windows_shell_selects_synthetic_package() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"synthetic inert MSI fixture; never an installer";
        let target = Target::StudioStable;
        let tag = "v0.1.4";
        let name = "OMP-Studio-Windows-x64.msi";
        let asset = validated_asset(target, tag, &raw(target, tag, name, bytes)).unwrap();
        let path = safe_download_dir(dir.path(), &asset).unwrap().join(name);
        fs::write(&path, bytes).unwrap();
        select_verified_handoff(dir.path(), &asset, &path, &AtomicBool::new(false)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        // Shell receives selection only (no ShellExecute, MSI or ZIP launch).
        // API success is not a visual screenshot of Explorer.
    }
    #[test]
    fn automatic_preview_requires_consistent_official_ancestor_fields() {
        use crate::update_watch::Relation;
        let base = "a".repeat(40);
        let head = "b".repeat(40);
        let merge = "c".repeat(40);
        let result = |status: &str, ahead: u64, behind: u64, merge: &str| {
            serde_json::json!({
                "status":status,"ahead_by":ahead,"behind_by":behind,
                "base_commit":{"sha":base},"merge_base_commit":{"sha":merge}
            })
        };
        assert_eq!(
            parse_watch_relationship(&result("ahead", 5, 0, &base), &base, &head),
            Relation::Ahead
        );
        assert_eq!(
            parse_watch_relationship(&result("ahead", 5, 0, &merge), &base, &head),
            Relation::Unknown
        );
        assert_eq!(
            parse_watch_relationship(&result("ahead", 5, 1, &base), &base, &head),
            Relation::Unknown
        );
        assert_eq!(
            parse_watch_relationship(&result("behind", 0, 5, &head), &base, &head),
            Relation::Behind
        );
        assert_eq!(
            parse_watch_relationship(&result("diverged", 2, 3, &merge), &base, &head),
            Relation::Diverged
        );
        let wrong = serde_json::json!({"status":"ahead","ahead_by":5,"behind_by":0,"base_commit":{"sha":head},"merge_base_commit":{"sha":base}});
        assert_eq!(
            parse_watch_relationship(&wrong, &base, &head),
            Relation::Unknown
        );
        assert_eq!(
            parse_watch_relationship(&serde_json::json!({"status":"ahead"}), &base, &head),
            Relation::Unknown
        );
    }
    #[test]
    fn official_paths_only_and_strict_tags() {
        let target = Target::StudioPreview;
        let tag = "windows-preview-807a7b66";
        let name = "OMP-Studio-Windows-x64.zip";
        let mut a = raw(target, tag, name, b"fixture");
        assert!(validated_asset(target, tag, &a).is_ok());
        a.browser_download_url = "https://evil.example/package.zip".into();
        assert!(validated_asset(target, tag, &a).is_err());
        a.browser_download_url =
            format!("https://github.com/{STUDIO_REPO}/releases/download/{tag}/{name}?x=1");
        assert!(validated_asset(target, tag, &a).is_err());
        assert!(asset_url(target, "../oops", name).is_err());
        assert!(asset_url(target, tag, "../omp.exe").is_err());
        assert!(!allowed_https(&Url::parse("http://github.com/x").unwrap()));
        assert!(!allowed_https(
            &Url::parse("https://github.com.evil.example/x").unwrap()
        ));
        assert!(!allowed_https(
            &Url::parse("https://user@github.com/x").unwrap()
        ));
        assert!(!allowed_https(
            &Url::parse("https://github.com:1234/x").unwrap()
        ));
        assert!(stable_version("v19.9.2").is_some());
        assert!(stable_version("v19.9.2-canary").is_none());
    }
    #[test]
    fn manifest_requires_exact_unique_agreement() {
        let name = "OMP-Studio-Windows-x64.zip";
        let hash = hash_bytes(b"fixture");
        assert_eq!(
            manifest_hash(format!("{hash}  {name}\n").as_bytes(), name).unwrap(),
            hash
        );
        assert_eq!(
            manifest_hash(format!("{hash} *{name}\r\n").as_bytes(), name).unwrap(),
            hash
        );
        assert!(manifest_hash(format!("{hash}  prefix-{name}\n").as_bytes(), name).is_err());
        assert!(
            manifest_hash(format!("{hash}  {name}\n{hash}  {name}\n").as_bytes(), name).is_err()
        );
        let mut a = raw(Target::StudioStable, "v0.1.1", name, b"fixture");
        a.digest = None;
        assert!(validated_asset(Target::StudioStable, "v0.1.1", &a).is_err());
    }
    #[test]
    fn bounded_stream_hash_rejects_short_long_wrong_or_cancelled() {
        let asset = validated_asset(
            Target::StudioStable,
            "v0.1.1",
            &raw(
                Target::StudioStable,
                "v0.1.1",
                "OMP-Studio-Windows-x64.zip",
                b"hello",
            ),
        )
        .unwrap();
        let flag = AtomicBool::new(false);
        let mut output = Vec::new();
        let (len, hash) = stream_hash(&mut &b"hello"[..], &mut output, &asset, &flag).unwrap();
        assert_eq!(len, 5);
        assert_eq!(hash, asset.digest);
        assert_eq!(output, b"hello");
        assert!(stream_hash(&mut &b"hi"[..], &mut std::io::sink(), &asset, &flag).is_err());
        assert!(stream_hash(&mut &b"too long"[..], &mut std::io::sink(), &asset, &flag).is_err());
        let (_, wrong) =
            stream_hash(&mut &b"wrong"[..], &mut std::io::sink(), &asset, &flag).unwrap();
        assert_ne!(wrong, asset.digest);
        flag.store(true, Ordering::Relaxed);
        assert!(stream_hash(&mut &b"hello"[..], &mut std::io::sink(), &asset, &flag).is_err());
    }
    #[test]
    fn verified_existing_file_reused_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let asset = validated_asset(
            Target::StudioStable,
            "v0.1.1",
            &raw(
                Target::StudioStable,
                "v0.1.1",
                "OMP-Studio-Windows-x64.zip",
                b"hello",
            ),
        )
        .unwrap();
        let dir = safe_download_dir(root.path(), &asset).unwrap();
        let path = dir.join(&asset.name);
        fs::write(&path, b"hello").unwrap();
        let flag = AtomicBool::new(false);
        assert_eq!(
            download(root.path(), asset.clone(), &flag, &AtomicU64::new(0), false).unwrap(),
            path
        );
        fs::write(&path, b"wrong").unwrap();
        assert!(download(root.path(), asset, &flag, &AtomicU64::new(0), false).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"wrong");
    }
    fn fixture_asset(content: &[u8]) -> Asset {
        validated_asset(
            Target::StudioStable,
            "v0.1.1",
            &raw(
                Target::StudioStable,
                "v0.1.1",
                "OMP-Studio-Windows-x64.zip",
                content,
            ),
        )
        .unwrap()
    }
    struct Interrupted {
        prefix: Option<Vec<u8>>,
    }
    impl Read for Interrupted {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            if let Some(prefix) = self.prefix.take() {
                output[..prefix.len()].copy_from_slice(&prefix);
                Ok(prefix.len())
            } else {
                Err(std::io::Error::other("mock interrupted stream"))
            }
        }
    }
    #[test]
    fn resume_interrupted_transfer_and_publish_only_verified_bytes() {
        let root = tempfile::tempdir().unwrap();
        let asset = fixture_asset(b"hello world");
        let flag = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let result = download_with(root.path(), &asset, &flag, &progress, false, |offset| {
            assert_eq!(offset, 0);
            Ok(Transfer {
                start: 0,
                reader: Box::new(Interrupted {
                    prefix: Some(b"hello ".to_vec()),
                }),
            })
        });
        assert!(result.is_err());
        let dir = safe_download_dir(root.path(), &asset).unwrap();
        let part = partial_path(&dir, &asset);
        assert_eq!(fs::read(&part).unwrap(), b"hello ");
        assert!(!dir.join(&asset.name).exists());
        let verified = download_with(root.path(), &asset, &flag, &progress, false, |offset| {
            assert_eq!(offset, 6);
            Ok(Transfer {
                start: 6,
                reader: Box::new(std::io::Cursor::new(b"world".to_vec())),
            })
        })
        .unwrap();
        assert_eq!(fs::read(verified).unwrap(), b"hello world");
        assert_eq!(progress.load(Ordering::Relaxed), 11);
        assert!(!part.exists());
    }
    #[test]
    fn rejected_partial_hash_and_full_response_restart() {
        let root = tempfile::tempdir().unwrap();
        let asset = fixture_asset(b"hello");
        let flag = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let dir = safe_download_dir(root.path(), &asset).unwrap();
        let part = partial_path(&dir, &asset);
        fs::write(&part, b"xx").unwrap();
        assert!(
            download_with(root.path(), &asset, &flag, &progress, false, |offset| {
                assert_eq!(offset, 2);
                Ok(Transfer {
                    start: 2,
                    reader: Box::new(std::io::Cursor::new(b"llo".to_vec())),
                })
            })
            .is_err()
        );
        assert!(!dir.join(&asset.name).exists());
        // A server ignoring Range permits a clean full restart, not concatenation.
        let path = download_with(root.path(), &asset, &flag, &progress, false, |offset| {
            assert_eq!(offset, 2);
            Ok(Transfer {
                start: 0,
                reader: Box::new(std::io::Cursor::new(b"hello".to_vec())),
            })
        })
        .unwrap();
        assert_eq!(fs::read(path).unwrap(), b"hello");
        assert!(expected_range("bytes 2-4/5", 2, 5));
        assert!(!expected_range("bytes 2-5/5", 2, 5));
        assert!(!expected_range("bytes 0-4/5", 2, 5));
    }
    #[test]
    fn reveal_rehashes_and_only_calls_directory_handler_on_match() {
        let root = tempfile::tempdir().unwrap();
        let asset = fixture_asset(b"hello");
        let flag = AtomicBool::new(false);
        let dir = safe_download_dir(root.path(), &asset).unwrap();
        let path = dir.join(&asset.name);
        fs::write(&path, b"hello").unwrap();
        let called = std::cell::Cell::new(false);
        reveal_with(root.path(), &asset, &path, &flag, |folder| {
            assert_eq!(folder, dir);
            assert!(folder.is_dir());
            called.set(true);
            Ok(())
        })
        .unwrap();
        assert!(called.get());
        called.set(false);
        fs::write(&path, b"wrong").unwrap();
        assert!(
            reveal_with(root.path(), &asset, &path, &flag, |_| {
                called.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!called.get());
        assert!(
            reveal_with(root.path(), &asset, &dir.join("other.zip"), &flag, |_| {
                called.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(!called.get());
        flag.store(true, Ordering::Relaxed);
        assert!(check(Target::StudioStable, &flag).is_err()); // cancelled before any HTTP
    }
    #[cfg(unix)]
    #[test]
    fn redirected_download_directory_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(other.path(), root.path().join("updates")).unwrap();
        let asset = validated_asset(
            Target::StudioStable,
            "v0.1.1",
            &raw(
                Target::StudioStable,
                "v0.1.1",
                "OMP-Studio-Windows-x64.zip",
                b"hello",
            ),
        )
        .unwrap();
        assert!(safe_download_dir(root.path(), &asset).is_err());
    }
    #[test]
    #[ignore = "live public API metadata check; network access required; no download"]
    fn public_runtime_release() {
        let release = check(Target::RuntimeStable, &AtomicBool::new(false))
            .unwrap()
            .expect("public stable Runtime");
        assert!(release.version().is_some());
        assert!(!release.assets.is_empty(), "{:?}", release.issues);
        println!(
            "Official Runtime stable: {} / {:?}",
            release.tag,
            release
                .assets
                .iter()
                .map(|a| (&a.name, &a.digest))
                .collect::<Vec<_>>()
        );
    }
}
