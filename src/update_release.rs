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
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use update_http::{
    blocking::{Client, Response},
    redirect::Policy,
};
use url::Url;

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
    raw.split_whitespace()
        .find_map(|part| Version::parse(part.trim_start_matches('v')).ok())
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
fn read_bounded(mut response: Response, limit: u64) -> Result<Vec<u8>> {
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
    Ok(out)
}
fn api_json(http: &Client, path: &str) -> Result<serde_json::Value> {
    let url = format!("https://api.github.com/{path}");
    let bytes = read_bounded(get(http, &url, "application/vnd.github+json")?, JSON_LIMIT)?;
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
fn verified_manifest(http: &Client, target: Target, r: &ApiRelease) -> Result<Vec<u8>> {
    let raw = one_asset(&r.assets, "SHA256SUMS.txt")?;
    let a = validated_asset(target, &r.tag_name, raw)?;
    let bytes = read_bounded(
        get(http, &a.url, "application/octet-stream")?,
        MANIFEST_LIMIT,
    )?;
    ensure!(
        bytes.len() as u64 == a.size && hash_bytes(&bytes) == a.digest,
        "SHA256SUMS 文件与 GitHub 摘要不一致"
    );
    Ok(bytes)
}
fn verified_commit(http: &Client, target: Target, tag: &str) -> Result<String> {
    let suffix = preview_suffix(tag).context("无效预览发行标签")?;
    let mut object = api_json(http, &format!("repos/{}/git/ref/tags/{tag}", target.repo()))?
        .get("object")
        .cloned()
        .context("发行标签没有指向提交")?;
    // GitHub PRs may use annotated tags. Resolve only same-repo tag objects.
    if object["type"] == "tag" {
        let sha = object["sha"]
            .as_str()
            .filter(|s| valid_hex(s, 40))
            .context("标签对象无效")?;
        object = api_json(http, &format!("repos/{}/git/tags/{sha}", target.repo()))?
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

pub(super) fn check(target: Target) -> Result<Option<Release>> {
    let http = client()?;
    let repo = target.repo();
    let chosen = if target == Target::StudioPreview {
        let v = api_json(&http, &format!("repos/{repo}/releases?per_page=30"))?;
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
        // No public stable release is not the same as "already on the latest".
        if response.status().as_u16() == 404 {
            return Ok(None);
        }
        let r: ApiRelease = serde_json::from_slice(&read_bounded(response, JSON_LIMIT)?)
            .context("稳定发行格式无效")?;
        ensure!(
            !r.draft && !r.prerelease && target.accepts_tag(&r.tag_name) && published(&r).is_some(),
            "稳定发行标签或发布时间无效"
        );
        Some(r)
    };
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
        match verified_commit(&http, target, &r.tag_name) {
            Ok(commit) => result.commit = Some(commit),
            Err(e) => {
                result.issues.push(format!("预览提交无法验证：{e:#}"));
                return Ok(Some(result));
            }
        }
    }
    let manifest = match verified_manifest(&http, target, &r) {
        Ok(m) => m,
        Err(e) => {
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
    Ok(Some(result))
}

fn cancelled(flag: &AtomicBool) -> Result<()> {
    ensure!(!flag.load(Ordering::Relaxed), "下载已取消");
    Ok(())
}
fn safe_download_dir(root: &Path, asset: &Asset) -> Result<PathBuf> {
    fs::create_dir_all(root).context("无法创建 Studio 数据目录")?;
    let root = root.canonicalize().context("无法解析 Studio 数据目录")?;
    let mut dir = root.clone();
    for component in ["updates", asset.target.directory(), &asset.tag] {
        dir.push(component);
        match fs::symlink_metadata(&dir) {
            Ok(meta) => ensure!(
                meta.is_dir() && !meta.file_type().is_symlink(),
                "下载目录不是普通目录"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&dir)?,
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
fn hash_file(path: &Path, asset: &Asset, flag: &AtomicBool) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !meta.file_type().is_symlink(),
        "下载目标不是普通文件"
    );
    ensure!(meta.len() == asset.size, "文件大小与发行不符");
    let mut input = fs::File::open(path)?;
    let (_, digest) = stream_hash(&mut input, &mut std::io::sink(), asset, flag)?;
    ensure!(digest == asset.digest, "文件 SHA-256 与发行不符");
    Ok(())
}
fn stream_hash(
    input: &mut impl Read,
    output: &mut impl Write,
    asset: &Asset,
    flag: &AtomicBool,
) -> Result<(u64, String)> {
    let started = Instant::now();
    let mut size = 0u64;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        cancelled(flag)?;
        ensure!(started.elapsed() < DOWNLOAD_DEADLINE, "下载或校验超时");
        let n = input.read(&mut buffer).context("读取资产字节失败")?;
        if n == 0 {
            break;
        }
        size = size.checked_add(n as u64).context("文件大小溢出")?;
        ensure!(
            size <= asset.size && size <= ASSET_LIMIT,
            "下载字节数超过发行声明"
        );
        hasher.update(&buffer[..n]);
        output
            .write_all(&buffer[..n])
            .context("写入临时下载文件失败")?;
    }
    cancelled(flag)?;
    ensure!(
        size == asset.size,
        "下载不完整：期望 {} 字节，收到 {size}",
        asset.size
    );
    Ok((size, format!("{:x}", hasher.finalize())))
}

pub(super) fn download(root: &Path, asset: Asset, flag: &AtomicBool) -> Result<PathBuf> {
    cancelled(flag)?;
    ensure!(
        asset.name != "SHA256SUMS.txt"
            && asset.url == asset_url(asset.target, &asset.tag, &asset.name)?,
        "拒绝非发行资产"
    );
    ensure!(
        valid_hex(&asset.digest, 64) && asset.size > 0 && asset.size <= ASSET_LIMIT,
        "发行资产校验信息无效"
    );
    let dir = safe_download_dir(root, &asset)?;
    let final_path = dir.join(&asset.name);
    if final_path.try_exists()? {
        hash_file(&final_path, &asset, flag)
            .context("已有同名文件不是该发行资产；不会覆盖，请移出后重试")?;
        return Ok(final_path);
    }
    let mut response = get(&client()?, &asset.url, "application/octet-stream")?;
    ensure!(
        response.status().is_success(),
        "资产下载 HTTP {}",
        response.status()
    );
    ensure!(
        response.content_length().is_none_or(|n| n == asset.size),
        "服务器文件大小与发行声明不同"
    );
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).context("无法创建下载临时文件")?;
    let (_, actual) = stream_hash(&mut response, tmp.as_file_mut(), &asset, flag)?;
    ensure!(actual == asset.digest, "SHA-256 不匹配；已拒绝该下载");
    tmp.as_file_mut().flush()?;
    tmp.as_file().sync_all()?;
    cancelled(flag)?;
    ensure!(dir.canonicalize()? == dir, "下载目录发生变化");
    // Atomic publication without overwriting an existing artifact. The name only
    // appears after bytes, size and SHA-256 have all been verified.
    tmp.persist_noclobber(&final_path)
        .context("无法保存已校验的下载（可能已有同名文件）")?;
    Ok(final_path)
}

#[cfg(test)]
mod tests {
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
        assert_eq!(download(root.path(), asset.clone(), &flag).unwrap(), path);
        fs::write(&path, b"wrong").unwrap();
        assert!(download(root.path(), asset, &flag).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"wrong");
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
        let release = check(Target::RuntimeStable)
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
