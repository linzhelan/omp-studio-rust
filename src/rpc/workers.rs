//! Native OMP v19.9.2 subagent observations. Keep a bounded retrospective
//! roster in memory because get_subagents lists *running* agents only.
use super::*;

#[derive(Default)]
pub(super) struct Hub {
    revision: u64,
    revisions: HashMap<String, u64>,
    instances: HashMap<String, u64>,
    bindings: HashMap<String, uuid::Uuid>,
    pub(super) offsets: HashMap<String, u64>,
    pub(super) notes: HashMap<String, String>,
    pub(super) errors: HashMap<String, String>,
    pub(super) todos: HashMap<String, V>,
    output: HashMap<String, WorkerOutput>,
    parent_tools: HashMap<String, V>,
    parent_order: VecDeque<String>,
    pub(super) parent_todos: Option<V>,
    pub(super) subscription: Option<bool>,
    confirm_stop: Option<(String, Instant)>,
    observations: HashMap<String, ObservationHistory>,
}
const RETAIN_INACTIVE: usize = 100;
const MAX_PROGRESS_DEPTH: usize = 2;

const RETAIN_OBSERVATIONS: usize = 24;

/// Only the source and status of a validated native observation are retained.
/// The clock is local receipt time, never a reconstructed native start time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ObservationSource {
    Lifecycle,
    Progress,
    Roster,
    RosterMissing,
}
impl ObservationSource {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Lifecycle => "原生生命周期",
            Self::Progress => "原生进度",
            Self::Roster => "原生名单",
            Self::RosterMissing => "名单缺席（结果未知）",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WorkerObservation {
    pub(crate) status: &'static str,
    pub(crate) source: ObservationSource,
    pub(crate) received: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct ObservationHistory {
    pub(crate) rows: VecDeque<WorkerObservation>,
    pub(crate) omitted: usize,
}

impl ObservationHistory {
    fn record(&mut self, status: &'static str, source: ObservationSource) {
        // Repeated progress/roster readings of the same state are not new
        // transitions. Preserve a distinct lifecycle report if it arrives
        // after a progress report of the same state.
        if self.rows.back().is_some_and(|old| {
            old.status == status && (source != ObservationSource::Lifecycle || old.source == source)
        }) {
            return;
        }
        if self.rows.len() == RETAIN_OBSERVATIONS {
            self.rows.pop_front();
            self.omitted = self.omitted.saturating_add(1);
        }
        self.rows.push_back(WorkerObservation {
            status,
            source,
            received: Instant::now(),
        });
    }
}

fn observed_status(v: &V) -> &'static str {
    match string(v) {
        "pending" => "pending",
        "running" => "running",
        "completed" => "completed",
        "failed" => "failed",
        "aborted" => "aborted",
        "not_listed" => "not_listed",
        _ => "unknown",
    }
}

const LIVE_TEXT_LIMIT: usize = 16_000;
#[derive(Default)]
struct WorkerOutput {
    partial: String,
    latest: String,
    streaming: bool,
    incomplete: bool,
    message_id: Option<String>,
    ended_id: Option<String>,
}
impl WorkerOutput {
    fn append(&mut self, delta: &str) {
        let remain = LIVE_TEXT_LIMIT.saturating_sub(self.partial.len());
        self.partial
            .push_str(&delta[..delta.floor_char_boundary(remain.min(delta.len()))]);
    }
    fn start(&mut self, event: &V) {
        self.partial.clear();
        self.streaming = true;
        self.message_id = event["messageId"].as_str().map(str::to_owned);
    }
    fn update(&mut self, event: &V) {
        let assistant = &event["assistantMessageEvent"];
        if assistant["type"] != "text_delta" {
            return;
        }
        let id = event["messageId"].as_str();
        if id.is_some() && id == self.ended_id.as_deref() {
            return;
        }
        if !self.streaming
            || (id.is_some() && self.message_id.is_some() && id != self.message_id.as_deref())
        {
            self.start(event);
        }
        self.append(string(&assistant["delta"]));
    }
    fn end(&mut self, event: &V) {
        let id = event["messageId"].as_str();
        if id.is_some() && id == self.ended_id.as_deref() {
            return;
        }
        if self.message_id.is_some() && id.is_some() && id != self.message_id.as_deref() {
            return;
        }
        let m = &event["message"];
        let mut final_text = String::new();
        if let Some(t) = m["content"].as_str() {
            final_text = t[..t.floor_char_boundary(LIVE_TEXT_LIMIT.min(t.len()))].to_owned();
        } else {
            for b in m["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| b["type"] == "text")
            {
                let t = string(&b["text"]);
                let remain = LIVE_TEXT_LIMIT.saturating_sub(final_text.len());
                if remain == 0 {
                    break;
                }
                final_text.push_str(&t[..t.floor_char_boundary(remain.min(t.len()))]);
            }
        }
        if final_text.is_empty() {
            final_text = std::mem::take(&mut self.partial);
        }
        if !final_text.is_empty() {
            self.latest = final_text;
            self.incomplete = matches!(string(&m["stopReason"]), "error" | "aborted");
        }
        self.partial.clear();
        self.streaming = false;
        self.message_id = None;
        self.ended_id = id.map(str::to_owned);
    }
    fn stop(&mut self) {
        if self.streaming && !self.partial.is_empty() {
            self.latest = std::mem::take(&mut self.partial);
            self.incomplete = true;
        }
        self.streaming = false;
        self.message_id = None;
    }
    fn view(&self) -> Option<(&'static str, &str)> {
        if self.streaming && !self.partial.is_empty() {
            Some(("正在接收原生文本", &self.partial))
        } else if !self.latest.is_empty() {
            Some((
                if self.incomplete {
                    "最近原生文本（可能不完整）"
                } else {
                    "最近原生回复"
                },
                &self.latest,
            ))
        } else {
            None
        }
    }
}

pub(super) fn running(row: &V) -> bool {
    matches!(string(&row["status"]), "running" | "pending")
}
fn terminal(row: &V) -> bool {
    matches!(string(&row["status"]), "completed" | "failed" | "aborted")
}
fn id(row: &V) -> Option<&str> {
    row["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 256)
}
fn same_owner(a: &V, b: &V) -> bool {
    ["parentToolCallId", "sessionFile"]
        .into_iter()
        .all(|k| match (a[k].as_str(), b[k].as_str()) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        })
}
fn owner(row: &V) -> String {
    // This value is a private equality fence, not a persisted path or command.
    serde_json::to_string(&json!([row["parentToolCallId"], row["sessionFile"]])).unwrap_or_default()
}
fn owner_matches(saved: &str, current: &V) -> bool {
    let Ok(old) = serde_json::from_str::<V>(saved) else {
        return false;
    };
    same_owner(
        &json!({"parentToolCallId":old[0],"sessionFile":old[1]}),
        current,
    )
}
fn project_text(v: &V, n: usize) -> V {
    V::String(short(string(v), n))
}
fn project_progress(p: &V, depth: usize) -> V {
    let mut out = json!({});
    for k in [
        "id",
        "agent",
        "status",
        "description",
        "task",
        "assignment",
        "lastIntent",
        "currentTool",
        "currentToolIntent",
        "resolvedModel",
        "stage",
    ] {
        if let Some(v) = p.get(k).filter(|v| v.is_string()) {
            out[k] = project_text(v, 4000);
        }
    }
    for k in [
        "index",
        "toolCount",
        "requests",
        "tokens",
        "contextTokens",
        "contextWindow",
        "cost",
        "durationMs",
        "completionPercent",
    ] {
        if p[k].is_number() {
            out[k] = p[k].clone();
        }
    }
    for k in ["retryState", "retryFailure"] {
        let d = &p[k];
        if d.is_object() {
            out[k] = json!({"attempt":d["attempt"],"maxAttempts":d["maxAttempts"],"delayMs":d["delayMs"],"errorMessage":project_text(&d["errorMessage"],2000)});
        }
    }
    if let Some(lines) = p["recentOutput"].as_array() {
        out["recentOutput"] = V::Array(
            lines
                .iter()
                .rev()
                .take(8)
                .rev()
                .map(|x| project_text(x, 1000))
                .collect(),
        );
    }
    if let Some(tools) = p["recentTools"].as_array() {
        out["recentTools"]=V::Array(tools.iter().rev().take(8).rev().map(|t|json!({"tool":project_text(&t["tool"],150),"intent":project_text(&t["intent"],500),"isError":t["isError"]})).collect());
    }
    // Native TaskToolDetails nested progress, not a separately addressable RPC roster.
    if depth < MAX_PROGRESS_DEPTH {
        if let Some(rows) = p["inflightTaskDetails"]["progress"].as_array() {
            out["inflightTaskDetails"] = json!({"progress":rows.iter().take(12).map(|r|project_progress(r,depth+1)).collect::<Vec<_>>()});
        }
    }
    out
}
fn project_worker(v: &V) -> V {
    let mut out = json!({});
    for k in [
        "id",
        "index",
        "agent",
        "agentSource",
        "status",
        "description",
        "task",
        "assignment",
        "sessionFile",
        "parentToolCallId",
        "lastUpdate",
        "detached",
    ] {
        if let Some(d) = v.get(k) {
            out[k] = d.clone();
        }
    }
    if v["progress"].is_object() {
        out["progress"] = project_progress(&v["progress"], 0);
    }
    out
}
fn project_todos(phases: &V) -> Option<V> {
    let phases = phases.as_array()?;
    Some(V::Array(phases.iter().take(12).map(|phase|json!({
        "name":project_text(&phase["name"],300),
        "tasks":phase["tasks"].as_array().into_iter().flatten().take(40).filter_map(|task|{
            let status=string(&task["status"]);
            if !matches!(status,"pending"|"in_progress"|"completed"|"abandoned") || !task["content"].is_string() {return None;}
            Some(json!({"content":project_text(&task["content"],1000),"status":status}))
        }).collect::<Vec<_>>()
    })).collect()))
}
fn todo_update(event: &V) -> Option<V> {
    match string(&event["type"]) {
        "todo_updated" => project_todos(&event["phases"]),
        "todo_auto_clear" => Some(json!([])),
        "tool_execution_end"
            if event["toolName"] == "todo"
                && event["isError"] != true
                && event["result"]["details"]["uncommitted"].is_null() =>
        {
            project_todos(&event["result"]["details"]["phases"])
        }
        _ => None,
    }
}
fn error_update(event: &V) -> Option<String> {
    match string(&event["type"]) {
        "message_end" if event["message"]["stopReason"] == "error" => {
            Some(short(string(&event["message"]["errorMessage"]), 2000))
        }
        "tool_execution_end" if event["isError"] == true => {
            let detail = event["result"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| b["text"].as_str())
                .take(2)
                .collect::<Vec<_>>()
                .join("\n");
            Some(format!(
                "{}：{}",
                short(string(&event["toolName"]), 200),
                short(&detail, 1800)
            ))
        }
        _ => None,
    }
    .filter(|s| !s.is_empty())
}

impl Live {
    pub(crate) fn worker_observations(&self, id: &str) -> Option<&ObservationHistory> {
        self.hub.observations.get(id)
    }
    fn observe_worker_status(&mut self, id: &str, source: ObservationSource) {
        if let Some(row) = self.workers.iter().find(|w| worker_id(w) == Some(id)) {
            self.hub
                .observations
                .entry(id.to_owned())
                .or_default()
                .record(observed_status(&row["status"]), source);
        }
    }
    pub fn worker_parent_tool(&self, id: &str) -> Option<&V> {
        self.hub.parent_tools.get(id)
    }
    pub fn worker_output(&self, id: &str) -> Option<(&'static str, &str)> {
        self.hub.output.get(id).and_then(WorkerOutput::view)
    }
    pub fn worker_note(&self, id: &str) -> Option<&str> {
        self.hub.notes.get(id).map(String::as_str)
    }
    pub fn worker_error(&self, id: &str) -> Option<&str> {
        self.hub.errors.get(id).map(String::as_str)
    }
    pub fn worker_todos(&self, id: &str) -> Option<&V> {
        self.hub.todos.get(id)
    }
    pub fn worker_parent_todos(&self) -> Option<&V> {
        self.hub.parent_todos.as_ref()
    }
    pub fn worker_subscription(&self) -> Option<bool> {
        self.hub.subscription
    }
    pub fn worker_offset(&self, id: &str) -> u64 {
        self.hub.offsets.get(id).copied().unwrap_or(0)
    }
    pub fn worker_busy(&self, id: &str) -> bool {
        self.pending.values().any(|p| {
            p.reference == id
                && matches!(
                    p.command.as_str(),
                    "get_subagent_messages" | "cancel_subagent" | "steer_subagent"
                )
        })
    }
    pub fn worker_pause_pending(&self) -> bool {
        self.pending.values().any(|p| p.command == "set_paused")
    }
    pub fn worker_roster_pending(&self) -> bool {
        self.pending.values().any(|p| p.command == "get_subagents")
    }
    /// Host-local identity of one observed worker lifecycle, including across reconnects.
    pub(crate) fn worker_binding(&self, id: &str) -> Option<uuid::Uuid> {
        self.hub.bindings.get(id).copied()
    }
    pub(crate) fn ensure_worker_binding(
        &self,
        id: &str,
        binding: Option<uuid::Uuid>,
    ) -> Result<()> {
        ensure!(
            binding.is_some() && self.worker_binding(id) == binding,
            "Agent 已替换或连接已变化，操作未发送"
        );
        Ok(())
    }
    pub(crate) fn worker_pending_label(&self, id: &str) -> &'static str {
        let pending = self.pending.values().find(|p| {
            p.reference == id
                && matches!(
                    p.command.as_str(),
                    "get_subagent_messages" | "cancel_subagent" | "steer_subagent"
                )
        });
        match pending {
            Some(p) if p.sent.elapsed() >= Duration::from_secs(60) => {
                "响应超时，结果未知；不会自动重发"
            }
            Some(p) => match p.command.as_str() {
                "get_subagent_messages" => "等待原生记录",
                "cancel_subagent" => "等待停止确认",
                "steer_subagent" => "等待补充要求确认",
                _ => "等待 OMP 响应",
            },
            None => "等待 OMP 响应",
        }
    }
    pub fn worker_confirming(&self, id: &str) -> bool {
        self.hub
            .confirm_stop
            .as_ref()
            .is_some_and(|(target, armed)| {
                target == id && armed.elapsed() < Duration::from_secs(30)
            })
    }
    pub fn worker_arm_stop(&mut self, id: &str) -> Result<bool> {
        ensure!(
            self.ready
                && !self.worker_busy(id)
                && self
                    .workers
                    .iter()
                    .any(|w| worker_id(w) == Some(id) && running(w)),
            "连接不可用或该 Agent 已不在可停止的运行状态"
        );
        if self.worker_confirming(id) {
            self.hub.confirm_stop = None;
            Ok(true)
        } else {
            self.hub.confirm_stop = Some((id.to_owned(), Instant::now()));
            Ok(false)
        }
    }
    pub fn worker_clear_confirmation(&mut self) {
        self.hub.confirm_stop = None;
    }
    pub(super) fn validate_worker_command(&self, v: &V) -> Result<()> {
        match string(&v["type"]) {
            "get_subagents" => ensure!(
                self.ready && !self.worker_roster_pending(),
                "请等待 OMP 连接或当前刷新完成"
            ),
            "set_paused" => ensure!(
                self.ready
                    && self.state_data["paused"].is_boolean()
                    && v["paused"].is_boolean()
                    && !self.worker_pause_pending(),
                "暂停状态未知或正在等待 OMP 确认"
            ),
            "get_subagent_messages" | "cancel_subagent" | "steer_subagent" => {
                let id = v["subagentId"].as_str().context("缺少子 Agent ID")?;
                ensure!(
                    self.ready && !self.worker_busy(id),
                    "连接不可用或此 Agent 正在等待 RPC 确认"
                );
                let row = self
                    .workers
                    .iter()
                    .find(|w| worker_id(w) == Some(id))
                    .context("该 Agent 已不在当前会话中")?;
                if v["type"] != "get_subagent_messages" {
                    ensure!(running(row), "该 Agent 已不在运行中，操作未发送");
                    if v["type"] == "steer_subagent" {
                        ensure!(!string(&v["message"]).trim().is_empty(), "补充要求不能为空");
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn worker_owner(&self, id: &str) -> String {
        self.workers
            .iter()
            .find(|w| worker_id(w) == Some(id))
            .map(owner)
            .unwrap_or_default()
    }
    fn bump_worker(&mut self, id: &str) {
        self.hub.revision = self.hub.revision.saturating_add(1);
        self.hub.revisions.insert(id.into(), self.hub.revision);
    }
    pub(super) fn worker_revision(&self) -> u64 {
        self.hub.revision
    }
    pub(super) fn worker_instance(&self, id: &str) -> u64 {
        self.hub.instances.get(id).copied().unwrap_or(0)
    }
    fn new_worker_instance(&mut self, id: &str) {
        self.bump_worker(id);
        self.hub.instances.insert(id.into(), self.hub.revision);
        self.hub.bindings.insert(id.into(), uuid::Uuid::new_v4());
    }
    fn forget_worker_details(&mut self, id: &str) {
        self.worker_messages.remove(id);
        self.hub.offsets.remove(id);
        self.hub.notes.remove(id);
        self.hub.errors.remove(id);
        self.hub.todos.remove(id);
        self.hub.output.remove(id);
        self.hub.observations.remove(id);
        if self.worker_confirming(id) {
            self.hub.confirm_stop = None;
        }
    }
    fn prune_workers(&mut self) {
        let mut inactive = self
            .workers
            .iter()
            .filter(|r| !running(r))
            .filter_map(worker_id)
            .map(|id| {
                (
                    self.hub.revisions.get(id).copied().unwrap_or(0),
                    id.to_owned(),
                )
            })
            .collect::<Vec<_>>();
        inactive.sort();
        let remove = inactive.len().saturating_sub(RETAIN_INACTIVE);
        for (_, id) in inactive.into_iter().take(remove) {
            self.workers.retain(|w| worker_id(w) != Some(&id));
            self.hub.revisions.remove(&id);
            self.hub.instances.remove(&id);
            self.hub.bindings.remove(&id);
            self.forget_worker_details(&id);
        }
    }
    pub(super) fn worker_lifecycle(&mut self, p: &V) -> bool {
        let Some(id) = id(p) else {
            return false;
        };
        let status = string(&p["status"]);
        if !matches!(status, "started" | "completed" | "failed" | "aborted") {
            return false;
        }
        let pos = self.workers.iter().position(|r| worker_id(r) == Some(id));
        let mut row = project_worker(p);
        row["status"] = V::String(
            if status == "started" {
                "running"
            } else {
                status
            }
            .into(),
        );
        if let Some(i) = pos {
            let old = &self.workers[i];
            if !same_owner(old, p) {
                if status != "started" || running(old) {
                    return false;
                }
                self.forget_worker_details(id);
                self.new_worker_instance(id);
                self.workers[i] = row;
            } else if status == "started" && !running(old) {
                // A new lifecycle may reuse the same scoped ID. Reset old observations.
                self.forget_worker_details(id);
                self.new_worker_instance(id);
                self.workers[i] = row;
            } else {
                let dst = &mut self.workers[i];
                if let Some(o) = row.as_object() {
                    for (k, v) in o {
                        dst[k] = v.clone();
                    }
                }
            }
        } else {
            // A terminal event can follow a subscription after the start; keep
            // the observed terminal outcome, not an invented start time.
            self.workers.push(row);
            self.new_worker_instance(id);
        }
        if status != "started" {
            if let Some(output) = self.hub.output.get_mut(id) {
                output.stop();
            }
        }
        if status != "started" && self.worker_confirming(id) {
            self.hub.confirm_stop = None;
        }
        self.bump_worker(id);
        self.observe_worker_status(id, ObservationSource::Lifecycle);
        self.prune_workers();
        true
    }
    pub(super) fn worker_progress(&mut self, p: &V) -> bool {
        let progress = &p["progress"];
        let Some(id) = id(progress) else {
            return false;
        };
        let Some(i) = self.workers.iter().position(|r| worker_id(r) == Some(id)) else {
            return false;
        };
        let w = &mut self.workers[i];
        if !same_owner(w, p) || terminal(w) {
            return false;
        }
        // Native identity is progress.id, not the non-unique (index, agent).
        for k in [
            "index",
            "agent",
            "agentSource",
            "task",
            "assignment",
            "sessionFile",
            "parentToolCallId",
            "detached",
        ] {
            if let Some(v) = p.get(k) {
                w[k] = v.clone();
            }
        }
        if matches!(
            string(&progress["status"]),
            "pending" | "running" | "completed" | "failed" | "aborted"
        ) {
            w["status"] = progress["status"].clone();
        }
        w["progress"] = project_progress(progress, 0);
        if !running(w) && self.worker_confirming(id) {
            self.worker_clear_confirmation();
        }
        self.bump_worker(id);
        self.observe_worker_status(id, ObservationSource::Progress);
        self.prune_workers();
        true
    }
    pub(super) fn merge_worker_roster(&mut self, rows: &V, at: u64) {
        let Some(rows) = rows.as_array() else {
            return;
        };
        let mut seen = HashSet::new();
        for row in rows {
            let Some(id) = id(row) else {
                continue;
            };
            if !seen.insert(id.to_owned()) {
                continue;
            }
            // A roster requested before a newer event cannot rewind that event.
            if self.hub.revisions.get(id).is_some_and(|rev| *rev > at) {
                continue;
            }
            if let Some(i) = self.workers.iter().position(|r| worker_id(r) == Some(id)) {
                if terminal(&self.workers[i]) && same_owner(&self.workers[i], row) {
                    continue;
                }
                if !same_owner(&self.workers[i], row) {
                    self.forget_worker_details(id);
                    self.new_worker_instance(id);
                }
                let old = &mut self.workers[i];
                let projected = project_worker(row);
                if let Some(o) = projected.as_object() {
                    for (k, v) in o {
                        old[k] = v.clone();
                    }
                }
            } else {
                self.workers.push(project_worker(row));
                self.new_worker_instance(id);
            }
            self.bump_worker(id);
            self.observe_worker_status(id, ObservationSource::Roster);
        }
        let missing = self
            .workers
            .iter()
            .filter(|r| running(r))
            .filter_map(worker_id)
            .filter(|id| {
                !seen.contains(*id) && self.hub.revisions.get(*id).is_none_or(|rev| *rev <= at)
            })
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for id in missing {
            if let Some(w) = self
                .workers
                .iter_mut()
                .find(|r| worker_id(r) == Some(id.as_str()))
            {
                // Absence only establishes not listed; it does not prove success/failure.
                w["status"] = json!("not_listed");
            }
            if self.worker_confirming(&id) {
                self.worker_clear_confirmation();
            }
            if let Some(output) = self.hub.output.get_mut(&id) {
                output.stop();
            }
            self.bump_worker(&id);
            self.observe_worker_status(&id, ObservationSource::RosterMissing);
        }
        self.prune_workers();
    }
    pub(super) fn worker_event(&mut self, p: &V) {
        let Some(id) = id(p) else {
            return;
        };
        if !self.workers.iter().any(|w| worker_id(w) == Some(id)) {
            return;
        }
        let e = &p["event"];
        let active = self
            .workers
            .iter()
            .find(|row| worker_id(row) == Some(id))
            .is_some_and(running);
        if e["type"] == "turn_start" && active {
            self.hub.output.entry(id.into()).or_default().start(e);
        }
        if e["message"]["role"] == "assistant" {
            match string(&e["type"]) {
                "message_start" if active => self.hub.output.entry(id.into()).or_default().start(e),
                "message_update" if active => {
                    self.hub.output.entry(id.into()).or_default().update(e)
                }
                // The live v19.9.2 child event bus forwards turn_end.message,
                // not necessarily assistant message_end. Both are authoritative.
                "message_end" | "turn_end" => self.hub.output.entry(id.into()).or_default().end(e),
                _ => {}
            }
        }
        if let Some(t) = todo_update(e) {
            self.hub.todos.insert(id.to_owned(), t);
        }
        if let Some(error) = error_update(e) {
            self.hub.errors.insert(id.to_owned(), error);
        }
    }
    pub(super) fn worker_parent_state(&mut self, d: &V) {
        if let Some(t) = project_todos(&d["todoPhases"]) {
            self.hub.parent_todos = Some(t);
        }
    }
    pub(super) fn worker_parent_event(&mut self, e: &V) {
        if let Some(t) = todo_update(e) {
            self.hub.parent_todos = Some(t);
        }
        let kind = string(&e["type"]);
        if !matches!(kind, "tool_execution_start" | "tool_execution_end") {
            return;
        }
        let Some(id) = e["toolCallId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 256)
        else {
            return;
        };
        // An asynchronous task tool can return long before its child completes.
        // Keep only native identity, name, intent and observed result state, never tool args.
        let record = self
            .hub
            .parent_tools
            .entry(id.to_owned())
            .or_insert_with(|| json!({"toolCallId":id}));
        if e["toolName"].is_string() {
            record["toolName"] = project_text(&e["toolName"], 200);
        }
        if e["intent"].is_string() {
            record["intent"] = project_text(&e["intent"], 500);
        }
        record["status"] = json!(if kind == "tool_execution_start" {
            "running"
        } else if e["isError"] == true {
            "error"
        } else {
            "returned"
        });
        self.hub.parent_order.retain(|old| old != id);
        self.hub.parent_order.push_back(id.to_owned());
        while self.hub.parent_order.len() > 256 {
            let index = self
                .hub
                .parent_order
                .iter()
                .position(|old| {
                    !self
                        .workers
                        .iter()
                        .any(|w| w["parentToolCallId"] == old.as_str())
                })
                .unwrap_or(0);
            if let Some(old) = self.hub.parent_order.remove(index) {
                self.hub.parent_tools.remove(&old);
            }
        }
    }
    pub(super) fn worker_failure(&mut self, p: &Pending, error: &str) {
        if p.command == "set_subagent_subscription" {
            self.hub.subscription = Some(false);
        }
        if matches!(
            p.command.as_str(),
            "get_subagent_messages" | "cancel_subagent" | "steer_subagent"
        ) && self.worker_current_pending(p)
        {
            self.hub
                .notes
                .insert(p.reference.clone(), short(error, 1200));
        }
    }
    fn worker_current_pending(&self, p: &Pending) -> bool {
        self.worker_instance(&p.reference) == p.worker_instance
            && self
                .workers
                .iter()
                .find(|w| worker_id(w) == Some(p.reference.as_str()))
                .is_some_and(|w| owner_matches(&p.worker_owner, w))
    }
    pub(super) fn worker_response(&mut self, p: &Pending, d: &V) {
        if !self.worker_current_pending(p) {
            return;
        }
        let id = &p.reference;
        let note = match p.command.as_str() {
            "cancel_subagent" => match d["cancelled"].as_bool() {
                Some(true) => "OMP 确认已发出强制停止，等待最终生命周期状态".to_owned(),
                Some(false) => "OMP 未取消：该 Agent 已不在可停止的运行状态".to_owned(),
                None => "OMP 返回的停止结果无效，状态未知".to_owned(),
            },
            "steer_subagent" => "OMP 已接受补充要求；不代表执行已完成".to_owned(),
            "get_subagent_messages" => {
                let Some(next) = d["nextByte"].as_u64() else {
                    return;
                };
                let Some(from) = d["fromByte"].as_u64() else {
                    return;
                };
                let reset = d["reset"] == true;
                let expected = self
                    .workers
                    .iter()
                    .find(|w| worker_id(w) == Some(id.as_str()))
                    .and_then(|w| w["sessionFile"].as_str());
                if !d["sessionFile"].is_string()
                    || expected.is_some_and(|f| d["sessionFile"] != f)
                    || next < from
                    || (reset && from != 0)
                    || (!reset && from != p.from_byte)
                    || !d["messages"].is_array()
                {
                    self.hub.notes.insert(
                        id.clone(),
                        "记录响应与当前 Agent 或字节位置不匹配，未采用".into(),
                    );
                    return;
                }
                if from != 0 && self.worker_offset(id) != from {
                    return;
                }
                let dst = self.worker_messages.entry(id.clone()).or_default();
                if from == 0 || reset {
                    dst.clear();
                }
                // Keep renderable transcript portions only; no opaque tool arguments or binary content.
                for msg in d["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .rev()
                    .take(200)
                    .rev()
                {
                    let body = if let Some(t) = msg["content"].as_str() {
                        short(t, 4000)
                    } else {
                        msg["content"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|b| b["text"].as_str())
                            .take(10)
                            .map(|t| short(t, 2000))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    if !body.is_empty() {
                        dst.push(json!({"role":project_text(&msg["role"],100),"content":short(&body,4000)}));
                    }
                }
                if dst.len() > 200 {
                    dst.drain(..dst.len() - 200);
                }
                self.hub.offsets.insert(id.clone(), next);
                if reset {
                    "原生记录已重置，已重新读取".into()
                } else if next == from {
                    "没有新的完整记录".into()
                } else {
                    "已读取原生记录（展示最近文本）".into()
                }
            }
            _ => return,
        };
        self.hub.notes.insert(id.clone(), note);
    }
}
// Separate alias avoids shadowing the native id helper in local bindings.
fn worker_id(v: &V) -> Option<&str> {
    id(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn start(id: &str, parent: &str) -> V {
        json!({"id":id,"index":0,"agent":"same","status":"started","parentToolCallId":parent})
    }
    #[test]
    fn stale_worker_control_binding_is_rejected_after_same_owner_restart_or_reconnect() {
        let mut s = Live::default();
        s.worker_lifecycle(&start("A", "x"));
        let old = s.worker_binding("A");
        let instance = s.worker_instance("A");
        assert!(s.ensure_worker_binding("A", old).is_ok());
        s.record_command(
            "old-ack",
            &json!({"type":"cancel_subagent","subagentId":"A"}),
            false,
        );
        let stale = s.pending.remove("old-ack").unwrap();
        s.worker_lifecycle(&json!({"id":"A","status":"completed","parentToolCallId":"x"}));
        s.worker_lifecycle(&start("A", "x"));
        assert_ne!(s.worker_instance("A"), instance);
        assert!(s.ensure_worker_binding("A", old).is_err());
        let current = s.worker_binding("A");
        assert!(s.ensure_worker_binding("A", current).is_ok());
        s.worker_response(&stale, &json!({"cancelled":true}));
        s.worker_failure(&stale, "stale failure");
        assert!(s.worker_note("A").is_none());
        let mut other = Live::default();
        other.worker_lifecycle(&start("A", "x"));
        assert!(other.ensure_worker_binding("A", current).is_err());
        assert!(other.ensure_worker_binding("missing", None).is_err());
    }
    #[test]
    fn observation_history_tracks_only_accepted_native_state_and_clears_on_reuse() {
        let mut live = Live::default();
        live.worker_lifecycle(&start("a", "p"));
        let reading = |status: &str, owner: &str| json!({"parentToolCallId":owner,"progress":{"id":"a","status":status}});
        let old = live.worker_revision();
        assert!(!live.worker_progress(&reading("failed", "wrong-owner")));
        assert!(live.worker_progress(&reading("running", "p")));
        assert!(live.worker_progress(&reading("pending", "p")));
        live.merge_worker_roster(&json!([]), old);
        let history = live.worker_observations("a").unwrap();
        assert_eq!(history.rows.len(), 2);
        assert_eq!(history.rows[0].source, ObservationSource::Lifecycle);
        assert_eq!(history.rows[1].status, "pending");
        live.merge_worker_roster(&json!([]), live.worker_revision());
        let history = live.worker_observations("a").unwrap();
        assert_eq!(history.rows.back().unwrap().status, "not_listed");
        assert_eq!(
            history.rows.back().unwrap().source,
            ObservationSource::RosterMissing
        );
        live.worker_lifecycle(&json!({"id":"a","status":"completed","parentToolCallId":"p"}));
        assert_eq!(
            live.worker_observations("a")
                .unwrap()
                .rows
                .back()
                .unwrap()
                .status,
            "completed"
        );
        live.worker_lifecycle(&start("a", "p"));
        assert_eq!(live.worker_observations("a").unwrap().rows.len(), 1);
        assert!(Live::default().worker_observations("a").is_none());
    }

    #[test]
    fn observation_history_is_bounded_and_deduplicated() {
        let mut live = Live::default();
        live.worker_lifecycle(&start("a", "p"));
        for i in 0..50 {
            let status = if i % 2 == 0 { "pending" } else { "running" };
            let event = json!({"parentToolCallId":"p","progress":{"id":"a","status":status,"toolCount":99}});
            assert!(live.worker_progress(&event));
            assert!(live.worker_progress(&event));
        }
        let history = live.worker_observations("a").unwrap();
        assert_eq!(history.rows.len(), RETAIN_OBSERVATIONS);
        assert_eq!(history.omitted, 51 - RETAIN_OBSERVATIONS);
        assert!(
            history
                .rows
                .iter()
                .zip(history.rows.iter().skip(1))
                .all(|(a, b)| a.status != b.status && a.received <= b.received)
        );
    }

    #[test]
    fn terminal_lifecycle_evidence_is_kept_after_terminal_progress_and_pruned_with_worker() {
        let mut live = Live::default();
        live.worker_lifecycle(&start("a", "p"));
        live.worker_progress(
            &json!({"parentToolCallId":"p","progress":{"id":"a","status":"completed"}}),
        );
        live.worker_lifecycle(&json!({"id":"a","status":"completed","parentToolCallId":"p"}));
        let h = live.worker_observations("a").unwrap();
        assert_eq!(h.rows.len(), 3);
        assert_eq!(h.rows[2].source, ObservationSource::Lifecycle);
        for i in 0..RETAIN_INACTIVE {
            live.worker_lifecycle(&json!({"id":format!("old{i}"),"status":"completed"}));
        }
        assert!(live.worker_observations("a").is_none());
        assert_eq!(live.hub.observations.len(), RETAIN_INACTIVE);
    }

    #[test]
    fn expired_control_stays_blocked_until_runtime_response() {
        let mut s = Live::default();
        s.ready = true;
        s.worker_lifecycle(&start("A", "x"));
        let cmd = json!({"type":"cancel_subagent","subagentId":"A"});
        s.record_command("wait", &cmd, false);
        assert_eq!(s.worker_pending_label("A"), "等待停止确认");
        s.pending.get_mut("wait").unwrap().sent = Instant::now() - Duration::from_secs(61);
        assert!(s.worker_pending_label("A").contains("结果未知"));
        assert!(s.worker_busy("A"));
        assert!(s.validate_worker_command(&cmd).is_err());
        assert!(s.worker_arm_stop("A").is_err());
        let p = s.pending.remove("wait").unwrap();
        s.worker_response(&p, &json!({"cancelled":false}));
        assert!(!s.worker_busy("A"));
        assert!(s.worker_note("A").unwrap().contains("未取消"));
    }
    #[test]
    fn stop_confirmation_expires_and_missing_roster_clears_it() {
        let mut s = Live::default();
        s.ready = true;
        s.worker_lifecycle(&start("A", "x"));
        assert!(!s.worker_arm_stop("A").unwrap());
        assert!(s.worker_confirming("A"));
        s.hub.confirm_stop = Some(("A".into(), Instant::now() - Duration::from_secs(31)));
        assert!(!s.worker_confirming("A"));
        assert!(!s.worker_arm_stop("A").unwrap()); // expired click only arms, never submits
        s.merge_worker_roster(&json!([]), s.worker_revision());
        assert!(!s.worker_confirming("A"));
        assert!(s.worker_arm_stop("A").is_err());
    }
    #[test]
    fn progress_correlates_exact_id_and_owner_and_terminal_survives_refresh() {
        let mut s = Live::default();
        s.worker_lifecycle(&start("A", "x"));
        s.worker_lifecycle(&start("B", "y"));
        let at = s.worker_revision();
        assert!(s.worker_progress(&json!({"index":0,"agent":"same","parentToolCallId":"y","progress":{"id":"B","status":"running","toolCount":7}})));
        assert_eq!(s.workers[0]["progress"], V::Null);
        assert_eq!(s.workers[1]["progress"]["toolCount"], 7);
        assert!(!s.worker_progress(
            &json!({"parentToolCallId":"x","progress":{"id":"B","status":"running"}})
        ));
        s.worker_lifecycle(&json!({"id":"B","status":"failed","parentToolCallId":"y"}));
        s.merge_worker_roster(
            &json!([{"id":"B","status":"running","parentToolCallId":"y"}]),
            at,
        );
        assert_eq!(s.workers[1]["status"], "failed");
        s.merge_worker_roster(&json!([]), s.worker_revision());
        assert_eq!(s.workers[0]["status"], "not_listed");
        assert_eq!(s.workers[1]["status"], "failed");
    }
    #[test]
    fn todo_events_are_native_and_failed_tools_dont_change_todos() {
        let mut s = Live::default();
        s.worker_lifecycle(&start("a", "p"));
        let phases = json!([{"name":"work","tasks":[{"content":"test","status":"in_progress"}]}]);
        s.worker_event(&json!({"id":"a","event":{"type":"todo_updated","phases":phases}}));
        assert_eq!(
            s.worker_todos("a").unwrap()[0]["tasks"][0]["status"],
            "in_progress"
        );
        s.worker_event(&json!({"id":"a","event":{"type":"tool_execution_end","toolName":"todo","isError":true,"result":{"details":{"phases":[]}}}}));
        assert_eq!(
            s.worker_todos("a").unwrap()[0]["tasks"][0]["content"],
            "test"
        );
        s.worker_event(&json!({"id":"a","event":{"type":"todo_auto_clear"}}));
        assert_eq!(s.worker_todos("a").unwrap(), &json!([]));
    }
    #[test]
    fn nested_progress_is_real_read_only_and_reused_owner_drops_old_records() {
        let mut s = Live::default();
        s.worker_lifecycle(&start("a", "p"));
        s.worker_progress(&json!({"parentToolCallId":"p","progress":{"id":"a","status":"running","inflightTaskDetails":{"progress":[{"id":"nested","status":"running","currentTool":"read"}]}}}));
        assert_eq!(
            s.workers[0]["progress"]["inflightTaskDetails"]["progress"][0]["id"],
            "nested"
        );
        s.worker_messages.insert(
            "a".into(),
            vec![json!({"role":"assistant","content":"old"})],
        );
        s.worker_lifecycle(&json!({"id":"a","status":"completed","parentToolCallId":"p"}));
        s.worker_lifecycle(&start("a", "new"));
        assert!(s.worker_messages.get("a").is_none());
    }
    #[test]
    fn native_child_deltas_and_turn_end_are_bounded_and_owner_scoped() {
        let mut s = Live::default();
        s.worker_lifecycle(&start("a", "p"));
        s.worker_lifecycle(&start("b", "p"));
        s.worker_event(&json!({"id":"a","event":{"type":"turn_start"}}));
        s.worker_event(&json!({"id":"a","event":{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"Native tange"}}}));
        assert_eq!(
            s.worker_output("a"),
            Some(("正在接收原生文本", "Native tange"))
        );
        assert!(s.worker_output("b").is_none());
        s.worker_event(&json!({"id":"a","event":{"type":"turn_end","message":{"role":"assistant","content":[{"type":"text","text":"Native tangent child output."}],"stopReason":"stop"}}}));
        s.worker_lifecycle(&json!({"id":"a","status":"completed","parentToolCallId":"p"}));
        assert_eq!(
            s.worker_output("a"),
            Some(("最近原生回复", "Native tangent child output."))
        );
        s.worker_event(&json!({"id":"b","event":{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"中".repeat(20_000)}}}));
        assert!(s.worker_output("b").unwrap().1.len() <= LIVE_TEXT_LIMIT);
        s.worker_lifecycle(&json!({"id":"b","status":"aborted","parentToolCallId":"p"}));
        assert_eq!(
            s.worker_output("b").unwrap().0,
            "最近原生文本（可能不完整）"
        );
    }
    #[test]
    fn async_parent_tool_return_does_not_erase_child_hierarchy() {
        let mut s = Live::default();
        s.worker_parent_event(&json!({"type":"tool_execution_start","toolCallId":"p","toolName":"task","intent":"delegate","args":{"secret":"must not retain"}}));
        s.worker_lifecycle(&start("child", "p"));
        s.worker_parent_event(&json!({"type":"tool_execution_end","toolCallId":"p","toolName":"task","isError":false}));
        let t = s.worker_parent_tool("p").unwrap();
        assert_eq!(t["toolName"], "task");
        assert_eq!(t["status"], "returned");
        assert!(t.get("args").is_none());
        assert!(running(&s.workers[0]));
    }
}
