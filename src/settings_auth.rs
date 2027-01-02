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
/// In-memory review of exactly the local configuration shown to the user.
/// Its private digest does not prove credential encryption. It is never exposed
/// or persisted, and distinguishes a missing file from an existing empty file.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthPreferenceReview {
    agent: PathBuf,
    project: PathBuf,
    path: PathBuf,
    digest: Option<[u8; 32]>,
    broker: bool,
    broker_uncertain: bool,
}
impl std::fmt::Debug for AuthPreferenceReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthPreferenceReview")
            .finish_non_exhaustive()
    }
}
impl AuthPreferenceReview {
    pub fn config_file(&self) -> &Path {
        &self.path
    }

    fn matches_snapshot(&self, path: &Path, old: &Option<Vec<u8>>) -> bool {
        self.path == path && self.digest == config_digest(old)
    }
}
fn config_digest(old: &Option<Vec<u8>>) -> Option<[u8; 32]> {
    old.as_ref().map(|raw| Sha256::digest(raw).into())
}
#[derive(Clone, Debug)]
pub struct AuthPosture {
    pub preference: EncryptionPreference,
    pub source: &'static str,
    pub config_file: PathBuf,
    pub broker: bool,
    pub broker_uncertain: bool,
    pub can_enable: bool,
    review: AuthPreferenceReview,
}
impl AuthPosture {
    pub fn review(&self) -> Option<AuthPreferenceReview> {
        self.can_enable.then(|| self.review.clone())
    }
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
fn broker_posture(root: &V, dotenv_broker: bool) -> (bool, bool) {
    let broker = std::env::var_os("OMP_AUTH_BROKER_URL").is_some_and(|v| !v.is_empty())
        || dotted(root, "auth.broker.url")
            .and_then(V::as_str)
            .is_some_and(|v| !v.trim().is_empty());
    (broker, dotenv_broker && !broker)
}
pub fn read_posture(agent: &Path, project: &Path) -> Result<AuthPosture> {
    let config_file = main_config(agent, false)?;
    let (root, old) = config_snapshot(&config_file)?;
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
    let (broker, broker_uncertain) = broker_posture(&root, dotenv_broker);
    let review = AuthPreferenceReview {
        agent: agent.to_path_buf(),
        project: project.to_path_buf(),
        path: config_file.clone(),
        digest: config_digest(&old),
        broker,
        broker_uncertain,
    };
    Ok(AuthPosture {
        preference,
        source,
        config_file,
        broker,
        broker_uncertain,
        can_enable,
        review,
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
fn save_reviewed_preference(
    path: &Path,
    mut root: V,
    old: Option<Vec<u8>>,
    reviewed: &AuthPreferenceReview,
) -> Result<()> {
    ensure!(
        reviewed.matches_snapshot(path, &old),
        "OMP 主配置在审核后已改变，未修改"
    );
    request_encryption(&mut root)?;
    save_config(path, &root, &old, true)
}
pub fn enable_preference(
    agent: &Path,
    project: &Path,
    reviewed: &AuthPreferenceReview,
) -> Result<()> {
    let before = read_posture(agent, project)?;
    ensure!(
        before.review().as_ref() == Some(reviewed),
        "OMP 主配置、项目、凭据服务状态或有效偏好已改变，请刷新并重新审核"
    );
    let path = main_config(agent, true)?;
    let (root, old) = config_snapshot(&path)?;
    ensure!(
        reviewed.matches_snapshot(&path, &old),
        "OMP 主配置在审核后已改变，未修改"
    );
    // Re-check environment/locator and precedence before writing. This is
    // only a bool preference in OMP's documented main config; no credential
    // import, migration, DB access, keyring access, or process launch.
    let (dotenv_encrypt, dotenv_broker) = local_config::auth_env_indicators(project, agent)?;
    ensure!(
        !dotenv_encrypt && std::env::var_os("OMP_AUTH_ENCRYPT").is_none_or(|v| v.is_empty()),
        "环境覆盖已改变，未修改"
    );
    ensure!(
        broker_posture(&root, dotenv_broker) == (reviewed.broker, reviewed.broker_uncertain),
        "凭据服务存在状态已改变，请重新审核"
    );
    ensure!(
        posture_from(&root, None, false).2,
        "加密偏好或配置结构已改变，未修改"
    );
    save_reviewed_preference(&path, root, old, reviewed)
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
    fn reviewed_preference_rejects_content_path_and_creation_changes() {
        let temp = tempfile::tempdir().unwrap();
        let agent = temp.path().join("agent");
        let project = temp.path().join("project");
        fs::create_dir(&agent).unwrap();
        fs::create_dir(&project).unwrap();
        let path = agent.join("config.yml");
        fs::write(&path, b"auth:\n  encrypt: false\nother: before\n").unwrap();
        let (_, old) = config_snapshot(&path).unwrap();
        let reviewed = AuthPreferenceReview {
            agent: agent.clone(),
            project,
            path: path.clone(),
            digest: config_digest(&old),
            broker: false,
            broker_uncertain: false,
        };
        assert!(reviewed.matches_snapshot(&path, &old));
        // Even an unrelated setting or comment changed since review prevents
        // a stale confirmation from reserializing the newly changed file.
        fs::write(&path, b"auth:\n  encrypt: false\nother: after\n").unwrap();
        let (changed_root, changed) = config_snapshot(&path).unwrap();
        assert!(!reviewed.matches_snapshot(&path, &changed));
        assert!(
            save_reviewed_preference(&path, changed_root.clone(), changed.clone(), &reviewed)
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), changed.clone().unwrap());
        let fresh = AuthPreferenceReview {
            digest: config_digest(&changed),
            ..reviewed.clone()
        };
        save_reviewed_preference(&path, changed_root, changed, &fresh).unwrap();
        let (after, _) = config_snapshot(&path).unwrap();
        assert_eq!(after["auth"]["encrypt"], true);
        assert_eq!(after["other"], "after");
        assert!(!reviewed.matches_snapshot(&agent.join("config.yaml"), &old));
        // Deletion and creation are distinct even for a byte-empty file.
        fs::remove_file(&path).unwrap();
        let (_, missing) = config_snapshot(&path).unwrap();
        assert!(!reviewed.matches_snapshot(&path, &missing));
        let absent = AuthPreferenceReview {
            digest: None,
            ..reviewed
        };
        assert!(absent.matches_snapshot(&path, &missing));
        fs::write(&path, b"").unwrap();
        let (_, empty) = config_snapshot(&path).unwrap();
        assert!(!absent.matches_snapshot(&path, &empty));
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
