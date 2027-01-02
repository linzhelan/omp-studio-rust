//! Native OMP configuration, not a shadow settings database.
//! References: oh-my-pi v19.9.2 docs/models.md, docs/skills.md and
//! site/src/docs/pages/customize/mcp.mdx. Never read auth exports or persist keys.
use crate::{data, rpc};
use anyhow::{Context, Result, bail, ensure};
#[path = "settings_model_catalog.rs"]
mod model_catalog;
pub use model_catalog::ModelRow;
use serde::Deserialize;
use sha2::{Digest, Sha256};
#[path = "settings_auth.rs"]
mod auth_posture;
#[path = "settings_local.rs"]
mod local_config;
#[path = "settings_plugins.rs"]
mod plugin_catalog;
pub use auth_posture::{
    AuthPosture, AuthPreferenceReview, EncryptionPreference, enable_preference,
};
pub use plugin_catalog::{
    PluginKind, PluginRow, PluginScope, PluginState, installed_plugins, toggle_installed_plugin,
};
#[path = "settings_skill.rs"]
mod skill_update;
use serde_json::{Map, Value as V, json};
pub use skill_update::{
    PreparedSkillUpdate, SkillProvenance, apply_skill_update, prepare_skill_restore,
    prepare_skill_update,
};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MAX_CONFIG: u64 = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_SKILL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SKILL_FILES: usize = 2000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    User,
    Project,
}
impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "全局",
            Self::Project => "当前项目",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Auth {
    #[default]
    Env,
    None,
    Retain,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transport {
    #[default]
    Stdio,
    Http,
    Sse,
}
impl Transport {
    pub fn value(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "http",
            Self::Sse => "sse",
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct ConfigModel {
    pub id: String,
    pub name: String,
    pub context: u64,
    pub output: u64,
    pub reasoning: bool,
    pub images: bool,
    /// Exact original JSON model entry digest for stale edit/delete protection.
    pub fingerprint: [u8; 32],
    pub declared_input: Option<Vec<String>>,
    pub chat_kind: bool,
}
#[derive(Clone, Debug)]
pub struct ProviderRow {
    pub id: String,
    pub url: String,
    pub api: String,
    pub discovery: bool,
    pub models: Vec<ConfigModel>,
    manual_definition_count: Option<usize>,
    /// Full provider-entry revision, held in memory only; never show auth.
    fingerprint: [u8; 32],
}
impl ProviderRow {
    pub(crate) fn model_count_label(&self) -> String {
        match self.manual_definition_count {
            Some(total) => format!("{total} 项手动模型定义（{} 项可识别）", self.models.len()),
            None => "手动模型字段格式未识别，无法准确计数".into(),
        }
    }
    pub(crate) fn same_revision(&self, other: &Self) -> bool {
        self.id == other.id && self.fingerprint == other.fingerprint
    }
}
#[derive(Clone)]
pub struct ProviderGuard {
    stamp: ModelStamp,
    fingerprint: Option<[u8; 32]>,
}
impl ProviderGuard {
    pub(crate) fn new(stamp: &ModelStamp, selected: Option<&ProviderRow>) -> Self {
        Self {
            stamp: stamp.clone(),
            fingerprint: selected.map(|p| p.fingerprint),
        }
    }
}

#[derive(Clone, Debug)]
pub struct McpRow {
    pub name: String,
    pub scope: Scope,
    pub transport: Transport,
    pub target: String,
    pub enabled: bool,
    pub note: String,
    fingerprint: [u8; 32],
    source_path: PathBuf,
    override_path: PathBuf,
    has_args: bool,
    has_auth_fields: bool,
}
impl McpRow {
    pub(crate) fn diagnostic_stamp(&self) -> [u8; 32] {
        self.fingerprint
    }
    pub(crate) fn same_revision(&self, other: &Self) -> bool {
        self.name == other.name
            && self.scope == other.scope
            && self.source_path == other.source_path
            && self.override_path == other.override_path
            && self.fingerprint == other.fingerprint
    }
    pub(crate) fn hidden_fields_label(&self) -> &'static str {
        match (self.has_args, self.has_auth_fields) {
            (true, true) => "含参数及认证/环境配置（内容隐藏）",
            (true, false) => "含参数（内容隐藏）",
            (false, true) => "含认证/环境配置（内容隐藏）",
            (false, false) => "未声明常见参数或认证字段；不代表无需凭据",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpMutation {
    Enable,
    Disable,
    Delete,
}
impl McpMutation {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Enable => "启用配置",
            Self::Disable => "关闭配置",
            Self::Delete => "删除定义",
        }
    }
}
#[derive(Clone, Debug)]
pub struct SkillRow {
    /// Folder identity used for moves, receipts and backups (not the native command name).
    pub name: String,
    pub command_name: String,
    pub description: String,
    pub frontmatter_enabled: bool,
    pub validation_error: Option<String>,
    pub file: PathBuf,
    pub source: String,
    pub native: Option<Scope>,
    pub enabled: bool,
    pub provenance: Option<SkillProvenance>,
}
#[derive(Clone)]
pub struct SkillPreview {
    pub row: SkillRow,
    pub original: String,
}

#[derive(Default)]
pub struct Inventory {
    pub agent: PathBuf,
    pub online_catalog: bool,
    pub auth_posture: Option<AuthPosture>,
    pub project: PathBuf,
    pub runtime: String,
    pub models: Vec<ModelRow>,
    pub models_stamp: Option<ModelStamp>,
    pub providers: Vec<ProviderRow>,
    pub mcps: Vec<McpRow>,
    pub skills: Vec<SkillRow>,
    pub warnings: Vec<String>,
}

fn text(v: &V) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// A bounded subprocess without a shell; stdout is never copied to an error or log.
fn drain(mut reader: impl Read) -> std::io::Result<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut buf = [0; 8192];
    loop {
        let count = reader.read(&mut buf)?;
        if count == 0 {
            break;
        }
        let copy = count.min(MAX_OUTPUT.saturating_sub(out.len()));
        out.extend_from_slice(&buf[..copy]);
        truncated |= copy != count;
    }
    Ok((out, truncated))
}
fn command_output_with_diagnostics(
    mut command: Command,
    duration: Duration,
    observe_stderr: bool,
) -> Result<(String, bool)> {
    let mut child = command
        .stdin(Stdio::null())
        .stderr(if observe_stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .spawn()
        .context("无法启动外部程序")?;
    let mut stdout = child.stdout.take().context("无法读取程序输出")?;
    let warn_rx = if observe_stderr {
        let mut stderr = child.stderr.take().context("无法读取诊断状态")?;
        let (warn_tx, warn_rx) = std::sync::mpsc::channel();
        // Only diagnostic presence; never retain or display provider stderr.
        thread::spawn(move || {
            let mut seen = false;
            let mut buffer = [0u8; 4096];
            loop {
                match stderr.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => seen |= buffer[..n].iter().any(|b| !b.is_ascii_whitespace()),
                    Err(_) => {
                        seen = true;
                        break;
                    }
                }
            }
            let _ = warn_tx.send(seen);
        });
        Some(warn_rx)
    } else {
        None
    };
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(drain(&mut stdout));
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err.into());
            }
        }
        if started.elapsed() >= duration {
            let _ = child.kill();
            let _ = child.wait();
            bail!("外部程序运行超时，请在 OMP 终端查看诊断");
        }
        thread::sleep(Duration::from_millis(50));
    };
    ensure!(
        status.success(),
        "外部程序未成功完成（{}），请在终端查看诊断",
        status
    );
    let (bytes, truncated) = rx
        .recv_timeout(Duration::from_secs(2))
        .context("程序输出未关闭")??;
    ensure!(!truncated, "程序输出超过 8 MiB，请缩小查询范围");
    let output = String::from_utf8(bytes).context("程序输出不是 UTF-8")?;
    let has_diagnostics =
        warn_rx.is_some_and(|rx| rx.recv_timeout(Duration::from_secs(2)).unwrap_or(true));
    Ok((output, has_diagnostics))
}
fn command_output(command: Command, duration: Duration) -> Result<String> {
    command_output_with_diagnostics(command, duration, false).map(|(out, _)| out)
}
fn omp(runtime: &str, project: &Path, args: &[&str], seconds: u64) -> Result<(String, bool)> {
    let mut command = rpc::command(rpc::resolve_binary(runtime)?);
    command.args(args);
    if project.is_dir() {
        command.current_dir(project);
    }
    command_output_with_diagnostics(command, Duration::from_secs(seconds), true)
}

fn known_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && !name.starts_with('.')
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        && name != "."
        && name != ".."
        && !name.ends_with('.')
        && !matches!(
            name.split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase()
                .as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}
