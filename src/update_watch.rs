//! Persistent scheduling and conservative version decisions for the optional
//! metadata-only Studio release watcher. No HTTP, GUI, credentials or assets
//! live in this module; the source and clock are supplied by the caller.
use anyhow::Result;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

pub const INTERVAL_SECONDS: i64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[default]
    Preview,
    Stable,
}
impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Preview => "Windows 预览版",
            Self::Stable => "稳定版",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildIdentity {
    pub version: String,
    pub commit: Option<String>,
}
impl BuildIdentity {
    pub fn new(version: &str, commit: Option<&str>) -> Self {
        Self {
            version: version.to_owned(),
            commit: commit.filter(|sha| valid_commit(sha)).map(str::to_owned),
        }
    }
}
fn valid_commit(sha: &str) -> bool {
    sha.len() == 40
        && sha
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    pub at: i64,
    pub channel: Channel,
    pub build: BuildIdentity,
    pub automatic: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeKind {
    Newer,
    Same,
    Older,
    Different,
    Unavailable,
    Failed,
    Cancelled,
}
impl OutcomeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Newer => "发现可确认的较新发布",
            Self::Same => "本机与已检查发布一致",
            Self::Older => "本机版本较新或已包含该发布",
            Self::Different => "无法确认发布与本机的升级关系",
            Self::Unavailable => "未发现可比较的公开发行",
            Self::Failed => "版本检测失败",
            Self::Cancelled => "版本检测已取消",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub kind: OutcomeKind,
    pub tag: Option<String>,
    pub published: Option<String>,
    pub detail: String,
}
impl Outcome {
    fn plain(kind: OutcomeKind, detail: impl AsRef<str>) -> Self {
        Self {
            kind,
            tag: None,
            published: None,
            detail: bounded(detail.as_ref()),
        }
    }
    fn from_release(kind: OutcomeKind, release: &Publication, detail: impl AsRef<str>) -> Self {
        Self {
            kind,
            tag: Some(bounded(&release.tag)),
            published: Some(bounded(&release.published)),
            detail: bounded(detail.as_ref()),
        }
    }
    pub fn cancelled(detail: &str) -> Self {
        Self::plain(OutcomeKind::Cancelled, detail)
    }
    pub fn failed(detail: &str) -> Self {
        Self::plain(OutcomeKind::Failed, detail)
    }
}
fn bounded(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(480)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub attempt: Attempt,
    pub completed_at: i64,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub enabled: bool,
    pub channel: Channel,
    /// Written before the HTTP worker starts; failures/cancellations also
    /// consume the interval so reopening after a failed check cannot spam GitHub.
    pub last_attempt: Option<Attempt>,
    pub last_result: Option<Record>,
}
impl Preferences {
    /// Injected epoch seconds make cadence deterministic in tests. A backward
    /// clock never triggers repeated requests; the user may explicitly check.
    pub fn due(&self, now: i64) -> bool {
        self.enabled
            && self.last_attempt.as_ref().is_none_or(|last| {
                now.checked_sub(last.at)
                    .is_some_and(|elapsed| elapsed >= INTERVAL_SECONDS)
            })
    }
    pub fn reserve(&mut self, now: i64, build: BuildIdentity, automatic: bool) -> Option<Attempt> {
        if automatic && !self.due(now) {
            return None;
        }
        let attempt = Attempt {
            at: now,
            channel: self.channel,
            build,
            automatic,
        };
        self.last_attempt = Some(attempt.clone());
        Some(attempt)
    }
    pub fn finish(&mut self, attempt: &Attempt, completed_at: i64, outcome: Outcome) -> bool {
        if self.last_attempt.as_ref() != Some(attempt) {
            return false;
        }
        self.last_result = Some(Record {
            attempt: attempt.clone(),
            completed_at,
            outcome,
        });
        true
    }
    pub fn current_result(&self, build: &BuildIdentity) -> Option<&Record> {
        self.last_result.as_ref().filter(|record| {
            record.attempt.channel == self.channel && &record.attempt.build == build
        })
    }
    pub fn new_version(&self, build: &BuildIdentity) -> bool {
        self.enabled
            && self
                .current_result(build)
                .is_some_and(|record| record.outcome.kind == OutcomeKind::Newer)
    }
}

