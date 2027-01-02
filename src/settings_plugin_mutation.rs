//! Conservative guard for OMP 19.9.2 scoped marketplace enable/disable.
//! Never write plugin settings ourselves. Hash private bounded inputs in memory;
//! expose only safe labels, and let the official native CLI own the mutation.
use super::{PluginKind, PluginRow, PluginScope, PluginState, marketplace_id, package_id};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const CONFIG_LIMIT: usize = 8 * 1024 * 1024;
const MANIFEST_LIMIT: usize = 256 * 1024;
const MAX_MANIFESTS: usize = 200;

type DigestBytes = [u8; 32];

fn digest(bytes: &[u8]) -> DigestBytes {
    Sha256::digest(bytes).into()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginToggle {
    // Fixed-size hashes only, no raw configuration or private plugin paths.
    list: DigestBytes,
    user: ScopeFingerprint,
    project: ScopeFingerprint,
    manifests: DigestBytes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScopeFingerprint {
    location: DigestBytes,
    registry: Option<DigestBytes>,
    lock: Option<DigestBytes>,
}

struct ScopeSnapshot {
    dir: PathBuf,
    fingerprint: ScopeFingerprint,
    registry: Option<Value>,
    lock_keys: HashSet<String>,
}

fn reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }
    #[cfg(not(windows))]
    false
}

fn plain_dir(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            ensure!(m.is_dir() && !reparse(&m), "插件配置目录不是普通目录");
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => anyhow::bail!("无法核验插件配置目录"),
    }
}

fn plain_bytes(path: &Path, limit: usize) -> Result<Option<Vec<u8>>> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => anyhow::bail!("无法核验插件配置文件"),
    };
    ensure!(m.is_file() && !reparse(&m), "插件配置不是普通文件");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(m.nlink() == 1, "插件配置存在硬链接");
    }
    ensure!(m.len() <= limit as u64, "插件配置超过安全限制");
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| anyhow::anyhow!("无法读取插件配置"))?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| anyhow::anyhow!("无法读取插件配置"))?;
    ensure!(bytes.len() <= limit, "插件配置超过安全限制");
    Ok(Some(bytes))
}

fn json(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|_| anyhow::anyhow!("本地插件配置格式不受支持"))
}