fn name_ok(name: &str) -> Result<()> {
    ensure!(
        known_name(name),
        "名称需为 1–80 位英文、数字、短横线、下划线或点，且不能是保留文件名"
    );
    Ok(())
}
fn env_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(c) if c.is_ascii_alphabetic() || c == b'_')
        && bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && name.len() <= 128
}
fn safe_url(value: &str) -> bool {
    if value.is_empty()
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
        || value.contains(['@', '?', '#', '\\'])
    {
        return false;
    }
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty() {
        return false;
    }
    let host = if authority.starts_with('[') {
        authority
            .split_once(']')
            .map(|(a, _)| a)
            .unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    !host.is_empty()
        && (scheme == "https"
            || (scheme == "http" && matches!(host, "localhost" | "127.0.0.1" | "[::1")))
}
fn sanitized_url(v: &V) -> String {
    let s = v.as_str().unwrap_or_default();
    if safe_url(s) { s.into() } else { String::new() }
}

/// Offline profile path is resolved locally from the pinned OMP rules.
/// Never start OMP just to inspect native config.
pub fn agent_dir(project: &Path) -> Result<PathBuf> {
    local_config::agent_dir(project)
}
fn plain_dir(dir: &Path, create: bool) -> Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => ensure!(
            meta.is_dir() && !meta.file_type().is_symlink(),
            "不支持符号链接配置目录"
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => {
            fs::create_dir_all(dir)?;
            let m = fs::symlink_metadata(dir)?;
            ensure!(
                m.is_dir() && !m.file_type().is_symlink(),
                "配置目录不是普通目录"
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
fn scope_dir(agent: &Path, project: &Path, scope: Scope, create: bool) -> Result<PathBuf> {
    let dir = match scope {
        Scope::User => {
            ensure!(agent.is_absolute(), "请先读取 OMP 配置目录");
            agent.to_path_buf()
        }
        Scope::Project => {
            ensure!(project.is_dir(), "请先打开项目");
            project.canonicalize()?.join(".omp")
        }
    };
    plain_dir(&dir, create)?;
    Ok(dir)
}
fn bytes(path: &Path, max: u64) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_file() && !meta.file_type().is_symlink(),
        "仅支持普通文件，不读取符号链接"
    );
    ensure!(meta.len() <= max, "文件超过安全读取限制");
    let mut out = Vec::new();
    fs::File::open(path)?.take(max + 1).read_to_end(&mut out)?;
    ensure!(out.len() as u64 <= max, "文件超过安全读取限制");
    Ok(Some(out))
}
fn model_path(agent: &Path, create: bool) -> Result<PathBuf> {
    let d = scope_dir(agent, Path::new(""), Scope::User, create)?;
    let yml = d.join("models.yml");
    let yaml = d.join("models.yaml");
    if yml.try_exists()? {
        return Ok(yml);
    }
    if yaml.try_exists()? {
        return Ok(yaml);
    }
    ensure!(
        !d.join("models.json").try_exists()?,
        "旧版 models.json 尚未迁移，请先在 OMP 中载入模型列表"
    );
    Ok(yml)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelStamp {
    path: PathBuf,
    digest: Option<[u8; 32]>,
}
pub fn model_stamp(agent: &Path) -> Result<ModelStamp> {
    let path = model_path(agent, false)?;
    let digest = bytes(&path, MAX_CONFIG)?.map(|raw| Sha256::digest(raw).into());
    Ok(ModelStamp { path, digest })
}
fn read_config(path: &Path, yaml: bool) -> Result<(V, Option<Vec<u8>>)> {
    let old = bytes(path, MAX_CONFIG)?;
    let value = match old.as_ref() {
        None => json!({}),
        Some(b) if yaml => {
            let v: V = serde_yaml::from_slice(b)
                .map_err(|_| anyhow::anyhow!("YAML 配置无效，未覆盖原文件"))?;
            v
        }
        Some(b) => serde_json::from_slice::<V>(b)
            .map_err(|_| anyhow::anyhow!("JSON 配置无效，未覆盖原文件"))?,
    };
    ensure!(value.is_object(), "配置必须是对象，未覆盖原文件");
    Ok((value, old))
}
fn map_at<'a>(root: &'a mut V, key: &str) -> Result<&'a mut Map<String, V>> {
    root.as_object_mut()
        .context("配置必须是对象")?
        .entry(key.to_owned())
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("配置节不是对象")
}
fn save_config(path: &Path, root: &V, old: &Option<Vec<u8>>, yaml: bool) -> Result<()> {
    ensure!(
        bytes(path, MAX_CONFIG)? == *old,
        "配置已被另一程序修改，请刷新后重试"
    );
    let content = if yaml {
        serde_yaml::to_string(root)
            .context("无法序列化 YAML")?
            .into_bytes()
    } else {
        let mut v = serde_json::to_vec_pretty(root)?;
        v.push(b'\n');
        v
    };
    ensure!(content.len() as u64 <= MAX_CONFIG, "配置超过安全存储限制");
    data::atomic(path, &content)
}

fn model_fingerprint(value: &V) -> [u8; 32] {
    let encoded = zeroize::Zeroizing::new(value.to_string());
    Sha256::digest(encoded.as_bytes()).into()
}
fn provider_rows(agent: &Path) -> Result<Vec<ProviderRow>> {
    let (data, _) = read_config(&model_path(agent, false)?, true)?;
    let mut list = Vec::new();
    if let Some(map) = data["providers"].as_object() {
        for (id, value) in map {
            if !value.is_object() {
                continue;
            }
            let models = value["models"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| {
                    Some(ConfigModel {
                        id: m["id"].as_str()?.to_owned(),
                        name: text(&m["name"]),
                        context: m["contextWindow"].as_u64().unwrap_or_default(),
                        output: m["maxTokens"].as_u64().unwrap_or_default(),
                        reasoning: m["reasoning"].as_bool().unwrap_or(false),
                        images: m["input"]
                            .as_array()
                            .is_some_and(|r| r.iter().any(|x| x.as_str() == Some("image"))),
                        fingerprint: model_fingerprint(m),
                        declared_input: model_catalog::declared_input(&m["input"]),
                        chat_kind: m["kind"].is_null() || m["kind"] == "chat",
                    })
                })
                .collect();
            list.push(ProviderRow {
                id: id.clone(),
                url: sanitized_url(&value["baseUrl"]),
                api: text(&value["api"]),
                discovery: value["discovery"].is_object(),
                models,
                manual_definition_count: match value.get("models") {
                    None | Some(V::Null) => Some(0),
                    Some(V::Array(rows)) => Some(rows.len()),
                    _ => None,
                },
                fingerprint: model_fingerprint(value),
            });
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(list)
}
pub struct ProviderEdit {
    pub id: String,
    pub url: String,
    pub api: String,
    pub model: String,
    pub label: String,
    pub context: String,
    pub output: String,
    pub reasoning: bool,
    pub images: bool,
    pub env: String,
    pub auth: Auth,
    pub discovery: bool,
    pub ollama: bool,
    pub editing: Option<String>,
    /// Some only when the user selected an existing manual model row.
    pub expected_model: Option<ConfigModel>,
}
pub(crate) fn validate_provider_edit(edit: &ProviderEdit) -> Result<()> {
    name_ok(&edit.id)?;
    ensure!(
        safe_url(&edit.url),
        "Base URL 必须为 HTTPS 或本地 HTTP，不能含凭据、查询串"
    );
    ensure!(
        matches!(
            edit.api.as_str(),
            "openai-completions"
                | "openai-responses"
                | "anthropic-messages"
                | "google-generative-ai"
        ),
        "请选择 OMP 支持的 API 类型"
    );
    ensure!(
        edit.model.is_empty() || model_catalog::valid_model_id(&edit.model),
        "模型 ID 不能包含空白或控制字符"
    );
    if let Some(expected) = &edit.expected_model {
        ensure!(
            edit.editing.as_deref() == Some(edit.id.as_str()) && expected.id == edit.model,
            "编辑已有模型时不可重命名模型 ID 或切换服务商；要新增模型请重新选择添加"
        );
    }
    if edit.auth == Auth::Env {
        ensure!(
            env_name(&edit.env),
            "API Key 字段只接受环境变量名称，不能填密钥"
        );
    }
    Ok(())
}
fn check_provider_guard(
    path: &Path,
    old: &Option<Vec<u8>>,
    root: &V,
    id: &str,
    guard: &ProviderGuard,
) -> Result<()> {
    // Bind the exact verified file/path and reviewed complete provider entry
    // to the mutation. We never display or persist this in-memory digest.
    ensure!(
        guard.stamp.path == path
            && guard.stamp.digest == old.as_ref().map(|raw| Sha256::digest(raw).into()),
        "模型配置已被修改或配置文件已改变，请刷新并重新审核服务商"
    );
    let actual = root
        .get("providers")
        .and_then(V::as_object)
        .and_then(|map| map.get(id));
    ensure!(
        actual.map(model_fingerprint) == guard.fingerprint,
        "服务商已改变，请刷新并重新审核"
    );
    Ok(())
}
pub fn save_provider(agent: &Path, edit: ProviderEdit, guard: &ProviderGuard) -> Result<()> {
    validate_provider_edit(&edit)?;
    let path = model_path(agent, true)?;
    let (mut root, old) = read_config(&path, true)?;
    check_provider_guard(&path, &old, &root, &edit.id, guard)?;
    ensure!(
        edit.editing.is_some() == guard.fingerprint.is_some(),
        "服务商审核状态不匹配，请重新选择编辑或新增"
    );
    let providers = map_at(&mut root, "providers")?;
    let exists = providers.contains_key(&edit.id);
    // Built-in provider IDs can reuse native OAuth credentials. A newly configured custom
    // endpoint must not shadow any native identity (presets use my-* IDs).
    const RESERVED: &[&str] = &[
        "openai",
        "anthropic",
        "google",
        "gemini",
        "deepseek",
        "openrouter",
        "openai-codex",
        "google-gemini-cli",
        "google-antigravity",
        "github-copilot",
        "azure-openai",
        "amazon-bedrock",
        "mistral",
        "xai",
        "groq",
        "cerebras",
        "huggingface",
        "ollama",
        "vercel-ai-gateway",
        "together",
        "opencode",
        "kimi",
        "moonshot",
        "minimax",
        "zai",
    ];
    ensure!(
        exists || !RESERVED.contains(&edit.id.to_ascii_lowercase().as_str()),
        "该 ID 属于运行时内置服务商，请使用独立 ID，例如 my-openai"
    );
    ensure!(
        !exists || edit.editing.as_deref() == Some(edit.id.as_str()),
        "该服务商已存在，请从已配置列表选择编辑"
    );
    let mut provider = providers
        .get(&edit.id)
        .cloned()
        .unwrap_or_else(|| json!({}));
    let config = provider.as_object_mut().context("旧配置格式不支持")?;
    ensure!(
        !edit.model.is_empty()
            || edit.discovery
            || (exists
                && config
                    .get("models")
                    .and_then(V::as_array)
                    .is_some_and(|rows| !rows.is_empty())),
        "新服务商需填写模型 ID，或启用原生模型发现；已有手动模型可仅编辑服务商参数"
    );
    let changed_url =
        exists && config.get("baseUrl").and_then(V::as_str) != Some(edit.url.as_str());
    let changed_api = exists && config.get("api").and_then(V::as_str) != Some(edit.api.as_str());
    if changed_url || changed_api {
        ensure!(
            !RESERVED.contains(&edit.id.to_ascii_lowercase().as_str()),
            "内置服务商不可重定向，请新建独立 ID"
        );
        ensure!(
            edit.auth != Auth::Retain,
            "更改服务地址时需重新指定认证方式"
        );
        ensure!(
            !config.contains_key("headers")
                && !config.contains_key("modelOverrides")
                && !config
                    .get("discovery")
                    .is_some_and(|d| d.get("headers").is_some())
                && !config
                    .get("models")
                    .and_then(V::as_array)
                    .is_some_and(|rows| rows.iter().any(|m| m.get("headers").is_some())),
            "旧服务商包含额外头部或模型覆盖，请新建服务商，避免转发旧凭据"
        );
    }
    config.insert("baseUrl".into(), json!(edit.url));
    config.insert("api".into(), json!(edit.api));
    match edit.auth {
        Auth::Env => {
            ensure!(
                env_name(&edit.env),
                "API Key 字段只接受环境变量名称，不能填密钥"
            );
            ensure!(
                std::env::var_os(&edit.env).is_some_and(|v| !v.is_empty()),
                "环境变量尚未设置。请设置后重启 Studio，或通过 OMP 登录"
            );
            config.insert("apiKey".into(), json!(edit.env));
            config.insert("auth".into(), json!("apiKey"));
        }
        Auth::None => {
            config.remove("apiKey");
            config.insert("auth".into(), json!("none"));
            config.remove("authHeader");
        }
        Auth::Retain => ensure!(exists, "新服务商请选择认证方式"),
    }
    if edit.discovery {
        ensure!(
            edit.api == "openai-completions" || edit.api == "openai-responses",
            "此处自动发现仅适用于 OpenAI 兼容端点/Ollama"
        );
        let d = if edit.ollama {
            "ollama"
        } else {
            "openai-models-list"
        };
        let entry = config.entry("discovery").or_insert_with(|| json!({}));
        let obj = entry.as_object_mut().context("已有 discovery 格式不支持")?;
        if changed_url || changed_api || !exists || obj.get("type").is_none() {
            obj.insert("type".into(), json!(d));
        }
    } else {
        config.remove("discovery");
    }
    if !edit.model.is_empty() {
        // Official OMP model definitions make both limits optional. Do
        // not invent a context/output budget; blank explicitly removes
        // the override and the native model registry resolves its defaults.
        let limit = |text: &str| -> Result<Option<u64>> {
            if text.is_empty() {
                return Ok(None);
            }
            let value = text.parse::<u64>().context("Token 上限不是整数")?;
            ensure!((1..=10_000_000).contains(&value), "Token 上限超出有效范围");
            Ok(Some(value))
        };
        let context = limit(&edit.context)?;
        let output = limit(&edit.output)?;
        ensure!(
            context.zip(output).is_none_or(|(c, o)| o <= c),
            "输出上限不能大于填写的上下文长度"
        );
        let rows = config
            .entry("models")
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .context("已有模型列表格式不支持")?;
        let matching: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, m)| m["id"].as_str() == Some(edit.model.as_str()))
            .map(|(i, _)| i)
            .collect();
        ensure!(
            matching.len() <= 1,
            "配置中存在重复模型 ID，请在 OMP 原生配置修复"
        );
        let old_model = matching.first().copied();
        if let Some(expected) = &edit.expected_model {
            let i = old_model.context("选中的原生模型已不存在，请刷新")?;
            ensure!(
                model_fingerprint(&rows[i]) == expected.fingerprint,
                "原生模型已被其他操作修改，请重新选择后编辑"
            );
        } else {
            ensure!(
                old_model.is_none(),
                "此模型已经存在，请在已写入列表选择编辑模型"
            );
        }
        let mut model = old_model
            .map(|i| rows[i].clone())
            .unwrap_or_else(|| json!({}));
        let object = model.as_object_mut().context("已有模型格式不支持")?;
        object.insert("id".into(), json!(edit.model));
        object.insert(
            "name".into(),
            json!(if edit.label.is_empty() {
                edit.model
            } else {
                edit.label
            }),
        );
        for (field, value) in [("contextWindow", context), ("maxTokens", output)] {
            if let Some(n) = value {
                object.insert(field.into(), json!(n));
            } else {
                object.remove(field);
            }
        }
        object.insert("reasoning".into(), json!(edit.reasoning));
        // The toggle edits only the image capability, preserving native
        // modalities the simplified GUI does not understand (audio/video).
        if let Some(old_input) = object.get_mut("input") {
            let array = old_input
                .as_array_mut()
                .context("原生 input 不是数组，请先修复配置")?;
            if !edit.images {
                array.retain(|mode| mode != "image");
            } else if !array.iter().any(|mode| mode == "image") {
                array.push(json!("image"));
            }
            ensure!(!array.is_empty(), "模型 input 不能为空；请审核原生配置");
        } else if edit.images || old_model.is_none() {
            object.insert(
                "input".into(),
                if edit.images {
                    json!(["text", "image"])
                } else {
                    json!(["text"])
                },
            );
        }
        if let Some(i) = old_model {
            rows[i] = model;
        } else {
            rows.push(model);
        }
    }
    providers.insert(edit.id, provider);
    save_config(&path, &root, &old, true)
}
/// Remove only the exact selected manual model definition. Keep provider,
/// credentials, discovery and overrides untouched, even for its last model.
pub fn delete_model(agent: &Path, provider: &str, selected: &ConfigModel) -> Result<()> {
    name_ok(provider)?;
    ensure!(model_catalog::valid_model_id(&selected.id), "无效的模型 ID");
    let path = model_path(agent, false)?;
    let (mut root, old) = read_config(&path, true)?;
    let providers = map_at(&mut root, "providers")?;
    let provider_config = providers
        .get_mut(provider)
        .context("服务商已不存在，请刷新")?;
    let rows = provider_config
        .get_mut("models")
        .and_then(V::as_array_mut)
        .context("手动模型列表不存在")?;
    let found: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, m)| m["id"] == selected.id)
        .map(|(i, _)| i)
        .collect();
    ensure!(found.len() == 1, "模型已不存在或配置中有重复 ID，请刷新");
    let i = found[0];
    ensure!(
        model_fingerprint(&rows[i]) == selected.fingerprint,
        "模型配置已变更，请重新确认删除"
    );
    rows.remove(i);
    save_config(&path, &root, &old, true)
}

