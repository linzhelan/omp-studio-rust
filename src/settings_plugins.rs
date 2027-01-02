//! Explicit native OMP 19.9.2 plugin metadata query. Never retain raw manifests,
//! arbitrary settings/default values, install paths or subprocess output.
use anyhow::{Result, ensure};
use serde::{Deserialize, de::IgnoredAny};
use std::{collections::HashSet, path::Path, time::Duration};

use super::{agent_dir, command_output};
use crate::rpc;
#[path = "settings_plugin_mutation.rs"]
mod mutation;
use mutation::PluginToggle;

const VERIFIED_VERSION: &str = "omp/19.9.2";
const MAX_ROWS: usize = 2000;
const MAX_ENTRIES: usize = 1000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginScope {
    User,
    Project,
}
impl PluginScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "全局",
            Self::Project => "当前项目",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum PluginKind {
    Package,
    Marketplace,
}
impl PluginKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Package => "包 / 本地链接",
            Self::Marketplace => "市场注册记录",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PluginState {
    Enabled,
    Disabled,
    Mixed,
}
impl PluginState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Enabled => "配置启用",
            Self::Disabled => "配置关闭",
            Self::Mixed => "记录状态不一致",
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginRow {
    pub id: String,
    pub scope: PluginScope,
    pub kind: PluginKind,
    pub versions: Vec<String>,
    pub state: PluginState,
    pub record_count: usize,
    pub feature_count: Option<usize>,
    pub shadowed_by_project: bool,
    pub toggle: Option<PluginToggle>,
}

