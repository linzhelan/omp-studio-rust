//! Bounded, in-memory diagnostic evidence. These are observations of explicit
//! temporary tests, never live service or shared-daemon state. No raw output,
//! endpoint/command, secret/config fields, or arbitrary errors are retained.
use super::native::{Inventory, McpRow, Scope};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::Instant,
};

const MAX_HISTORY: usize = 48;
const MAX_PER_VIEW: usize = 3;
const MAX_TOOLS: usize = 200;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    LocalConfig,
    Runtime,
    Builtin,
    Scope,
    Recheck,
    Connection,
    FinalConfig,
}
impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalConfig => "核验所选服务配置",
            Self::Runtime => "启动独立 OMP 诊断进程",
            Self::Builtin => "核对原生 /mcp 命令",
            Self::Scope => "核对 OMP 实际范围、目标与启用状态",
            Self::Recheck => "连接前重新核验选中配置",
            Self::Connection => "执行临时 /mcp test 并核对工具清单",
            Self::FinalConfig => "结束时重新核验配置",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Verified,
    Unverified,
    Cancelled,
    ConfigChanged,
}
impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "上次独立测试成功",
            Self::Unverified => "上次连接未验证",
            Self::Cancelled => "上次测试已取消",
            Self::ConfigChanged => "配置变化或不能重新核验",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Step {
    pub stage: Stage,
    pub elapsed_ms: u64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub outcome: Outcome,
    pub elapsed_ms: u64,
    pub passed: Vec<Step>,
    pub last: Stage,
    pub count: Option<usize>,
    pub tools: Vec<String>,
}
impl Diagnostic {
    /// A cancel signal racing the worker's successful return must not leave
    /// positive status/contents in the report.
    pub fn cancel(&mut self) {
        self.outcome = Outcome::Cancelled;
        self.count = None;
        self.tools.clear();
    }
}
pub struct Progress {
    started: Instant,
    current: Stage,
    passed: Vec<Step>,
}
impl Progress {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            current: Stage::LocalConfig,
            passed: Vec::with_capacity(7),
        }
    }
    pub fn enter(&mut self, stage: Stage) {
        self.current = stage;
    }
    fn elapsed(&self) -> u64 {
        self.started.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
    pub fn pass(&mut self) {
        if self.passed.len() < 7 {
            self.passed.push(Step {
                stage: self.current,
                elapsed_ms: self.elapsed(),
            });
        }
    }
    pub fn finish(self, result: Option<(usize, Vec<String>)>, cancelled: bool) -> Diagnostic {
        let elapsed_ms = self.elapsed();
        let outcome = if cancelled {
            Outcome::Cancelled
        } else if result.is_some() {
            Outcome::Verified
        } else if matches!(self.current, Stage::Recheck | Stage::FinalConfig) {
            Outcome::ConfigChanged
        } else {
            Outcome::Unverified
        };
        let (count, tools) = if outcome == Outcome::Verified {
            let (count, names) = result.unwrap_or_default();
            let tools = names
                .into_iter()
                .filter(|n| {
                    !n.is_empty()
                        && n.len() <= 128
                        && n.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                })
                .take(MAX_TOOLS)
                .collect();
            (Some(count), tools)
        } else {
            (None, Vec::new())
        };
        Diagnostic {
            outcome,
            elapsed_ms,
            passed: self.passed,
            last: self.current,
            count,
            tools,
        }
    }
}

