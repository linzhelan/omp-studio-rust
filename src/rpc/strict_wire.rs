//! Restricted future strict rpc-ui transport. The normal Agent's arbitrary
//! command surface is deliberately not reused. Actual OMP phase9 lacks the
//! positive ready marker required here; no packaged runtime is approved.
use super::{Failure, Process, Profile, Result, RuntimeMode, TIMEOUT, VaultProtocol, child_path};
use serde::Deserialize;
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    io::{BufReader, Read, Write},
    path::{Component, Path, PathBuf},
    process::ChildStdin,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};
const PHYSICAL_LIMIT: usize = 1024 * 1024;
const LOGICAL_LIMIT: usize = 8 * 1024 * 1024;
const MAX_CALLS: usize = 32;
const MAX_TEXT: usize = 65536;
const MAX_FILE: usize = 1024 * 1024;
#[path = "strict_edit_contract.rs"]
mod exact_edit;
pub(crate) use exact_edit::EditPreview;
use exact_edit::{EditArgs, ReadReceipt};

// Mode is explicitly selected before launch; v3 never follows from v2's
// vault/manifest version. The v3 constructor is test-fixture only.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionMode {
    ReadWrite,
    ExactEditV3,
}
impl SessionMode {
    fn tools(self) -> &'static str {
        match self {
            Self::ReadWrite => "read,write",
            Self::ExactEditV3 => "read,write,strict_edit",
        }
    }
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::ReadWrite => &["read", "write"],
            Self::ExactEditV3 => &["read", "write", "strict_edit"],
        }
    }
    fn capability(self, protocol: VaultProtocol) -> u8 {
        match self {
            Self::ReadWrite => protocol.capability_version(),
            Self::ExactEditV3 => 3,
        }
    }
    fn marker(self) -> &'static str {
        match self {
            Self::ReadWrite => "approved_file_read_write",
            Self::ExactEditV3 => "approved_file_read_write_literal_edit",
        }
    }
}

