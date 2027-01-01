//! Local-only credential preference posture, NOT credential storage or proof
//! of encryption. Pinned OMP v19.9.2 auth-broker/discover.ts + utils/env.ts.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncryptionPreference {
    Requested,
    Disabled,
    Automatic,
    Unknown,
}
impl EncryptionPreference {
    pub fn label(self) -> &'static str {
        match self {
            Self::Requested => "已请求加密（未验证实际存储）",
            Self::Disabled => "已关闭加密偏好",
            Self::Automatic => "自动 / 沿用 OMP 当前存储模式",
            Self::Unknown => "无法确认有效偏好",
        }
    }
}
#[derive(Clone, Debug)]
pub struct AuthPosture {
    pub preference: EncryptionPreference,
    pub source: &'static str,
    pub config_file: PathBuf,
    pub broker: bool,
    pub broker_uncertain: bool,
    pub can_enable: bool,
}
fn main_config(agent: &Path, create: bool) -> Result<PathBuf> {
    let dir = scope_dir(agent, Path::new(""), Scope::User, create)?;
    let yml = dir.join("config.yml");
    let yaml = dir.join("config.yaml");
    if yml.try_exists()? {
        return Ok(yml);
    }
    if yaml.try_exists()? {
        return Ok(yaml);
    }
    Ok(yml)
}
fn config_snapshot(path: &Path) -> Result<(V, Option<Vec<u8>>)> {
    let old = bytes(path, MAX_CONFIG)?;
    let root = if let Some(raw) = &old {
        let v: V = serde_yaml::from_slice(raw)
            .map_err(|_| anyhow::anyhow!("OMP 主配置 YAML 无效，未读取凭据偏好"))?;
        if v.is_null() { json!({}) } else { v }
    } else {
        json!({})
    };
    ensure!(root.is_object(), "OMP 主配置不是对象");
    Ok((root, old))
}
fn dotted<'a>(root: &'a V, key: &str) -> Option<&'a V> {
    let mut current = root;
    for part in key.split('.') {
        let Some(next) = current.as_object().and_then(|m| m.get(part)) else {
            return root.get(key);
        };
        current = next;
    }
    Some(current)
}
fn env_flag(value: &str) -> bool {
    // Exact truthy values from pinned packages/utils/src/env.ts::parseFlag.
    matches!(
        value,
        "1" | "Y" | "y" | "TRUE" | "true" | "YES" | "yes" | "ON" | "on"
    )
}
fn posture_from(
    root: &V,
    env: Option<&str>,
    dotenv: bool,
) -> (EncryptionPreference, &'static str, bool) {
    let env = env.filter(|v| !v.is_empty());
    if let Some(value) = env {
        return (
            if env_flag(value) {
                EncryptionPreference::Requested
            } else {
                EncryptionPreference::Disabled
            },
            "启动环境 OMP_AUTH_ENCRYPT",
            false,
        );
    }
    if dotenv {
        return (
            EncryptionPreference::Unknown,
            ".env 中存在认证偏好定位项（未读取值）",
            false,
        );
    }
    let (pref, source) = match dotted(root, "auth.encrypt") {
        Some(V::Bool(true)) => (
            EncryptionPreference::Requested,
            "本地 OMP 主配置 auth.encrypt",
        ),
        Some(V::Bool(false)) => (
            EncryptionPreference::Disabled,
            "本地 OMP 主配置 auth.encrypt",
        ),
        Some(_) => (
            EncryptionPreference::Unknown,
            "auth.encrypt 非布尔值，OMP 可能按未设置处理",
        ),
        None => (
            EncryptionPreference::Automatic,
            "没有明确加密偏好（OMP 自动模式）",
        ),
    };
    let writable_shape = root.get("auth").is_none_or(V::is_object);
    (
        pref,
        source,
        pref != EncryptionPreference::Requested && writable_shape,
    )
}
pub fn read_posture(agent: &Path, project: &Path) -> Result<AuthPosture> {
    let config_file = main_config(agent, false)?;
    let (root, _) = config_snapshot(&config_file)?;
    let (dotenv_encrypt, dotenv_broker) = local_config::auth_env_indicators(project, agent)?;
    let raw = std::env::var_os("OMP_AUTH_ENCRYPT").filter(|v| !v.is_empty());
    let (preference, source, can_enable) = if raw.as_ref().is_some_and(|v| v.to_str().is_none()) {
        (
            EncryptionPreference::Unknown,
            "启动环境存在无法安全识别的加密偏好",
            false,
        )
    } else {
        posture_from(&root, raw.as_ref().and_then(|v| v.to_str()), dotenv_encrypt)
    };
    // Report presence only: never display broker URL, token, account, or
    // read the SQLite store / OS keyring. A configured URL may itself be
    // an env/command reference; that is not resolved here.
    let broker = std::env::var_os("OMP_AUTH_BROKER_URL").is_some_and(|v| !v.is_empty())
        || dotted(&root, "auth.broker.url")
            .and_then(V::as_str)
            .is_some_and(|v| !v.trim().is_empty());
    Ok(AuthPosture {
        preference,
        source,
        config_file,
        broker,
        broker_uncertain: dotenv_broker && !broker,
        can_enable,
    })
}
fn request_encryption(root: &mut V) -> Result<()> {
    let has_flat = root.get("auth.encrypt").is_some();
    let has_nested = root.get("auth").is_some();
    ensure!(
        root.get("auth").is_none_or(V::is_object),
        "auth 配置节不是对象，未修改"
    );
    // Official readDottedValue prefers nested spelling. Keep existing legacy
    // flat spelling synchronized if present; do not touch any other auth field.
    if has_flat {
        root["auth.encrypt"] = json!(true);
    }
    if has_nested || !has_flat {
        map_at(root, "auth")?.insert("encrypt".into(), json!(true));
    }
    Ok(())
}
pub fn enable_preference(agent: &Path, project: &Path) -> Result<()> {
    let before = read_posture(agent, project)?;
    ensure!(
        before.can_enable,
        "加密偏好已请求、存在环境覆盖或配置格式不可安全修改，请先刷新"
    );
    let path = main_config(agent, true)?;
    ensure!(path == before.config_file, "OMP 主配置路径已改变，未修改");
    let (mut root, old) = config_snapshot(&path)?;
    // Re-check environment/locator and precedence before writing. This is
    // only a bool preference in OMP's documented main config; no credential
    // import, migration, DB access, keyring access, or process launch.
    let (dotenv_encrypt, _) = local_config::auth_env_indicators(project, agent)?;
    ensure!(
        !dotenv_encrypt && std::env::var_os("OMP_AUTH_ENCRYPT").is_none_or(|v| v.is_empty()),
        "环境覆盖已改变，未修改"
    );
    ensure!(
        posture_from(&root, None, false).2,
        "加密偏好或配置结构已改变，未修改"
    );
    request_encryption(&mut root)?;
    save_config(&path, &root, &old, true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encryption_preference_precedence_and_unknowns() {
        let root = json!({"auth":{"encrypt":false},"auth.encrypt":true});
        assert_eq!(
            posture_from(&root, None, false).0,
            EncryptionPreference::Disabled
        );
        assert_eq!(
            posture_from(&root, Some("YES"), true).0,
            EncryptionPreference::Requested
        );
        assert_eq!(
            posture_from(&root, Some("True"), false).0,
            EncryptionPreference::Disabled
        );
        assert_eq!(
            posture_from(&root, None, true).0,
            EncryptionPreference::Unknown
        );
        assert!(!posture_from(&root, Some("0"), false).2);
        assert!(posture_from(&root, None, false).2);
        assert_eq!(
            posture_from(&json!({}), None, false).0,
            EncryptionPreference::Automatic
        );
        assert_eq!(
            posture_from(&json!({"auth.encrypt":"true"}), None, false).0,
            EncryptionPreference::Unknown
        );
    }
    #[test]
    fn opt_in_only_updates_bool_and_preserves_other_fields() {
        let mut root = json!({"auth":{"encrypt":false,"broker":{"url":"https://example.invalid"}},"auth.encrypt":false,"other":42});
        request_encryption(&mut root).unwrap();
        assert_eq!(root["auth"]["encrypt"], true);
        assert_eq!(root["auth.encrypt"], true);
        assert_eq!(root["auth"]["broker"]["url"], "https://example.invalid");
        assert_eq!(root["other"], 42);
        let mut flat = json!({"auth.encrypt":false});
        request_encryption(&mut flat).unwrap();
        assert_eq!(flat, json!({"auth.encrypt":true}));
        let mut invalid = json!({"auth":"unexpected"});
        assert!(request_encryption(&mut invalid).is_err());
        assert_eq!(invalid, json!({"auth":"unexpected"}));
    }
}