pub fn delete_provider(agent: &Path, id: &str, guard: &ProviderGuard) -> Result<()> {
    name_ok(id)?;
    ensure!(guard.fingerprint.is_some(), "请先审核已有服务商");
    let path = model_path(agent, false)?;
    let (mut root, old) = read_config(&path, true)?;
    check_provider_guard(&path, &old, &root, id, guard)?;
    ensure!(
        map_at(&mut root, "providers")?.remove(id).is_some(),
        "服务商已不存在"
    );
    save_config(&path, &root, &old, true)
}

fn mcp_path(agent: &Path, project: &Path, scope: Scope, create: bool) -> Result<PathBuf> {
    // OMP's own getMCPConfigPath uses mcp.json in these two scopes.
    // Don't conflate portable .mcp.json/other clients' files with native config.
    Ok(scope_dir(agent, project, scope, create)?.join("mcp.json"))
}
fn override_contains(root: &V, list: &str, name: &str) -> bool {
    root[list]
        .as_array()
        .is_some_and(|rows| rows.iter().any(|v| v.as_str() == Some(name)))
}
fn remove_override(root: &mut V, list: &str, name: &str) -> Result<()> {
    if let Some(value) = root.get_mut(list) {
        value
            .as_array_mut()
            .context("全局 MCP 覆盖列表格式不支持")?
            .retain(|v| v.as_str() != Some(name));
    }
    Ok(())
}
fn mcp_fingerprint(value: &V, blocked: bool, forced: bool) -> [u8; 32] {
    // In-memory only. Include relevant effective user overrides so a result
    // cannot be presented for a changed enablement policy even when the
    // selected JSON entry and effective enabled boolean are unchanged.
    let mut digest = Sha256::new();
    digest.update([u8::from(blocked), u8::from(forced)]);
    let encoded = zeroize::Zeroizing::new(value.to_string());
    digest.update(encoded.as_bytes());
    digest.finalize().into()
}
fn read_override_policy(root: &V, name: &str) -> Result<(bool, bool)> {
    for list in ["disabledServers", "enabledServers"] {
        if let Some(value) = root.get(list) {
            ensure!(
                value
                    .as_array()
                    .is_some_and(|rows| rows.iter().all(V::is_string)),
                "全局 MCP 覆盖列表格式不支持"
            );
        }
    }
    Ok((
        override_contains(root, "disabledServers", name),
        override_contains(root, "enabledServers", name),
    ))
}
fn mcp_rows(agent: &Path, project: &Path, scope: Scope) -> Result<Vec<McpRow>> {
    let source_path = mcp_path(agent, project, scope, false)?;
    let override_path = mcp_path(agent, project, Scope::User, false)?;
    let (root, _) = read_config(&source_path, false)?;
    let user = if scope == Scope::User {
        root.clone()
    } else {
        read_config(&override_path, false)?.0
    };
    let mut rows = Vec::new();
    if let Some(map) = root["mcpServers"].as_object() {
        for (name, v) in map {
            let transport = match v["type"].as_str().or_else(|| v["transport"].as_str()) {
                Some("sse") => Transport::Sse,
                Some("http") => Transport::Http,
                _ if v["url"].is_string() => Transport::Http,
                _ => Transport::Stdio,
            };
            let target = if transport == Transport::Stdio {
                text(&v["command"])
            } else {
                sanitized_url(&v["url"])
            };
            let (blocked, forced) = read_override_policy(&user, name)?;
            let configured = v["enabled"].as_bool().unwrap_or(true);
            let note = if blocked {
                "全局禁用列表覆盖"
            } else if forced && !configured {
                "全局强制启用列表覆盖"
            } else {
                ""
            };
            rows.push(McpRow {
                name: name.clone(),
                scope,
                transport,
                target,
                enabled: !blocked && (configured || forced),
                note: note.into(),
                fingerprint: mcp_fingerprint(v, blocked, forced),
                source_path: source_path.clone(),
                override_path: override_path.clone(),
                has_args: v.get("args").is_some(),
                has_auth_fields: [
                    "env",
                    "headers",
                    "auth",
                    "oauth",
                    "envPolicy",
                    "envLiteralKeys",
                    "headerPolicy",
                ]
                .iter()
                .any(|k| v.get(k).is_some()),
            });
        }
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(rows)
}
/// Re-read the exact selected native row before a live test. Refuse stale,
/// disabled, malformed or secret-bearing URLs rather than contact a different
/// effective service. The RPC preflight separately checks OMP's chosen scope.
pub fn verify_mcp_test(agent: &Path, project: &Path, selected: &McpRow) -> Result<()> {
    name_ok(&selected.name)?;
    let row = mcp_rows(agent, project, selected.scope)?
        .into_iter()
        .find(|r| r.name == selected.name)
        .context("服务已不存在")?;
    ensure!(
        row.enabled && selected.enabled && row.same_revision(selected),
        "服务配置已改变或未启用，请刷新审核"
    );
    let (root, _) = read_config(&mcp_path(agent, project, selected.scope, false)?, false)?;
    validate_mcp_target(&root["mcpServers"][&selected.name])
}
fn validate_mcp_target(v: &V) -> Result<()> {
    let typ = v["type"]
        .as_str()
        .or_else(|| v["transport"].as_str())
        .unwrap_or(if v["url"].is_string() {
            "http"
        } else {
            "stdio"
        });
    match typ {
        "stdio" => ensure!(
            v["command"]
                .as_str()
                .is_some_and(|x| !x.is_empty() && !x.chars().any(char::is_control)),
            "命令配置无效"
        ),
        "http" | "sse" => ensure!(
            v["url"].as_str().is_some_and(safe_url),
            "含查询参数、嵌入凭据或不受支持的地址请使用 OMP 官方终端审核"
        ),
        _ => bail!("不支持此 MCP 传输类型"),
    }
    Ok(())
}
pub struct McpEdit {
    pub scope: Scope,
    pub name: String,
    pub target: String,
    pub args: String,
    pub env: String,
    pub transport: Transport,
    pub editing: Option<String>,
}
pub fn save_mcp(agent: &Path, project: &Path, edit: McpEdit) -> Result<()> {
    name_ok(&edit.name)?;
    ensure!(
        !edit.target.is_empty()
            && edit.target.len() <= 2048
            && !edit.target.chars().any(char::is_control),
        "请填写命令路径或 URL"
    );
    let path = mcp_path(agent, project, edit.scope, true)?;
    let (mut root, old) = read_config(&path, false)?;
    // enabledServers is an active-profile global override and wins over
    // per-server enabled:false. Never claim a newly saved row is disabled if
    // the existing allowlist would run it.
    if edit.scope == Scope::User {
        remove_override(&mut root, "enabledServers", &edit.name)?;
    } else {
        let (user, _) = read_config(&mcp_path(agent, project, Scope::User, false)?, false)?;
        ensure!(
            !override_contains(&user, "enabledServers", &edit.name)
                || override_contains(&user, "disabledServers", &edit.name),
            "全局强制启用了同名服务。先在 OMP 全局配置中移除此覆盖，再保存项目服务"
        );
    }
    let map = map_at(&mut root, "mcpServers")?;
    let exists = map.contains_key(&edit.name);
    ensure!(
        !exists || edit.editing.as_deref() == Some(edit.name.as_str()),
        "服务已存在，请选择编辑"
    );
    let mut entry = map
        .get(&edit.name)
        .cloned()
        .unwrap_or_else(|| json!({"enabled":false}));
    let obj = entry.as_object_mut().context("原服务配置不是对象")?;
    // Never reuse credentials or arguments on a different executable/origin.
    let old_target = if edit.transport == Transport::Stdio {
        obj.get("command")
    } else {
        obj.get("url")
    }
    .and_then(V::as_str)
    .unwrap_or_default();
    if exists && old_target != edit.target {
        for field in [
            "env",
            "headers",
            "auth",
            "oauth",
            "args",
            "cwd",
            "envPolicy",
            "envLiteralKeys",
            "headerPolicy",
        ] {
            obj.remove(field);
        }
    }
    // Every save disables the server: the user explicitly enables after review.
    obj.insert("enabled".into(), json!(false));
    obj.remove("transport");
    obj.insert("type".into(), json!(edit.transport.value()));
    match edit.transport {
        Transport::Stdio => {
            ensure!(
                !edit.target.starts_with('-') && !edit.target.contains([';', '|', '\n', '\r']),
                "请输入单个程序名或路径，参数单独填写，不支持 shell 命令串"
            );
            obj.insert("command".into(), json!(edit.target));
            obj.remove("url");
            obj.remove("headers");
            obj.remove("auth");
            obj.remove("oauth");
            if !edit.args.trim().is_empty() {
                let args: Vec<String> = serde_json::from_str(&edit.args)
                    .map_err(|_| anyhow::anyhow!("参数须为 JSON 字符串数组，如 [\"--help\"]"))?;
                ensure!(
                    args.len() <= 128
                        && args.iter().all(|s| {
                            let l = s.to_ascii_lowercase();
                            s.len() <= 4096
                                && !s.chars().any(char::is_control)
                                && ![
                                    "--token",
                                    "--api-key",
                                    "--apikey",
                                    "--password",
                                    "--secret",
                                    "authorization:",
                                ]
                                .iter()
                                .any(|k| l.starts_with(k))
                        }),
                    "参数长度或数量过大，密钥请使用环境变量引用"
                );
                obj.insert("args".into(), json!(args));
            }
            if !edit.env.trim().is_empty() {
                let env: Map<String, V> = serde_json::from_str(&edit.env)
                    .map_err(|_| anyhow::anyhow!("环境变量须为 JSON 对象"))?;
                ensure!(
                    env.len() <= 64
                        && env.iter().all(|(k, v)| {
                            env_name(k)
                                && v.as_str()
                                    .and_then(|s| s.strip_prefix("${"))
                                    .and_then(|s| s.strip_suffix('}'))
                                    .is_some_and(env_name)
                        }),
                    "环境变量值仅可引用系统环境，如 ${{MY_TOKEN}}，不能输入真实密钥"
                );
                obj.insert("env".into(), V::Object(env));
                obj.remove("envPolicy");
                obj.remove("envLiteralKeys");
            }
        }
        _ => {
            ensure!(
                safe_url(&edit.target),
                "远程 MCP URL 必须为 HTTPS 或本地 HTTP，不能包含密钥"
            );
            obj.insert("url".into(), json!(edit.target));
            obj.remove("command");
            obj.remove("args");
            obj.remove("env");
            obj.remove("cwd");
            obj.remove("envPolicy");
            obj.remove("envLiteralKeys");
            // Existing headers and OAuth are retained, never displayed or re-entered.
        }
    }
    map.insert(edit.name, entry);
    save_config(&path, &root, &old, false)
}
/// Apply only the immutable reviewed local definition; never start or stop a service.
pub fn mutate_mcp(
    agent: &Path,
    project: &Path,
    selected: &McpRow,
    mutation: McpMutation,
) -> Result<()> {
    let name = &selected.name;
    name_ok(name)?;
    let p = mcp_path(agent, project, selected.scope, false)?;
    let override_path = mcp_path(agent, project, Scope::User, false)?;
    ensure!(
        p == selected.source_path && override_path == selected.override_path,
        "MCP 配置来源已改变；请刷新并重新审核"
    );
    let (mut root, old) = read_config(&p, false)?;
    let (user, user_old) = if selected.scope == Scope::Project {
        read_config(&override_path, false)?
    } else {
        (root.clone(), None)
    };
    let (blocked, forced) = read_override_policy(&user, name)?;
    let entry = root["mcpServers"]
        .get(name)
        .context("服务已不存在，请刷新")?;
    ensure!(
        entry.is_object() && mcp_fingerprint(entry, blocked, forced) == selected.fingerprint,
        "服务或全局覆盖已改变；请刷新并重新审核"
    );
    match mutation {
        McpMutation::Delete => {
            // Keep global override lists: another scope may define the same name.
            map_at(&mut root, "mcpServers")?.remove(name);
        }
        McpMutation::Enable | McpMutation::Disable => {
            let enable = mutation == McpMutation::Enable;
            ensure!(
                enable != selected.enabled,
                "此服务已处于所选配置状态，请刷新"
            );
            if enable {
                validate_mcp_target(entry)?;
            }
            if selected.scope == Scope::Project {
                if enable {
                    ensure!(!blocked, "此服务被全局禁用，请先审核全局覆盖");
                } else {
                    ensure!(!forced || blocked, "此服务被全局强制启用，请先审核全局覆盖");
                }
            } else if enable {
                remove_override(&mut root, "disabledServers", name)?;
            } else {
                remove_override(&mut root, "enabledServers", name)?;
            }
            map_at(&mut root, "mcpServers")?
                .get_mut(name)
                .context("服务已不存在")?
                .as_object_mut()
                .context("配置不支持")?
                .insert("enabled".into(), json!(enable));
        }
    }
    if selected.scope == Scope::Project {
        ensure!(
            bytes(&override_path, MAX_CONFIG)? == user_old,
            "全局覆盖已被另一程序修改，请刷新后重试"
        );
    }
    save_config(&p, &root, &old, false)
}

fn local_json_path(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json")),
        "请选择本地绝对路径的 .json 文件"
    );
    ensure!(
        path.parent().is_some_and(Path::is_dir),
        "文件所在目录不存在"
    );
    Ok(())
}
fn import_args(value: Option<&V>) -> Result<Vec<String>> {
    let Some(value) = value else {
        return Ok(vec![]);
    };
    let args = value.as_array().context("MCP args 必须是字符串数组")?;
    ensure!(args.len() <= 128, "MCP 参数数量过多");
    args.iter()
        .map(|v| {
            let s = v.as_str().context("MCP 参数必须是字符串")?;
            let l = s.to_ascii_lowercase();
            ensure!(
                s.len() <= 4096
                    && !s.chars().any(char::is_control)
                    && ![
                        "--token",
                        "--api-key",
                        "--apikey",
                        "--password",
                        "--secret",
                        "authorization:"
                    ]
                    .iter()
                    .any(|k| l.starts_with(k)),
                "参数疑似包含密钥或不合法，请手动审核"
            );
            Ok(s.to_owned())
        })
        .collect()
}
fn import_env(value: Option<&V>) -> Result<Map<String, V>> {
    let Some(value) = value else {
        return Ok(Map::new());
    };
    let env = value.as_object().context("MCP env 必须是对象")?;
    ensure!(
        env.len() <= 64
            && env.iter().all(|(k, v)| env_name(k)
                && v.as_str()
                    .and_then(|s| s.strip_prefix("${"))
                    .and_then(|s| s.strip_suffix('}'))
                    .is_some_and(env_name)),
        "只导入系统环境变量引用，不导入明文凭据"
    );
    Ok(env.clone())
}
fn imported_entry(v: &V) -> Result<V> {
    let obj = v.as_object().context("MCP 服务定义必须是对象")?;
    ensure!(
        obj.keys().all(|k| matches!(
            k.as_str(),
            "type" | "transport" | "command" | "args" | "env" | "url" | "enabled"
        )),
        "存在高级配置或凭据字段；请经 OMP 官方配置工具审核，Studio 不复制这些字段"
    );
    let typ = obj
        .get("type")
        .or_else(|| obj.get("transport"))
        .and_then(V::as_str)
        .unwrap_or(if obj.contains_key("url") {
            "http"
        } else {
            "stdio"
        });
    match typ {
        "stdio" => {
            let cmd = obj
                .get("command")
                .and_then(V::as_str)
                .context("缺少 command")?;
            ensure!(
                !cmd.is_empty()
                    && cmd.len() <= 2048
                    && !cmd.starts_with('-')
                    && !cmd.contains([';', '|'])
                    && !cmd.chars().any(char::is_control)
                    && !obj.contains_key("url"),
                "命令路径无效或存在混合传输配置"
            );
            Ok(
                json!({"type":"stdio","command":cmd,"args":import_args(obj.get("args"))?,"env":import_env(obj.get("env"))?,"enabled":false}),
            )
        }
        "http" | "sse" => {
            let url = obj.get("url").and_then(V::as_str).context("缺少 MCP URL")?;
            ensure!(
                safe_url(url)
                    && !obj.contains_key("command")
                    && !obj.contains_key("args")
                    && !obj.contains_key("env"),
                "URL 无效、含敏感参数或存在混合传输配置"
            );
            Ok(json!({"type":typ,"url":url,"enabled":false}))
        }
        _ => bail!("仅支持 stdio/http/sse"),
    }
}
pub fn import_mcp(agent: &Path, project: &Path, scope: Scope, source: &Path) -> Result<()> {
    local_json_path(source)?;
    let (incoming, old_source) = read_config(source, false)?;
    ensure!(old_source.is_some(), "导入文件不存在");
    let rows = incoming["mcpServers"]
        .as_object()
        .context("JSON 必须包含 mcpServers 对象")?;
    ensure!(
        !rows.is_empty() && rows.len() <= 100,
        "导入服务数须为 1–100"
    );
    let target = mcp_path(agent, project, scope, true)?;
    ensure!(
        source.canonicalize()? != target.canonicalize().unwrap_or_else(|_| target.clone()),
        "导入源与目标配置相同"
    );
    let (mut root, old) = read_config(&target, false)?;
    let user = if scope == Scope::User {
        root.clone()
    } else {
        read_config(&mcp_path(agent, project, Scope::User, false)?, false)?.0
    };
    let mut staged = Map::new();
    for (name, v) in rows {
        name_ok(name)?;
        ensure!(
            !override_contains(&user, "enabledServers", name)
                || override_contains(&user, "disabledServers", name),
            "全局强制启用了同名服务，无法保证导入后保持关闭"
        );
        let entry = imported_entry(v).map_err(|_| {
            anyhow::anyhow!(
                "服务 {name} 导入校验失败：只支持不含密钥的原生 stdio/http/sse 基础配置"
            )
        })?;
        staged.insert(name.clone(), entry);
    }
    let map = map_at(&mut root, "mcpServers")?;
    ensure!(
        staged.keys().all(|k| !map.contains_key(k)),
        "存在同名服务，不覆盖已有配置"
    );
    map.extend(staged);
    save_config(&target, &root, &old, false)
}
/// Deliberately not a credential backup. Exports connection skeletons only,
/// excluding args, env, headers, OAuth and every unknown field.
pub fn export_mcp_template(
    agent: &Path,
    project: &Path,
    scope: Scope,
    destination: &Path,
) -> Result<()> {
    local_json_path(destination)?;
    ensure!(
        !destination.try_exists()?,
        "目标已存在，Studio 不覆盖任何文件"
    );
    let (root, _) = read_config(&mcp_path(agent, project, scope, false)?, false)?;
    let entries = root["mcpServers"]
        .as_object()
        .context("本范围没有原生服务配置")?;
    let mut output = Map::new();
    ensure!(entries.len() <= 100, "服务过多，请分批管理");
    for (name, v) in entries {
        name_ok(name)?;
        let typ = v["type"]
            .as_str()
            .or_else(|| v["transport"].as_str())
            .unwrap_or(if v["url"].is_string() {
                "http"
            } else {
                "stdio"
            });
        let src = match typ {
            "stdio" => json!({"type":typ,"command":v["command"],"enabled":false}),
            "http" | "sse" => json!({"type":typ,"url":v["url"],"enabled":false}),
            _ => bail!("存在不支持的传输类型；未导出"),
        };
        output.insert(
            name.clone(),
            imported_entry(&src)
                .map_err(|_| anyhow::anyhow!("存在不支持或包含敏感参数的目标地址；未导出"))?,
        );
    }
    let mut bytes = serde_json::to_vec_pretty(&json!({"mcpServers":output}))?;
    bytes.push(b'\n');
    ensure!(bytes.len() as u64 <= MAX_CONFIG, "导出过大");
    // A create-new operation closes the race with another producer; no overwrite.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .context("无法创建导出文件")?;
    file.write_all(&bytes).context("无法写入导出文件")?;
    Ok(())
}