#[derive(Deserialize)]
struct NativeList {
    npm: Vec<NativePackage>,
    marketplace: Vec<NativeMarket>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativePackage {
    name: String,
    version: String,
    enabled: bool,
    enabled_features: Option<Vec<IgnoredAny>>,
    // path, manifest and settings are skipped by serde.
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeMarket {
    id: String,
    scope: PluginScope,
    entries: Vec<NativeEntry>,
    shadowed_by: Option<PluginScope>,
}
#[derive(Deserialize)]
struct NativeEntry {
    scope: PluginScope,
    version: String,
    #[serde(default = "enabled_by_default")]
    enabled: bool,
    // installPath, dates, gitCommitSha and all other metadata ignored.
}
fn enabled_by_default() -> bool {
    true
}
fn package_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 214
        && !value.starts_with('-')
        && (value.as_bytes()[0].is_ascii_alphanumeric() || value.starts_with('~'))
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
}
fn package_id(id: &str) -> bool {
    id.len() <= 214
        && if let Some(scoped) = id.strip_prefix('@') {
            scoped
                .split_once('/')
                .is_some_and(|(scope, name)| package_segment(scope) && package_segment(name))
        } else {
            package_segment(id)
        }
}
fn market_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
}
fn marketplace_id(id: &str) -> bool {
    id.len() <= 128
        && id
            .rsplit_once('@')
            .is_some_and(|(name, market)| market_segment(name) && market_segment(market))
}
fn safe_version(version: &str) -> String {
    if !version.is_empty()
        && version.len() <= 80
        && (version.as_bytes()[0].is_ascii_digit()
            || (version.starts_with('v')
                && version.as_bytes().get(1).is_some_and(u8::is_ascii_digit)))
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-_".contains(&b))
    {
        version.to_owned()
    } else {
        "版本格式未知".to_owned()
    }
}
fn parse_report(input: &str) -> Result<Vec<PluginRow>> {
    let raw: NativeList = serde_json::from_str(input)
        .map_err(|_| anyhow::anyhow!("OMP 插件列表格式不受支持；未显示原始响应"))?;
    ensure!(
        raw.npm.len().saturating_add(raw.marketplace.len()) <= MAX_ROWS,
        "OMP 插件记录超过安全限制"
    );
    let mut rows = Vec::new();
    let mut identities = HashSet::new();
    for p in raw.npm {
        ensure!(package_id(&p.name), "OMP 返回无效的包标识；未显示原始响应");
        let count = p.enabled_features.as_ref().map(Vec::len);
        ensure!(
            count.is_none_or(|n| n <= MAX_ENTRIES),
            "OMP 插件特性数量超过安全限制"
        );
        ensure!(
            identities.insert((PluginKind::Package, PluginScope::User, p.name.clone())),
            "OMP 插件列表存在重复的包标识"
        );
        rows.push(PluginRow {
            id: p.name,
            scope: PluginScope::User,
            kind: PluginKind::Package,
            versions: vec![safe_version(&p.version)],
            state: if p.enabled {
                PluginState::Enabled
            } else {
                PluginState::Disabled
            },
            record_count: 1,
            feature_count: count,
            shadowed_by_project: false,
            toggle: None,
        });
    }
    for p in raw.marketplace {
        ensure!(
            marketplace_id(&p.id),
            "OMP 返回无效的市场插件标识；未显示原始响应"
        );
        ensure!(
            !p.entries.is_empty()
                && p.entries.len() <= MAX_ENTRIES
                && p.entries.iter().all(|e| e.scope == p.scope),
            "OMP 插件注册范围或记录数不一致；未显示原始响应"
        );
        ensure!(
            p.shadowed_by.is_none()
                || (p.scope == PluginScope::User && p.shadowed_by == Some(PluginScope::Project)),
            "OMP 插件覆盖范围不一致"
        );
        ensure!(
            identities.insert((PluginKind::Marketplace, p.scope, p.id.clone())),
            "OMP 插件列表存在重复的范围标识"
        );
        let state = if p.entries.iter().all(|e| e.enabled) {
            PluginState::Enabled
        } else if p.entries.iter().all(|e| !e.enabled) {
            PluginState::Disabled
        } else {
            PluginState::Mixed
        };
        let mut versions = p
            .entries
            .iter()
            .map(|e| safe_version(&e.version))
            .collect::<Vec<_>>();
        versions.sort();
        versions.dedup();
        rows.push(PluginRow {
            id: p.id,
            scope: p.scope,
            kind: PluginKind::Marketplace,
            versions,
            state,
            record_count: p.entries.len(),
            feature_count: None,
            shadowed_by_project: p.shadowed_by.is_some(),
            toggle: None,
        });
    }
    rows.sort_by(|a, b| {
        (
            a.scope == PluginScope::User,
            &a.id,
            a.kind == PluginKind::Package,
        )
            .cmp(&(
                b.scope == PluginScope::User,
                &b.id,
                b.kind == PluginKind::Package,
            ))
    });
    Ok(rows)
}
#[cfg(test)]
fn query_with(mut run: impl FnMut(&[&str]) -> Result<String>) -> Result<Vec<PluginRow>> {
    let version = run(&["--version"])?;
    ensure!(
        version.trim() == VERIFIED_VERSION,
        "当前 OMP 版本未验证结构化插件协议；请使用官方终端插件列表"
    );
    let output = run(&["plugin", "list", "--json"])?;
    parse_report(&output)
}

/// Only the user explicitly invokes this query. The official CLI may do its
/// normal local bootstrap and logging; no plugin install, enable or import.
pub fn installed_plugins(
    runtime: &str,
    project: &Path,
    expected_agent: &Path,
) -> Result<Vec<PluginRow>> {
    ensure!(
        agent_dir(project)? == expected_agent,
        "OMP 配置目录已变化，请刷新后重新确认"
    );
    let binary = rpc::resolve_binary(runtime)?;
    let run = |args: &[&str]| {
        let mut cmd = rpc::command(&binary);
        cmd.args(args);
        if project.is_dir() {
            cmd.current_dir(project);
        }
        command_output(cmd, Duration::from_secs(20))
            .map_err(|_| anyhow::anyhow!("OMP 插件命令未成功完成；详细诊断请使用官方管理"))
    };
    let raw = run(&["--version"])?;
    ensure!(
        raw.trim() == VERIFIED_VERSION,
        "当前 OMP 版本未验证结构化插件协议；请使用官方终端插件列表"
    );
    let raw = run(&["plugin", "list", "--json"])?;
    let mut rows = parse_report(&raw)?;
    let value =
        serde_json::from_str(&raw).map_err(|_| anyhow::anyhow!("OMP 插件列表格式不受支持"))?;
    // Nonstandard/inherited layouts remain readable; no mutation button unless
    // we positively match the native registry entries and all bounded guards.
    if super::local_config::plugin_location_guard(project, expected_agent).is_ok() {
        let _ = mutation::attach_guards(&value, &mut rows, project, expected_agent);
    }
    ensure!(
        agent_dir(project)? == expected_agent,
        "OMP 配置目录在查询期间改变，结果已丢弃"
    );
    Ok(rows)
}