fn args(profile: &Profile, session: &str, mode: SessionMode) -> Vec<OsString> {
    [
        "--mode",
        "rpc-ui",
        "--session-id",
        session,
        "--no-tools",
        "--tools",
        mode.tools(),
        "--approval-mode",
        "always-ask",
        "--untrusted-project",
        "--no-extensions",
        "--no-skills",
        "--no-rules",
        "--no-context-files",
        "--no-lsp",
        "--no-title",
        "--thinking",
        "off",
        "--model",
    ]
    .into_iter()
    .map(OsString::from)
    .chain(std::iter::once(profile.manifest.selection.wire().into()))
    .collect()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadyMarker {
    capability_version: u8,
    profile_id: String,
    mode: String,
    provider: String,
    model_id: String,
    session_id: String,
    active_tools: Vec<String>,
    key_storage: String,
}
fn tools_match(names: &[String], mode: SessionMode) -> bool {
    let expected = mode.names();
    names.len() == expected.len() && expected.iter().all(|name| names.iter().any(|n| n == *name))
}
fn ready(frame: &V, profile: &Profile, session: &str, mode: SessionMode) -> Result<usize> {
    if frame["type"] != "ready"
        || frame["protocolVersion"] != 1
        || frame["supportedProtocolVersions"] != json!([1, 2])
        || frame["supportsBashExcludeFromContext"] != false
    {
        return Err(Failure::Capability);
    }
    let cap: ReadyMarker =
        serde_json::from_value(frame["studioStrict"].clone()).map_err(|_| Failure::Capability)?;
    let protocol = profile.manager.runtime.pin.protocol;
    if cap.capability_version != mode.capability(protocol)
        || cap.profile_id != profile.manifest.id
        || cap.mode != mode.marker()
        || cap.provider != profile.manifest.selection.provider
        || cap.model_id != profile.manifest.selection.model
        || cap.session_id != session
        || !tools_match(&cap.active_tools, mode)
        || cap.key_storage != protocol.key_storage()
    {
        return Err(Failure::Capability);
    }
    frame["maxFrameBytes"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n >= MAX_TEXT + 512)
        .map(|n| n.min(PHYSICAL_LIMIT))
        .ok_or(Failure::Capability)
}
fn state(frame: &V, profile: &mut Profile, session: &str, mode: SessionMode) -> Result<()> {
    let d = &frame["data"];
    let names: Option<Vec<String>> = d["dumpTools"].as_array().map(|a| {
        a.iter()
            .filter_map(|r| r["name"].as_str().map(str::to_owned))
            .collect()
    });
    if frame["type"] != "response"
        || frame["command"] != "get_state"
        || frame["success"] != true
        || d["sessionId"] != session
        || d["model"]["provider"] != profile.manifest.selection.provider
        || d["model"]["id"] != profile.manifest.selection.model
        || d["model"]["api"] != "openai-completions"
        || d["model"]["baseUrl"]
            .as_str()
            .and_then(|url| super::endpoint(url).ok())
            .as_deref()
            != Some(profile.manifest.selection.base_url())
        || d["isStreaming"] != false
        || d["isSettled"] != true
        || d["isCompacting"] != false
        || d["hasPendingAsyncWork"] != false
        || d["queuedMessageCount"] != 0
        || !names.as_ref().is_some_and(|n| tools_match(n, mode))
        || d["dumpTools"]
            .as_array()
            .is_none_or(|a| a.len() != mode.names().len())
    {
        return Err(Failure::Protocol);
    }
    // Do not resume a host/stock journal. Lazy session file must be inside
    // this verified dedicated agent's sessions directory, on a plain local path.
    let file = PathBuf::from(d["sessionFile"].as_str().ok_or(Failure::Protocol)?);
    let path_ok = file.is_absolute()
        && file.extension().is_some_and(|e| e == "jsonl")
        && !file
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir));
    if !path_ok {
        return Err(Failure::Protocol);
    }
    let agent = child_path(
        &profile
            .layout
            .agent
            .canonicalize()
            .map_err(|_| Failure::Protocol)?,
    )?;
    let parent = child_path(
        &file
            .parent()
            .ok_or(Failure::Protocol)?
            .canonicalize()
            .map_err(|_| Failure::Protocol)?,
    )?;
    if !under_sessions(&parent, &agent.join("sessions")) {
        return Err(Failure::Protocol);
    }
    // New-session-only adapter. It does not restore a pre-existing journal.
    match std::fs::symlink_metadata(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err(Failure::Protocol),
    }
    if profile.manager.runtime.pin.protocol == VaultProtocol::DedicatedV2 {
        profile.layout.session_journal = Some(file);
        profile.layout.verify_dirs()?;
    }
    Ok(())
}
fn under_sessions(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        PathBuf::from(a.to_string_lossy().to_lowercase())
            .starts_with(PathBuf::from(b.to_string_lossy().to_lowercase()))
    }
    #[cfg(not(windows))]
    {
        a.starts_with(b)
    }
}
fn literal_prompt(text: &str) -> bool {
    if text.len() > MAX_TEXT || text.trim().is_empty() || text.contains('@') {
        return false;
    } // no implicit references
    let prefix = text.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}')
    });
    !prefix.starts_with(['!', '/', '@'])
        && !text
            .chars()
            .any(|c| c == '\u{7f}' || ((c as u32) < 32 && !matches!(c, '\r' | '\n' | '\t')))
}
fn path_ok(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 512 || raw.starts_with('/') || raw.contains(['\\', ':']) {
        return false;
    }
    for part in raw.split('/') {
        let lower = part.to_ascii_lowercase();
        let stem = lower.split('.').next().unwrap_or("");
        let device = matches!(stem, "con" | "prn" | "aux" | "nul")
            || (stem.len() == 4
                && (stem.starts_with("com") || stem.starts_with("lpt"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9'));
        if part.is_empty()
            || part.starts_with('.')
            || part.ends_with(['.', ' '])
            || device
            || matches!(
                stem,
                "auth" | "credential" | "credentials" | "secret" | "secrets"
            )
            || lower == "agent.db"
            || !part
                .chars()
                .all(|c| c.is_alphanumeric() || "-_+.@ ".contains(c))
        {
            return false;
        }
    }
    let lower = raw.to_ascii_lowercase();
    ![
        ".db",
        ".db-wal",
        ".db-shm",
        ".db-journal",
        ".sqlite",
        ".sqlite3",
        ".zip",
        ".tar",
        ".gz",
        ".7z",
        ".rar",
        ".exe",
        ".dll",
        ".node",
        ".so",
        ".dylib",
        ".pem",
        ".key",
        ".pfx",
        ".p12",
        ".der",
        ".crt",
        ".pdf",
        ".doc",
        ".docx",
        ".xls",
        ".xlsx",
        ".ppt",
        ".pptx",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
}
#[derive(Clone, PartialEq, Eq)]
struct FileCall {
    tool: String,
    path: String,
    content: Option<String>,
    edit: Option<EditArgs>,
    preview: Option<EditPreview>,
    digest: [u8; 32],
}
impl FileCall {
    fn decode(frame: &V, mode: SessionMode) -> Result<Self> {
        let tool = frame["toolName"].as_str().ok_or(Failure::Protocol)?;
        let args = frame["args"].as_object().ok_or(Failure::Protocol)?;
        let path = args
            .get("path")
            .and_then(V::as_str)
            .filter(|p| path_ok(p))
            .ok_or(Failure::Protocol)?;
        let edit = if mode == SessionMode::ExactEditV3 && tool == "strict_edit" {
            Some(EditArgs::decode(&frame["args"])?)
        } else {
            None
        };
        let content = match tool {
            "strict_edit" if edit.is_some() => None,
            "read" if args.len() == 1 => None,
            "write" if args.len() == 2 => Some(
                args.get("content")
                    .and_then(V::as_str)
                    .filter(|s| s.len() <= MAX_FILE && !s.contains('\0'))
                    .ok_or(Failure::Protocol)?
                    .to_owned(),
            ),
            _ => return Err(Failure::Protocol),
        };
        let digest = Sha256::digest(
            serde_json::to_vec(&if let Some(edit) = &edit {
                json!([tool, edit])
            } else {
                json!([tool, path, content])
            })
            .map_err(|_| Failure::Protocol)?,
        )
        .into();
        Ok(Self {
            tool: tool.into(),
            path: path.into(),
            content,
            edit,
            preview: None,
            digest,
        })
    }
}
/// Unique, non-replayable review token. Caller must render the exact path and
/// full write content before presenting an explicit one-time approval.
pub(crate) struct Approval {
    id: String,
    call_id: String,
    call: FileCall,
}
impl Approval {
    pub(crate) fn call_id(&self) -> &str {
        &self.call_id
    }
    pub(crate) fn tool(&self) -> &str {
        &self.call.tool
    }
    pub(crate) fn path(&self) -> &str {
        &self.call.path
    }
    pub(crate) fn content(&self) -> Option<&str> {
        self.call.content.as_deref()
    }
    pub(crate) fn edit_review(&self) -> Option<String> {
        self.call.edit.as_ref()?.review_json().ok()
    }
    pub(crate) fn edit_expected_sha(&self) -> Option<&str> {
        self.call.edit.as_ref().map(EditArgs::expected_sha)
    }
    pub(crate) fn edit_preview(&self) -> Option<&EditPreview> {
        self.call.preview.as_ref()
    }
}
// Legacy read/write retain their existing one-call protocol compatibility.
// Exact-edit v3 must spell its one-time grant explicitly, never plain Approve.
fn approval_choice(mode: SessionMode, tool: &str, choices: &[V]) -> Option<&'static str> {
    if choices.len() != 2 || choices[1] != "Deny" {
        return None;
    }
    match choices[0].as_str() {
        Some("Approve Once") => Some("Approve Once"),
        Some("Approve") if mode != SessionMode::ExactEditV3 || tool != "strict_edit" => {
            Some("Approve")
        }
        _ => None,
    }
}
struct PendingApproval {
    call_id: String,
    digest: [u8; 32],
    approve: String,
}
pub(crate) enum Event {
    /// Exact positive response for the currently issued prompt, not settlement.
    PromptAccepted,
    /// Exact native strict empty-output warning, no raw provider diagnostics.
    EmptyOutput,
    Approval(Approval),
    // Actual native message frames; never route raw diagnostics into logs.
    Message(V),
    ToolFinished,
    EditFinished {
        call_id: String,
        preview: EditPreview,
    },
    EditRefused,
    Settled,
    Aborted,
    Notice,
}
pub(crate) struct StrictSession {
    process: Process,
    mode: SessionMode,
    read_receipt: Option<ReadReceipt>,
    stdin: Option<ChildStdin>,
    rx: Receiver<Result<V>>,
    frame_limit: usize,
    session_id: String,
    next: u64,
    busy: Option<String>,
    prompt_accepted: bool,
    empty_output: bool,
    abort_request: Option<String>,
    pending_settle: bool,
    failed: bool,
    calls: HashMap<String, FileCall>,
    approvals: HashMap<String, PendingApproval>,
    used_ids: HashSet<String>,
    authorized: HashSet<String>,
    decided: HashSet<String>,
    // Last field: owns verified executable and dedicated profile lock for
    // this child's lifetime. No stock Runtime/Session is ever mutated.
    _profile: Profile,
}
pub(super) fn launch(profile: Profile) -> Result<StrictSession> {
    if profile.manager.runtime.pin.mode != RuntimeMode::ReadWrite {
        return Err(Failure::Disabled);
    }
    launch_mode(profile, SessionMode::ReadWrite)
}
pub(super) fn launch_edit_production(profile: Profile) -> Result<StrictSession> {
    let pin = super::approved_release_for(RuntimeMode::ExactEditV3)?;
    if profile.manager.runtime.pin.mode != RuntimeMode::ExactEditV3
        || profile.manager.runtime.pin.sha256 != pin.sha256
    {
        return Err(Failure::Identity);
    }
    launch_mode(profile, SessionMode::ExactEditV3)
}
#[cfg(all(test, windows))]
pub(super) fn launch_edit_fixture(profile: Profile) -> Result<StrictSession> {
    if profile.manager.runtime.pin.mode != RuntimeMode::ExactEditV3
        || profile.manager.runtime.pin.sha256 != super::V3_WINDOWS_FIXTURE_PIN.sha256
        || !super::disposable_hosted()
        || profile.layout.fixture_proxy_port.is_none()
    {
        return Err(Failure::Disabled);
    }
    launch_mode(profile, SessionMode::ExactEditV3)
}
fn launch_mode(mut profile: Profile, mode: SessionMode) -> Result<StrictSession> {
    if mode == SessionMode::ExactEditV3
        && (profile.manager.runtime.pin.protocol != VaultProtocol::DedicatedV2
            || profile.manager.runtime.pin.mode != RuntimeMode::ExactEditV3)
    {
        return Err(Failure::Disabled);
    }
    let session_id = uuid::Uuid::new_v4().to_string();
    let argv = args(&profile, &session_id, mode);
    let cmd = profile.command(&argv, true, true)?;
    let mut process = Process::start(cmd)?;
    #[cfg(all(test, windows))]
    if profile.layout.fixture_proxy_port.is_some() {
        super::record_windows_gui_session_phase("child_spawned", None);
    }
    let stdin = process.child.stdin.take().ok_or(Failure::Launch)?;
    let stdout = process.child.stdout.take().ok_or(Failure::Launch)?;
    let mut stderr = process.child.stderr.take().ok_or(Failure::Launch)?;
    let (tx, rx) = mpsc::sync_channel(4);
    thread::Builder::new()
        .spawn(move || {
            let mut decoder = super::super::FrameDecoder::default();
            let mut reader = BufReader::new(stdout);
            loop {
                let line = match super::super::read_record(&mut reader, PHYSICAL_LIMIT) {
                    Ok(Some(l)) => l,
                    _ => {
                        let _ = tx.send(Err(Failure::Protocol));
                        break;
                    }
                };
                match decoder.decode(&line) {
                    Ok(Some(v)) => {
                        if v["type"] == "ready" {
                            decoder.logical_limit = Some(
                                decoder
                                    .logical_limit
                                    .unwrap_or(LOGICAL_LIMIT)
                                    .min(LOGICAL_LIMIT),
                            );
                        }
                        if tx.send(Ok(v)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {}
                    Err(_) => {
                        let _ = tx.send(Err(Failure::Protocol));
                        break;
                    }
                }
            }
        })
        .map_err(|_| Failure::Launch)?;
    thread::Builder::new()
        .spawn(move || {
            let mut scratch = Zeroizing::new([0u8; 4096]);
            while let Ok(n) = stderr.read(&mut scratch[..]) {
                if n == 0 {
                    break;
                }
                scratch[..n].zeroize();
            }
        })
        .map_err(|_| Failure::Launch)?;
    let mut a = StrictSession {
        process,
        mode,
        read_receipt: None,
        stdin: Some(stdin),
        rx,
        frame_limit: PHYSICAL_LIMIT,
        session_id,
        next: 0,
        busy: None,
        prompt_accepted: false,
        empty_output: false,
        abort_request: None,
        pending_settle: false,
        failed: false,
        calls: HashMap::new(),
        approvals: HashMap::new(),
        used_ids: HashSet::new(),
        authorized: HashSet::new(),
        decided: HashSet::new(),
        _profile: profile,
    };
    let deadline = Instant::now() + TIMEOUT;
    let r = a.required(deadline)?;
    a.frame_limit = ready(&r, &a._profile, &a.session_id, mode)?;
    #[cfg(all(test, windows))]
    if a._profile.layout.fixture_proxy_port.is_some() {
        super::record_windows_gui_session_phase("child_ready_verified", None);
    }
    let negotiation = a.id()?;
    a.write(json!({"type":"negotiate_protocol","id":negotiation,"protocolVersion":2}))?;
    let r = a.await_response(deadline, &negotiation)?;
    if r["command"] != "negotiate_protocol"
        || r["success"] != true
        || r["data"]["protocolVersion"] != 2
    {
        return Err(Failure::Capability);
    }
    let state_id = a.id()?;
    a.write(json!({"type":"get_state","id":state_id}))?;
    let r = a.await_response(deadline, &state_id)?;
    state(&r, &mut a._profile, &a.session_id, mode)?;
    #[cfg(all(test, windows))]
    if a._profile.layout.fixture_proxy_port.is_some() {
        super::record_windows_gui_session_phase("child_state_verified", None);
    }
    Ok(a)
}
impl StrictSession {
    pub(crate) fn exact_edit_enabled(&self) -> bool {
        self.mode == SessionMode::ExactEditV3
    }
    pub(crate) fn session_id(&self) -> &str {
        &self.session_id
    }
    fn id(&mut self) -> Result<String> {
        self.next = self.next.checked_add(1).ok_or(Failure::Protocol)?;
        Ok(format!("studio-strict-{}", self.next))
    }
    fn stop(&mut self) {
        self.failed = true;
        self.read_receipt = None;
        self.prompt_accepted = false;
        self.empty_output = false;
        self.approvals.clear();
        self.calls.clear();
        self.authorized.clear();
        self.decided.clear();
        self.stdin.take();
        if self.process.child.try_wait().ok().flatten().is_none() {
            self.process.job.stop();
            let _ = self.process.child.kill();
            let _ = self.process.child.wait();
        }
    }
    fn write(&mut self, frame: V) -> Result<()> {
        if self.failed {
            return Err(Failure::Protocol);
        }
        let mut bytes = serde_json::to_vec(&frame).map_err(|_| Failure::Protocol)?;
        bytes.push(b'\n');
        if bytes.len() > self.frame_limit {
            return Err(Failure::Input);
        }
        let mut input = self.stdin.take().ok_or(Failure::Protocol)?;
        let (tx, rx) = mpsc::sync_channel(1);
        if thread::Builder::new()
            .spawn(move || {
                let ok = input.write_all(&bytes).and_then(|_| input.flush()).is_ok();
                let _ = tx.send((input, ok));
            })
            .is_err()
        {
            self.stop();
            return Err(Failure::Unconfirmed);
        }
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok((input, true)) => {
                self.stdin = Some(input);
                Ok(())
            }
            _ => {
                self.stop();
                Err(Failure::Unconfirmed)
            }
        }
    }
    fn required(&mut self, deadline: Instant) -> Result<V> {
        match self
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(Ok(v)) => Ok(v),
            _ => {
                self.stop();
                Err(Failure::Capability)
            }
        }
    }
    fn await_response(&mut self, deadline: Instant, id: &str) -> Result<V> {
        for _ in 0..64 {
            let v = self.required(deadline)?;
            if v["type"] == "response" && v["id"].as_str() == Some(id) {
                return Ok(v);
            }
            if !self.passive(&v) {
                return Err(Failure::Protocol);
            }
        }
        Err(Failure::Protocol)
    }
    fn passive(&self, v: &V) -> bool {
        match v["type"].as_str() {
            Some("available_commands_update") => {
                v["commands"].as_array().is_some_and(Vec::is_empty)
            }
            Some("session_info_update") => v["sessionId"] == self.session_id,
            _ => false,
        }
    }
    /// No startup queue, streamingBehavior, tool/host controls, raw slash
    /// command, attachments, or automatic replay.
    pub(crate) fn prompt(&mut self, text: &str) -> Result<()> {
        if self.failed
            || self.busy.is_some()
            || !self.calls.is_empty()
            || !self.approvals.is_empty()
            || !literal_prompt(text)
        {
            return Err(Failure::Input);
        }
        if self._profile.layout.verify().is_err()
            || super::check_project(
                &self._profile.manifest.project,
                &self._profile.manager.studio,
            )
            .is_err()
        {
            self.stop();
            return Err(Failure::Profile);
        }
        let id = self.id()?;
        self.write(json!({"type":"prompt","id":id,"message":text}))?;
        self.busy = Some(id);
        self.prompt_accepted = false;
        self.empty_output = false;
        Ok(())
    }
    pub(crate) fn abort(&mut self) -> Result<()> {
        self.read_receipt = None;
        self.approvals.clear();
        self.calls.clear();
        self.authorized.clear();
        self.decided.clear();
        let id = self.id()?;
        self.write(json!({"type":"abort","id":id}))?;
        self.abort_request = Some(id);
        Ok(())
    }
    pub(crate) fn answer(&mut self, review: Approval, approve: bool) -> Result<()> {
        let pending = self.approvals.remove(&review.id).ok_or(Failure::Protocol)?;
        if pending.call_id != review.call_id
            || pending.digest != review.call.digest
            || self
                .calls
                .get(&review.call_id)
                .is_none_or(|c| c != &review.call)
        {
            self.stop();
            return Err(Failure::Protocol);
        }
        if approve && review.call.edit.is_some() && review.call.preview.is_none() {
            self.stop();
            return Err(Failure::Protocol);
        }
        if approve
            && (self._profile.layout.verify().is_err()
                || super::check_project(
                    &self._profile.manifest.project,
                    &self._profile.manager.studio,
                )
                .is_err())
        {
            self.stop();
            return Err(Failure::Profile);
        }
        if self.decided.len() >= MAX_CALLS || !self.decided.insert(review.call_id.clone()) {
            self.stop();
            return Err(Failure::Protocol);
        }
        let frame = if approve {
            json!({"type":"extension_ui_response","id":review.id,"value":pending.approve})
        } else {
            json!({"type":"extension_ui_response","id":review.id,"cancelled":true})
        };
        self.write(frame)?;
        if approve {
            self.authorized.insert(review.call_id);
        }
        Ok(())
    }
    fn observe(&mut self, v: V) -> Result<Option<Event>> {
        match v["type"].as_str() {
            Some("response") => {
                if v["success"] != true {
                    return Err(Failure::Refused);
                }
                if self
                    .busy
                    .as_ref()
                    .is_some_and(|id| v["id"].as_str() == Some(id.as_str()))
                    && v["command"] == "prompt"
                {
                    if self.prompt_accepted {
                        return Err(Failure::Protocol);
                    }
                    self.prompt_accepted = true;
                    return Ok(Some(Event::PromptAccepted));
                }
                if self
                    .abort_request
                    .as_ref()
                    .is_some_and(|id| v["id"].as_str() == Some(id.as_str()))
                    && v["command"] == "abort"
                {
                    self.abort_request = None;
                    return Ok(None);
                }
                Err(Failure::Protocol)
            }
            Some("tool_execution_start") => {
                if self.busy.is_none()
                    || self.calls.len() >= MAX_CALLS
                    || (self.mode == SessionMode::ExactEditV3 && !self.calls.is_empty())
                {
                    return Err(Failure::Protocol);
                }
                let id = v["toolCallId"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 256)
                    .ok_or(Failure::Protocol)?
                    .to_owned();
                if self.calls.contains_key(&id) {
                    return Err(Failure::Protocol);
                }
                let call = FileCall::decode(&v, self.mode)?;
                // Cache only the most recent exact approved read; an attempted
                // full write or new read invalidates the earlier receipt.
                if self.mode == SessionMode::ExactEditV3 && call.edit.is_none() {
                    self.read_receipt = None;
                }
                self.calls.insert(id, call);
                Ok(None)
            }
            Some("tool_execution_end") => {
                let id = v["toolCallId"].as_str().ok_or(Failure::Protocol)?;
                let call = self.calls.remove(id);
                if call.is_none() && self.abort_request.is_none() {
                    return Err(Failure::Protocol);
                }
                let authorized = self.authorized.remove(id);
                self.decided.remove(id);
                if !v["isError"].is_boolean() || (!authorized && v["isError"] == false) {
                    return Err(Failure::Protocol);
                }
                self.approvals.retain(|_, a| a.call_id != id);
                if self.mode == SessionMode::ExactEditV3 {
                    if let Some(call) = call {
                        if v["toolName"].as_str() != Some(call.tool.as_str()) {
                            return Err(Failure::Protocol);
                        }
                        if call.edit.is_some() {
                            self.read_receipt = None;
                            if v["isError"] == true {
                                return Ok(Some(Event::EditRefused));
                            }
                            let preview = call.preview.ok_or(Failure::Protocol)?;
                            preview.validate_result(&v["result"])?;
                            return Ok(Some(Event::EditFinished {
                                call_id: id.to_owned(),
                                preview,
                            }));
                        }
                        if call.tool == "read" && authorized && v["isError"] == false {
                            self.read_receipt =
                                Some(ReadReceipt::from_result(&call.path, &v["result"])?);
                        }
                    }
                }
                Ok(Some(Event::ToolFinished))
            }
            Some("extension_ui_request") => {
                if v["method"] != "select"
                    || v["approval"] != true
                    || self.approvals.len() >= MAX_CALLS
                    || self.used_ids.len() >= 10000
                {
                    return Err(Failure::Protocol);
                }
                let id = v["id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 128)
                    .ok_or(Failure::Protocol)?
                    .to_owned();
                let call_id = v["toolCallId"]
                    .as_str()
                    .ok_or(Failure::Protocol)?
                    .to_owned();
                let call = self.calls.get_mut(&call_id).ok_or(Failure::Protocol)?;
                if let Some(edit) = &call.edit {
                    edit.validate_title(&v["title"])?;
                    // One attempt consumes the prior read receipt. A stale or
                    // unverifiable prediction is displayed deny-only.
                    call.preview = self
                        .read_receipt
                        .take()
                        .as_ref()
                        .and_then(|r| edit.preview(r));
                }
                let call = call.clone();
                let choices = v["options"].as_array().ok_or(Failure::Protocol)?;
                let approve = approval_choice(self.mode, &call.tool, choices);
                #[cfg(all(test, windows))]
                if self.mode == SessionMode::ExactEditV3 && call.tool == "strict_edit" {
                    if approve == Some("Approve Once") {
                        println!("hosted v3 exact edit one-time native label: Approve Once / Deny");
                    } else if choices.first().is_some_and(|v| v == "Approve") {
                        println!("hosted v3 exact edit plain Approve label refused");
                    }
                }
                if approve.is_none()
                    || v["initialIndex"] != 1
                    || self.decided.contains(&call_id)
                    || self.approvals.values().any(|a| a.call_id == call_id)
                    || !self.used_ids.insert(id.clone())
                {
                    return Err(Failure::Protocol);
                }
                let approve = approve.ok_or(Failure::Protocol)?.to_owned();
                self.approvals.insert(
                    id.clone(),
                    PendingApproval {
                        call_id: call_id.clone(),
                        digest: call.digest,
                        approve,
                    },
                );
                Ok(Some(Event::Approval(Approval { id, call_id, call })))
            }
            Some("prompt_result") => {
                if self
                    .busy
                    .as_ref()
                    .is_none_or(|id| v["id"].as_str() != Some(id.as_str()))
                    || !self.prompt_accepted
                    || !self.approvals.is_empty()
                    || !self.calls.is_empty()
                {
                    return Err(Failure::Protocol);
                }
                if self._profile.manager.runtime.pin.protocol == VaultProtocol::DedicatedV2 {
                    self._profile.layout.verify_dirs()?;
                }
                if v["status"] == "aborted" {
                    self.busy = None;
                    self.prompt_accepted = false;
                    self.empty_output = false;
                    self.pending_settle = false;
                    return Ok(Some(Event::Aborted));
                }
                if v["status"] != "completed" || v["agentInvoked"] != true {
                    return Err(Failure::Refused);
                }
                if v["sessionSettled"] == true {
                    self.busy = None;
                    self.prompt_accepted = false;
                    self.empty_output = false;
                    Ok(Some(Event::Settled))
                } else {
                    self.pending_settle = true;
                    Ok(None)
                }
            }
            Some("session_settled") => {
                if self.pending_settle && self.calls.is_empty() && self.approvals.is_empty() {
                    if self._profile.manager.runtime.pin.protocol == VaultProtocol::DedicatedV2 {
                        self._profile.layout.verify_dirs()?;
                    }
                    self.busy = None;
                    self.prompt_accepted = false;
                    self.empty_output = false;
                    self.pending_settle = false;
                    Ok(Some(Event::Settled))
                } else {
                    Ok(None)
                } // this event alone is never completion evidence
            }
            Some("message_start" | "message_update" | "message_end") if self.busy.is_some() => {
                Ok(Some(Event::Message(v)))
            }
            Some(
                "agent_start"
                | "agent_end"
                | "turn_start"
                | "turn_end"
                | "tool_execution_update"
                | "tool_stream_update",
            ) => Ok(None),
            Some("notice")
                if v["level"] == "warning"
                    && v["source"] == "strict"
                    && v["message"]
                        == "Configured model returned no assistant output; strict automatic retry disabled." =>
            {
                if self.busy.is_none() || self.empty_output {
                    return Err(Failure::Protocol);
                }
                self.empty_output = true;
                Ok(Some(Event::EmptyOutput))
            }
            Some("notice") if v["level"] != "error" => Ok(Some(Event::Notice)),
            _ if self.passive(&v) => Ok(None),
            _ => Err(Failure::Protocol),
        }
    }
    /// Explicit idle disconnect: close stdin and wait for verified process exit.
    /// A busy or failed session is not reported as a clean persisted shutdown.
    pub(crate) fn close(mut self) -> Result<()> {
        if self.failed
            || self.busy.is_some()
            || self.abort_request.is_some()
            || !self.calls.is_empty()
            || !self.approvals.is_empty()
        {
            return Err(Failure::Unconfirmed);
        }
        self.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(status) = self
                .process
                .child
                .try_wait()
                .map_err(|_| Failure::Unconfirmed)?
            {
                return if status.success() {
                    Ok(())
                } else {
                    Err(Failure::Unconfirmed)
                };
            }
            if Instant::now() >= deadline {
                return Err(Failure::Unconfirmed);
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    /// Worker loop. A timeout merely means there is no frame yet. A rejected
    /// or malformed frame, EOF, or vault loss response latches disconnect.
    pub(crate) fn next_event(&mut self, timeout: Duration) -> Result<Option<Event>> {
        if self.failed {
            return Err(Failure::Protocol);
        }
        let answer = match self.rx.recv_timeout(timeout) {
            Ok(Ok(v)) => self.observe(v),
            Ok(Err(e)) => Err(e),
            Err(RecvTimeoutError::Timeout) => return Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(Failure::Protocol),
        };
        if answer.is_err() {
            self.stop();
        }
        answer
    }
}
impl Drop for StrictSession {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod edit_mode_tests {
    use super::*;

    #[test]
    fn exact_v3_mode_never_implied_by_v2_vault_or_legacy_tools() {
        let legacy = SessionMode::ReadWrite;
        let edit = SessionMode::ExactEditV3;
        let rw = vec!["read".to_owned(), "write".to_owned()];
        let v3 = vec![
            "read".to_owned(),
            "write".to_owned(),
            "strict_edit".to_owned(),
        ];
        assert_eq!(legacy.capability(VaultProtocol::DedicatedV2), 2);
        assert_eq!(edit.capability(VaultProtocol::DedicatedV2), 3);
        assert!(tools_match(&rw, legacy));
        assert!(!tools_match(&rw, edit));
        assert!(!tools_match(&v3, legacy));
        assert!(tools_match(&v3, edit));
        assert!(!tools_match(
            &["read".into(), "read".into(), "strict_edit".into()],
            edit
        ));
        let call = json!({"toolName":"strict_edit","args":{"path":"src/a.rs","expected_sha256":"a".repeat(64),"old_text":"a","new_text":"b"}});
        assert!(FileCall::decode(&call, legacy).is_err());
        assert!(FileCall::decode(&call, edit).is_ok());
        let mut invalid = call;
        invalid["args"]["path"] = json!("../outside");
        assert!(FileCall::decode(&invalid, edit).is_err());
        assert!(
            FileCall::decode(
                &json!({"toolName":"shell","args":{"path":"src/a.rs"}}),
                edit
            )
            .is_err()
        );
    }
    #[test]
    fn v3_exact_edit_requires_explicit_approve_once_label() {
        let once = [json!("Approve Once"), json!("Deny")];
        let plain = [json!("Approve"), json!("Deny")];
        let broad = [json!("Approve Once"), json!("Deny"), json!("Always Allow")];
        let edit = SessionMode::ExactEditV3;
        let legacy = SessionMode::ReadWrite;
        assert_eq!(
            approval_choice(edit, "strict_edit", &once),
            Some("Approve Once")
        );
        assert_eq!(approval_choice(edit, "strict_edit", &plain), None);
        assert_eq!(approval_choice(edit, "strict_edit", &broad), None);
        assert_eq!(approval_choice(edit, "strict_edit", &once[..1]), None);
        assert_eq!(approval_choice(legacy, "read", &plain), Some("Approve"));
        assert_eq!(
            approval_choice(legacy, "write", &once),
            Some("Approve Once")
        );
        assert_eq!(approval_choice(edit, "write", &plain), Some("Approve"));
    }
}