fn skill_root(
    agent: &Path,
    project: &Path,
    scope: Scope,
    enabled: bool,
    create: bool,
) -> Result<PathBuf> {
    let base = scope_dir(agent, project, scope, create)?;
    if base.try_exists()? {
        skill_update::safe_metadata(&base, true)?;
    }
    let path = base.join(if enabled {
        "skills"
    } else {
        ".studio-disabled-skills"
    });
    plain_dir(&path, create)?;
    if path.try_exists()? {
        skill_update::safe_metadata(&path, true)?;
    }
    Ok(path)
}
fn skill_dir(row: &SkillRow, agent: &Path, project: &Path) -> Result<PathBuf> {
    let scope = row.native.context("只管理原生 OMP 技能")?;
    let root = skill_root(agent, project, scope, row.enabled, false)?;
    let dir = row.file.parent().context("技能路径缺失")?;
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .context("技能名称无效")?;
    name_ok(name)?;
    ensure!(
        dir == root.join(name) && row.file == dir.join("SKILL.md"),
        "技能路径不在原生技能目录"
    );
    skill_update::safe_metadata(&root, true)?;
    skill_update::safe_metadata(dir, true)?;
    ensure!(dir.is_dir(), "技能目录已不存在");
    Ok(dir.to_path_buf())
}
/// Native OMP v19.9.2 discovery reads YAML frontmatter; missing description
/// skips a native skill, and its actual name may differ from the folder name.
/// Keep directory identity separate from discovery metadata and never evaluate
/// any instructions or scripts while parsing these bounded local files.
struct SkillMetadata {
    command_name: String,
    description: String,
    enabled: bool,
}
fn skill_metadata(content: &str, folder: &str) -> Result<SkillMetadata> {
    let mut lines = content.trim_start_matches('\u{feff}').lines();
    ensure!(
        lines.next().is_some_and(|line| line.trim() == "---"),
        "原生技能缺少 YAML frontmatter"
    );
    let mut yaml = String::new();
    let mut closed = false;
    for line in lines {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        yaml.push_str(line);
        yaml.push('\n');
    }
    ensure!(closed, "SKILL.md frontmatter 未闭合");
    let front: V = serde_yaml::from_str(&yaml).context("SKILL.md frontmatter 格式错误")?;
    ensure!(front.is_object(), "SKILL.md frontmatter 必须为对象");
    let command_name = front
        .get("name")
        .and_then(V::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(folder);
    ensure!(
        !command_name.contains(['/', '\\']) && !command_name.chars().any(char::is_control),
        "原生技能名包含非法路径分隔符或控制字符"
    );
    let description = front
        .get("description")
        .and_then(V::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .context("原生 OMP 技能需要非空 description")?;
    Ok(SkillMetadata {
        command_name: command_name.to_owned(),
        description: description.chars().take(350).collect(),
        enabled: front["enabled"] != false,
    })
}
fn validate_native_skill(file: &Path, folder: &str) -> Result<SkillMetadata> {
    skill_update::safe_metadata(file, false)?;
    let content = String::from_utf8(bytes(file, MAX_CONFIG)?.context("SKILL.md 不存在")?)
        .context("SKILL.md 不是 UTF-8")?;
    skill_metadata(&content, folder)
}
fn scan_skills(agent: &Path, project: &Path, scope: Scope, enabled: bool) -> Result<Vec<SkillRow>> {
    let root = skill_root(agent, project, scope, enabled, false)?;
    if !root.is_dir() {
        return Ok(vec![]);
    }
    let mut rows = Vec::new();
    for entry in fs::read_dir(root)?.take(MAX_SKILL_FILES) {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || skill_update::safe_metadata(&entry.path(), true).is_err()
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !known_name(&name) {
            continue;
        }
        let file = entry.path().join("SKILL.md");
        if skill_update::safe_metadata(&file, false).is_err() {
            continue;
        }
        if let Ok(Some(content)) = bytes(&file, MAX_CONFIG) {
            let metadata = String::from_utf8(content)
                .context("SKILL.md 不是 UTF-8")
                .and_then(|text| skill_metadata(&text, &name));
            let (command_name, description, frontmatter_enabled, validation_error) = match metadata
            {
                Ok(meta) => (meta.command_name, meta.description, meta.enabled, None),
                Err(error) => (
                    name.clone(),
                    String::new(),
                    false,
                    Some(format!("{error:#}")),
                ),
            };
            rows.push(SkillRow {
                name: name.clone(),
                command_name,
                description,
                frontmatter_enabled,
                validation_error,
                file,
                source: scope.label().into(),
                native: Some(scope),
                enabled,
                provenance: skill_update::load_receipt(agent, project, scope, &name)
                    .ok()
                    .flatten(),
            });
        }
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(rows)
}
fn github_repo(value: &str) -> bool {
    let Some(p) = value.strip_prefix("https://github.com/") else {
        return false;
    };
    let p = p.trim_end_matches('/');
    let p = p.strip_suffix(".git").unwrap_or(p);
    let parts: Vec<_> = p.split('/').collect();
    parts.len() == 2 && parts.iter().all(|s| known_name(s))
}
fn copy_skill(src: &Path, dest: &Path, count: &mut usize, total: &mut u64) -> Result<()> {
    skill_update::safe_metadata(src, true)?;
    fs::create_dir(dest)?;
    skill_update::private_permissions(dest, true)?;
    let mut folded = std::collections::BTreeSet::new();
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let filename = entry.file_name();
        let name = filename.to_str().context("技能包含不可移植的文件名")?;
        if skill_update::excluded(name) {
            continue;
        }
        ensure!(
            skill_update::safe_component(name) && folded.insert(name.to_lowercase()),
            "技能文件名不安全、不可移植或有大小写冲突"
        );
        let kind = entry.file_type()?;
        skill_update::safe_metadata(&entry.path(), kind.is_dir())?;
        *count += 1;
        ensure!(*count <= MAX_SKILL_FILES, "技能包含超过 2000 个文件/目录");
        let out = dest.join(&filename);
        if kind.is_dir() {
            copy_skill(&entry.path(), &out, count, total)?;
        } else {
            ensure!(kind.is_file(), "技能包含特殊文件，未安装");
            let remaining = MAX_SKILL_BYTES.saturating_sub(*total);
            let data = bytes(&entry.path(), remaining)?.context("技能文件已不存在")?;
            *total += data.len() as u64;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(out)?;
            file.write_all(&data)?;
            skill_update::private_permissions(&dest.join(&filename), false)?;
        }
    }
    Ok(())
}
pub fn install_skill(
    agent: &Path,
    project: &Path,
    scope: Scope,
    source: &str,
    name: &str,
) -> Result<()> {
    name_ok(name)?;
    let disabled = skill_root(agent, project, scope, false, true)?;
    let active = skill_root(agent, project, scope, true, false)?;
    ensure!(
        !active.join(name).try_exists()? && !disabled.join(name).try_exists()?,
        "同名技能已经存在"
    );
    let temp = tempfile::tempdir_in(&disabled)?;
    let (source_path, github) = if source.starts_with("https://") {
        let checkout = skill_update::clone_github(source, temp.path(), None)?;
        (checkout.path.clone(), Some(checkout))
    } else {
        let input = PathBuf::from(source);
        ensure!(input.is_dir(), "请填写本地技能目录或 GitHub 仓库地址");
        skill_update::safe_metadata(&input, true)?;
        (input.canonicalize()?, None)
    };
    ensure!(
        !disabled.canonicalize()?.starts_with(&source_path),
        "不能将技能目录安装到自身里面"
    );
    let _ = bytes(&source_path.join("SKILL.md"), MAX_CONFIG)?.context("目录根缺少 SKILL.md")?;
    let staging = temp.path().join("skill");
    copy_skill(&source_path, &staging, &mut 0, &mut 0)?;
    validate_native_skill(&staging.join("SKILL.md"), name)?;
    let receipt = if let Some(checkout) = github {
        Some(skill_update::new_receipt(
            agent, project, scope, name, &checkout, &staging,
        )?)
    } else {
        None
    };
    let target = disabled.join(name);
    ensure!(
        !target.try_exists()? && !active.join(name).try_exists()?,
        "同名技能已安装"
    );
    fs::rename(&staging, &target)?;
    // Publish only Studio-generated provenance. A local reinstall must not
    // inherit a stale GitHub receipt from a removed same-name skill.
    if let Err(e) = skill_update::commit_initial_receipt(agent, project, scope, name, receipt) {
        if fs::rename(&target, &staging).is_err() {
            bail!(
                "来源记录写入失败；已保留关闭技能于 {}，请手动检查",
                target.display()
            );
        }
        return Err(e);
    }
    Ok(())
}
pub struct SkillActivationReview {
    row: SkillRow,
    agent: PathBuf,
    project: PathBuf,
    source: PathBuf,
    target: PathBuf,
    digest: String,
    command_name: String,
    stats: skill_update::Stats,
}
impl SkillActivationReview {
    pub(crate) fn row(&self) -> &SkillRow {
        &self.row
    }
    pub(crate) fn command_name(&self) -> &str {
        &self.command_name
    }
    pub(crate) fn stats(&self) -> (usize, u64, usize) {
        (
            self.stats.files,
            self.stats.bytes,
            self.stats.executable_files,
        )
    }
}
pub fn prepare_skill_activation(
    agent: &Path,
    project: &Path,
    row: &SkillRow,
) -> Result<SkillActivationReview> {
    ensure!(!row.enabled, "仅审核尚未开启的技能目录");
    let scope = row.native.context("非原生技能")?;
    let source = skill_dir(row, agent, project)?;
    ensure!(
        source.file_name().and_then(|n| n.to_str()) == Some(row.name.as_str()),
        "技能目录身份已改变，请刷新"
    );
    let target = skill_root(agent, project, scope, true, false)?.join(&row.name);
    reject_existing_skill_target(&target)?;
    let (digest, stats, metadata) = skill_update::activation_tree(&source, &row.name)?;
    ensure!(
        metadata.enabled,
        "SKILL.md frontmatter 已设置 enabled: false，请编辑确认后再启用目录"
    );
    Ok(SkillActivationReview {
        row: row.clone(),
        agent: agent.to_owned(),
        project: project.to_owned(),
        source,
        target,
        digest,
        command_name: metadata.command_name,
        stats,
    })
}
fn reject_existing_skill_target(target: &Path) -> Result<()> {
    match fs::symlink_metadata(target) {
        Ok(_) => bail!("目标已有同名技能，未覆盖"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => bail!("无法核验技能目标目录"),
    }
}
/// Atomic no-replace move. A concurrent empty destination must not be
/// overwritten. All supported platforms fail closed rather than emulate it
/// with a check followed by a potentially clobbering rename.
fn move_skill_no_replace(source: &Path, target: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let src = std::ffi::CString::new(source.as_os_str().as_bytes())?;
        let dst = std::ffi::CString::new(target.as_os_str().as_bytes())?;
        ensure!(
            unsafe {
                libc::renameat2(
                    libc::AT_FDCWD,
                    src.as_ptr(),
                    libc::AT_FDCWD,
                    dst.as_ptr(),
                    libc::RENAME_NOREPLACE,
                )
            } == 0,
            "无法无覆盖移动技能；目录可能已改变或文件系统不支持"
        );
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let src = std::ffi::CString::new(source.as_os_str().as_bytes())?;
        let dst = std::ffi::CString::new(target.as_os_str().as_bytes())?;
        ensure!(
            unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_EXCL) } == 0,
            "无法无覆盖移动技能；目录可能已改变或文件系统不支持"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let src: Vec<u16> = source
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dst: Vec<u16> = target
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        ensure!(
            unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), 0) } != 0,
            "无法无覆盖移动技能；目录可能已改变或文件系统不支持"
        );
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    bail!("当前平台没有核验过的无覆盖目录移动方式");
    Ok(())
}
pub fn apply_skill_activation(
    agent: &Path,
    project: &Path,
    review: SkillActivationReview,
) -> Result<()> {
    ensure!(
        agent == review.agent && project == review.project,
        "项目或 OMP 配置目录已经改变，请重新审核"
    );
    let scope = review.row.native.context("非原生技能")?;
    let source = skill_dir(&review.row, agent, project)?;
    let target = skill_root(agent, project, scope, true, false)?.join(&review.row.name);
    ensure!(
        source == review.source && target == review.target,
        "技能来源或目标路径已改变，请重新审核"
    );
    reject_existing_skill_target(&target)?;
    let (digest, _, metadata) = skill_update::activation_tree(&source, &review.row.name)?;
    ensure!(
        digest == review.digest && metadata.command_name == review.command_name && metadata.enabled,
        "技能内容、元数据或文件属性已经改变，请重新审核"
    );
    let root = skill_root(agent, project, scope, true, true)?;
    ensure!(root.join(&review.row.name) == target, "技能目标目录已改变");
    move_skill_no_replace(&source, &target)
}
pub fn toggle_skill(agent: &Path, project: &Path, row: &SkillRow) -> Result<()> {
    // Activation deliberately has no unreviewed shortcut. Keep the existing
    // disable path, including for skills whose metadata is no longer valid.
    ensure!(row.enabled, "请先审核完整技能目录，再明确确认启用");
    let source = skill_dir(row, agent, project)?;
    let root = skill_root(
        agent,
        project,
        row.native.context("非原生技能")?,
        false,
        true,
    )?;
    let target = root.join(source.file_name().context("技能目录缺失")?);
    ensure!(!target.try_exists()?, "目标已有同名技能，未覆盖");
    fs::rename(source, target)?;
    Ok(())
}
pub fn uninstall_skill(agent: &Path, project: &Path, row: &SkillRow) -> Result<()> {
    let source = skill_dir(row, agent, project)?;
    let scope = row.native.context("非原生技能")?;
    let trash = scope_dir(agent, project, scope, true)?.join(".studio-removed-skills");
    plain_dir(&trash, true)?;
    skill_update::safe_metadata(&trash, true)?;
    fs::rename(
        &source,
        trash.join(format!("{}-{}", row.name, uuid::Uuid::new_v4())),
    )?;
    Ok(())
}
pub fn skill_preview(agent: &Path, project: &Path, row: SkillRow) -> Result<SkillPreview> {
    skill_dir(&row, agent, project)?;
    skill_update::safe_metadata(&row.file, false)?;
    let original = String::from_utf8(bytes(&row.file, MAX_CONFIG)?.context("技能文件已不存在")?)
        .context("技能文件不是 UTF-8")?;
    Ok(SkillPreview { row, original })
}
pub fn save_skill(
    agent: &Path,
    project: &Path,
    preview: SkillPreview,
    content: String,
) -> Result<()> {
    skill_dir(&preview.row, agent, project)?;
    skill_update::safe_metadata(&preview.row.file, false)?;
    ensure!(
        content.len() as u64 <= MAX_CONFIG && !content.trim().is_empty(),
        "技能内容为空或超过 4 MiB"
    );
    ensure!(
        bytes(&preview.row.file, MAX_CONFIG)?.as_deref() == Some(preview.original.as_bytes()),
        "技能文件已被其他程序修改，请重新预览"
    );
    skill_metadata(&content, &preview.row.name)?;
    data::atomic(&preview.row.file, content.as_bytes())
}