/// The hash covers only the selected native definition and effective global
/// enable/disable overrides. Paths/runtime are in-memory context binding,
/// not displayed or persisted. It is NOT a fingerprint of resolved external
/// environment variables, OAuth token values, executable bytes or server state.
#[derive(Clone, Eq, PartialEq)]
pub struct Identity {
    project: PathBuf,
    agent: PathBuf,
    runtime: String,
    runtime_path: String,
    runtime_version: String,
    name: String,
    scope: Scope,
    stamp: [u8; 32],
}
impl Identity {
    pub fn for_row(
        project: &Path,
        agent: &Path,
        runtime: &str,
        runtime_path: &str,
        runtime_version: &str,
        row: &McpRow,
    ) -> Self {
        Self {
            project: project.to_owned(),
            agent: agent.to_owned(),
            runtime: runtime.to_owned(),
            runtime_path: runtime_path.to_owned(),
            runtime_version: runtime_version.to_owned(),
            name: row.name.clone(),
            scope: row.scope,
            stamp: row.diagnostic_stamp(),
        }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn scope(&self) -> Scope {
        self.scope
    }
    fn same_service(&self, other: &Self) -> bool {
        self.project == other.project
            && self.agent == other.agent
            && self.runtime == other.runtime
            && self.runtime_path == other.runtime_path
            && self.runtime_version == other.runtime_version
            && self.name == other.name
            && self.scope == other.scope
    }
}
pub struct Attempt {
    pub identity: Identity,
    pub at: String,
    pub diagnostic: Diagnostic,
    superseded: bool,
}
impl Attempt {
    pub fn new(identity: Identity, at: String, diagnostic: Diagnostic) -> Self {
        Self {
            identity,
            at,
            diagnostic,
            superseded: false,
        }
    }
    pub fn superseded(&self) -> bool {
        self.superseded
    }
}
#[derive(Default)]
pub struct History {
    attempts: VecDeque<Attempt>,
}
impl History {
    pub fn record(&mut self, attempt: Attempt) {
        for prior in &mut self.attempts {
            if prior.identity.same_service(&attempt.identity) && prior.identity != attempt.identity
            {
                prior.superseded = true;
            }
        }
        while self.attempts.len() >= MAX_HISTORY {
            self.attempts.pop_back();
        }
        self.attempts.push_front(attempt);
    }
    /// Reconcile observations on every successful native inventory refresh.
    /// Once observed changed/deleted, old evidence never becomes current
    /// again merely because the same definition is restored later.
    pub fn observe_inventory(
        &mut self,
        inventory: &Inventory,
        runtime_path: &str,
        runtime_version: &str,
    ) {
        let current: Vec<_> = inventory
            .mcps
            .iter()
            .map(|row| {
                Identity::for_row(
                    &inventory.project,
                    &inventory.agent,
                    &inventory.runtime,
                    runtime_path,
                    runtime_version,
                    row,
                )
            })
            .collect();
        for attempt in &mut self.attempts {
            let key = &attempt.identity;
            if key.project == inventory.project
                && key.agent == inventory.agent
                && key.runtime == inventory.runtime
                && !current.contains(key)
            {
                attempt.superseded = true;
            }
        }
    }
    pub fn invalidate_context(&mut self, project: &Path, runtime: &str) {
        for attempt in &mut self.attempts {
            if attempt.identity.project == project && attempt.identity.runtime == runtime {
                attempt.superseded = true;
            }
        }
    }
    pub fn latest(&self, key: &Identity) -> Option<&Attempt> {
        self.attempts
            .iter()
            .find(|a| &a.identity == key && !a.superseded)
    }
    pub fn stale(&self, key: &Identity) -> bool {
        self.attempts
            .iter()
            .any(|a| a.identity.same_service(key) && (a.superseded || &a.identity != key))
            && self.latest(key).is_none()
    }
    pub fn recent<'a>(&'a self, key: &'a Identity) -> impl Iterator<Item = &'a Attempt> {
        self.attempts
            .iter()
            .filter(move |a| a.identity.same_service(key))
            .take(MAX_PER_VIEW)
    }
    pub fn is_empty(&self) -> bool {
        self.attempts.is_empty()
    }
    pub fn clear(&mut self) {
        self.attempts.clear();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn identity(name: &str, scope: Scope, stamp: u8) -> Identity {
        Identity {
            project: PathBuf::from("project-a"),
            agent: PathBuf::from("profile"),
            runtime: "runtime-setting".into(),
            runtime_path: "runtime".into(),
            runtime_version: "omp/19.9.2".into(),
            name: name.into(),
            scope,
            stamp: [stamp; 32],
        }
    }
    fn attempt(key: Identity) -> Attempt {
        let mut progress = Progress::new();
        progress.pass();
        progress.enter(Stage::Connection);
        progress.pass();
        Attempt::new(
            key,
            "synthetic-time".into(),
            progress.finish(
                Some((2, vec!["safe-tool".into(), "secret=http://private".into()])),
                false,
            ),
        )
    }
    #[test]
    fn history_is_context_scoped_stale_and_bounded() {
        let key = identity("one", Scope::User, 1);
        let two = identity("two", Scope::User, 1);
        let project_copy = identity("one", Scope::Project, 1);
        let changed = identity("one", Scope::User, 2);
        let mut other_profile = key.clone();
        other_profile.agent = PathBuf::from("different");
        let mut h = History::default();
        h.record(attempt(key.clone()));
        h.record(attempt(two.clone()));
        h.record(attempt(project_copy.clone()));
        assert!(h.latest(&key).is_some());
        assert!(h.latest(&two).is_some());
        assert!(h.latest(&project_copy).is_some());
        assert!(h.latest(&changed).is_none() && h.stale(&changed));
        assert!(h.latest(&other_profile).is_none() && !h.stale(&other_profile));
        for _ in 0..60 {
            h.record(attempt(two.clone()));
        }
        assert_eq!(h.attempts.len(), MAX_HISTORY);
        assert_eq!(h.recent(&two).count(), MAX_PER_VIEW);
        assert!(h.latest(&key).is_none());
        h.clear();
        assert!(h.latest(&two).is_none());
    }
    #[test]
    fn observed_removal_and_revision_reversion_never_resurrect_success() {
        let key = identity("one", Scope::User, 1);
        let changed = identity("one", Scope::User, 2);
        let unrelated = identity("two", Scope::Project, 1);
        let mut history = History::default();
        history.record(attempt(key.clone()));
        history.record(attempt(unrelated.clone()));
        history.record(attempt(changed.clone()));
        assert!(history.latest(&key).is_none() && history.stale(&key));
        assert!(history.latest(&unrelated).is_some());
        assert!(history.recent(&key).any(|a| a.superseded()));
        let inventory = Inventory {
            project: key.project.clone(),
            agent: key.agent.clone(),
            runtime: key.runtime.clone(),
            ..Default::default()
        };
        history.observe_inventory(&inventory, &key.runtime_path, &key.runtime_version);
        assert!(history.latest(&changed).is_none() && history.stale(&changed));
        history.record(attempt(key.clone()));
        assert!(history.latest(&key).is_some() && !history.stale(&key));
        assert!(history.recent(&key).skip(1).all(Attempt::superseded));
        history.invalidate_context(&key.project, &key.runtime);
        assert!(history.latest(&key).is_none());
        assert!(history.stale(&key));
    }
    #[test]
    fn cancellation_and_failed_postcheck_never_preserve_tools() {
        let mut success = attempt(identity("one", Scope::User, 1)).diagnostic;
        assert_eq!(success.outcome, Outcome::Verified);
        assert_eq!(success.tools, vec!["safe-tool"]);
        success.cancel();
        assert_eq!(success.outcome, Outcome::Cancelled);
        assert!(success.tools.is_empty() && success.count.is_none());
        let mut progress = Progress::new();
        progress.enter(Stage::Connection);
        progress.pass();
        progress.enter(Stage::FinalConfig);
        let failed = progress.finish(None, false);
        assert_eq!(failed.outcome, Outcome::ConfigChanged);
        assert!(failed.count.is_none() && failed.tools.is_empty());
        assert_eq!(failed.last, Stage::FinalConfig);
    }
}
