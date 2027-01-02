//! Local-only OMP configuration directory resolution. No runtime subprocess,
//! auth database, network, extension discovery, or dotenv evaluation.
//! Pinned reference: OMP v19.9.2 packages/utils/src/dirs.ts, env.ts.
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Read},
    path::{Component, Path, PathBuf},
};

const LOCATORS: &[&str] = &[
    "PI_CODING_AGENT_DIR",
    "OMP_CODING_AGENT_DIR",
    "PI_CONFIG_DIR",
    "OMP_CONFIG_DIR",
    "OMP_PROFILE",
    "PI_PROFILE",
    "HOME",
    "USERPROFILE",
];
const MAX_DOTENV: u64 = 1024 * 1024;
fn env_text(key: &str) -> Result<Option<String>> {
    std::env::var_os(key)
        .map(|v| {
            v.into_string()
                .map_err(|_| anyhow::anyhow!("OMP 目录环境变量不是 UTF-8"))
        })
        .transpose()
}
fn profile(value: Option<&str>) -> Result<Option<&str>> {
    let s = value.unwrap_or_default().trim();
    if s.is_empty() || s == "default" {
        return Ok(None);
    }
    let mut chars = s.bytes();
    let first = chars.next().unwrap_or_default();
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    ensure!(
        s.len() <= 64
            && (first.is_ascii_lowercase() || first.is_ascii_digit())
            && chars.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
            && !s.ends_with('.')
            && !reserved,
        "OMP profile 名称无效"
    );
    Ok(Some(s))
}
fn normalize_absolute(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute(), "OMP 配置目录必须为绝对路径");
    let mut result = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                ensure!(
                    matches!(result.components().next_back(), Some(Component::Normal(_))),
                    "OMP 配置路径越过根目录"
                );
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    ensure!(result.is_absolute(), "OMP 配置目录无效");
    Ok(result)
}
fn resolve(
    home: &Path,
    _launch: &Path,
    config: Option<&str>,
    omp_profile: Option<&str>,
    pi_profile: Option<&str>,
    override_dir: Option<&Path>,
) -> Result<(PathBuf, PathBuf)> {
    let name = Path::new(config.filter(|s| !s.is_empty()).unwrap_or(".omp"));
    // Official code uses path.join(home, PI_CONFIG_DIR). To avoid writing to
    // an unexpected path, support only non-traversing relative config names.
    ensure!(
        !name.is_absolute()
            && name.components().any(|c| matches!(c, Component::Normal(_)))
            && name
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "PI_CONFIG_DIR 必须为不含路径跳转的相对目录"
    );
    let base = normalize_absolute(&home.join(name))?;
    let selected = profile(omp_profile.or(pi_profile))?;
    if let Some(p) = selected {
        let root = base.join("profiles").join(p);
        return Ok((root.clone(), root.join("agent")));
    }
    // A named profile ignores PI_CODING_AGENT_DIR. When switching explicitly
    // to default, OMP also ignores a previous PI_PROFILE-derived override.
    let legacy = profile(pi_profile).unwrap_or(None);
    let previous = legacy.map(|p| base.join("profiles").join(p).join("agent"));
    let custom =
        override_dir.filter(|p| !p.as_os_str().is_empty() && previous.as_deref() != Some(*p));
    let agent = if let Some(p) = custom {
        // Studio also uses isolated temp working directories for diagnostics.
        // A relative override would resolve to a different profile there.
        ensure!(
            p.is_absolute(),
            "请将 PI_CODING_AGENT_DIR 设置为绝对路径，避免操作不同配置"
        );
        normalize_absolute(p)?
    } else {
        base.join("agent")
    };
    Ok((base, agent))
}
fn dotenv_key(line: &[u8]) -> Result<&str> {
    let key = line.split(|b| *b == b'=').next().unwrap_or_default();
    let key = std::str::from_utf8(key)
        .map_err(|_| anyhow::anyhow!("无法安全识别 .env 键"))?
        .trim_start_matches('\u{feff}')
        .trim();
    Ok(key
        .strip_prefix("export")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .map(str::trim)
        .unwrap_or(key))
}
#[cfg(test)]
fn is_locator_line(line: &[u8]) -> bool {
    dotenv_key(line).map_or(true, |key| {
        LOCATORS.iter().any(|known| key.eq_ignore_ascii_case(known))
    })
}
fn scan_dotenv_keys(path: &Path, known: &[&str]) -> Result<BTreeSet<String>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(_) => anyhow::bail!("无法安全检查 OMP 目录覆盖文件：{}", path.display()),
    };
    ensure!(
        meta.is_file() && !meta.file_type().is_symlink() && meta.len() <= MAX_DOTENV,
        "无法安全检查 OMP 目录覆盖文件：{}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "OMP 目录覆盖文件包含重解析点"
        );
    }
    let file = fs::File::open(path)
        .map_err(|_| anyhow::anyhow!("无法安全检查 OMP 目录覆盖文件：{}", path.display()))?;
    let mut reader = BufReader::new(file).take(MAX_DOTENV + 1);
    let mut key = Vec::new();
    let mut skip = false;
    let mut size = 0u64;
    let mut found = BTreeSet::new();
    loop {
        let buffer = reader
            .fill_buf()
            .map_err(|_| anyhow::anyhow!("无法读取 OMP 目录定位项"))?;
        if buffer.is_empty() {
            break;
        }
        let count = buffer.len();
        size += count as u64;
        ensure!(size <= MAX_DOTENV, "OMP 目录覆盖文件超出安全检查限制");
        // Only collect the possible key, skipping values and comments in
        // the stream. No secret value is parsed, stored in a record, or shown.
        for &byte in buffer {
            if byte == b'\n' {
                key.clear();
                skip = false;
                continue;
            }
            if skip {
                continue;
            }
            if key.is_empty() && byte.is_ascii_whitespace() {
                continue;
            }
            if key.is_empty() && byte == b'#' {
                skip = true;
                continue;
            }
            if byte == b'=' {
                let name = dotenv_key(&key)?;
                if let Some(matched) = known.iter().find(|k| name.eq_ignore_ascii_case(k)) {
                    found.insert((*matched).to_owned());
                }
                key.clear();
                skip = true;
                continue;
            }
            ensure!(key.len() < 512, "无法安全确认 .env 目录定位项");
            key.push(byte);
        }
        reader.consume(count);
    }
    Ok(found)
}
fn local_context(project: &Path) -> Result<(PathBuf, BTreeSet<PathBuf>)> {
    let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(home_key)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .context("无法确定 OMP 用户目录")?;
    ensure!(
        home.to_str().is_some(),
        "OMP 用户目录不是 UTF-8，无法可靠匹配运行时"
    );
    let launch = if project.is_dir() {
        project.canonicalize()?
    } else {
        std::env::current_dir()?
    };
    let config = env_text("PI_CONFIG_DIR")?;
    let omp = env_text("OMP_PROFILE")?;
    let pi = env_text("PI_PROFILE")?;
    let custom: Option<OsString> = std::env::var_os("PI_CODING_AGENT_DIR");
    ensure!(
        custom.as_ref().is_none_or(|p| p.to_str().is_some()),
        "OMP agent 目录不是 UTF-8，无法可靠匹配运行时"
    );
    let (root, agent) = resolve(
        &home,
        &launch,
        config.as_deref(),
        omp.as_deref(),
        pi.as_deref(),
        custom.as_deref().map(Path::new),
    )?;
    // OMP's env.ts reads launch project, agent, active config root and HOME .env.
    // Bun can also autoload mode/local dotenv files in the launch directory.
    // Do not source them; if they define a locator, fail closed. Other settings
    // and credential values are neither parsed nor returned.
    let mut paths = BTreeSet::from([
        home.join(".env"),
        root.join(".env"),
        agent.join(".env"),
        launch.join(".env"),
    ]);
    let mut count = 0usize;
    for entry in fs::read_dir(&launch).context("无法检查项目中的 OMP 配置目录覆盖")? {
        let entry = entry?;
        count += 1;
        ensure!(
            count <= 20000,
            "项目根目录条目过多，无法安全检查 .env 目录定位项"
        );
        if entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(".env."))
        {
            paths.insert(entry.path());
            ensure!(paths.len() <= 64, ".env 文件过多，无法安全确认 OMP 目录");
        }
    }
    Ok((agent, paths))
}
fn check_locators(path: &Path, found: &BTreeSet<String>) -> Result<()> {
    ensure!(
        !LOCATORS.iter().any(|k| found.contains(*k)),
        "发现 .env 中的 OMP 目录覆盖：{}。为防止写错配置目录，请将目录定位项移至启动 Studio 的系统环境，再重新打开。",
        path.display()
    );
    Ok(())
}
pub fn agent_dir(project: &Path) -> Result<PathBuf> {
    let (agent, paths) = local_context(project)?;
    for path in paths {
        check_locators(&path, &scan_dotenv_keys(&path, LOCATORS)?)?;
    }
    Ok(agent)
}
/// Marketplace registry resolution additionally depends on the XDG data root
/// and project discovery temporary-directory ceilings. Do not evaluate dotenv
/// files or permit a late runtime locator to redirect a confirmed mutation.
pub fn plugin_location_guard(project: &Path, expected_agent: &Path) -> Result<()> {
    let (agent, paths) = local_context(project)?;
    ensure!(agent == expected_agent, "OMP 配置目录已改变，请重新读取");
    const KEYS: &[&str] = &["XDG_DATA_HOME", "TMPDIR", "TEMP", "TMP"];
    for path in paths {
        ensure!(
            scan_dotenv_keys(&path, KEYS)?.is_empty(),
            "发现 .env 中的插件注册定位项；请使用官方插件管理"
        );
    }
    Ok(())
}
/// Presence only. We deliberately do not parse values from credential-related
/// dotenv entries, nor initiate any broker, vault, or runtime operation.
pub fn auth_env_indicators(project: &Path, expected_agent: &Path) -> Result<(bool, bool)> {
    let (agent, paths) = local_context(project)?;
    ensure!(agent == expected_agent, "OMP 配置目录已改变，请刷新");
    let known: Vec<_> = LOCATORS
        .iter()
        .copied()
        .chain([
            "OMP_AUTH_ENCRYPT",
            "PI_AUTH_ENCRYPT",
            "OMP_AUTH_BROKER_URL",
            "PI_AUTH_BROKER_URL",
        ])
        .collect();
    let mut encrypt = false;
    let mut broker = false;
    for path in paths {
        let found = scan_dotenv_keys(&path, &known)?;
        check_locators(&path, &found)?;
        encrypt |= found.contains("OMP_AUTH_ENCRYPT") || found.contains("PI_AUTH_ENCRYPT");
        broker |= found.contains("OMP_AUTH_BROKER_URL") || found.contains("PI_AUTH_BROKER_URL");
    }
    Ok((encrypt, broker))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_profile_and_override_resolution() {
        let home = if cfg!(windows) {
            PathBuf::from(r"C:\Users\test")
        } else {
            PathBuf::from("/home/test")
        };
        let launch = home.join("project");
        let other = home.join("custom");
        let (_, a) = resolve(&home, &launch, None, None, None, None).unwrap();
        assert_eq!(a, home.join(".omp/agent"));
        let (_, a) = resolve(
            &home,
            &launch,
            Some(".custom"),
            Some("work"),
            Some("legacy"),
            Some(&other),
        )
        .unwrap();
        assert_eq!(a, home.join(".custom/profiles/work/agent"));
        let old = home.join(".omp/profiles/work/agent");
        let (_, a) = resolve(&home, &launch, None, Some(""), Some("work"), Some(&old)).unwrap();
        assert_eq!(a, home.join(".omp/agent"));
        assert!(resolve(&home, &launch, None, None, None, Some(Path::new("local"))).is_err());
        let (_, a) = resolve(&home, &launch, None, None, None, Some(&other)).unwrap();
        assert_eq!(a, other);
        assert!(resolve(&home, &launch, Some("../bad"), None, None, None).is_err());
        assert!(resolve(&home, &launch, None, Some("../bad"), None, None).is_err());
    }
    #[test]
    fn dotenv_guard_checks_key_not_secret_values() {
        assert!(is_locator_line(b"export PI_CODING_AGENT_DIR = ignored"));
        assert!(is_locator_line(b"OMP_PROFILE=work"));
        assert!(is_locator_line(b"PI_CONFIG_DIR=anything"));
        assert!(!is_locator_line(b"API_KEY=PI_CODING_AGENT_DIR"));
        assert!(!is_locator_line(b"# OMP_PROFILE=comment"));
        assert!(!is_locator_line(b"MY_CUSTOM_KEY=anything"));
    }
    #[test]
    fn auth_dotenv_scan_reports_only_key_presence() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join(".env");
        fs::write(&file,"# OMP_AUTH_BROKER_URL=ignored\nFAKE_VALUE=OMP_AUTH_ENCRYPT\nexport OMP_AUTH_ENCRYPT = synthetic\nOMP_AUTH_BROKER_URL=https://example.invalid\n").unwrap();
        let keys = scan_dotenv_keys(&file, &["OMP_AUTH_ENCRYPT", "OMP_AUTH_BROKER_URL"]).unwrap();
        assert_eq!(
            keys,
            BTreeSet::from(["OMP_AUTH_ENCRYPT".into(), "OMP_AUTH_BROKER_URL".into()])
        );
    }
}