fn configured_models(providers: &[ProviderRow]) -> Vec<ModelRow> {
    providers
        .iter()
        .flat_map(|provider| {
            provider.models.iter().filter_map(|model| {
                if !model.chat_kind {
                    return None;
                }
                ModelRow::configured(
                    &provider.id,
                    &model.id,
                    &model.name,
                    model.context,
                    model.output,
                    model.reasoning,
                    model.declared_input.clone(),
                )
            })
        })
        .collect()
}
/// Offline inventory reads native configuration only. In particular OMP
/// `models ls` uses online-if-uncached and is not an offline command.
pub fn inventory(runtime: String, project: PathBuf, online: bool) -> Result<Inventory> {
    let agent = agent_dir(&project)?;
    let mut inv = Inventory {
        agent: agent.clone(),
        project: project.clone(),
        runtime: runtime.clone(),
        ..Default::default()
    };
    match auth_posture::read_posture(&agent, &project) {
        Ok(posture) => inv.auth_posture = Some(posture),
        Err(_) => inv
            .warnings
            .push("无法安全判断 OMP 凭据加密偏好；未读取账号凭据或数据库".into()),
    }
    let stamp = model_stamp(&agent).ok();
    match provider_rows(&agent) {
        Ok(rows) => {
            inv.models = configured_models(&rows);
            inv.providers = rows;
            if stamp.is_some() && model_stamp(&agent).ok() == stamp {
                inv.models_stamp = stamp.clone();
            } else {
                inv.warnings.push(
                    "模型配置读取期间改变或无法核验，请刷新；暂不可确认连接测试目标。".into(),
                );
            }
        }
        Err(e) => inv.warnings.push(format!("自定义服务商配置：{e}")),
    }
    if online {
        // Explicitly confirmed online query only. Pinned OMP non-refresh
        // models-cli disables command-backed credentials. Never use
        // `models refresh` here: it can execute arbitrary !command config.
        match omp(
            &runtime,
            &project,
            &["models", "--json", "--no-extensions"],
            45,
        )
        .and_then(|(out, diagnostics)| {
            let root =
                serde_json::from_str::<V>(&out).map_err(|_| anyhow::anyhow!("无法解析模型列表"))?;
            let (models, skipped) = model_catalog::parse_catalog(&root)?;
            Ok((models, skipped, diagnostics))
        }) {
            Ok((models, skipped, diagnostics)) => {
                if inv.models_stamp.is_some() && model_stamp(&agent).ok() != inv.models_stamp {
                    inv.models_stamp = None;
                    inv.warnings.push(
                        "查询目录期间本地模型配置已改变；本次结果未必匹配当前配置，请刷新。".into(),
                    );
                }
                let count = models.len();
                inv.models = model_catalog::merge_catalog(models, std::mem::take(&mut inv.models));
                inv.online_catalog = true;
                if diagnostics {
                    inv.warnings.push("OMP 目录查询返回诊断（可能有发现或配置项失败）；只显示实际返回的模型与本地配置，未输出原始诊断。".into());
                }
                if skipped > 0 {
                    inv.warnings.push(format!(
                        "跳过 {skipped} 个无效或重复模型目录条目；不能将目录当作完整提供商列表。"
                    ));
                }
                if count == 0 {
                    inv.warnings
                        .push("本次 OMP 目录未列出模型；本地配置仍可查看，但未确认可用。".into());
                }
            }
            Err(e) => inv
                .warnings
                .push(format!("在线模型目录未完成，保留本地配置：{e}")),
        }
    }
    for scope in [Scope::User, Scope::Project] {
        if scope == Scope::Project && !project.is_dir() {
            continue;
        }
        match mcp_rows(&agent, &project, scope) {
            Ok(rows) => inv.mcps.extend(rows),
            Err(e) => inv.warnings.push(format!("{} MCP：{e}", scope.label())),
        }
        for enabled in [true, false] {
            match scan_skills(&agent, &project, scope, enabled) {
                Ok(rows) => inv.skills.extend(rows),
                Err(e) => inv.warnings.push(format!("{} 技能：{e}", scope.label())),
            }
        }
    }
    // Do not invoke `omp skill list` automatically: it initializes full OMP
    // discovery and extension roots. External/plugin skills are managed in an
    // explicitly opened official OMP interface, not this local native view.
    Ok(inv)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_model_list_is_only_explicit_config_rows() {
        let rows = vec![ProviderRow {
            id: "my-local".into(),
            url: "http://localhost:11434/v1".into(),
            api: "openai-completions".into(),
            discovery: true,
            fingerprint: [0; 32],
            manual_definition_count: Some(1),
            models: vec![ConfigModel {
                id: "model".into(),
                name: "Local".into(),
                context: 4096,
                output: 1024,
                reasoning: false,
                images: false,
                fingerprint: [0; 32],
                declared_input: None,
                chat_kind: true,
            }],
        }];
        let list = configured_models(&rows);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key(), "my-local/model");
        assert_eq!(list[0].context_window, 4096);
        assert!(configured_models(&[]).is_empty());
    }
    #[test]
    #[ignore = "requires verified official OMP and isolated localhost model catalog fixture"]
    fn official_omp_discovery_catalog_and_probe_loopback() {
        let runtime = std::env::var("OMP_STUDIO_LOCAL_TEST_RUNTIME").unwrap();
        assert!(std::env::var_os("PI_CODING_AGENT_DIR").is_some());
        let project = tempfile::tempdir().unwrap();
        let local = inventory(runtime.clone(), project.path().to_owned(), false).unwrap();
        assert!(
            local
                .models
                .iter()
                .any(|m| m.key() == "my-fixture/manual-only")
        );
        assert!(
            !local
                .models
                .iter()
                .any(|m| m.key() == "my-fixture/discovered-only")
        );
        assert!(!local.online_catalog);
        let online = inventory(runtime.clone(), project.path().to_owned(), true).unwrap();
        assert!(online.online_catalog, "{}", online.warnings.join("; "));
        let discovered = online
            .models
            .iter()
            .find(|m| m.key() == "my-fixture/discovered-only")
            .unwrap();
        assert_eq!(discovered.source, model_catalog::Source::Catalog);
        assert_eq!(discovered.context_window, 8192);
        assert_eq!(discovered.max_tokens, 1234);
        assert!(discovered.detail_lines()[2].contains("不能当作免费"));
        let result = super::super::probe::test_model(
            &runtime,
            &discovered.provider,
            &discovered.id,
            &discovered.key(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            result.exact_ok,
            "local model fixture must respond exactly OK"
        );
    }
    #[test]
    fn config_preserves_others_and_rejects_raw_key() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("models.yml");
        fs::write(&p, "providers:\n  other:\n    auth: none\nmisc: true\n").unwrap();
        let edit = |auth| ProviderEdit {
            id: "local-test".into(),
            url: "http://127.0.0.1:11434/v1".into(),
            api: "openai-completions".into(),
            model: "test".into(),
            label: String::new(),
            context: "15000".into(),
            output: "4000".into(),
            reasoning: false,
            images: false,
            env: "sk-real-secret-123".into(),
            auth,
            discovery: false,
            ollama: false,
            editing: None,
            expected_model: None,
        };
        let new_guard = ProviderGuard::new(&model_stamp(d.path()).unwrap(), None);
        assert!(save_provider(d.path(), edit(Auth::Env), &new_guard).is_err());
        save_provider(d.path(), edit(Auth::None), &new_guard).unwrap();
        let (v, _) = read_config(&p, true).unwrap();
        assert_eq!(v["providers"]["other"]["auth"], "none");
        assert_eq!(v["providers"]["local-test"]["models"][0]["maxTokens"], 4000);
        assert_eq!(v["misc"], true);
        assert!(v["providers"]["local-test"].get("apiKey").is_none());
        let row = provider_rows(d.path())
            .unwrap()
            .into_iter()
            .find(|p| p.id == "local-test")
            .unwrap();
        let guard = ProviderGuard::new(&model_stamp(d.path()).unwrap(), Some(&row));
        delete_provider(d.path(), "local-test", &guard).unwrap();
        assert!(
            provider_rows(d.path())
                .unwrap()
                .iter()
                .all(|r| r.id != "local-test")
        );
    }
    #[test]
    fn selective_model_edit_delete_keep_native_fields_and_refuse_stale_row() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("models.yml");
        let root = json!({"providers":{"custom":{"baseUrl":"http://127.0.0.1:11434/v1",
            "api":"openai-completions","auth":"none","models":[
                {"id":"first","name":"Old","contextWindow":32100,"maxTokens":4096,"input":["text","image","audio"],"supportsTools":true},
                {"id":"second","name":"Other","contextWindow":8000}
            ]}},"other":true});
        fs::write(&path, serde_yaml::to_string(&root).unwrap()).unwrap();
        let provider = provider_rows(d.path()).unwrap()[0].clone();
        let old = provider.models[0].clone();
        let guard = ProviderGuard::new(&model_stamp(d.path()).unwrap(), Some(&provider));
        let make_edit = |expected_model| ProviderEdit {
            id: "custom".into(),
            url: "http://127.0.0.1:11434/v1".into(),
            api: "openai-completions".into(),
            model: "first".into(),
            label: "Renamed".into(),
            context: String::new(),
            output: String::new(),
            reasoning: false,
            images: false,
            env: String::new(),
            auth: Auth::Retain,
            discovery: false,
            ollama: false,
            editing: Some("custom".into()),
            expected_model,
        };
        assert!(
            save_provider(d.path(), make_edit(None), &guard).is_err(),
            "adding duplicate must not overwrite"
        );
        save_provider(d.path(), make_edit(Some(old.clone())), &guard).unwrap();
        let (value, _) = read_config(&path, true).unwrap();
        let first = &value["providers"]["custom"]["models"][0];
        assert!(first.get("contextWindow").is_none() && first.get("maxTokens").is_none());
        assert_eq!(first["input"], json!(["text", "audio"]));
        assert_eq!(first["supportsTools"], true);
        assert_eq!(
            value["providers"]["custom"]["models"][1],
            root["providers"]["custom"]["models"][1]
        );
        assert_eq!(value["providers"]["custom"]["auth"], "none");
        assert!(save_provider(d.path(), make_edit(Some(old.clone())), &guard).is_err());
        let fresh_provider = provider_rows(d.path()).unwrap()[0].clone();
        let fresh_guard =
            ProviderGuard::new(&model_stamp(d.path()).unwrap(), Some(&fresh_provider));
        assert!(save_provider(d.path(), make_edit(Some(old.clone())), &fresh_guard).is_err());
        assert!(delete_model(d.path(), "custom", &old).is_err());
        let current = provider_rows(d.path()).unwrap()[0].models[0].clone();
        delete_model(d.path(), "custom", &current).unwrap();
        let (value, _) = read_config(&path, true).unwrap();
        assert_eq!(
            value["providers"]["custom"]["models"],
            json!([root["providers"]["custom"]["models"][1]])
        );
        assert_eq!(value["providers"]["custom"]["auth"], "none");
        assert_eq!(value["other"], true);
        let remaining = provider_rows(d.path()).unwrap()[0].models[0].clone();
        delete_model(d.path(), "custom", &remaining).unwrap();
        let (value, _) = read_config(&path, true).unwrap();
        assert_eq!(value["providers"]["custom"]["models"], json!([]));
        assert_eq!(value["providers"]["custom"]["auth"], "none");
    }

    #[test]
    fn provider_review_guards_full_route_file_and_preserves_unrelated_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.yml");
        let original = json!({
            "providers": {
                "target": {"baseUrl":"https://fixture.example.invalid/v1","api":"openai-completions",
                    "auth":"apiKey","apiKey":"SYNTHETIC_TARGET_ENV","headers":{"X-Synthetic":"existing"},
                    "models":[{"id":"one","name":"Old"},{"id":"two","name":"Second"}]},
                "unrelated": {"baseUrl":"https://other.example.invalid/v1","api":"openai-completions",
                    "auth":"apiKey","apiKey":"SYNTHETIC_OTHER_ENV","headers":{"X-Synthetic":"preserve"},
                    "models":[{"id":"other"}]}
            },
            "otherNativeField": {"preserve": true}
        });
        fs::write(&path, serde_yaml::to_string(&original).unwrap()).unwrap();
        fs::write(
            other.path().join("models.yml"),
            serde_yaml::to_string(&original).unwrap(),
        )
        .unwrap();
        let row = provider_rows(dir.path())
            .unwrap()
            .into_iter()
            .find(|p| p.id == "target")
            .unwrap();
        let guard = ProviderGuard::new(&model_stamp(dir.path()).unwrap(), Some(&row));
        let edit = |row: &ProviderRow| ProviderEdit {
            id: row.id.clone(),
            url: row.url.clone(),
            api: row.api.clone(),
            model: "one".into(),
            label: "Reviewed".into(),
            context: String::new(),
            output: String::new(),
            reasoning: false,
            images: false,
            env: String::new(),
            auth: Auth::Retain,
            discovery: false,
            ollama: false,
            editing: Some(row.id.clone()),
            expected_model: Some(row.models[0].clone()),
        };
        // Same provider bytes in a different profile path are not the review.
        assert!(delete_provider(other.path(), "target", &guard).is_err());
        assert!(save_provider(other.path(), edit(&row), &guard).is_err());
        let mut external = original.clone();
        external["providers"]["target"]["baseUrl"] = json!("https://changed.example.invalid/v1");
        external["providers"]["target"]["authHeader"] = json!(true);
        fs::write(&path, serde_yaml::to_string(&external).unwrap()).unwrap();
        let changed = fs::read(&path).unwrap();
        assert!(delete_provider(dir.path(), "target", &guard).is_err());
        assert!(save_provider(dir.path(), edit(&row), &guard).is_err());
        assert_eq!(
            fs::read(&path).unwrap(),
            changed,
            "stale review wrote configuration"
        );
        let fresh = provider_rows(dir.path())
            .unwrap()
            .into_iter()
            .find(|p| p.id == "target")
            .unwrap();
        assert!(!row.same_revision(&fresh));
        let fresh_guard = ProviderGuard::new(&model_stamp(dir.path()).unwrap(), Some(&fresh));
        save_provider(dir.path(), edit(&fresh), &fresh_guard).unwrap();
        let (after, _) = read_config(&path, true).unwrap();
        assert_eq!(
            after["providers"]["target"]["apiKey"],
            "SYNTHETIC_TARGET_ENV"
        );
        assert_eq!(
            after["providers"]["target"]["headers"],
            external["providers"]["target"]["headers"]
        );
        assert_eq!(
            after["providers"]["target"]["models"][1],
            external["providers"]["target"]["models"][1]
        );
        assert_eq!(
            after["providers"]["unrelated"],
            original["providers"]["unrelated"]
        );
        assert_eq!(after["otherNativeField"], original["otherNativeField"]);
        assert!(
            delete_provider(dir.path(), "target", &fresh_guard).is_err(),
            "save invalidates prior delete review"
        );
        let final_row = provider_rows(dir.path())
            .unwrap()
            .into_iter()
            .find(|p| p.id == "target")
            .unwrap();
        let final_guard = ProviderGuard::new(&model_stamp(dir.path()).unwrap(), Some(&final_row));
        delete_provider(dir.path(), "target", &final_guard).unwrap();
        let (after, _) = read_config(&path, true).unwrap();
        assert!(after["providers"].get("target").is_none());
        assert_eq!(
            after["providers"]["unrelated"],
            original["providers"]["unrelated"]
        );
        assert_eq!(after["otherNativeField"], original["otherNativeField"]);
        assert!(
            !dir.path().join("agent.db").exists(),
            "never modify account DB"
        );
    }

    #[test]
    fn mcp_disabled_on_save_and_reference_only() {
        let d = tempfile::tempdir().unwrap();
        let edit = |env: &str| McpEdit {
            scope: Scope::User,
            name: "test".into(),
            target: "tool.exe".into(),
            args: "[\"--stdio\"]".into(),
            env: env.into(),
            transport: Transport::Stdio,
            editing: None,
        };
        assert!(
            save_mcp(
                d.path(),
                Path::new(""),
                edit(r#"{"TOKEN":"literal-secret"}"#)
            )
            .is_err()
        );
        save_mcp(d.path(), Path::new(""), edit(r#"{"TOKEN":"${MY_SECRET}"}"#)).unwrap();
        let rows = mcp_rows(d.path(), Path::new(""), Scope::User).unwrap();
        assert!(!rows[0].enabled);
        mutate_mcp(d.path(), Path::new(""), &rows[0], McpMutation::Enable).unwrap();
        let rows = mcp_rows(d.path(), Path::new(""), Scope::User).unwrap();
        assert!(rows[0].enabled);
        mutate_mcp(d.path(), Path::new(""), &rows[0], McpMutation::Delete).unwrap();
    }
    #[test]
    fn mcp_review_rejects_stale_definition_override_and_scope() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        let project = d.path().join("project");
        fs::create_dir(&agent).unwrap();
        fs::create_dir_all(project.join(".omp")).unwrap();
        let global = agent.join("mcp.json");
        let file = project.join(".omp/mcp.json");
        let config = json!({"mcpServers":{
            "target":{"command":"old","enabled":false,"args":["fixture"],"env":{"X":"SYNTHETIC"}},
            "unrelated":{"command":"keep","enabled":false,"headers":{"other":"SYNTHETIC_OTHER"}}
        },"extra":{"keep":true}});
        fs::write(
            &global,
            r#"{"mcpServers":{"target":{"command":"global","enabled":false}}}"#,
        )
        .unwrap();
        fs::write(&file, serde_json::to_vec(&config).unwrap()).unwrap();
        let row = mcp_rows(&agent, &project, Scope::Project)
            .unwrap()
            .into_iter()
            .find(|r| r.name == "target")
            .unwrap();
        assert_eq!(
            row.hidden_fields_label(),
            "含参数及认证/环境配置（内容隐藏）"
        );
        let mut changed = config.clone();
        changed["mcpServers"]["target"]["command"] = json!("changed");
        let bytes = serde_json::to_vec(&changed).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert!(mutate_mcp(&agent, &project, &row, McpMutation::Enable).is_err());
        assert!(mutate_mcp(&agent, &project, &row, McpMutation::Delete).is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        fs::write(&file, serde_json::to_vec(&config).unwrap()).unwrap();
        fs::write(&global, r#"{"disabledServers":["target"],"mcpServers":{}}"#).unwrap();
        assert!(mutate_mcp(&agent, &project, &row, McpMutation::Enable).is_err());
        fs::write(&global, r#"{"disabledServers":"target","mcpServers":{}}"#).unwrap();
        assert!(mutate_mcp(&agent, &project, &row, McpMutation::Delete).is_err());
        fs::write(
            &global,
            r#"{"mcpServers":{"target":{"command":"global","enabled":false}}}"#,
        )
        .unwrap();
        let global_before = fs::read(&global).unwrap();
        let another = d.path().join("another");
        fs::create_dir_all(another.join(".omp")).unwrap();
        fs::write(
            another.join(".omp/mcp.json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        assert!(mutate_mcp(&agent, &another, &row, McpMutation::Enable).is_err());
        mutate_mcp(&agent, &project, &row, McpMutation::Enable).unwrap();
        let row = mcp_rows(&agent, &project, Scope::Project)
            .unwrap()
            .into_iter()
            .find(|r| r.name == "target")
            .unwrap();
        assert!(row.enabled);
        mutate_mcp(&agent, &project, &row, McpMutation::Disable).unwrap();
        let row = mcp_rows(&agent, &project, Scope::Project)
            .unwrap()
            .into_iter()
            .find(|r| r.name == "target")
            .unwrap();
        assert!(!row.enabled);
        mutate_mcp(&agent, &project, &row, McpMutation::Delete).unwrap();
        let output: V = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert!(output["mcpServers"].get("target").is_none());
        assert_eq!(
            output["mcpServers"]["unrelated"],
            config["mcpServers"]["unrelated"]
        );
        assert_eq!(output["extra"], config["extra"]);
        assert_eq!(fs::read(&global).unwrap(), global_before);
    }
    #[test]
    fn mcp_import_is_atomic_disabled_and_export_excludes_credentials() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        let src = d.path().join("source.json");
        fs::write(&src,r#"{"mcpServers":{"ok":{"command":"server","args":["--stdio"],"env":{"TOKEN":"${MY_TOKEN}"},"enabled":true},"bad":{"url":"https://example.com/mcp?secret=x"}}}"#).unwrap();
        assert!(import_mcp(&agent, Path::new(""), Scope::User, &src).is_err());
        assert!(!agent.join("mcp.json").exists());
        fs::write(&src,r#"{"enabledServers":["ok"],"mcpServers":{"ok":{"command":"server","args":["--stdio"],"env":{"TOKEN":"${MY_TOKEN}"},"enabled":true}}}"#).unwrap();
        import_mcp(&agent, Path::new(""), Scope::User, &src).unwrap();
        let rows = mcp_rows(&agent, Path::new(""), Scope::User).unwrap();
        assert!(!rows[0].enabled);
        assert!(import_mcp(&agent, Path::new(""), Scope::User, &src).is_err());
        let dest = d.path().join("out.json");
        export_mcp_template(&agent, Path::new(""), Scope::User, &dest).unwrap();
        let text = fs::read_to_string(&dest).unwrap();
        assert!(!text.contains("MY_TOKEN") && !text.contains("--stdio"));
        assert!(export_mcp_template(&agent, Path::new(""), Scope::User, &dest).is_err());
    }
    #[test]
    fn mcp_profile_overrides_are_effective_and_stale_test_refused() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        fs::create_dir(&agent).unwrap();
        let project = d.path().join("project");
        fs::create_dir(&project).unwrap();
        fs::create_dir(project.join(".omp")).unwrap();
        fs::write(
            agent.join("mcp.json"),
            r#"{"enabledServers":["test"],"mcpServers":{}}"#,
        )
        .unwrap();
        let cfg = project.join(".omp/mcp.json");
        fs::write(
            &cfg,
            r#"{"mcpServers":{"test":{"command":"server","enabled":false}}}"#,
        )
        .unwrap();
        let row = mcp_rows(&agent, &project, Scope::Project)
            .unwrap()
            .remove(0);
        assert!(row.enabled && row.note.contains("强制"));
        assert!(mutate_mcp(&agent, &project, &row, McpMutation::Disable).is_err());
        verify_mcp_test(&agent, &project, &row).unwrap();
        fs::write(
            &cfg,
            r#"{"mcpServers":{"test":{"command":"server","args":["changed"],"enabled":false}}}"#,
        )
        .unwrap();
        assert!(verify_mcp_test(&agent, &project, &row).is_err());
        fs::write(
            agent.join("mcp.json"),
            r#"{"enabledServers":["test"],"disabledServers":["test"],"mcpServers":{}}"#,
        )
        .unwrap();
        assert!(!mcp_rows(&agent, &project, Scope::Project).unwrap()[0].enabled);
    }
    #[test]
    fn mcp_history_observed_config_reversion_and_deletion_do_not_resurrect() {
        use super::super::mcp_trace::{Attempt, History, Identity, Progress};
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        let project = d.path().join("project");
        fs::create_dir(&agent).unwrap();
        fs::create_dir_all(project.join(".omp")).unwrap();
        fs::write(agent.join("mcp.json"), r#"{"mcpServers":{}}"#).unwrap();
        let cfg = project.join(".omp/mcp.json");
        let original = r#"{"mcpServers":{"one":{"command":"synthetic-a","enabled":true},"two":{"command":"synthetic-other","enabled":true}}}"#;
        fs::write(&cfg, original).unwrap();
        let inventory = || Inventory {
            agent: agent.clone(),
            project: project.clone(),
            runtime: "runtime-setting".into(),
            mcps: mcp_rows(&agent, &project, Scope::Project).unwrap(),
            ..Default::default()
        };
        let mut history = History::default();
        let inv = inventory();
        let key = |name: &str, inv: &Inventory| {
            Identity::for_row(
                &project,
                &agent,
                &inv.runtime,
                "runtime",
                "omp/19.9.2",
                inv.mcps.iter().find(|row| row.name == name).unwrap(),
            )
        };
        let one = key("one", &inv);
        let two = key("two", &inv);
        for identity in [&one, &two] {
            history.record(Attempt::new(
                identity.clone(),
                "test".into(),
                Progress::new().finish(Some((1, vec!["synthetic".into()])), false),
            ));
        }
        history.observe_inventory(&inv, "runtime", "omp/19.9.2");
        assert!(history.latest(&one).is_some() && history.latest(&two).is_some());
        fs::write(&cfg, original.replace("synthetic-a", "synthetic-b")).unwrap();
        history.observe_inventory(&inventory(), "runtime", "omp/19.9.2");
        assert!(history.latest(&one).is_none() && history.stale(&one));
        assert!(history.latest(&two).is_some());
        fs::write(&cfg, original).unwrap();
        let reverted = inventory();
        assert!(key("one", &reverted) == one);
        history.observe_inventory(&reverted, "runtime", "omp/19.9.2");
        assert!(history.latest(&one).is_none() && history.latest(&two).is_some());
        assert!(history.recent(&one).all(Attempt::superseded));
        fs::write(&cfg, r#"{"mcpServers":{}}"#).unwrap();
        history.observe_inventory(&inventory(), "runtime", "omp/19.9.2");
        fs::write(&cfg, original).unwrap();
        history.observe_inventory(&inventory(), "runtime", "omp/19.9.2");
        assert!(history.latest(&two).is_none() && history.stale(&two));
        history.record(Attempt::new(
            two.clone(),
            "test-new".into(),
            Progress::new().finish(Some((0, Vec::new())), false),
        ));
        assert!(history.latest(&two).is_some() && !history.stale(&two));
        assert!(history.recent(&two).skip(1).all(Attempt::superseded));
        // No external command, service or tool is started by these metadata tests.
    }
    #[test]
    fn mcp_diagnostic_stamp_tracks_effective_override_and_entire_connection_definition() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        let project = d.path().join("project");
        fs::create_dir(&agent).unwrap();
        fs::create_dir_all(project.join(".omp")).unwrap();
        let user = agent.join("mcp.json");
        let cfg = project.join(".omp/mcp.json");
        fs::write(&user, r#"{"mcpServers":{}}"#).unwrap();
        fs::write(
            &cfg,
            r#"{"mcpServers":{"test":{"command":"server","enabled":true,"args":["first"]}}}"#,
        )
        .unwrap();
        let original = mcp_rows(&agent, &project, Scope::Project)
            .unwrap()
            .remove(0);
        verify_mcp_test(&agent, &project, &original).unwrap();
        fs::write(&user, r#"{"mcpServers":{},"enabledServers":["test"]}"#).unwrap();
        let forced = mcp_rows(&agent, &project, Scope::Project)
            .unwrap()
            .remove(0);
        assert!(forced.enabled && original.enabled);
        assert_ne!(original.diagnostic_stamp(), forced.diagnostic_stamp());
        assert!(verify_mcp_test(&agent, &project, &original).is_err());
        fs::write(
            &user,
            r#"{"mcpServers":{},"enabledServers":["test","unrelated"]}"#,
        )
        .unwrap();
        assert_eq!(
            forced.diagnostic_stamp(),
            mcp_rows(&agent, &project, Scope::Project).unwrap()[0].diagnostic_stamp()
        );
        fs::write(
            &cfg,
            r#"{"mcpServers":{"test":{"command":"server","enabled":true,"args":["second"]}}}"#,
        )
        .unwrap();
        assert_ne!(
            forced.diagnostic_stamp(),
            mcp_rows(&agent, &project, Scope::Project).unwrap()[0].diagnostic_stamp()
        );
        assert!(verify_mcp_test(&agent, &project, &forced).is_err());
    }
    #[test]
    fn native_skill_metadata_follows_directory_alias_and_description_requirements() {
        let d = tempfile::tempdir().unwrap();
        let agent = d.path().join("agent");
        let src = d.path().join("source");
        fs::create_dir(&src).unwrap();
        let file = src.join("SKILL.md");
        fs::write(&file,"---\nname: actual-command\ndescription: >\n  folded description\n  more text\n---\nBody\n").unwrap();
        install_skill(
            &agent,
            Path::new(""),
            Scope::User,
            src.to_str().unwrap(),
            "installed-folder",
        )
        .unwrap();
        let mut rows = scan_skills(&agent, Path::new(""), Scope::User, false).unwrap();
        let row = rows.remove(0);
        assert_eq!(row.name, "installed-folder");
        assert_eq!(row.command_name, "actual-command");
        assert!(row.description.contains("folded description more text"));
        let preview = skill_preview(&agent, Path::new(""), row.clone()).unwrap();
        assert!(
            save_skill(
                &agent,
                Path::new(""),
                preview.clone(),
                "invalid without description".into()
            )
            .is_err()
        );
        save_skill(
            &agent,
            Path::new(""),
            preview,
            "---\ndescription: valid\nenabled: false\n---\nBody\n".into(),
        )
        .unwrap();
        let row = scan_skills(&agent, Path::new(""), Scope::User, false)
            .unwrap()
            .remove(0);
        assert_eq!(row.command_name, "installed-folder");
        assert!(!row.frontmatter_enabled);
        assert!(prepare_skill_activation(&agent, Path::new(""), &row).is_err());
        assert!(toggle_skill(&agent, Path::new(""), &row).is_err());
        fs::write(&file, "---\nname: missing-description\n---\nBody\n").unwrap();
        assert!(
            install_skill(
                &agent,
                Path::new(""),
                Scope::User,
                src.to_str().unwrap(),
                "invalid-skill"
            )
            .is_err()
        );
        assert!(!agent.join(".studio-disabled-skills/invalid-skill").exists());
    }
    #[test]
    fn skill_activation_review_requires_exact_tree_and_source_and_preserves_collisions() {
        let temp = tempfile::tempdir().unwrap();
        let agent = temp.path().join("agent");
        let project = temp.path().join("project");
        let other_project = temp.path().join("other");
        let source = temp.path().join("source");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&other_project).unwrap();
        fs::create_dir(&source).unwrap();
        let skill_text = "---\nname: command-alias\ndescription: fixture\n---\nSynthetic content";
        fs::write(source.join("SKILL.md"), skill_text).unwrap();
        fs::write(source.join("companion.txt"), "before").unwrap();
        install_skill(
            &agent,
            &project,
            Scope::Project,
            source.to_str().unwrap(),
            "fixture",
        )
        .unwrap();
        install_skill(
            &agent,
            &other_project,
            Scope::Project,
            source.to_str().unwrap(),
            "fixture",
        )
        .unwrap();
        let row = scan_skills(&agent, &project, Scope::Project, false)
            .unwrap()
            .remove(0);
        let folder = row.file.parent().unwrap();
        let companion = folder.join("companion.txt");
        let target = project.join(".omp/skills/fixture");
        assert!(toggle_skill(&agent, &project, &row).is_err());
        let review = prepare_skill_activation(&agent, &project, &row).unwrap();
        assert_eq!(review.command_name(), "command-alias");
        assert_eq!(review.stats().0, 2);
        assert!(!target.exists());
        fs::write(&companion, "changed").unwrap();
        assert!(apply_skill_activation(&agent, &project, review).is_err());
        assert_eq!(fs::read_to_string(&companion).unwrap(), "changed");
        assert!(!target.exists());
        let review = prepare_skill_activation(&agent, &project, &row).unwrap();
        fs::write(
            &row.file,
            skill_text.replace("command-alias", "changed-alias"),
        )
        .unwrap();
        assert!(apply_skill_activation(&agent, &project, review).is_err());
        let review = prepare_skill_activation(&agent, &project, &row).unwrap();
        assert_eq!(review.command_name(), "changed-alias");
        assert!(apply_skill_activation(&agent, &other_project, review).is_err());
        assert!(
            other_project
                .join(".omp/.studio-disabled-skills/fixture/SKILL.md")
                .exists()
        );
        let review = prepare_skill_activation(&agent, &project, &row).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("keep"), "unrelated").unwrap();
        assert!(apply_skill_activation(&agent, &project, review).is_err());
        assert_eq!(
            fs::read_to_string(target.join("keep")).unwrap(),
            "unrelated"
        );
        fs::remove_dir_all(&target).unwrap();
        // The primitive itself must never clobber even an empty destination.
        fs::create_dir(&target).unwrap();
        assert!(move_skill_no_replace(folder, &target).is_err());
        assert!(folder.exists() && target.is_dir());
        fs::remove_dir(&target).unwrap();
        let review = prepare_skill_activation(&agent, &project, &row).unwrap();
        apply_skill_activation(&agent, &project, review).unwrap();
        assert!(!folder.exists());
        assert_eq!(
            fs::read_to_string(target.join("companion.txt")).unwrap(),
            "changed"
        );
        let active = scan_skills(&agent, &project, Scope::Project, true)
            .unwrap()
            .remove(0);
        toggle_skill(&agent, &project, &active).unwrap();
        assert!(folder.exists());
    }
    #[test]
    fn skill_activation_rejects_excluded_and_hardlinked_files() {
        let temp = tempfile::tempdir().unwrap();
        let agent = temp.path().join("agent");
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            "---\ndescription: fixture\n---\nSynthetic",
        )
        .unwrap();
        install_skill(
            &agent,
            Path::new(""),
            Scope::User,
            source.to_str().unwrap(),
            "fixture",
        )
        .unwrap();
        let row = scan_skills(&agent, Path::new(""), Scope::User, false)
            .unwrap()
            .remove(0);
        let dir = row.file.parent().unwrap();
        fs::write(dir.join(".env"), "SYNTHETIC_EXCLUDED").unwrap();
        assert!(prepare_skill_activation(&agent, Path::new(""), &row).is_err());
        fs::remove_file(dir.join(".env")).unwrap();
        let outside = temp.path().join("outside");
        fs::write(&outside, "SYNTHETIC_ONLY").unwrap();
        fs::hard_link(&outside, dir.join("companion.txt")).unwrap();
        assert!(prepare_skill_activation(&agent, Path::new(""), &row).is_err());
        fs::remove_file(dir.join("companion.txt")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, dir.join("companion.txt")).unwrap();
            assert!(prepare_skill_activation(&agent, Path::new(""), &row).is_err());
            fs::remove_file(dir.join("companion.txt")).unwrap();
        }
        assert!(prepare_skill_activation(&agent, Path::new(""), &row).is_ok());
        assert!(!agent.join("skills/fixture").exists());
    }
    #[test]
    fn local_skills_install_disabled_toggle_restore() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("source");
        fs::create_dir(&src).unwrap();
        fs::write(
            src.join("SKILL.md"),
            "---\nname: test\ndescription: test\n---\nHello",
        )
        .unwrap();
        let agent = d.path().join("agent");
        assert!(
            install_skill(
                &agent,
                Path::new(""),
                Scope::User,
                src.to_str().unwrap(),
                "../escape"
            )
            .is_err()
        );
        install_skill(
            &agent,
            Path::new(""),
            Scope::User,
            src.to_str().unwrap(),
            "test",
        )
        .unwrap();
        assert!(
            install_skill(
                &agent,
                Path::new(""),
                Scope::User,
                src.to_str().unwrap(),
                "test"
            )
            .is_err()
        );
        let row = scan_skills(&agent, Path::new(""), Scope::User, false)
            .unwrap()
            .remove(0);
        let review = prepare_skill_activation(&agent, Path::new(""), &row).unwrap();
        apply_skill_activation(&agent, Path::new(""), review).unwrap();
        let row = scan_skills(&agent, Path::new(""), Scope::User, true)
            .unwrap()
            .remove(0);
        let preview = skill_preview(&agent, Path::new(""), row.clone()).unwrap();
        fs::write(&row.file, "external edit").unwrap();
        assert!(save_skill(&agent, Path::new(""), preview, "new".into()).is_err());
        uninstall_skill(&agent, Path::new(""), &row).unwrap();
        assert!(!row.file.exists());
    }
}