#[derive(Clone, Debug)]
pub struct Publication {
    pub tag: String,
    pub published: String,
    /// Only a verified preview tag may provide a precise commit.
    pub commit: Option<String>,
    pub note: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Ahead,
    Behind,
    Identical,
    Diverged,
    Unknown,
}
pub trait MetadataSource {
    fn latest(&mut self, channel: Channel, cancel: &AtomicBool) -> Result<Option<Publication>>;
    fn compare(&mut self, base: &str, head: &str, cancel: &AtomicBool) -> Result<Relation>;
}

/// The source is deliberately limited to release metadata and ancestry. Even a
/// confirmed newer release does not make an installer available or execute it.
pub fn check_with(
    source: &mut impl MetadataSource,
    attempt: &Attempt,
    cancel: &AtomicBool,
) -> Outcome {
    let cancelled = || cancel.load(Ordering::Acquire);
    let cancelled_outcome = || Outcome::cancelled("已停止版本检测，不会下载或执行任何文件。");
    if cancelled() {
        return cancelled_outcome();
    }
    let release = match source.latest(attempt.channel, cancel) {
        Ok(Some(release)) => release,
        Ok(None) if !cancelled() => {
            return Outcome::plain(
                OutcomeKind::Unavailable,
                match attempt.channel {
                    Channel::Preview => {
                        "最近 30 条公开发行中无可验证的 Windows 预览；不代表本机已是最新。"
                    }
                    Channel::Stable => "暂无公开稳定发布；不代表本机已是最新。",
                },
            );
        }
        Ok(None) => return cancelled_outcome(),
        Err(error) if !cancelled() => return Outcome::failed(&format!("{error:#}")),
        Err(_) => return cancelled_outcome(),
    };
    if cancelled() {
        return cancelled_outcome();
    }
    if attempt.channel == Channel::Stable {
        let current = Version::parse(&attempt.build.version).ok();
        let latest = Version::parse(release.tag.strip_prefix('v').unwrap_or(&release.tag))
            .ok()
            .filter(|version| version.pre.is_empty() && version.build.is_empty());
        let (kind, detail) = match (current, latest) {
            (Some(c), Some(l)) if c.cmp_precedence(&l).is_lt() => (
                OutcomeKind::Newer,
                "已依据稳定版 SemVer 版本号比较；未验证或下载安装资产。",
            ),
            (Some(c), Some(l)) if c.cmp_precedence(&l).is_eq() => (
                OutcomeKind::Same,
                "稳定发行版本号一致；不表示安装文件或提交完全一致。",
            ),
            (Some(_), Some(_)) => (OutcomeKind::Older, "本机版本号较高，不建议降级。"),
            _ => (OutcomeKind::Different, "版本号无法安全比较，不作升级提醒。"),
        };
        return Outcome::from_release(kind, &release, detail);
    }
    let Some(base) = attempt
        .build
        .commit
        .as_deref()
        .filter(|sha| valid_commit(sha))
    else {
        return Outcome::from_release(
            OutcomeKind::Different,
            &release,
            "本机构建缺少有效完整提交摘要，不能确认预览版先后。",
        );
    };
    let Some(head) = release.commit.as_deref().filter(|sha| valid_commit(sha)) else {
        return Outcome::from_release(
            OutcomeKind::Different,
            &release,
            if release.note.is_empty() {
                "预览标签指向的提交无法验证，不作升级提醒。"
            } else {
                &release.note
            },
        );
    };
    if base == head {
        return Outcome::from_release(
            OutcomeKind::Same,
            &release,
            "本机构建与预览标签指向同一提交。",
        );
    }
    let relation = source.compare(base, head, cancel);
    if cancelled() {
        return cancelled_outcome();
    }
    match relation {
        Ok(Relation::Ahead) => Outcome::from_release(
            OutcomeKind::Newer,
            &release,
            "官方 GitHub 提交比较确认此预览是本机构建的后代；未验证或下载安装资产。",
        ),
        Ok(Relation::Behind) => Outcome::from_release(
            OutcomeKind::Older,
            &release,
            "官方 GitHub 提交比较确认本机构建已包含此预览；不建议降级。",
        ),
        Ok(Relation::Diverged) => Outcome::from_release(
            OutcomeKind::Different,
            &release,
            "提交历史分叉，不能据此判定升级。",
        ),
        Ok(Relation::Identical | Relation::Unknown) => Outcome::from_release(
            OutcomeKind::Different,
            &release,
            "无法证明发布提交为本机构建的后代；不作升级提醒。",
        ),
        Err(error) => Outcome::from_release(
            OutcomeKind::Different,
            &release,
            format!("无法核验提交先后：{error:#}；不作升级提醒。"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    fn build() -> BuildIdentity {
        BuildIdentity::new("0.1.2", Some(BASE))
    }
    struct FakeClock(i64);
    impl FakeClock {
        fn now(&self) -> i64 {
            self.0
        }
        fn advance(&mut self, seconds: i64) {
            self.0 += seconds;
        }
    }
    struct Mock {
        publication: Option<Publication>,
        relation: Relation,
        calls: Vec<String>,
        cancel_after_latest: bool,
        compare_error: bool,
    }
    impl MetadataSource for Mock {
        fn latest(&mut self, channel: Channel, cancel: &AtomicBool) -> Result<Option<Publication>> {
            self.calls.push(format!("latest:{channel:?}"));
            if self.cancel_after_latest {
                cancel.store(true, Ordering::Release);
            }
            Ok(self.publication.clone())
        }
        fn compare(&mut self, base: &str, head: &str, _: &AtomicBool) -> Result<Relation> {
            self.calls.push(format!("compare:{base}...{head}"));
            if self.compare_error {
                anyhow::bail!("mock API unavailable");
            }
            Ok(self.relation)
        }
    }
    fn mock(channel: Channel, relation: Relation) -> Mock {
        Mock {
            publication: Some(Publication {
                tag: if channel == Channel::Stable {
                    "v0.1.3".into()
                } else {
                    "windows-preview-bbbbbbbb".into()
                },
                published: "2027-01-01T00:00:00Z".into(),
                commit: Some(HEAD.into()),
                note: String::new(),
            }),
            relation,
            calls: vec![],
            cancel_after_latest: false,
            compare_error: false,
        }
    }
    fn attempt(channel: Channel) -> Attempt {
        Attempt {
            at: 0,
            channel,
            build: build(),
            automatic: true,
        }
    }
    #[test]
    fn opt_in_cadence_and_backward_clock_are_conservative() {
        let mut clock = FakeClock(100_000);
        let mut prefs = Preferences::default();
        assert!(!prefs.due(clock.now()));
        assert!(prefs.reserve(clock.now(), build(), true).is_none());
        prefs.enabled = true;
        assert!(prefs.due(clock.now()));
        let reserved = prefs.reserve(clock.now(), build(), true).unwrap();
        assert!(prefs.finish(&reserved, clock.now() + 1, Outcome::failed("offline")));
        clock.advance(INTERVAL_SECONDS - 1);
        assert!(!prefs.due(clock.now()));
        clock.advance(1);
        assert!(prefs.due(clock.now()));
        // Persisting the attempt before a request also throttles after restart,
        // even if there is no result yet.
        let next = prefs.reserve(clock.now(), build(), true).unwrap();
        let restarted: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert!(!restarted.due(clock.now()));
        assert!(!restarted.due(clock.now() - 5000));
        assert_eq!(restarted.last_attempt, Some(next));
    }
    #[test]
    fn manual_check_when_disabled_and_cancelled_attempts_are_persisted() {
        let mut prefs = Preferences::default();
        let a = prefs.reserve(100, build(), false).unwrap();
        assert!(prefs.finish(&a, 101, Outcome::cancelled("cancelled")));
        prefs.enabled = true;
        assert!(!prefs.due(102));
        prefs.channel = Channel::Stable;
        assert!(!prefs.due(102)); // switching does not bypass the global throttle
        let b = prefs.reserve(103, build(), false).unwrap();
        assert!(!prefs.finish(&a, 104, Outcome::failed("late callback")));
        assert!(prefs.finish(&b, 104, Outcome::cancelled("cancelled")));
        assert_eq!(
            prefs.current_result(&build()).unwrap().outcome.kind,
            OutcomeKind::Cancelled
        );
    }
    #[test]
    fn preview_requires_proven_ancestry_and_filters_stale_badge() {
        let flag = AtomicBool::new(false);
        let a = attempt(Channel::Preview);
        for (relation, expected) in [
            (Relation::Ahead, OutcomeKind::Newer),
            (Relation::Behind, OutcomeKind::Older),
            (Relation::Diverged, OutcomeKind::Different),
            (Relation::Unknown, OutcomeKind::Different),
        ] {
            let mut source = mock(Channel::Preview, relation);
            let result = check_with(&mut source, &a, &flag);
            assert_eq!(result.kind, expected);
            assert_eq!(source.calls.len(), 2);
        }
        let mut missing = mock(Channel::Preview, Relation::Ahead);
        let mut local = a.clone();
        local.build.commit = None;
        assert_eq!(
            check_with(&mut missing, &local, &flag).kind,
            OutcomeKind::Different
        );
        assert_eq!(missing.calls.len(), 1);
        let mut bad = mock(Channel::Preview, Relation::Ahead);
        bad.compare_error = true;
        assert_eq!(check_with(&mut bad, &a, &flag).kind, OutcomeKind::Different);
        let mut prefs = Preferences {
            enabled: true,
            ..Default::default()
        };
        let reserved = prefs.reserve(10, build(), true).unwrap();
        let mut newer = mock(Channel::Preview, Relation::Ahead);
        assert!(prefs.finish(&reserved, 11, check_with(&mut newer, &reserved, &flag)));
        assert!(prefs.new_version(&build()));
        assert!(!prefs.new_version(&BuildIdentity::new("0.1.3", Some(HEAD))));
        prefs.channel = Channel::Stable;
        assert!(!prefs.new_version(&build()));
        prefs.channel = Channel::Preview;
        prefs.enabled = false;
        assert!(!prefs.new_version(&build()));
    }
    #[test]
    fn verified_same_preview_and_missing_release_never_alert() {
        let flag = AtomicBool::new(false);
        let mut same = mock(Channel::Preview, Relation::Ahead);
        same.publication.as_mut().unwrap().commit = Some(BASE.into());
        assert_eq!(
            check_with(&mut same, &attempt(Channel::Preview), &flag).kind,
            OutcomeKind::Same
        );
        assert_eq!(same.calls.len(), 1);
        let mut missing = mock(Channel::Stable, Relation::Ahead);
        missing.publication = None;
        assert_eq!(
            check_with(&mut missing, &attempt(Channel::Stable), &flag).kind,
            OutcomeKind::Unavailable
        );
        assert_eq!(missing.calls.len(), 1);
        let mut unverified = mock(Channel::Preview, Relation::Ahead);
        unverified.publication.as_mut().unwrap().commit = None;
        assert_eq!(
            check_with(&mut unverified, &attempt(Channel::Preview), &flag).kind,
            OutcomeKind::Different
        );
        assert_eq!(unverified.calls.len(), 1);
    }
    #[test]
    fn stable_only_uses_versions_and_cancellation_prevents_followup() {
        let flag = AtomicBool::new(false);
        let mut stable = mock(Channel::Stable, Relation::Unknown);
        assert_eq!(
            check_with(&mut stable, &attempt(Channel::Stable), &flag).kind,
            OutcomeKind::Newer
        );
        assert_eq!(stable.calls, vec!["latest:Stable"]);
        let mut cancelled = mock(Channel::Preview, Relation::Ahead);
        cancelled.cancel_after_latest = true;
        assert_eq!(
            check_with(&mut cancelled, &attempt(Channel::Preview), &flag).kind,
            OutcomeKind::Cancelled
        );
        assert_eq!(cancelled.calls.len(), 1);
        let mut never = mock(Channel::Preview, Relation::Ahead);
        assert_eq!(
            check_with(&mut never, &attempt(Channel::Preview), &flag).kind,
            OutcomeKind::Cancelled
        );
        assert!(never.calls.is_empty());
    }
}