/// Re-query exact scope/config immediately prior to the native command, then
/// verify a freshly queried result. No shell, plugin import, or install.
pub fn toggle_installed_plugin(
    runtime: &str,
    project: &Path,
    agent: &Path,
    expected: &PluginRow,
    enabled: bool,
) -> Result<Vec<PluginRow>> {
    let current = installed_plugins(runtime, project, agent)?;
    mutation::validate(&current, expected, enabled)?;
    let binary = rpc::resolve_binary(runtime)?;
    let action = if enabled { "enable" } else { "disable" };
    let scope = match expected.scope {
        PluginScope::User => "--scope=user",
        PluginScope::Project => "--scope=project",
    };
    let mut cmd = rpc::command(&binary);
    cmd.current_dir(project)
        .args(["plugin", action, &expected.id, scope, "--json"]);
    // Output contains arbitrary runtime strings. Discard it rather than trusting
    // exit code alone or showing raw diagnostics.
    let _ = command_output(cmd, Duration::from_secs(20))
        .map_err(|_| anyhow::anyhow!("插件命令未核验完成，可能部分改变配置；请重新读取核对"))?;
    let rows = installed_plugins(runtime, project, agent)
        .map_err(|_| anyhow::anyhow!("插件命令已结束，但后续查询失败；请重新读取核对"))?;
    mutation::verify(expected, &rows, enabled)?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_whitelisted_metadata_survives_native_shapes() {
        let reply = json!({"npm":[{"name":"@synthetic/linked","version":"1.2.3","enabled":false,
            "enabledFeatures":["SECRET_FEATURE_VALUE","another"],"path":"/private/runtime/path",
            "manifest":{"description":"SECRET_DESCRIPTION","settings":{"credential":{"default":"SECRET_DEFAULT"}}}}],
            "marketplace":[
                {"id":"sample@catalog","scope":"user","shadowedBy":"project","entries":[{"scope":"user","version":"1.0.0","installPath":"/private/user/path"}]},
                {"id":"sample@catalog","scope":"project","entries":[{"scope":"project","version":"2.0.0","enabled":true,"installPath":"/private/project/path"},{"scope":"project","version":"2.1.0","enabled":false}]}]});
        let rows = parse_report(&reply.to_string()).unwrap();
        assert_eq!(rows.len(), 3);
        let project = &rows[0];
        assert_eq!(project.scope, PluginScope::Project);
        assert_eq!(project.state, PluginState::Mixed);
        assert_eq!(project.versions, ["2.0.0", "2.1.0"]);
        assert_eq!(project.record_count, 2);
        let package = rows.iter().find(|r| r.kind == PluginKind::Package).unwrap();
        assert_eq!(package.state, PluginState::Disabled);
        assert_eq!(package.feature_count, Some(2));
        let user = rows
            .iter()
            .find(|r| r.kind == PluginKind::Marketplace && r.scope == PluginScope::User)
            .unwrap();
        assert_eq!(user.state, PluginState::Enabled);
        assert!(user.shadowed_by_project);
        let safe = format!("{rows:?}");
        for marker in ["SECRET", "/private/"] {
            assert!(!safe.contains(marker));
        }
    }

    #[test]
    fn rejects_unknown_duplicate_malformed_and_unsafe_rows_without_raw_errors() {
        for input in [
            r#"{}"#,
            r#"{"npm":[{"name":"--flag","enabled":true,"version":"1"}],"marketplace":[]}"#,
            r#"{"npm":[{"name":"x","enabled":true,"version":"1"},{"name":"x","enabled":false,"version":"2"}],"marketplace":[]}"#,
            r#"{"npm":[],"marketplace":[{"id":"p@m","scope":"user","entries":[{"scope":"project","version":"1"}]}]}"#,
            r#"{"npm":[],"marketplace":[{"id":"p@m","scope":"other","entries":[]}]}"#,
            "UNSAFE_SECRET_VALUE",
        ] {
            let err = parse_report(input).unwrap_err().to_string();
            assert!(!err.contains("UNSAFE_SECRET_VALUE"));
        }
        let rows = parse_report(r#"{"npm":[{"name":"fixture","enabled":true,"version":"https://secret.invalid","enabledFeatures":null}],"marketplace":[]}"#).unwrap();
        assert_eq!(rows[0].versions, ["版本格式未知"]);
        assert_eq!(rows[0].feature_count, None);
    }

    #[test]
    fn version_gate_and_exact_local_command() {
        let mut calls = Vec::new();
        let rows = query_with(|args| {
            calls.push(args.iter().map(|v| v.to_string()).collect::<Vec<_>>());
            Ok(if args == ["--version"] {
                VERIFIED_VERSION.into()
            } else {
                r#"{"npm":[],"marketplace":[]}"#.into()
            })
        })
        .unwrap();
        assert!(rows.is_empty());
        assert_eq!(
            calls,
            vec![vec!["--version"], vec!["plugin", "list", "--json"]]
        );
        let mut count = 0;
        assert!(
            query_with(|_| {
                count += 1;
                Ok("omp/unknown".into())
            })
            .is_err()
        );
        assert_eq!(count, 1);
    }

    #[test]
    #[ignore = "requires isolated official-runtime synthetic registry from scripts/plugin-catalog-smoke.py"]
    fn actual_native_scoped_mutation() {
        use std::{fs, path::PathBuf};
        let runtime = std::env::var("OMP_STUDIO_TEST_PLUGIN_RUNTIME").unwrap();
        let project = PathBuf::from(std::env::var_os("OMP_STUDIO_TEST_PLUGIN_PROJECT").unwrap());
        let agent = PathBuf::from(std::env::var_os("OMP_STUDIO_TEST_PLUGIN_AGENT").unwrap());
        let home = PathBuf::from(
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap(),
        );
        let global_registry = home.join(".omp/plugins/installed_plugins.json");
        let global_lock = home.join(".omp/plugins/omp-plugins.lock.json");
        let project_registry = project.join(".omp/plugins/installed_plugins.json");
        let project_lock = project.join(".omp/plugins/omp-plugins.lock.json");
        let read = |p: &Path| fs::read(p).unwrap();
        let global_before = (read(&global_registry), read(&global_lock));
        let local_before = (read(&project_registry), read(&project_lock));
        let target = |rows: &[PluginRow], scope| {
            rows.iter()
                .find(|r| r.id == "fixture-plugin@synthetic-catalog" && r.scope == scope)
                .expect("fixture native marketplace row")
                .clone()
        };
        let rows = installed_plugins(&runtime, &project, &agent).unwrap();
        let project_row = target(&rows, PluginScope::Project);
        assert!(
            project_row.toggle.is_some(),
            "direct project registry must be safely mutable"
        );
        assert!(target(&rows, PluginScope::User).toggle.is_some());
        let package = rows.iter().find(|r| r.kind == PluginKind::Package).unwrap();
        assert!(package.toggle.is_none());
        assert!(toggle_installed_plugin(&runtime, &project, &agent, package, false).is_err());
        let rows =
            toggle_installed_plugin(&runtime, &project, &agent, &project_row, false).unwrap();
        assert_eq!(
            target(&rows, PluginScope::Project).state,
            PluginState::Disabled
        );
        assert_eq!((read(&global_registry), read(&global_lock)), global_before);
        assert!(toggle_installed_plugin(&runtime, &project, &agent, &project_row, true).is_err());
        let project_disabled = target(&rows, PluginScope::Project);
        let rows =
            toggle_installed_plugin(&runtime, &project, &agent, &project_disabled, true).unwrap();
        assert_eq!(
            target(&rows, PluginScope::Project).state,
            PluginState::Enabled
        );
        assert_eq!((read(&global_registry), read(&global_lock)), global_before);

        let local_checkpoint = (read(&project_registry), read(&project_lock));
        let user = target(&rows, PluginScope::User);
        let rows = toggle_installed_plugin(&runtime, &project, &agent, &user, false).unwrap();
        assert_eq!(
            target(&rows, PluginScope::User).state,
            PluginState::Disabled
        );
        assert_eq!(
            (read(&project_registry), read(&project_lock)),
            local_checkpoint
        );
        let user_disabled = target(&rows, PluginScope::User);
        let rows =
            toggle_installed_plugin(&runtime, &project, &agent, &user_disabled, true).unwrap();
        assert_eq!(target(&rows, PluginScope::User).state, PluginState::Enabled);
        assert_eq!(
            (read(&project_registry), read(&project_lock)),
            local_checkpoint
        );

        // Fingerprint includes raw config bytes even if safe display rows have
        // identical values. A concurrent external edit must fail closed.
        let selected = target(&rows, PluginScope::Project);
        let mut modified = read(&project_lock);
        modified.push(b'\n');
        fs::write(&project_lock, &modified).unwrap();
        assert!(toggle_installed_plugin(&runtime, &project, &agent, &selected, false).is_err());
        assert_eq!(
            (read(&project_registry), read(&project_lock)),
            (local_checkpoint.0.clone(), modified)
        );
        // A pre-existing fixed native registry temp file must never be touched.
        let tmp = project_registry.with_file_name("installed_plugins.json.tmp");
        fs::write(&tmp, b"fixture external operation").unwrap();
        let rows = installed_plugins(&runtime, &project, &agent).unwrap();
        assert!(target(&rows, PluginScope::Project).toggle.is_none());
        assert_eq!(read(&tmp), b"fixture external operation");
        fs::remove_file(tmp).unwrap();
        // Restore only the synthetic fixture to simplify script proof.
        fs::write(&global_registry, global_before.0).unwrap();
        fs::write(&global_lock, global_before.1).unwrap();
        fs::write(&project_registry, local_before.0).unwrap();
        fs::write(&project_lock, local_before.1).unwrap();
        // Windows Studio uses a GUI subsystem, so an inherited console may
        // show no libtest output. The isolated fixture must prove the test
        // body actually completed, not mistake a zero-test exit for success.
        let proof = project
            .parent()
            .unwrap()
            .join("native-plugin-adapter-proof");
        fs::write(&proof, b"PASS actual scoped plugin mutation adapter").unwrap();
    }

    #[test]
    #[ignore = "requires generated synthetic CLI fixture from scripts/plugin-catalog-smoke.py"]
    fn actual_native_fixture_output_is_parsed_selectively() {
        let path = std::env::var_os("OMP_STUDIO_TEST_PLUGIN_FIXTURE")
            .expect("set path to synthetic native fixture JSON");
        let input = std::fs::read_to_string(path).unwrap();
        assert!(input.contains("MANIFEST_SECRET_SHOULD_NOT_APPEAR"));
        let rows = parse_report(&input).unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().any(|r| r.id == "fixture-linked-plugin"
            && r.kind == PluginKind::Package
            && r.state == PluginState::Enabled));
        assert!(
            rows.iter()
                .any(|r| r.id == "fixture-plugin@synthetic-catalog"
                    && r.scope == PluginScope::User
                    && r.shadowed_by_project)
        );
        assert!(
            rows.iter()
                .any(|r| r.id == "fixture-plugin@synthetic-catalog"
                    && r.scope == PluginScope::Project
                    && !r.shadowed_by_project)
        );
        assert!(!format!("{rows:?}").contains("MANIFEST_SECRET_SHOULD_NOT_APPEAR"));
    }
}