fn snapshot(root: &Path) -> Result<ScopeSnapshot> {
    let dir = root.join("plugins");
    // Avoid native writes through link/junction directories. In the ordinary
    // supported layout root's own parent is a canonicalized project/home.
    let root_exists = plain_dir(root)?;
    let dir_exists = root_exists && plain_dir(&dir)?;
    let (registry, lock) = if dir_exists {
        // OMP v19.9.2 registry writer uses this exact fixed sibling name.
        ensure!(
            matches!(
                fs::symlink_metadata(dir.join("installed_plugins.json.tmp")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound
            ),
            "插件注册临时文件已存在，请等待外部操作完成"
        );
        (
            plain_bytes(&dir.join("installed_plugins.json"), CONFIG_LIMIT)?,
            plain_bytes(&dir.join("omp-plugins.lock.json"), CONFIG_LIMIT)?,
        )
    } else {
        (None, None)
    };
    let parsed = registry.as_deref().map(json).transpose()?;
    if let Some(v) = &parsed {
        ensure!(
            v["version"].as_u64() == Some(2) && v["plugins"].is_object(),
            "仅支持原生 v2 插件注册文件"
        );
    }
    let mut lock_keys = HashSet::new();
    if let Some(lock) = lock.as_deref() {
        let v = json(lock)?;
        ensure!(
            v.is_object()
                && (v.get("plugins").is_none() || v["plugins"].is_object())
                && (v.get("settings").is_none() || v["settings"].is_object()),
            "插件运行配置格式不受支持"
        );
        if let Some(plugins) = v["plugins"].as_object() {
            lock_keys.extend(plugins.keys().cloned());
        }
    }
    let fingerprint = ScopeFingerprint {
        location: digest(dir.to_string_lossy().as_bytes()),
        registry: registry.as_deref().map(digest),
        lock: lock.as_deref().map(digest),
    };
    Ok(ScopeSnapshot {
        dir,
        fingerprint,
        registry: parsed,
        lock_keys,
    })
}

fn standard_roots(project: &Path) -> Result<(PathBuf, PathBuf)> {
    // Native profiles, relocated/custom config and inherited registries are
    // still visible via list. Do not guess their write targets.
    ensure!(
        std::env::var_os("PI_CONFIG_DIR").is_none_or(|s| s.is_empty() || s == ".omp"),
        "自定义配置目录请使用官方插件管理"
    );
    let profile = std::env::var_os("OMP_PROFILE").or_else(|| std::env::var_os("PI_PROFILE"));
    ensure!(
        profile.is_none_or(|s| s.is_empty() || s == "default"),
        "命名 profile 请使用官方插件管理"
    );
    let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(home_key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .context("无法定位 OMP 用户目录")?
        .canonicalize()
        .map_err(|_| anyhow::anyhow!("无法确认 OMP 用户目录"))?;
    let global = home.join(".omp");
    // An XDG migration can move the registry; leave that layout to OMP's
    // official terminal instead of risking a guessed write location.
    if cfg!(any(target_os = "linux", target_os = "macos"))
        && let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty())
    {
        ensure!(
            !PathBuf::from(data).join("omp").exists(),
            "XDG 插件布局请使用官方管理"
        );
    }
    let project = project
        .canonicalize()
        .map_err(|_| anyhow::anyhow!("请先打开有效项目"))?;
    ensure!(
        project != home
            && project
                != std::env::temp_dir()
                    .canonicalize()
                    .unwrap_or_else(|_| std::env::temp_dir())
            && project != Path::new("/tmp")
            && project != Path::new("/var/tmp"),
        "当前目录不是支持的项目根目录"
    );
    let local = project.join(".omp");
    ensure!(
        !local.starts_with(&global) && !global.starts_with(&local),
        "项目与全局插件配置目录可能重叠"
    );
    // Inactive local-agent roots may be skipped by OMP ancestor discovery.
    ensure!(
        !local.join("agent").exists(),
        "带项目 agent 的注册目录请使用官方插件管理"
    );
    Ok((global, local))
}

fn scope_entries(report: &Value, scope: PluginScope) -> Result<HashMap<&str, &Value>> {
    let scope = match scope {
        PluginScope::User => "user",
        PluginScope::Project => "project",
    };
    let rows = report["marketplace"]
        .as_array()
        .context("插件列表格式不受支持")?;
    let mut entries = HashMap::new();
    for row in rows {
        if row["scope"].as_str() == Some(scope) {
            let id = row["id"].as_str().context("插件列表缺少完整标识")?;
            ensure!(
                entries.insert(id, &row["entries"]).is_none(),
                "插件列表标识重复"
            );
        }
    }
    Ok(entries)
}

fn exact_scope(report: &Value, scope: PluginScope, snapshot: &ScopeSnapshot) -> Result<()> {
    let reported = scope_entries(report, scope)?;
    let local = snapshot
        .registry
        .as_ref()
        .and_then(|v| v["plugins"].as_object());
    ensure!(
        reported.len() == local.map_or(0, |p| p.len()),
        "注册来源不是已核验的直接配置目录"
    );
    for (id, entries) in reported {
        ensure!(
            local.and_then(|map| map.get(id)) == Some(entries),
            "插件列表与直接注册文件不一致"
        );
    }
    Ok(())
}

fn manifest_hash(snapshot: &ScopeSnapshot, user: &ScopeSnapshot) -> Result<DigestBytes> {
    let registry = snapshot.registry.as_ref().context("插件注册文件已不存在")?;
    let plugins = registry["plugins"]
        .as_object()
        .context("插件注册格式不受支持")?;
    ensure!(
        plugins.len() <= MAX_MANIFESTS,
        "插件注册过多，需使用官方管理"
    );
    ensure!(
        plain_dir(&user.dir.join("cache"))? && plain_dir(&user.dir.join("cache/plugins"))?,
        "无法核验本地插件缓存"
    );
    let cache = user
        .dir
        .join("cache")
        .join("plugins")
        .canonicalize()
        .map_err(|_| anyhow::anyhow!("无法确认本地插件缓存"))?;
    // The official command resolves each selected installation's package name
    // (or plugin-id fallback) and changes that name's runtime lock entry.
    // Refuse overlapping names across distinct marketplace identities.
    let mut names = HashMap::<String, String>::new();
    let mut selected = Sha256::new();
    let mut count = 0usize;
    let mut total_bytes = 0usize;
    for (plugin_id, rows) in plugins {
        ensure!(marketplace_id(plugin_id), "插件注册标识不受支持");
        let entries = rows.as_array().context("插件注册格式不受支持")?;
        for row in entries {
            count += 1;
            ensure!(count <= MAX_MANIFESTS, "插件记录过多，需使用官方管理");
            let path = Path::new(row["installPath"].as_str().context("插件缺少安装路径")?);
            ensure!(path.is_absolute(), "插件安装路径不是绝对路径");
            let path = path
                .canonicalize()
                .map_err(|_| anyhow::anyhow!("插件安装目录不存在"))?;
            ensure!(
                path.is_dir() && path.starts_with(&cache) && path != cache,
                "插件安装目录不属于已核验的本地缓存"
            );
            let bytes = plain_bytes(&path.join("package.json"), MANIFEST_LIMIT)?;
            total_bytes = total_bytes.saturating_add(bytes.as_ref().map_or(0, Vec::len));
            ensure!(total_bytes <= CONFIG_LIMIT, "插件清单总大小超过限制");
            let manifest = bytes.as_deref().map(json).transpose()?;
            let fallback = plugin_id.split_once('@').map(|v| v.0).unwrap_or_default();
            let name = manifest
                .as_ref()
                .and_then(|v| v["name"].as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback);
            ensure!(package_id(name), "插件运行包标识不安全");
            // Treat case aliases conservatively across platforms.
            if let Some(previous) = names.insert(name.to_ascii_lowercase(), plugin_id.clone()) {
                ensure!(
                    previous == *plugin_id,
                    "不同插件共用运行包标识，请使用官方管理"
                );
            }
            selected.update((plugin_id.len() as u64).to_le_bytes());
            selected.update(plugin_id.as_bytes());
            selected.update((name.len() as u64).to_le_bytes());
            selected.update(name.as_bytes());
            selected.update(digest(path.to_string_lossy().as_bytes()));
            selected.update(bytes.as_deref().map(digest).unwrap_or([0; 32]));
        }
    }
    Ok(selected.finalize().into())
}

pub(super) fn attach_guards(
    report: &Value,
    rows: &mut [PluginRow],
    project: &Path,
    _agent: &Path,
) -> Result<()> {
    let (user_root, project_root) = standard_roots(project)?;
    let user = snapshot(&user_root)?;
    let project = snapshot(&project_root)?;
    // Require both scopes to match native listing to avoid an ancestor/custom
    // registry silently masquerading as the selected project.
    exact_scope(report, PluginScope::User, &user)?;
    exact_scope(report, PluginScope::Project, &project)?;
    let list = digest(&serde_json::to_vec(report)?);
    let user_manifests = manifest_hash(&user, &user).ok();
    let project_manifests = manifest_hash(&project, &user).ok();
    for row in rows
        .iter_mut()
        .filter(|r| r.kind == PluginKind::Marketplace)
    {
        // If the marketplace row disappears during an external race, OMP
        // tries its npm manager. Reject an ambiguous full-id lock key so
        // the project action cannot silently target a global package.
        if user.lock_keys.contains(&row.id) {
            continue;
        }
        if let Some(manifests) = match row.scope {
            PluginScope::User => user_manifests,
            PluginScope::Project => project_manifests,
        } {
            row.toggle = Some(PluginToggle {
                list,
                user: user.fingerprint.clone(),
                project: project.fingerprint.clone(),
                manifests,
            });
        }
    }
    Ok(())
}

pub(super) fn validate(current: &[PluginRow], expected: &PluginRow, enabled: bool) -> Result<()> {
    ensure!(
        expected.kind == PluginKind::Marketplace && marketplace_id(&expected.id),
        "仅支持完整市场插件注册标识"
    );
    ensure!(expected.toggle.is_some(), "未核验插件配置来源，请重新读取");
    ensure!(
        expected.state
            != if enabled {
                PluginState::Enabled
            } else {
                PluginState::Disabled
            },
        "插件已是指定配置状态"
    );
    ensure!(
        current.iter().any(|row| row == expected),
        "插件注册或配置已改变；未执行，请重新读取并确认"
    );
    Ok(())
}

pub(super) fn verify(before: &PluginRow, rows: &[PluginRow], enabled: bool) -> Result<()> {
    let wanted = if enabled {
        PluginState::Enabled
    } else {
        PluginState::Disabled
    };
    let after = rows
        .iter()
        .find(|row| row.id == before.id && row.scope == before.scope && row.kind == before.kind)
        .context("命令结束后未找到原插件记录，请重新读取核对")?;
    ensure!(
        after.state == wanted
            && after.versions == before.versions
            && after.record_count == before.record_count,
        "命令结束后状态未核验，请重新读取核对"
    );
    let a = after
        .toggle
        .as_ref()
        .context("命令结束后无法核验配置来源，请重新读取核对")?;
    let b = before.toggle.as_ref().context("缺少原配置核验")?;
    ensure!(
        a.manifests == b.manifests
            && match before.scope {
                PluginScope::Project => a.user == b.user,
                PluginScope::User => a.project == b.project,
            },
        "命令结束后其他范围配置或插件清单发生变化，请重新读取核对"
    );
    Ok(())
}
