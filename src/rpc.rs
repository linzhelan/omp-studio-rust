//! Standard OMP JSONL RPC, not the patched Studio Host bridge.
//! Wire reference: can1357/oh-my-pi v19.9.2 docs/rpc.md and wire/{commands,events,frames,state}.ts.
#[cfg(test)]
#[path = "rpc/agent_smoke.rs"]
mod agent_smoke;
#[path = "rpc/native_entries.rs"]
mod native_entries;
#[cfg(test)]
#[path = "rpc/recovery.rs"]
mod recovery;
#[path = "rpc/strict_runtime.rs"]
pub(crate) mod strict_runtime;
pub use native_entries::{EntryPage, EntrySelection};
#[path = "rpc/mcp_runtime.rs"]
pub(crate) mod mcp_runtime;
#[path = "rpc/native_fork.rs"]
mod native_fork;
#[path = "rpc/workers.rs"]
mod workers;
use crate::{
    data::Session,
    media::{self, Budget, InlineImage},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
pub use native_fork::VerifiedFork;
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

const FRAME_LIMIT: usize = 1024 * 1024;
const LOGICAL_LIMIT: usize = 64 * 1024 * 1024;
const TEXT_LIMIT: usize = 200_000;
const START_TIMEOUT: Duration = Duration::from_secs(60);

fn exe_name() -> &'static str {
    if cfg!(windows) { "omp.exe" } else { "omp" }
}

/// Resolve outside the project before changing cwd, never through a relative PATH entry.
pub fn resolve_binary(setting: &str) -> Result<PathBuf> {
    fn file(path: &Path, automatic: bool) -> Option<PathBuf> {
        if !path.is_absolute() {
            return None;
        }
        let real = path.canonicalize().ok()?;
        let meta = real.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode();
            if mode & 0o111 == 0 || (automatic && mode & 0o022 != 0) {
                return None;
            }
        }
        #[cfg(not(unix))]
        let _ = automatic;
        Some(real)
    }
    let setting = setting.trim();
    if !setting.is_empty() {
        let path = Path::new(setting);
        ensure!(path.is_absolute(), "OMP 路径必须是绝对路径");
        return file(path, false).context("指定的 OMP 路径不存在或不可执行");
    }
    let exe = exe_name();
    let mut candidates = Vec::new();
    // The packaged, checksum-verified runtime is preferred over machine-wide installations.
    if let Ok(me) = std::env::current_exe() {
        candidates.push(me.with_file_name(exe));
    }
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(base).join("omp").join(exe));
    }
    if let Some(home) = dirs::home_dir() {
        for dir in [".local/bin", ".bun/bin", ".omp/bin", ".cargo/bin"] {
            candidates.push(home.join(dir).join(exe));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path).filter(|p| p.is_absolute()) {
            candidates.push(directory.join(exe));
        }
    }
    candidates
        .into_iter()
        .find_map(|p| file(&p, true))
        .context("未找到可执行的 OMP，请在设置中指定完整路径")
}

pub fn binary(setting: &str) -> PathBuf {
    resolve_binary(setting).unwrap_or_else(|_| {
        if setting.trim().is_empty() {
            // Compatibility helper for old callers. Preserve failure instead of executing
            // an unverified executable relative to the selected project.
            std::env::current_exe()
                .ok()
                .map(|p| p.with_file_name(exe_name()))
                .unwrap_or_else(|| PathBuf::from(exe_name()))
        } else {
            PathBuf::from(setting.trim())
        }
    })
}

pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c
}

#[derive(Clone, Debug)]
pub struct RuntimeInfo {
    pub path: PathBuf,
    pub version: String,
}

pub fn detect(setting: &str) -> Result<RuntimeInfo> {
    let path = resolve_binary(setting)?;
    let mut child = command(&path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("无法启动 OMP 版本检查")?;
    let read = |stream: Box<dyn Read + Send>| {
        let (tx, rx) = sync_channel(1);
        thread::spawn(move || {
            let mut captured = Vec::new();
            let result = stream
                .take(32_768)
                .read_to_end(&mut captured)
                .map(|_| String::from_utf8_lossy(&captured).trim().to_owned());
            let _ = tx.send(result);
        });
        rx
    };
    let out = read(Box::new(child.stdout.take().context("OMP stdout 不可用")?));
    let err = read(Box::new(child.stderr.take().context("OMP stderr 不可用")?));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= Duration::from_secs(8) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("OMP 版本检测超时（8 秒）：{}", path.display());
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout = out
        .recv_timeout(Duration::from_secs(1))
        .context("OMP 版本输出未关闭")??;
    let stderr = err
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or(Ok(String::new()))?;
    ensure!(
        status.success() && !stdout.is_empty(),
        "OMP 版本检查失败（{status}）：{}",
        short(&stderr, 2000)
    );
    Ok(RuntimeInfo {
        path,
        version: short(&stdout, 500),
    })
}

enum Incoming {
    Frame(V),
    Stderr(String),
    Failed(String),
    Closed,
}

pub struct Agent {
    child: Child,
    output: Option<SyncSender<Vec<u8>>>,
    stopping: Arc<AtomicBool>,
    rx: Receiver<Incoming>,
    state_since: Instant,
    phase: Phase,
    session_id: String,
    expected_native_file: Option<PathBuf>,
    // OMP announces a path before the first turn creates its journal.
    // Keep it separately from the verified, persisted file binding.
    announced_native_file: Option<PathBuf>,
    require_existing_journal: bool,
    next_id: u64,
    frame_limit: usize,
    waiting: VecDeque<V>,
    stdout_closed: bool,
    child_exit: Option<(String, Instant)>,
    graceful_fault: bool,
    issued: HashSet<String>,
    pub state: Live,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    AwaitReady,
    AwaitProtocol,
    AwaitState,
    Running,
}

/// Host-local correlation token for a single arrival of a runtime dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiRequestBinding {
    id: String,
    arrival: uuid::Uuid,
}
impl UiRequestBinding {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
}

#[derive(Default)]
pub struct Live {
    pub ready: bool,
    pub busy: bool,
    pub partial: String,
    pub partial_images: Vec<(u64, InlineImage)>,
    pub thinking: String,
    pub requests: VecDeque<V>,
    request_arrivals: HashMap<String, uuid::Uuid>,
    pub structured_ask: bool,
    pub workers: Vec<V>,
    hub: workers::Hub,
    pub models: Vec<String>,
    pub current: String,
    pub diagnostics: VecDeque<String>,
    pub unread: bool,

    pub pending_prompts: usize,
    pub thinking_level: String,
    pub thinking_levels: Vec<String>,
    pub session_id: String,
    pub session_file: String,
    pub steering_messages: Vec<String>,
    pub follow_up_messages: Vec<String>,
    pub live_steered: usize,
    pub queued_count: usize,
    pub last_status: String,
    pub model_rows: Vec<V>,
    // Exact provider/model keys from the native catalog, not a model-name guess.
    pub model_image_inputs: HashMap<String, bool>,
    pub login_providers: Vec<V>,
    pub logout_accounts: Vec<V>,
    pub logout_provider: String,
    pub open_urls: VecDeque<V>,
    pub state_data: V,
    pub context_breakdown: V,
    pub commands: Vec<V>,
    pub mcp_tools_observed: bool,
    pub mcp_top_level_tools: Vec<String>,
    pub mcp_commands_observed: bool,
    pub(crate) mcp_runtime: Option<mcp_runtime::Observation>,
    mcp_disconnect_review: Option<McpDisconnectReview>,
    pub(crate) mcp_disconnect_notice: String,
    pub worker_messages: HashMap<String, Vec<V>>,
    pub active_tools: Vec<V>,
    pub settled_count: u64,
    pub turn_failed: bool,

    pending: HashMap<String, Pending>,
    prompts: HashSet<String>,
    streaming: bool,
    runtime_active: bool,
    modern: bool,
    legacy_yielded: bool,
    stretch_candidate: bool,
    stretch_success: bool,
    ended_ids: VecDeque<String>,
}

// The native review ID is never retained in persisted state or diagnostic text.
struct McpDisconnectReview {
    action: mcp_runtime::Action,
    name: String,
    session: String,
    native_id: uuid::Uuid,
    ui_id: uuid::Uuid,
    sent: Instant,
}

#[derive(Clone)]
struct Pending {
    command: String,
    reference: String,
    from_byte: u64,
    worker_revision: u64,
    worker_owner: String,
    worker_instance: u64,
    enabled: Option<bool>,
    sent: Instant,
    warned: bool,
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.output.take();
        // An explicitly graceful close already reaped the process. Never send
        // a termination request to an exited child.
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        // If idle, let EOF allow the runtime to persist its session. Never wait on a
        // blocked writer or unattended approval. Upstream session leases fence a restart.
        let deadline = Instant::now() + Duration::from_millis(200);
        if !self.state.busy {
            while Instant::now() < deadline {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                while self.rx.try_recv().is_ok() {}
                thread::sleep(Duration::from_millis(10));
            }
        }
        // On Unix contain the ordinary OMP descendants in the process group we created.
        // Independently detached jobs are owned by OMP itself and are not claimed killed.
        #[cfg(unix)]
        if self.child.try_wait().ok().flatten().is_none() {
            if let Ok(pid) = i32::try_from(self.child.id()) {
                unsafe extern "C" {
                    fn kill(pid: i32, sig: i32) -> i32;
                }
                // SIGKILL; negative PID targets this child's new process group.
                unsafe {
                    kill(-pid, 9);
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Agent {
    pub fn start(path: &str, s: &Session) -> Result<Self> {
        ensure!(s.project.is_dir(), "项目目录不存在");
        let id = uuid::Uuid::parse_str(&s.id).context("本地会话 ID 无效")?;
        ensure!(id.to_string() == s.id, "本地会话 ID 不是标准 UUID");
        let expected_native_file = if let Some(origin) = &s.fork_origin {
            let (file, header) =
                native_fork::journal_header(&origin.native_file, &s.id, &s.project)?;
            native_fork::verify_origin(&header, origin)?;
            if let Some(binding) = &s.native_session_file {
                ensure!(
                    binding.canonicalize().ok().as_ref() == Some(&file),
                    "原生分支的文件绑定不一致"
                );
            }
            Some(file)
        } else if let Some(binding) = &s.native_session_file {
            Some(
                native_fork::journal_header(binding, &s.id, &s.project)
                    .with_context(|| {
                        format!("已保存的 OMP 原生会话文件缺失或不匹配：{}。请恢复原文件或显式新建对话，未自动发送任务", binding.display())
                    })?
                    .0,
            )
        } else {
            None
        };
        // Existing user/assistant/tool history without a binding is a legacy
        // conversation, not proof that the same UUID still has its context.
        // Capture this at START, before this connection can queue a new prompt.
        let require_existing_journal = expected_native_file.is_some()
            || s.messages.iter().any(|message| {
                matches!(
                    message.role.as_str(),
                    "你" | "OMP" | "未完成的回复" | "调用工具" | "工具结果"
                )
            });
        let program = resolve_binary(path)?;
        let mut c = command(&program);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        // rpc-ui enables real tool UI as well as extension UI. Do not use --no-ui or
        // auto-confirm flags; the runtime's approvals, project trust and policy stay in force.
        c.current_dir(s.project.canonicalize()?)
            .args(["--mode", "rpc-ui", "--session-id", &s.id]);
        if s.readonly {
            // Match the plain-chat safety boundary: do not load project or
            // user extension/skill hooks that could otherwise mutate files.
            // Explicit native commands still pass the UI's command guard.
            c.args([
                "--no-tools",
                "--untrusted-project",
                "--no-extensions",
                "--no-skills",
                "--no-rules",
                "--no-context-files",
                "--no-lsp",
            ]);
        } else if !s.follow_runtime_approval {
            // The supported official OMP mode requests approval for actionable tools.
            // Never downgrade automatically if an older runtime rejects the option.
            c.args(["--approval-mode", "always-ask"]);
        }
        if !s.model.is_empty() {
            c.args(["--model", &s.model]);
        }
        if !s.thinking.is_empty() {
            c.args(["--thinking", &s.thinking]);
        }
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("无法启动 OMP：{}", program.display()))?;
        let input = child.stdin.take().expect("piped stdin");
        let out = child.stdout.take().expect("piped stdout");
        let err = child.stderr.take().expect("piped stderr");
        let (tx, rx) = sync_channel(24);
        let (output, outgoing) = sync_channel::<Vec<u8>>(32);
        let stopping = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stopping);
        let failure = tx.clone();
        thread::spawn(move || {
            let mut input = input;
            for line in outgoing {
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                if let Err(e) = input.write_all(&line).and_then(|_| input.flush()) {
                    let _ = failure.send(Incoming::Failed(format!("OMP stdin 写入失败：{e}")));
                    break;
                }
            }
        });
        let log = tx.clone();
        thread::spawn(move || {
            let mut err = BufReader::new(err);
            // Bounded stderr records prevent arbitrary log lines from exhausting the GUI.
            while let Ok(Some(line)) = read_record(&mut err, FRAME_LIMIT) {
                if log
                    .send(Incoming::Stderr(short(
                        &String::from_utf8_lossy(&line),
                        3000,
                    )))
                    .is_err()
                {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut out = BufReader::new(out);
            let mut decoder = FrameDecoder::default();
            let result = (|| -> Result<()> {
                while let Some(line) = read_record(&mut out, FRAME_LIMIT)? {
                    if line.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    if let Some(frame) = decoder.decode(&line)? {
                        if tx.send(Incoming::Frame(frame)).is_err() {
                            return Ok(());
                        }
                    }
                }
                ensure!(decoder.chunk.is_none(), "OMP 在分块帧传输中断开");
                Ok(())
            })();
            if let Err(e) = result {
                let _ = tx.send(Incoming::Failed(format!("OMP RPC 协议错误：{e:#}")));
            }
            let _ = tx.send(Incoming::Closed);
        });
        Ok(Self {
            child,
            output: Some(output),
            stopping,
            rx,
            state_since: Instant::now(),
            phase: Phase::AwaitReady,
            session_id: s.id.clone(),
            expected_native_file,
            announced_native_file: None,
            require_existing_journal,
            next_id: 0,
            frame_limit: FRAME_LIMIT,
            waiting: VecDeque::new(),
            stdout_closed: false,
            child_exit: None,
            graceful_fault: false,
            issued: HashSet::new(),
            state: Live {
                last_status: "正在启动 OMP".into(),
                ..Live::default()
            },
        })
    }

    fn id(&mut self, value: &mut V) -> Result<String> {
        ensure!(
            value.is_object() && value["type"].is_string(),
            "无效 RPC 命令"
        );
        if let Some(id) = value["id"].as_str() {
            ensure!(
                !id.is_empty() && !self.issued.contains(id),
                "RPC 请求 ID 已使用"
            );
            ensure!(
                self.issued.len() < 1_000_000,
                "RPC 请求 ID 历史已满，请重新连接"
            );
            self.issued.insert(id.to_owned());
            return Ok(id.to_owned());
        }
        ensure!(value["id"].is_null(), "RPC 请求 ID 必须是字符串");
        self.next_id = self.next_id.checked_add(1).context("RPC 请求 ID 已耗尽")?;
        let mut id = format!("studio-{}", self.next_id);
        while self.issued.contains(&id) {
            self.next_id = self.next_id.checked_add(1).context("RPC 请求 ID 已耗尽")?;
            id = format!("studio-{}", self.next_id);
        }
        ensure!(
            self.issued.len() < 1_000_000,
            "RPC 请求 ID 历史已满，请重新连接"
        );
        self.issued.insert(id.clone());
        value["id"] = json!(id);
        Ok(id)
    }

    fn write(&self, value: &V) -> Result<()> {
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');
        ensure!(
            line.len() <= self.frame_limit,
            "RPC 消息超过 OMP 允许的大小，请拆分后发送"
        );
        match self.output.as_ref().context("OMP 已断开")?.try_send(line) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => bail!("OMP 输入队列已满，请稍后再试"),
            Err(TrySendError::Disconnected(_)) => bail!("OMP 已断开"),
        }
    }

    fn control(&mut self, mut value: V) -> Result<()> {
        let id = self.id(&mut value)?;
        self.write(&value)?;
        self.state.record_command(&id, &value, false);
        Ok(())
    }

    pub fn inbound_frame_limit(&self) -> usize {
        self.frame_limit
    }
    pub fn image_input_capability(&self) -> Option<bool> {
        let selected = &self.state.state_data["model"];
        if model(selected) == self.state.current && !self.state.current.is_empty() {
            if let Some(input) = selected["input"]
                .as_array()
                .filter(|a| !a.is_empty() && a.iter().all(V::is_string))
            {
                return Some(input.iter().any(|v| v == "image"));
            }
        }
        self.state
            .model_image_inputs
            .get(&self.state.current)
            .copied()
    }
    pub fn send(&mut self, mut value: V) -> Result<()> {
        ensure!(
            !self.stdout_closed
                && self.child_exit.is_none()
                && !self.stopping.load(Ordering::Acquire),
            "OMP 已断开"
        );
        let kind = string(&value["type"]).to_owned();
        ensure!(
            !kind.starts_with("studio_"),
            "Studio 私有 RPC 必须经过专用审核界面"
        );
        ensure!(
            !self.state.mcp_disconnect_pending(),
            "请先等待 MCP 单连接操作确认结果"
        );
        self.state.cancel_mcp_disconnect_review();
        // Do not add a new user task if a previously verified journal has
        // disappeared while the connection was alive. Keep abort/cancellation
        // and non-prompt controls available to stop or inspect current work.
        if matches!(
            kind.as_str(),
            "prompt" | "abort_and_prompt" | "steer" | "follow_up" | "resume"
        ) {
            if let Some(file) = &self.expected_native_file {
                ensure!(
                    std::fs::symlink_metadata(file)
                        .is_ok_and(|m| m.is_file() && !m.file_type().is_symlink()),
                    "已绑定的 OMP 原生会话文件已不可访问；未发送新任务。请断开并恢复原文件"
                );
            }
        }
        self.state.validate_worker_command(&value)?;
        if kind == "extension_ui_response" {
            let id = value["id"].clone();
            return self.respond(&id, value);
        }
        // The UI must not change the native conversation behind the UUID's back.
        ensure!(
            !matches!(
                kind.as_str(),
                "new_session" | "open_session" | "switch_session" | "fork" | "branch"
            ),
            "此操作需要由会话管理器重新绑定原生会话，当前不支持"
        );
        if self.phase != Phase::Running
            && matches!(kind.as_str(), "abort" | "abort_and_restore_queue")
        {
            let cancelled: Vec<_> = self
                .waiting
                .iter()
                .filter(|p| {
                    matches!(
                        string(&p["type"]),
                        "prompt" | "abort_and_prompt" | "steer" | "follow_up" | "resume"
                    )
                })
                .map(|p| string(&p["id"]).to_owned())
                .collect();
            self.waiting
                .retain(|p| !cancelled.iter().any(|id| id == string(&p["id"])));
            for id in cancelled {
                self.state.remove_pending(&id);
            }
            self.state.turn_failed = true;
            self.state.stretch_candidate = false;
            self.state.last_status = "启动前已取消待发送任务".into();
            self.state.recompute_busy();
            return Ok(());
        }
        ensure!(
            self.state.pending.len() < 128 && self.state.prompts.len() < 64,
            "等待中的 RPC 请求过多"
        );
        let id = self.id(&mut value)?;
        ensure!(
            serde_json::to_vec(&value)?.len() < self.frame_limit,
            "RPC 消息超过限制"
        );
        if self.phase == Phase::Running {
            self.write(&value)?;
        } else {
            ensure!(self.waiting.len() < 32, "启动队列已满，请等待 OMP 就绪");
            self.waiting.push_back(value.clone());
        }
        self.state.record_command(&id, &value, true);
        Ok(())
    }

    /// Replies are bound to the exact currently visible request, never dequeued by position.
    /// Runtime validation remains authoritative; cancellation never sets timedOut (which
    /// would accept defaults for asks/forms). No host-side remembered approvals.
    pub(crate) fn respond_bound(&mut self, binding: &UiRequestBinding, value: V) -> Result<()> {
        ensure!(
            self.state.matches_request(binding),
            "该交互请求已取消、替换或处理"
        );
        self.respond(&json!(binding.id()), value)
    }
    pub fn respond(&mut self, id: &V, value: V) -> Result<()> {
        let id_str = id
            .as_str()
            .filter(|i| !i.is_empty())
            .context("无效的交互请求 ID")?;
        let request = self
            .state
            .requests
            .iter()
            .find(|r| r["id"] == *id)
            .context("这个交互请求已取消或已处理")?;
        let response = validate_answer(request, id_str, value)?;
        self.write(&response)?;
        self.state.requests.retain(|r| r["id"] != *id);
        self.state.request_arrivals.remove(id_str);
        self.state.recompute_busy();
        Ok(())
    }

    fn refresh(&mut self, kind: &str) -> Result<()> {
        if self.phase == Phase::Running && !self.state.pending.values().any(|p| p.command == kind) {
            self.control(json!({"type":kind}))?;
        }
        Ok(())
    }

    /// Verify native journal identity rather than trusting a UUID and path
    /// advertised by OMP. New sessions legitimately have no on-disk file until
    /// their first completed turn. Existing sessions must never silently start
    /// a new context under the same UUID if their journal is missing.
    fn bind_native_journal(&mut self, s: &mut Session) -> Result<bool> {
        let Some(path) = self.announced_native_file.as_ref() else {
            return Ok(false);
        };
        match std::fs::symlink_metadata(path) {
            Ok(_) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && self.expected_native_file.is_none() =>
            {
                return Ok(false);
            }
            Err(error) => return Err(error).context("此前核验的原生会话文件不可访问"),
        }
        let (file, header) = native_fork::journal_header(path, &s.id, &s.project)?;
        if let Some(origin) = &s.fork_origin {
            native_fork::verify_origin(&header, origin)?;
        }
        ensure!(
            self.expected_native_file
                .as_ref()
                .is_none_or(|expected| expected == &file),
            "OMP 原生会话文件发生变化，已断开以保护历史"
        );
        if let Some(saved) = &s.native_session_file {
            ensure!(
                saved.canonicalize().ok().as_ref() == Some(&file),
                "本地原生会话文件绑定发生变化"
            );
        }
        // The caller marks Session dirty on every received frame, including
        // get_state/prompt_result. Persist the canonical verified path there.
        let changed = s.native_session_file.as_ref() != Some(&file);
        s.native_session_file = Some(file.clone());
        self.expected_native_file = Some(file);
        Ok(changed)
    }

    fn verify_native_state(&mut self, s: &mut Session, data: &V) -> Result<()> {
        ensure!(
            data["sessionId"].as_str() == Some(self.session_id.as_str()),
            "OMP 加载了不同的原生会话；已停止，未向错误会话发送任务"
        );
        let reported = data["sessionFile"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        if let Some(path) = reported {
            ensure!(
                path.is_absolute() && path.extension().is_some_and(|e| e == "jsonl"),
                "OMP 返回的原生会话路径无效"
            );
            if let Some(expected) = &self.expected_native_file {
                ensure!(
                    path.canonicalize().ok().as_ref() == Some(expected),
                    "OMP 未加载此前核验的原生会话文件，已断开"
                );
            } else if let Some(previous) = &self.announced_native_file {
                // Do not accept a new prospective path in the same connection.
                // Canonical equivalence is allowed once the file is created.
                ensure!(
                    &path == previous
                        || path
                            .canonicalize()
                            .ok()
                            .zip(previous.canonicalize().ok())
                            .is_some_and(|(a, b)| a == b),
                    "OMP 更改了原生会话路径，已断开"
                );
            }
            self.announced_native_file = Some(path);
            // Read the bounded header during the initial handshake or first
            // idle state of a lazy journal, not on every state refresh.
            if self.phase == Phase::AwaitState
                || (self.expected_native_file.is_none() && data["isSettled"] == true)
            {
                self.bind_native_journal(s)?;
            }
        } else {
            ensure!(
                self.expected_native_file.is_none() && self.announced_native_file.is_none(),
                "OMP 不再报告此前核验的原生会话路径，已断开"
            );
        }
        if self.require_existing_journal && self.expected_native_file.is_none() {
            bail!(
                "本地已有对话记录，但未找到可核验的 OMP 原生会话文件；为避免把历史误当作仍在模型上下文中，未恢复或发送任务。请恢复原 OMP 会话文件/配置目录，或显式新建对话并检查、复制需要的内容"
            );
        }
        Ok(())
    }

    fn handshake(&mut self, s: &mut Session, frame: &V) -> Result<()> {
        let kind = string(&frame["type"]);
        if kind == "ready" {
            ensure!(self.phase == Phase::AwaitReady, "收到重复 OMP ready 帧");
            ensure!(
                frame["protocolVersion"].as_u64().unwrap_or(1) == 1,
                "不支持的 OMP 启动协议"
            );
            if let Some(max) = frame["maxFrameBytes"].as_u64() {
                ensure!(max >= 1024, "OMP 宣告的 RPC 帧上限无效");
                self.frame_limit = usize::try_from(max).unwrap_or(FRAME_LIMIT).min(FRAME_LIMIT);
            }
            let v2 = frame["supportedProtocolVersions"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v.as_u64() == Some(2)));
            self.state.modern = v2;
            self.state_since = Instant::now();
            if v2 {
                self.phase = Phase::AwaitProtocol;
                self.control(json!({"type":"negotiate_protocol","protocolVersion":2}))?;
            } else {
                self.phase = Phase::AwaitState;
                self.control(json!({"type":"get_state"}))?;
            }
        } else if kind == "response" {
            let command = string(&frame["command"]);
            let known = self.state.pending.get(string(&frame["id"]));
            ensure!(
                known.is_none_or(|p| p.command == command),
                "RPC 响应命令与请求不匹配"
            );
            ensure!(
                command != "parse",
                "OMP 无法解析发送的 RPC 请求：{}",
                error_text(&frame["error"])
            );
            let correlated = known.is_some();
            if self.phase == Phase::AwaitProtocol && command == "negotiate_protocol" && correlated {
                ensure!(
                    frame["success"] == true && frame["data"]["protocolVersion"] == 2,
                    "OMP RPC v2 协商失败：{}",
                    error_text(&frame["error"])
                );
                self.phase = Phase::AwaitState;
                self.state_since = Instant::now();
                self.control(json!({"type":"get_state"}))?;
            } else if command == "get_state" && correlated {
                if self.phase == Phase::AwaitState {
                    ensure!(
                        frame["success"] == true,
                        "OMP 会话初始化失败：{}",
                        error_text(&frame["error"])
                    );
                }
                if frame["success"] == true {
                    self.verify_native_state(s, &frame["data"])?;
                    if self.phase == Phase::AwaitState {
                        self.phase = Phase::Running;
                        self.state.ready = true;
                        self.state.last_status = "OMP 已连接".into();
                        // Optional official v19.9.2 whole extension ask-dialog opt-in.
                        self.control(json!({"type":"set_ask_dialog","enabled":true}))?;
                        self.control(json!({"type":"set_subagent_subscription","level":"events"}))?;
                        self.control(json!({"type":"get_available_commands"}))?;
                        self.control(json!({"type":"get_session_stats"}))?;
                    }
                }
            }
        } else if kind == "session_info_update" && frame["sessionId"].is_string() {
            ensure!(
                frame["sessionId"].as_str() == Some(self.session_id.as_str()),
                "OMP 会话发生切换，已断开以保护本地会话"
            );
        }
        Ok(())
    }

    fn fail(&mut self, s: &mut Session, mut detail: String) -> Result<bool> {
        // Fence pending writes immediately. Already accepted/in-flight bytes
        // remain ambiguous; no prompt or approval is ever automatically replayed.
        self.stopping.store(true, Ordering::Release);
        self.output.take();
        // A crash can happen after OMP created a valid journal but before its
        // final get_state arrived. Preserve only the already-observed path
        // with verified ID/project; never guess a candidate or overwrite a binding.
        if self.phase == Phase::Running
            && self.expected_native_file.is_none()
            && self.announced_native_file.is_some()
        {
            if let Err(error) = self.bind_native_journal(s) {
                detail.push_str(&format!("\n原生会话文件未能核验：{error:#}"));
            }
        }
        if !self.state.partial.is_empty() {
            s.add("未完成的回复", std::mem::take(&mut self.state.partial));
        }
        let never_sent = self
            .waiting
            .iter()
            .filter(|value| {
                matches!(
                    string(&value["type"]),
                    "prompt" | "abort_and_prompt" | "steer" | "follow_up" | "resume"
                )
            })
            .count();
        if never_sent > 0 {
            s.add("错误", format!("有 {never_sent} 条任务仍在启动队列，确定未写入 RPC；未自动重发。请从本地记录检查并复制需要的原文。"));
        }
        if self.state.busy || !self.state.prompts.is_empty() || !self.state.requests.is_empty() {
            s.add("错误", "运行中断：其余已送出或等待交互的任务/审批最终结果未知。不会自动重新发送；重新连接只尝试核验原 OMP 会话文件，请先检查状态。");
        }
        self.state.turn_failed = true;
        self.state.ready = false;
        self.state.cancel_mcp_disconnect_review();
        self.state.mcp_runtime = None;
        self.state.busy = false;
        self.state.requests.clear();
        self.state.request_arrivals.clear();
        self.state.open_urls.clear();
        self.waiting.clear();
        let diagnostics = self
            .state
            .diagnostics
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        bail!("{detail}\n{diagnostics}")
    }

    #[cfg(test)]
    pub fn poll(&mut self, s: &mut Session) -> Result<bool> {
        let mut budget = Budget::default();
        for image in s.messages.iter().flat_map(|m| &m.images) {
            budget.account(image);
        }
        for (_, image) in &self.state.partial_images {
            budget.account(image);
        }
        self.poll_with_budget(s, &mut budget)
    }
    /// Refresh only existing session metadata; never launches a Runtime or
    /// issues a prompt, tool call, slash command, or credential command.
    pub fn refresh_mcp_inventory(&mut self) -> Result<()> {
        ensure!(
            self.phase == Phase::Running
                && self.state.ready
                && !self.stdout_closed
                && !self.stopping.load(Ordering::Acquire),
            "当前 OMP 会话尚未就绪"
        );
        ensure!(
            !self.state.mcp_disconnect_pending(),
            "请先等待 MCP 单连接操作确认结果"
        );
        self.state.cancel_mcp_disconnect_review();
        self.state.mcp_runtime = None;
        self.refresh("get_state")?;
        self.refresh("get_available_commands")?;
        Ok(())
    }
    pub(crate) fn request_mcp_disconnect_review(&mut self, s: &Session, name: &str) -> Result<()> {
        self.request_mcp_action_review(s, name, mcp_runtime::Action::Disconnect)
    }

    pub(crate) fn request_mcp_action_review(
        &mut self,
        s: &Session,
        name: &str,
        action: mcp_runtime::Action,
    ) -> Result<()> {
        ensure!(
            !s.readonly
                && !s.deleted
                && !s.archived
                && self.session_id == s.id
                && self.state.session_id == s.id
                && self.can_graceful_restart()
                && self
                    .state
                    .mcp_runtime
                    .as_ref()
                    .is_some_and(|o| o.may_action(name, action)),
            "需要当前已核验、空闲且支持此操作的 MCP stdio 连接；请刷新状态"
        );
        self.state.cancel_mcp_disconnect_review();
        self.state.mcp_disconnect_notice =
            format!("正在请求原生{}审核（不改变连接）…", action.label());
        let cmd = if action == mcp_runtime::Action::Disconnect {
            json!({"type":"studio_mcp_disconnect_review","name":name,"sessionId":s.id})
        } else {
            json!({"type":"studio_mcp_maintenance_review","name":name,"sessionId":s.id,"action":action.wire()})
        };
        if let Err(e) = self.control(cmd) {
            self.state.mcp_disconnect_notice = "审核请求未送达；请重新读取状态".into();
            return Err(e);
        }
        Ok(())
    }

    pub(crate) fn confirm_mcp_disconnect(
        &mut self,
        s: &Session,
        name: &str,
        ui_id: uuid::Uuid,
    ) -> Result<()> {
        self.confirm_mcp_action(s, name, mcp_runtime::Action::Disconnect, ui_id)
    }

    pub(crate) fn confirm_mcp_action(
        &mut self,
        s: &Session,
        name: &str,
        action: mcp_runtime::Action,
        ui_id: uuid::Uuid,
    ) -> Result<()> {
        let review = self
            .state
            .mcp_disconnect_review
            .take()
            .context("审核已取消或过期")?;
        ensure!(
            !s.readonly
                && !s.deleted
                && !s.archived
                && self.session_id == s.id
                && self.state.session_id == s.id
                && review.session == s.id
                && review.name == name
                && review.action == action
                && review.ui_id == ui_id
                && review.sent.elapsed().as_secs() < 25
                && self.can_graceful_restart()
                && self
                    .state
                    .mcp_runtime
                    .as_ref()
                    .is_some_and(|o| o.may_action(name, action)),
            "审核与当前连接不一致或已过期；请重新审核"
        );
        self.state.mcp_runtime = None;
        self.state.mcp_disconnect_notice =
            format!("已请求{}所选连接；等待原生结果，不自动重试", action.label());
        let cmd = if action == mcp_runtime::Action::Disconnect {
            json!({"type":"studio_mcp_disconnect","name":name,"sessionId":s.id,"reviewId":review.native_id.to_string()})
        } else {
            json!({"type":"studio_mcp_maintenance","name":name,"action":action.wire(),"sessionId":s.id,"reviewId":review.native_id.to_string()})
        };
        if let Err(e) = self.control(cmd) {
            self.state.mcp_disconnect_notice = "未获得原生确认，请刷新状态；不会重试".into();
            return Err(e);
        }
        Ok(())
    }

    pub fn mcp_inventory_pending(&self) -> bool {
        self.state
            .pending
            .values()
            .any(|v| matches!(v.command.as_str(), "get_state" | "get_available_commands"))
    }
    pub fn can_graceful_restart(&self) -> bool {
        self.phase == Phase::Running
            && self.state.ready
            && !self.stdout_closed
            && !self.stopping.load(Ordering::Acquire)
            && self.state.state_data["isSettled"] == true
            && self.state.state_data["hasPendingAsyncWork"] == false
            && self.state.state_data["isStreaming"] == false
            && self.state.state_data["isCompacting"] == false
            && !self.state.busy
            && !self.state.runtime_active
            && self.state.pending.is_empty()
            && self.state.prompts.is_empty()
            && self.state.pending_prompts == 0
            && self.waiting.is_empty()
            && self.state.requests.is_empty()
            && self.state.queued_count == 0
            && self.state.active_tools.is_empty()
            && self.state.partial_images.is_empty()
            && self.state.partial.is_empty()
            && self.state.thinking.is_empty()
            && !self.state.workers.iter().any(workers::running)
    }
    /// Once stdin is closed it cannot be restored. The UI must wait for OS
    /// process exit and must not drop this Agent or start another session early.
    pub fn begin_graceful_restart(&mut self) -> Result<()> {
        ensure!(
            self.can_graceful_restart(),
            "OMP 未明确处于空闲稳定状态，或仍有待处理请求"
        );
        self.stopping.store(true, Ordering::Release);
        self.state.cancel_mcp_disconnect_review();
        self.state.mcp_runtime = None;
        self.output.take();
        self.graceful_fault = false;
        self.state.ready = false;
        self.state.busy = true;
        self.state.last_status = "正在等待 OMP 正常关闭".into();
        Ok(())
    }
    /// Poll a closing Runtime without writing to stdin. Never kill it or
    /// automatically approve late UI requests. Return only after actual OS
    /// exit and drain of final stdout (or bounded drain after process exit).
    pub fn poll_graceful_restart(
        &mut self,
        s: &mut Session,
        budget: &mut Budget,
    ) -> Result<(bool, Option<(bool, String)>)> {
        let mut changed = false;
        for _ in 0..256 {
            match self.rx.try_recv() {
                Ok(Incoming::Frame(v)) => {
                    // Preserve complete final session events. Deliberately ignore
                    // automatic refresh requests: RPC stdin is already closed.
                    let _ = self.state.apply_with_budget(s, v, budget);
                    changed = true;
                }
                Ok(Incoming::Stderr(_)) => {} // Don't expose raw shutdown logs here.
                Ok(Incoming::Failed(_)) => {
                    self.graceful_fault = true;
                }
                Ok(Incoming::Closed) | Err(TryRecvError::Disconnected) => {
                    self.stdout_closed = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        self.state.ready = false;
        self.state.busy = true;
        if let Some(status) = self.child.try_wait()? {
            if self.child_exit.is_none() {
                self.child_exit = Some((status.to_string(), Instant::now()));
            }
            if self.stdout_closed
                || self
                    .child_exit
                    .as_ref()
                    .is_some_and(|(_, since)| since.elapsed() > Duration::from_secs(3))
            {
                let safe = status.success()
                    && self.stdout_closed
                    && !self.graceful_fault
                    && !self.state.runtime_active
                    && self.state.requests.is_empty()
                    && self.state.prompts.is_empty()
                    && self.state.queued_count == 0
                    && self.state.active_tools.is_empty();
                return Ok((true, Some((safe, status.to_string()))));
            }
        }
        Ok((changed, None))
    }
    pub fn poll_with_budget(&mut self, s: &mut Session, budget: &mut Budget) -> Result<bool> {
        let mut changed = false;
        for _ in 0..256 {
            match self.rx.try_recv() {
                Ok(Incoming::Frame(v)) => {
                    changed = true;
                    if let Err(e) = self.handshake(s, &v) {
                        return self.fail(s, format!("{e:#}"));
                    }
                    if v["type"] == "extension_ui_request"
                        && self.state.requests.len() >= 128
                        && matches!(
                            string(&v["method"]),
                            "select"
                                | "input"
                                | "editor"
                                | "confirm"
                                | "form"
                                | "ask"
                                | "multiselect"
                        )
                        && !self.state.requests.iter().any(|r| r["id"] == v["id"])
                    {
                        return self
                            .fail(s, "OMP 待处理交互过多，已断开；未自动提交任何审批".into());
                    }
                    // v19.9.2 creates the lazy journal before its successful
                    // prompt_result. Bind it before publishing settlement to the
                    // snapshot tracker. Aborted/failed turns may still have saved
                    // partial native records; verify them if present.
                    let correlated_prompt_result = v["type"] == "prompt_result"
                        && self.state.prompts.contains(string(&v["id"]));
                    if self.phase == Phase::Running
                        && (correlated_prompt_result
                            || (self.expected_native_file.is_none()
                                && v["type"] == "session_settled"))
                    {
                        if let Err(error) = self.bind_native_journal(s) {
                            return self.fail(s, format!("{error:#}"));
                        }
                        if self.expected_native_file.is_none()
                            && self.state.modern
                            && correlated_prompt_result
                            && v["status"] == "completed"
                            && v["agentInvoked"] == true
                        {
                            return self.fail(
                                s,
                                "OMP 报告任务结束，但原生会话文件没有保存；无法确认可恢复的历史。请检查 OMP 存储，未自动重试".into(),
                            );
                        }
                    }
                    let refresh = self.state.apply_with_budget(s, v, budget);
                    if let Some(reply) = refresh {
                        if let Err(e) = self.refresh(string(&reply["type"])) {
                            // A full input queue should not discard user commands; refresh later.
                            self.state.log(format!("刷新 RPC 状态失败：{e:#}"));
                        }
                    }
                }
                Ok(Incoming::Stderr(line)) => {
                    self.state.log(line);
                    changed = true;
                }
                Ok(Incoming::Failed(e)) => return self.fail(s, e),
                Ok(Incoming::Closed) | Err(TryRecvError::Disconnected) => {
                    self.stdout_closed = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if self.phase == Phase::Running && !self.stdout_closed {
            while let Some(value) = self.waiting.front() {
                match self.write(value) {
                    Ok(()) => {
                        self.waiting.pop_front();
                        changed = true;
                    }
                    Err(e) => {
                        if self.output.as_ref().is_some()
                            && !self.stopping.load(Ordering::Acquire)
                            && e.to_string().contains("队列已满")
                        {
                            break;
                        }
                        return self.fail(s, format!("{e:#}"));
                    }
                }
            }
        }
        // Startup dialogs are allowed to remain pending indefinitely for the user;
        // after dismissal/answer restart the handshake budget instead of approving.
        if self.phase != Phase::Running {
            if !self.state.requests.is_empty() {
                self.state_since = Instant::now();
            }
            if self.state_since.elapsed() > START_TIMEOUT {
                return self.fail(s, "OMP RPC 初始化超时，请检查运行时、模型或项目配置".into());
            }
        }
        // The stdout reader sends closure after all complete frames; don't lose final
        // messages just because the OS already reports the process exited.
        if self.child_exit.is_none() {
            if let Some(status) = self.child.try_wait()? {
                self.child_exit = Some((status.to_string(), Instant::now()));
            }
        }
        if self.stdout_closed
            || self
                .child_exit
                .as_ref()
                .is_some_and(|(_, since)| since.elapsed() > Duration::from_secs(3))
        {
            let status = self
                .child_exit
                .as_ref()
                .map(|(status, _)| status.as_str())
                .unwrap_or("stdout 已关闭");
            return self.fail(s, format!("OMP 已退出或连接中断（{status}）"));
        }
        if self.phase == Phase::Running && self.state.requests.is_empty() {
            for pending in self.state.pending.values_mut() {
                let limit = if pending.command == "login" { 600 } else { 60 };
                if !pending.warned && pending.sent.elapsed() > Duration::from_secs(limit) {
                    pending.warned = true;
                    self.state.last_status = format!(
                        "OMP 尚未响应 {}；可以检查运行状态或断开，不会自动重试",
                        pending.command
                    );
                    changed = true;
                }
            }
        }
        Ok(changed)
    }
}

/// Read one bounded physical JSONL record. End-of-stream without a full JSONL record
/// is an error for stdout; this is intentionally stricter than a log parser.
fn read_record(reader: &mut impl BufRead, limit: usize) -> Result<Option<Vec<u8>>> {
    let mut record = Vec::new();
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            ensure!(record.is_empty(), "未结束的 RPC 记录");
            return Ok(None);
        }
        let end = buf.iter().position(|b| *b == b'\n');
        let take = end.map_or(buf.len(), |n| n + 1);
        ensure!(
            record.len().checked_add(take).is_some_and(|n| n <= limit),
            "RPC 帧超过传输上限"
        );
        record.extend_from_slice(&buf[..take]);
        reader.consume(take);
        if end.is_some() {
            return Ok(Some(record));
        }
    }
}

#[derive(Default)]
struct FrameDecoder {
    v2: bool,
    logical_limit: Option<usize>,
    physical_limit: Option<usize>,
    chunk: Option<Chunks>,
}
struct Chunks {
    id: String,
    count: usize,
    length: usize,
    next: usize,
    bytes: Vec<u8>,
}
impl FrameDecoder {
    fn decode(&mut self, line: &[u8]) -> Result<Option<V>> {
        ensure!(
            line.len() <= self.physical_limit.unwrap_or(FRAME_LIMIT),
            "RPC 帧超过声明的上限"
        );
        let frame: V = serde_json::from_slice(line).context("无效 JSONL")?;
        ensure!(
            frame.is_object() && frame["type"].is_string(),
            "RPC 帧缺少 type"
        );
        if frame["type"] != "rpc_chunk" {
            ensure!(self.chunk.is_none(), "分块帧传输被打断");
            if frame["type"] == "ready" {
                let limit = frame["maxReassembledFrameBytes"]
                    .as_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .unwrap_or(LOGICAL_LIMIT);
                self.logical_limit = Some(limit.min(LOGICAL_LIMIT));
                self.physical_limit = frame["maxFrameBytes"]
                    .as_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .map(|v| v.min(FRAME_LIMIT));
            }
            if frame["type"] == "response"
                && frame["command"] == "negotiate_protocol"
                && frame["success"] == true
                && frame["data"]["protocolVersion"] == 2
            {
                self.v2 = true;
            }
            return Ok(Some(frame));
        }
        ensure!(self.v2, "尚未协商 RPC v2");
        let id = frame["chunkId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("分块 ID 无效")?;
        let n = |name: &str| -> Result<usize> {
            frame[name]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .context("分块数字无效")
        };
        let (index, count, length) = (n("index")?, n("count")?, n("byteLength")?);
        ensure!(
            count > 0
                && count <= 1024
                && length > 0
                && count <= length
                && index < count
                && length <= self.logical_limit.unwrap_or(LOGICAL_LIMIT),
            "分块数量或长度超限"
        );
        if self.chunk.is_none() {
            ensure!(index == 0, "分块序列未从零开始");
            self.chunk = Some(Chunks {
                id: id.into(),
                count,
                length,
                next: 0,
                bytes: Vec::new(),
            });
        }
        let c = self.chunk.as_mut().unwrap();
        ensure!(
            c.id == id && c.count == count && c.length == length && c.next == index,
            "分块序列交错或次序不正确"
        );
        let bytes = STANDARD
            .decode(frame["data"].as_str().context("分块内容无效")?)
            .context("分块 Base64 无效")?;
        ensure!(
            !bytes.is_empty()
                && c.bytes
                    .len()
                    .checked_add(bytes.len())
                    .is_some_and(|n| n <= length),
            "分块内容长度不正确"
        );
        c.bytes.extend(bytes);
        c.next += 1;
        if c.next != count {
            return Ok(None);
        }
        let complete = self.chunk.take().unwrap();
        ensure!(complete.bytes.len() == length, "重组长度与声明不符");
        let value: V = serde_json::from_slice(&complete.bytes).context("重组 JSON 无效")?;
        ensure!(
            value.is_object() && value["type"].is_string() && value["type"] != "rpc_chunk",
            "重组帧无效"
        );
        Ok(Some(value))
    }
}

fn validate_answer(request: &V, id: &str, value: V) -> Result<V> {
    ensure!(value.is_object(), "交互回复必须为对象");
    // Never send a host-side timeout: the protocol may turn it into defaults/approval.
    if value["cancelled"] == true {
        return Ok(json!({"type":"extension_ui_response","id":id,"cancelled":true}));
    }
    let mut response = json!({"type":"extension_ui_response","id":id});
    match string(&request["method"]) {
        "confirm" => {
            response["confirmed"] =
                json!(value["confirmed"].as_bool().context("请明确同意或拒绝")?);
        }
        "select" => {
            let chosen = value["value"].as_str().context("请选择一个选项")?;
            ensure!(
                request["options"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(chosen))),
                "选项不属于当前请求"
            );
            response["value"] = json!(chosen);
        }
        "input" | "editor" => {
            ensure!(
                request["secret"] != true,
                "当前界面不支持安全输入，请取消并在 OMP 终端中完成"
            );
            response["value"] = json!(value["value"].as_str().context("请输入文本")?);
        }
        "form" => {
            let data = value["data"].as_object().context("缺少表单回答")?;
            ensure!(
                data.values().all(|v| v.is_string()
                    || v.is_number()
                    || v.as_array().is_some_and(|a| a.iter().all(V::is_string))),
                "表单回答的数据类型不正确"
            );
            response["data"] = V::Object(data.clone());
        }
        "ask" => {
            let questions = request["questions"].as_array().context("无效问题")?;
            let answers = value["answers"].as_array().context("缺少问题回答")?;
            ensure!(questions.len() == answers.len(), "每道问题都需要回答");
            let mut normalized = Vec::new();
            for (q, a) in questions.iter().zip(answers) {
                ensure!(
                    q["id"].is_string() && a["id"] == q["id"],
                    "回答不属于当前问题"
                );
                let labels = a["selectedOptions"].as_array().context("缺少所选选项")?;
                let options = q["options"].as_array().context("无效选项")?;
                let mut seen = HashSet::new();
                for label in labels {
                    let label = label.as_str().context("选项必须是文本")?;
                    ensure!(
                        seen.insert(label)
                            && options.iter().any(|o| o["label"].as_str() == Some(label)),
                        "选项无效或重复"
                    );
                }
                let custom = a["customInput"]
                    .as_str()
                    .map(str::trim)
                    .filter(|v| !v.is_empty());
                ensure!(
                    a["customInput"].is_null() || a["customInput"].is_string(),
                    "自定义回答必须是文本"
                );
                ensure!(
                    q["multi"] == true
                        || (labels.len() <= 1 && (labels.is_empty() || custom.is_none())),
                    "单选问题不能提交多个答案"
                );
                let mut item = json!({"id":q["id"],"selectedOptions":labels});
                if let Some(custom) = custom {
                    item["customInput"] = json!(custom);
                }
                normalized.push(item);
            }
            response["answers"] = json!(normalized);
        }
        _ => bail!("未知交互类型，只能取消，不能猜测回答"),
    }
    Ok(response)
}

pub fn string(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn model(v: &V) -> String {
    let provider = string(&v["provider"]);
    let id = string(&v["id"]);
    if provider.is_empty() || id.is_empty() {
        String::new()
    } else {
        format!("{provider}/{id}")
    }
}
fn content(v: &V) -> String {
    if let Some(a) = v.as_array() {
        a.iter()
            .filter(|b| b["type"] != "image")
            .filter_map(|b| b["text"].as_str().or_else(|| b.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        string(v).to_owned()
    }
}
fn short(s: &str, limit: usize) -> String {
    if s.len() <= limit {
        s.to_owned()
    } else {
        format!("{}\n… 已截短", &s[..s.floor_char_boundary(limit)])
    }
}
fn append_text(dst: &mut String, s: &str) {
    let room = TEXT_LIMIT.saturating_sub(dst.len());
    if room > 0 {
        dst.push_str(&s[..s.floor_char_boundary(room.min(s.len()))]);
    }
}
fn values(v: &V) -> Vec<V> {
    v.as_array().cloned().unwrap_or_default()
}
fn strings(v: &V) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            s.as_str()
                .map(str::to_owned)
                .or_else(|| s["text"].as_str().map(str::to_owned))
        })
        .collect()
}
fn error_text(v: &V) -> String {
    if let Some(s) = v.as_str().or_else(|| v["message"].as_str()) {
        short(s, 5000)
    } else {
        "未知错误".into()
    }
}
fn redact(v: &V) -> V {
    // Avoid cloning or exposing large base64/URL/provider file descriptors in diagnostics.
    if v["type"] == "image" {
        return json!({"type":"image","data":"[图片内容已省略]"});
    }
    match v {
        V::Object(o) => V::Object(
            o.iter()
                .map(|(k, v)| {
                    let key = k.to_ascii_lowercase().replace(['-', '_'], "");
                    let hidden = [
                        "password",
                        "secret",
                        "apikey",
                        "authorization",
                        "accesstoken",
                        "refreshtoken",
                        "credential",
                        "token",
                    ]
                    .iter()
                    .any(|p| key == *p);
                    (
                        k.clone(),
                        if hidden {
                            json!("[已隐藏]")
                        } else {
                            redact(v)
                        },
                    )
                })
                .collect(),
        ),
        V::Array(a) => V::Array(a.iter().map(redact).collect()),
        _ => v.clone(),
    }
}

/// MCP labels only; don't retain tool schemas, examples, descriptions, arguments,
/// server secrets or arbitrary control characters from runtime metadata.
fn safe_mcp_label(v: &V) -> Option<String> {
    let s = v.as_str()?;
    if s.is_empty()
        || s.len() > 160
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
    {
        return None;
    }
    Some(s.to_owned())
}
fn mcp_top_level_names(tools: &V) -> Vec<String> {
    let mut names: Vec<_> = tools
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let n = safe_mcp_label(&v["name"])?;
            (n.starts_with("mcp__") || n.starts_with("mcp-")).then_some(n)
        })
        .take(500)
        .collect();
    names.sort();
    names.dedup();
    names
}
impl Live {
    pub(crate) fn mcp_disconnect_pending(&self) -> bool {
        self.pending.values().any(|p| {
            matches!(
                p.command.as_str(),
                "studio_mcp_disconnect" | "studio_mcp_maintenance"
            )
        })
    }
    pub(crate) fn mcp_disconnect_review_id(&self, name: &str) -> Option<uuid::Uuid> {
        self.mcp_action_review_id(name, mcp_runtime::Action::Disconnect)
    }
    pub(crate) fn mcp_action_review_id(
        &self,
        name: &str,
        action: mcp_runtime::Action,
    ) -> Option<uuid::Uuid> {
        let review = self.mcp_disconnect_review.as_ref()?;
        (review.name == name
            && review.action == action
            && review.session == self.session_id
            && review.sent.elapsed().as_secs() < 25
            && self
                .mcp_runtime
                .as_ref()
                .is_some_and(|o| o.may_action(name, action)))
        .then_some(review.ui_id)
    }
    pub(crate) fn cancel_mcp_disconnect_review(&mut self) {
        self.mcp_disconnect_review = None;
        // A late correlated review must not become a new approval UI.
        for pending in self.pending.values_mut() {
            if matches!(
                pending.command.as_str(),
                "studio_mcp_disconnect_review" | "studio_mcp_maintenance_review"
            ) {
                pending.reference.clear();
            }
        }
    }
    pub fn mcp_prompt_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .commands
            .iter()
            .filter(|v| v["source"] == "mcp_prompt")
            .filter_map(|v| safe_mcp_label(&v["name"]))
            .take(500)
            .collect();
        names.sort();
        names.dedup();
        names
    }
    fn log(&mut self, message: String) {
        if self.diagnostics.len() >= 30 {
            self.diagnostics.pop_front();
        }
        self.diagnostics.push_back(short(&message, 3000));
    }

    fn recompute_busy(&mut self) {
        self.pending_prompts = self.prompts.len();
        self.busy = self.runtime_active
            || !self.prompts.is_empty()
            || self.queued_count > 0
            || !self.requests.is_empty()
            || self.pending.values().any(|p| {
                matches!(
                    p.command.as_str(),
                    "steer"
                        | "follow_up"
                        | "resume"
                        | "compact"
                        | "clear_context"
                        | "set_auto_compaction"
                        | "login"
                        | "logout"
                        | "abort_and_deliver_queue"
                )
            });
    }

    fn record_command(&mut self, id: &str, v: &V, user: bool) {
        let command = string(&v["type"]);
        let prompt = matches!(command, "prompt" | "abort_and_prompt");
        if matches!(
            command,
            "prompt"
                | "abort_and_prompt"
                | "resume"
                | "steer"
                | "follow_up"
                | "compact"
                | "clear_context"
                | "set_model"
                | "cycle_model"
                | "set_auto_compaction"
        ) {
            self.context_breakdown = V::Null;
        }
        if user && prompt {
            if self.busy || !self.prompts.is_empty() || command == "abort_and_prompt" {
                self.turn_failed = true;
            } else {
                self.turn_failed = false;
                self.stretch_candidate = true;
                self.stretch_success = false;
            }
            self.prompts.insert(id.into());
            self.legacy_yielded = false;
            self.last_status = "任务已排入发送队列，等待 OMP 确认".into();
        }
        if matches!(
            command,
            "abort"
                | "abort_and_prompt"
                | "abort_and_restore_queue"
                | "abort_and_deliver_queue"
                | "resume"
                | "steer"
                | "follow_up"
                | "remove_queued_message"
                | "promote_queued_message"
                | "steer_subagent"
                | "cancel_subagent"
                | "clear_context"
        ) {
            self.turn_failed = true;
        }
        let worker_revision = self.worker_revision();
        let worker_owner = self.worker_owner(string(&v["subagentId"]));
        let worker_instance = self.worker_instance(string(&v["subagentId"]));
        self.pending.insert(
            id.to_owned(),
            Pending {
                command: command.into(),
                reference: if matches!(
                    command,
                    "studio_mcp_disconnect_review" | "studio_mcp_disconnect"
                ) {
                    string(&v["name"]).to_owned()
                } else if matches!(
                    command,
                    "studio_mcp_maintenance_review" | "studio_mcp_maintenance"
                ) {
                    format!("{}:{}", string(&v["action"]), string(&v["name"]))
                } else {
                    v["subagentId"]
                        .as_str()
                        .or_else(|| v["providerId"].as_str())
                        .unwrap_or_default()
                        .into()
                },
                from_byte: v["fromByte"].as_u64().unwrap_or_default(),
                worker_revision,
                worker_owner,
                worker_instance,
                enabled: v["enabled"].as_bool(),
                sent: Instant::now(),
                warned: false,
            },
        );
        self.recompute_busy();
    }

    fn remove_pending(&mut self, id: &str) {
        self.pending.remove(id);
        self.prompts.remove(id);
        self.recompute_busy();
    }

    fn settled(&mut self) {
        self.runtime_active = false;
        self.streaming = false;
        if self.prompts.is_empty() {
            self.queued_count = 0;
            self.steering_messages.clear();
            self.follow_up_messages.clear();
            self.live_steered = 0;
            if self.stretch_candidate && self.stretch_success && !self.turn_failed {
                self.settled_count = self.settled_count.saturating_add(1);
            }
            self.stretch_candidate = false;
            self.stretch_success = false;
            self.unread = true;
            self.last_status = if self.turn_failed {
                "会话结束（有中断或错误）"
            } else {
                "会话已结束"
            }
            .into();
        }
        self.recompute_busy();
    }

    fn apply_state(&mut self, s: &mut Session, d: &V) {
        let selected = model(&d["model"]);
        if self.current != selected || d["isStreaming"] == true || d["isCompacting"] == true {
            self.context_breakdown = V::Null;
        }
        self.current = selected;
        if let Some(t) = d["configuredThinkingLevel"]
            .as_str()
            .or_else(|| d["thinkingLevel"].as_str())
        {
            self.thinking_level = t.into();
        }
        if d["thinkingLevels"].is_array() {
            self.thinking_levels = strings(&d["thinkingLevels"]);
        }
        if let Some(id) = d["sessionId"].as_str() {
            self.session_id = id.into();
        }
        if let Some(file) = d["sessionFile"].as_str() {
            self.session_file = file.into();
        }
        self.streaming = d["isStreaming"] == true;
        self.runtime_active = d["isSettled"] == false
            || self.streaming
            || d["isCompacting"] == true
            || d["hasPendingAsyncWork"] == true;
        if let Some(count) = d["queuedMessageCount"].as_u64() {
            self.queued_count = count as usize;
        }
        if d["queuedMessages"].is_object() {
            self.steering_messages = strings(&d["queuedMessages"]["steering"]);
            self.follow_up_messages = strings(&d["queuedMessages"]["followUp"]);
        }
        self.worker_parent_state(d);
        self.mcp_tools_observed = d["dumpTools"].is_array();
        self.mcp_top_level_tools = mcp_top_level_names(&d["dumpTools"]);
        self.mcp_runtime = if !s.readonly && d["sessionId"].as_str() == Some(s.id.as_str()) {
            mcp_runtime::Observation::parse(&d["studioMcp"])
        } else {
            None
        };
        if self.mcp_disconnect_review.as_ref().is_some_and(|r| {
            r.session != s.id
                || !self
                    .mcp_runtime
                    .as_ref()
                    .is_some_and(|o| o.may_action(&r.name, r.action))
        }) {
            self.cancel_mcp_disconnect_review();
        }
        self.state_data = d.clone();
        if let Some(o) = self.state_data.as_object_mut() {
            o.remove("systemPrompt");
            o.remove("dumpTools");
            o.remove("studioMcp");
        }
        // Old runtimes may not implement correlated prompt_result. A verified idle
        // state can recover UI liveness, but is never successful snapshot evidence.
        if !self.modern
            && self.legacy_yielded
            && !self.runtime_active
            && self.queued_count == 0
            && !self.prompts.is_empty()
            && self.prompts.iter().all(|id| !self.pending.contains_key(id))
        {
            self.prompts.clear();
            self.turn_failed = true;
            self.stretch_candidate = false;
            self.unread = true;
        }
        if self.session_matches(s) {
            // The authoritative configured effort is shown separately from transient effective effort.
            if !self.thinking_level.is_empty() {
                s.thinking = self.thinking_level.clone();
            }
        }
    }
    fn session_matches(&self, s: &Session) -> bool {
        self.session_id == s.id
    }

    fn clear_partial_images(&mut self, budget: &mut Budget) {
        for (_, image) in self.partial_images.drain(..) {
            budget.refund(&image);
        }
    }
    #[cfg(test)]
    pub fn apply(&mut self, s: &mut Session, v: V) -> Option<V> {
        let mut budget = Budget::default();
        for image in s.messages.iter().flat_map(|m| &m.images) {
            budget.account(image);
        }
        for (_, image) in &self.partial_images {
            budget.account(image);
        }
        self.apply_with_budget(s, v, &mut budget)
    }
    pub(crate) fn request_binding(&self, id: &str) -> Option<UiRequestBinding> {
        if !self.requests.iter().any(|r| r["id"].as_str() == Some(id)) {
            return None;
        }
        Some(UiRequestBinding {
            id: id.to_owned(),
            arrival: *self.request_arrivals.get(id)?,
        })
    }
    pub(crate) fn matches_request(&self, binding: &UiRequestBinding) -> bool {
        self.request_binding(binding.id()).as_ref() == Some(binding)
    }
    pub fn apply_with_budget(&mut self, s: &mut Session, v: V, budget: &mut Budget) -> Option<V> {
        self.worker_parent_event(&v);
        let d = &v["data"];
        let mut refresh = None;
        match string(&v["type"]) {
            "stderr" => self.log(string(&v["line"]).into()),
            "ready" => {}
            "response" => {
                let id = string(&v["id"]);
                let cmd = string(&v["command"]);
                let pending = self.pending.remove(id);
                if pending.as_ref().is_some_and(|p| p.command != cmd) {
                    self.turn_failed = true;
                    self.log(format!("RPC 响应命令不匹配：{cmd}"));
                    return None;
                }
                if pending.is_none() && !self.prompts.contains(id) && cmd != "parse" {
                    // Unknown/stale response, not authoritative for a current action.
                    return None;
                }
                if cmd == "set_ask_dialog" {
                    self.structured_ask = v["success"] == true && d["enabled"] == true;
                    if !self.structured_ask {
                        self.log("OMP 使用兼容的 select/editor 交互模式".into());
                    }
                } else if matches!(
                    cmd,
                    "studio_mcp_disconnect_review"
                        | "studio_mcp_disconnect"
                        | "studio_mcp_maintenance_review"
                        | "studio_mcp_maintenance"
                ) {
                    self.mcp_disconnect_review = None;
                    if matches!(
                        cmd,
                        "studio_mcp_disconnect_review" | "studio_mcp_maintenance_review"
                    ) {
                        let reviewed = pending.as_ref().and_then(|p| {
                            if cmd == "studio_mcp_disconnect_review" {
                                Some((mcp_runtime::Action::Disconnect, p.reference.as_str()))
                            } else {
                                let (action, name) = p.reference.split_once(':')?;
                                let action = mcp_runtime::Action::maintenance(action)?;
                                (d["action"].as_str() == Some(action.wire()))
                                    .then_some((action, name))
                            }
                        });
                        if let Some((action, name)) = reviewed
                            && let Some(p) = pending.as_ref().filter(|p| {
                                !p.reference.is_empty() && p.sent.elapsed().as_secs() < 25
                            })
                            && v["success"] == true
                            && !s.readonly
                            && self.session_id == s.id
                            && d["sessionId"].as_str() == Some(s.id.as_str())
                            && !name.is_empty()
                            && d["name"].as_str() == Some(name)
                            && self
                                .mcp_runtime
                                .as_ref()
                                .is_some_and(|o| o.may_action(name, action))
                            && let Some(native_id) = d["reviewId"]
                                .as_str()
                                .and_then(|id| uuid::Uuid::parse_str(id).ok())
                        {
                            self.mcp_disconnect_review = Some(McpDisconnectReview {
                                action,
                                name: name.to_owned(),
                                session: s.id.clone(),
                                native_id,
                                ui_id: uuid::Uuid::new_v4(),
                                sent: p.sent,
                            });
                            self.mcp_disconnect_notice =
                                "已获得原生一次性审核，请明确确认或取消".into();
                        } else {
                            self.mcp_disconnect_notice =
                                "未获得有效原生审核；不会改变连接，请刷新状态".into();
                        }
                    } else {
                        self.mcp_runtime = None;
                        self.mcp_disconnect_notice = if cmd == "studio_mcp_disconnect"
                            && v["success"] == true
                            && d["disconnected"] == true
                        {
                            "已获原生断开确认（仅当前连接，配置不变）".into()
                        } else if cmd == "studio_mcp_maintenance"
                            && v["success"] == true
                            && d["connected"] == true
                        {
                            "已获原生连接就绪确认（仅指定连接，配置不变）".into()
                        } else {
                            "未获原生确认；请检查当前连接，不会自动重试".into()
                        };
                        refresh = Some(json!({"type":"get_state"}));
                    }
                } else if v["success"] != true {
                    if cmd == "get_state" {
                        self.mcp_runtime = None;
                        self.cancel_mcp_disconnect_review();
                    }
                    if matches!(cmd, "prompt" | "abort_and_prompt") {
                        self.prompts.remove(id);
                        self.turn_failed = true;
                    }
                    if cmd == "login" {
                        self.open_urls.clear();
                    }
                    let msg = format!("{cmd}：{}", error_text(&v["error"]));
                    self.last_status = short(&msg, 1000);
                    if let Some(p) = &pending {
                        self.worker_failure(p, &msg);
                    }
                    s.add("错误", msg);
                } else {
                    match cmd {
                        "get_state" => self.apply_state(s, d),
                        "prompt" | "abort_and_prompt" => {
                            if d["agentInvoked"] == false {
                                self.prompts.remove(id);
                                if !self.runtime_active && self.prompts.is_empty() {
                                    self.stretch_candidate = false;
                                    self.unread = true;
                                }
                            } else {
                                self.last_status = "OMP 已接收任务".into();
                            }
                        }
                        "set_model" => {
                            let selected = model(if d["model"].is_object() {
                                &d["model"]
                            } else {
                                d
                            });
                            if !selected.is_empty() {
                                self.current = selected.clone();
                                s.model = selected;
                            }
                            refresh = Some(json!({"type":"get_state"}));
                        }
                        "cycle_model"
                        | "set_thinking_level"
                        | "cycle_thinking_level"
                        | "set_fast_mode"
                        | "set_slow_mode"
                        | "resume"
                        | "abort"
                        | "abort_and_restore_queue"
                        | "abort_and_deliver_queue"
                        | "steer"
                        | "follow_up"
                        | "remove_queued_message"
                        | "promote_queued_message" => {
                            if matches!(
                                cmd,
                                "resume" | "steer" | "follow_up" | "abort_and_deliver_queue"
                            ) {
                                self.runtime_active = true;
                            }
                            refresh = Some(json!({"type":"get_state"}));
                        }
                        "clear_context" => {
                            // The official command resets context in-place, preserving
                            // the local and native transcript files and UUID.
                            if self.session_matches(s) {
                                self.context_breakdown = V::Null;
                                let dropped = d["droppedCount"]
                                    .as_u64()
                                    .map(|n| format!("（运行时报告移除 {n} 项）"))
                                    .unwrap_or_default();
                                s.add("上下文重置",format!("OMP 已清理当前上下文{dropped}。上方消息作为历史保留，不再用于后续上下文。"));
                                self.last_status = "OMP 上下文清理完成".into();
                                self.unread = true;
                            }
                            refresh = Some(json!({"type":"get_state"}));
                        }
                        "compact" => {
                            // Only a successful, correlated official response records
                            // this boundary. A failed/skipped result is not a success.
                            if self.session_matches(s) && d["summary"].is_string() {
                                let before = d["tokensBefore"]
                                    .as_u64()
                                    .map(|n| format!("压缩前 {n} Tokens。"))
                                    .unwrap_or_default();
                                s.add(
                                    "上下文压缩",
                                    format!("OMP 已生成上下文摘要。{before}原始对话历史保留。"),
                                );
                                self.last_status = "OMP 上下文压缩完成".into();
                                self.unread = true;
                            } else {
                                self.last_status = "OMP 未返回可核验的压缩结果".into();
                            }
                            self.context_breakdown = V::Null;
                            refresh = Some(json!({"type":"get_state"}));
                        }
                        "set_auto_compaction" => {
                            if let Some(enabled) = pending.as_ref().and_then(|p| p.enabled) {
                                if self.state_data.is_object() {
                                    self.state_data["autoCompactionEnabled"] = json!(enabled);
                                }
                                self.last_status = if enabled {
                                    "OMP 已启用自动压缩"
                                } else {
                                    "OMP 已关闭自动压缩"
                                }
                                .into();
                            }
                            self.context_breakdown = V::Null;
                            refresh = Some(json!({"type":"get_state"}));
                        }
                        "get_context_breakdown" => {
                            if self.session_matches(s)
                                && !self.runtime_active
                                && self.prompts.is_empty()
                                && self.queued_count == 0
                                && d["contextWindow"].as_u64().is_some()
                                && d["categories"].is_array()
                            {
                                self.context_breakdown = redact(d);
                                self.last_status = "已读取 OMP 上下文分类用量".into();
                            }
                        }
                        "get_available_thinking_levels" => {
                            self.thinking_levels = strings(&d["levels"])
                        }
                        "get_available_commands" => {
                            self.mcp_commands_observed = d["commands"].is_array();
                            self.commands = values(&d["commands"]);
                        }
                        "set_subagent_subscription" => {
                            self.hub.subscription = Some(d["level"] == "events");
                            refresh = Some(json!({"type":"get_subagents"}));
                        }
                        "get_subagents" => {
                            if let Some(p) = &pending {
                                self.merge_worker_roster(&d["subagents"], p.worker_revision);
                            }
                        }
                        "get_subagent_messages" | "cancel_subagent" | "steer_subagent" => {
                            if let Some(p) = &pending {
                                self.worker_response(p, d);
                            }
                            if cmd == "cancel_subagent" {
                                refresh = Some(json!({"type":"get_subagents"}));
                            }
                        }
                        "set_paused" => {
                            if let Some(paused) = d["paused"].as_bool() {
                                self.state_data["paused"] = json!(paused);
                                self.last_status = if paused {
                                    "OMP 已确认此进程暂停新步骤"
                                } else {
                                    "OMP 已解除此进程的暂停"
                                }
                                .into();
                            } else {
                                self.last_status = "OMP 未返回暂停状态，结果未知".into();
                            }
                            refresh = Some(json!({"type":"get_state"}));
                        }
                        "get_available_models" => {
                            let models = values(&d["models"]);
                            self.models =
                                models.iter().map(model).filter(|m| !m.is_empty()).collect();
                            self.model_image_inputs = models
                                .iter()
                                .filter_map(|row| {
                                    let key = model(row);
                                    if key.is_empty() {
                                        return None;
                                    }
                                    let input = row["input"]
                                        .as_array()
                                        .filter(|a| !a.is_empty() && a.iter().all(V::is_string))?;
                                    Some((key, input.iter().any(|v| v == "image")))
                                })
                                .collect();
                        }
                        "get_model_picker" => self.model_rows = values(&d["rows"]),
                        "get_login_providers" => self.login_providers = values(&d["providers"]),
                        "get_logout_accounts" => {
                            self.logout_provider = pending
                                .as_ref()
                                .map(|p| p.reference.clone())
                                .unwrap_or_default();
                            self.logout_accounts = values(&d["accounts"]);
                        }
                        "login" | "logout" => {
                            self.open_urls.clear();
                            self.logout_accounts.clear();
                            self.logout_provider.clear();
                            self.models.clear();
                            self.model_rows.clear();
                            self.model_image_inputs.clear();
                            self.last_status = if cmd == "login" {
                                "OMP 登录完成".into()
                            } else if d["signOutError"].is_string() {
                                format!(
                                    "本地凭证已移除，服务商注销失败：{}",
                                    error_text(&d["signOutError"])
                                )
                            } else {
                                "OMP 凭证已移除".into()
                            };
                            refresh = Some(json!({"type":"get_login_providers"}));
                        }
                        "get_session_stats" => {
                            if d["sessionId"].as_str() == Some(s.id.as_str()) {
                                s.apply_runtime_usage(
                                    d["tokens"]["total"].as_u64(),
                                    d["cost"].as_f64().filter(|n| n.is_finite() && *n >= 0.),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            "agent_start" => {
                self.context_breakdown = V::Null;
                self.legacy_yielded = false;
                self.runtime_active = true;
                self.streaming = true;
                self.last_status = "执行中".into();
                self.partial.clear();
                self.clear_partial_images(budget);
                self.thinking.clear();
            }
            "message_start" if v["message"]["role"] == "assistant" => {
                self.partial.clear();
                self.clear_partial_images(budget);
                self.thinking.clear();
            }
            "message_update" => {
                let e = &v["assistantMessageEvent"];
                match string(&e["type"]) {
                    "text_delta" => append_text(&mut self.partial, string(&e["delta"])),
                    "thinking_delta" => append_text(&mut self.thinking, string(&e["delta"])),
                    "image_end" if v["message"]["role"] == "assistant" => {
                        if let Some(index) = e["contentIndex"].as_u64() {
                            let block = &e["content"];
                            if !self
                                .partial_images
                                .iter()
                                .any(|(i, img)| *i == index && img.matches(block))
                            {
                                if let Some(old) =
                                    self.partial_images.iter().position(|(i, _)| *i == index)
                                {
                                    let (_, img) = self.partial_images.remove(old);
                                    budget.refund(&img);
                                }
                                if self.partial_images.len() < media::MAX_MESSAGE_IMAGES {
                                    if let Ok(img) = InlineImage::from_block(block, budget) {
                                        self.partial_images.push((index, img));
                                        self.partial_images.sort_by_key(|(i, _)| *i);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            "message_end" if v["message"]["role"] == "assistant" => {
                if let Some(id) = v["messageId"].as_str() {
                    if self.ended_ids.iter().any(|seen| seen == id) {
                        return None;
                    }
                    if self.ended_ids.len() >= 4096 {
                        self.ended_ids.pop_front();
                    }
                    self.ended_ids.push_back(id.into());
                }
                let m = &v["message"];
                let mut text = content(&m["content"]);
                if text.is_empty() {
                    text = std::mem::take(&mut self.partial);
                }
                self.partial.clear();
                // The final message is authoritative. Reuse any exactly matching
                // image_end work rather than enqueueing or decoding it a second time.
                let mut previous = Vec::new();
                for (_, image) in self.partial_images.drain(..) {
                    budget.refund(&image);
                    previous.push(image);
                }
                let (images, images_omitted) =
                    media::collect_reusing(&m["content"], budget, previous);
                let mut reasoning = m["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["thinking"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                if reasoning.is_empty() {
                    reasoning = std::mem::take(&mut self.thinking);
                }
                self.thinking.clear();
                if !reasoning.is_empty() {
                    s.add("思考", reasoning);
                }
                let usage_tokens = m["usage"]["totalTokens"].as_u64();
                let tokens = usage_tokens.unwrap_or_default();
                let usage_cost = m["usage"]["cost"]["total"]
                    .as_f64()
                    .filter(|cost| cost.is_finite() && *cost >= 0.);
                // Record model identity from the assistant event, never the current model picker.
                let reported_id = |value: &V| {
                    value
                        .as_str()
                        .map(str::trim)
                        .filter(|id| !id.is_empty() && id.len() <= 512)
                        .map(str::to_owned)
                };
                let provider = reported_id(&m["provider"]);
                let model = reported_id(&m["model"]);
                s.record_runtime_usage(tokens, usage_cost);
                if !text.is_empty()
                    || usage_tokens.is_some()
                    || usage_cost.is_some()
                    || !images.is_empty()
                    || images_omitted > 0
                {
                    s.add("OMP", text);
                    if let Some(last) = s.messages.last_mut() {
                        last.images = images;
                        last.images_omitted = images_omitted;
                        last.tokens = tokens;
                        last.usage_provider = provider;
                        last.usage_model = model;
                        last.usage_cost = usage_cost;
                    }
                }
                if matches!(string(&m["stopReason"]), "error" | "aborted") {
                    self.turn_failed = true;
                }
                if let Some(error) = m["errorMessage"].as_str().filter(|s| !s.is_empty()) {
                    s.add("错误", short(error, 5000));
                }
            }
            "tool_execution_start" => {
                let id = string(&v["toolCallId"]);
                self.active_tools
                    .retain(|t| t["toolCallId"].as_str() != Some(id));
                self.active_tools.push(redact(&v));
                s.add(
                    "调用工具",
                    format!(
                        "{}  {}",
                        string(&v["toolName"]),
                        short(&redact(&v["args"]).to_string(), 12000)
                    ),
                );
            }
            "tool_execution_update" | "tool_stream_update" => {
                let id = string(&v["toolCallId"]);
                if let Some(tool) = self
                    .active_tools
                    .iter_mut()
                    .find(|t| t["toolCallId"].as_str() == Some(id))
                {
                    let update = v
                        .get("partialResult")
                        .or_else(|| v.get("update"))
                        .map(redact)
                        .unwrap_or(V::Null);
                    tool["progress"] = json!(short(&update.to_string(), 16000));
                }
            }
            "tool_execution_end" => {
                let id = string(&v["toolCallId"]);
                self.active_tools
                    .retain(|t| t["toolCallId"].as_str() != Some(id));
                let result = content(&v["result"]["content"]);
                let (images, images_omitted) = media::collect(&v["result"]["content"], budget);
                let has_media = !images.is_empty() || images_omitted > 0;
                if v["isError"] == true {
                    self.turn_failed = true;
                }
                s.add(
                    if v["isError"] == true {
                        "错误"
                    } else {
                        "工具结果"
                    },
                    if result.is_empty() && !has_media {
                        short(&redact(&v["result"]).to_string(), TEXT_LIMIT)
                    } else {
                        result
                    },
                );
                if let Some(last) = s.messages.last_mut() {
                    last.images = images;
                    last.images_omitted = images_omitted;
                }
            }
            "queue_update" => {
                self.steering_messages = strings(&v["steering"]);
                self.follow_up_messages = strings(&v["followUp"]);
                self.live_steered = v["liveSteered"].as_u64().unwrap_or(0) as usize;
                self.queued_count = self
                    .steering_messages
                    .len()
                    .saturating_sub(self.live_steered)
                    + self.follow_up_messages.len();
            }
            "subagent_lifecycle" => {
                self.worker_lifecycle(&v["payload"]);
            }
            "subagent_progress" => {
                if !self.worker_progress(&v["payload"]) {
                    // If the subscription began after start, discover the live roster.
                    if !self
                        .workers
                        .iter()
                        .any(|w| w["id"] == v["payload"]["progress"]["id"])
                    {
                        refresh = Some(json!({"type":"get_subagents"}));
                    }
                }
            }
            "subagent_event" => self.worker_event(&v["payload"]),
            "extension_ui_request" => match string(&v["method"]) {
                "cancel" => {
                    self.requests.retain(|r| r["id"] != v["targetId"]);
                    if let Some(id) = v["targetId"].as_str() {
                        self.request_arrivals.remove(id);
                    }
                }
                "notify" => self.last_status = short(string(&v["message"]), 2000),
                "setStatus" => self.last_status = short(string(&v["statusText"]), 2000),
                "open_url" => {
                    // Kept in memory for explicit user action; not opened or persisted here.
                    if self.open_urls.len() >= 8 {
                        self.open_urls.pop_front();
                    }
                    self.open_urls.push_back(v);
                }
                "select" | "input" | "editor" | "confirm" | "form" | "ask" | "multiselect" => {
                    if v["id"].as_str().is_some_and(|id| !id.is_empty())
                        && !self.requests.iter().any(|r| r["id"] == v["id"])
                    {
                        let id = string(&v["id"]).to_owned();
                        self.request_arrivals.insert(id, uuid::Uuid::new_v4());
                        self.requests.push_back(v);
                        self.last_status = "等待用户交互".into();
                    }
                }
                _ => {}
            },
            "available_commands_update" => {
                self.mcp_commands_observed = v["commands"].is_array();
                self.commands = values(&v["commands"]);
            }
            "config_update" | "model_changed" => {
                let selected = model(&v["model"]);
                if !selected.is_empty() {
                    self.current = selected.clone();
                    s.model = selected;
                }
                if let Some(level) = v["thinkingLevel"].as_str() {
                    self.thinking_level = level.into();
                    s.thinking = level.into();
                }
                refresh = Some(json!({"type":"get_state"}));
            }
            "thinking_level_changed" => {
                if let Some(level) = v["configured"]
                    .as_str()
                    .or_else(|| v["thinkingLevel"].as_str())
                {
                    self.thinking_level = level.into();
                    s.thinking = level.into();
                }
            }
            "session_info_update" => {
                if let Some(title) = v["title"].as_str().filter(|t| !t.trim().is_empty()) {
                    s.title = short(title, 300);
                }
                refresh = Some(json!({"type":"get_state"}));
            }
            "command_output" => s.add("通知", string(&v["text"])),
            "notice" | "extension_error" | "rpc_frame_error" => {
                let error = v["level"] == "error" || v["type"] != "notice";
                if error {
                    self.turn_failed = true;
                }
                let msg = v["message"]
                    .as_str()
                    .or_else(|| v["error"].as_str())
                    .unwrap_or("OMP 通知");
                self.log(msg.into());
                s.add(if error { "错误" } else { "通知" }, short(msg, 5000));
            }
            "auto_retry_start" => self.last_status = "OMP 正在重试".into(),
            "auto_retry_end" if v["success"] == false => self.turn_failed = true,
            "manual_compaction_start" | "auto_compaction_start" => {
                self.context_breakdown = V::Null;
                self.runtime_active = true;
                self.last_status = "正在整理上下文".into();
            }
            "manual_compaction_end" | "auto_compaction_end" => {
                if v["aborted"] == true || v["errorMessage"].is_string() {
                    self.turn_failed = true;
                } else if v["type"] == "auto_compaction_end"
                    && v["result"]["summary"].is_string()
                    && self.session_matches(s)
                {
                    s.add("上下文压缩", "OMP 自动生成了上下文摘要，原始历史保留。");
                }
                refresh = Some(json!({"type":"get_state"}));
            }
            "agent_end" => {
                self.legacy_yielded = v["yielded"] != false && v["isTerminal"] != false;
                self.streaming = false;
                self.last_status = if v["yielded"] == false {
                    "等待 OMP 继续"
                } else {
                    "等待会话结束"
                }
                .into();
                // An agent yield is not a session completion. Background work or queued
                // prompts may continue; get_state is only a UI refresh.
                refresh = Some(json!({"type":"get_state"}));
            }
            "prompt_result" => {
                let id = string(&v["id"]);
                if self.prompts.remove(id) {
                    self.pending.remove(id);
                    match string(&v["status"]) {
                        "completed" if v["agentInvoked"] == true => self.stretch_success = true,
                        "completed" => {}
                        "aborted" => {
                            self.turn_failed = true;
                            self.last_status = "任务已中止".into();
                        }
                        "error" => {
                            self.turn_failed = true;
                            s.add("错误", error_text(&v["error"]));
                        }
                        _ => self.turn_failed = true,
                    }
                    if v["sessionSettled"] == true {
                        self.clear_partial_images(budget);
                        self.settled();
                    } else {
                        self.runtime_active = true;
                    }
                }
            }
            "session_settled" => {
                self.clear_partial_images(budget);
                self.settled();
                refresh = Some(json!({"type":"get_session_stats"}));
            }
            _ => {}
        }
        self.recompute_busy();
        refresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Session {
        Session {
            id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        }
    }
    fn prompt(l: &mut Live, id: &str) {
        l.record_command(id, &json!({"type":"prompt"}), true);
    }
    fn ack(l: &mut Live, s: &mut Session, id: &str) {
        l.apply(
            s,
            json!({"type":"response","command":"prompt","id":id,"success":true}),
        );
    }
    fn completed(l: &mut Live, s: &mut Session, id: &str, settled: bool) {
        l.apply(s, json!({"type":"prompt_result","id":id,"agentInvoked":true,"status":"completed","sessionSettled":settled}));
    }
    #[test]
    fn mcp_inventory_retains_only_safe_rpc_labels() {
        let mut l = Live::default();
        let mut s = session();
        let data = json!({"sessionId":s.id,"isSettled":true,"systemPrompt":"not retained","dumpTools":[
            {"name":"mcp__fixture_echo","description":"not retained","parameters":{"fake":"not retained"}},
            {"name":"bash"},{"name":"mcp__bad\nlabel"},{"name":"mcp-fixture"}
        ]});
        l.apply_state(&mut s, &data);
        assert!(l.mcp_tools_observed);
        assert_eq!(
            l.mcp_top_level_tools,
            vec!["mcp-fixture", "mcp__fixture_echo"]
        );
        assert!(l.state_data.get("dumpTools").is_none());
        assert!(l.state_data.get("systemPrompt").is_none());
        l.apply(
            &mut s,
            json!({"type":"available_commands_update","commands":[
                {"source":"mcp_prompt","name":"fixture:hello"},{"source":"builtin","name":"mcp"},
                {"source":"mcp_prompt","name":"bad\nlabel"}
            ]}),
        );
        assert!(l.mcp_commands_observed);
        assert_eq!(l.mcp_prompt_names(), vec!["fixture:hello"]);
        let id = s.id.clone();
        l.apply_state(&mut s, &json!({"sessionId":id,"isSettled":true}));
        assert!(!l.mcp_tools_observed && l.mcp_top_level_tools.is_empty());
    }
    #[test]
    fn studio_mcp_status_binds_to_correlated_state_and_drops_raw_metadata() {
        let mut l = Live::default();
        let mut s = session();
        let state = json!({"sessionId":s.id,"studioMcp":{"schema":1,"available":true,"omitted":0,"servers":[
            {"name":"fixture","origin":"config","transport":"stdio","status":"connected","toolCount":1,
             "unexpected":"sensitive-data"}
        ]}});
        l.apply(&mut s, json!({"type":"response","id":"stale","command":"get_state","success":true,"data":state}));
        assert!(l.mcp_runtime.is_none());
        l.record_command("read", &json!({"type":"get_state"}), false);
        l.apply(&mut s, json!({"type":"response","id":"read","command":"get_state","success":true,"data":state}));
        assert_eq!(l.mcp_runtime.as_ref().unwrap().servers[0].name, "fixture");
        assert!(l.state_data.get("studioMcp").is_none());
        l.record_command("read2", &json!({"type":"get_state"}), false);
        l.apply(&mut s, json!({"type":"response","id":"read2","command":"get_state","success":false,"error":"unavailable"}));
        assert!(l.mcp_runtime.is_none());
        s.readonly = true;
        l.apply_state(&mut s, &state);
        assert!(l.mcp_runtime.is_none());
    }
    #[test]
    fn native_image_events_are_inline_and_final_message_is_authoritative() {
        let mut l = Live::default();
        let mut s = session();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(3, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image =
            json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(png.into_inner())});
        l.apply(
            &mut s,
            json!({"type":"message_start","messageId":"im1","message":{"role":"assistant"}}),
        );
        let delta = json!({"type":"message_update","messageId":"im1","message":{"role":"assistant"},"assistantMessageEvent":{"type":"image_end","contentIndex":0,"content":image.clone()}});
        l.apply(&mut s, delta.clone());
        l.apply(&mut s, delta);
        assert_eq!(l.partial_images.len(), 1);
        let end = json!({"type":"message_end","messageId":"im1","message":{"role":"assistant","content":[image.clone()]}});
        l.apply(&mut s, end.clone());
        l.apply(&mut s, end);
        assert_eq!(s.messages.len(), 1);
        assert!(l.partial_images.is_empty());
        assert_eq!(s.messages[0].images.len(), 1);
        assert!(s.messages[0].text.is_empty());
        l.apply(&mut s,json!({"type":"tool_execution_end","toolCallId":"t1","result":{"content":[image,{"type":"image","mimeType":"image/png","url":"https://example.invalid/never-fetch.png"}]}}));
        assert_eq!(s.messages[1].images.len(), 1);
        assert_eq!(s.messages[1].images_omitted, 1);
        assert!(s.messages[1].text.is_empty());
    }
    #[test]
    fn prompt_yield_is_not_settle() {
        let mut l = Live {
            modern: true,
            ..Default::default()
        };
        let mut s = session();
        prompt(&mut l, "p");
        ack(&mut l, &mut s, "p");
        for v in [
            json!({"type":"agent_start"}),
            json!({"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"hi"}}),
            json!({"type":"message_end","messageId":"m1","message":{"role":"assistant","provider":"native","model":"example","content":[{"text":"hi"}],"usage":{"totalTokens":24,"cost":{"total":0.125}}}}),
            json!({"type":"agent_end","yielded":true}),
        ] {
            l.apply(&mut s, v);
        }
        assert!(l.busy);
        assert_eq!(l.settled_count, 0);
        completed(&mut l, &mut s, "p", false);
        assert!(l.busy);
        l.apply(&mut s, json!({"type":"session_settled"}));
        assert!(!l.busy);
        assert_eq!(l.settled_count, 1);
        assert!(l.partial.is_empty());
        assert_eq!(s.messages.len(), 1);
        assert_eq!(s.tokens, 24);
        assert_eq!(s.messages[0].usage_provider.as_deref(), Some("native"));
        assert_eq!(s.messages[0].usage_model.as_deref(), Some("example"));
        assert_eq!(s.messages[0].usage_cost, Some(0.125));
        l.apply(&mut s, json!({"type":"session_settled"}));
        assert_eq!(l.settled_count, 1);
    }
    #[test]
    fn overlapping_aborted_and_stale_prompts_never_count_snapshot() {
        let mut l = Live::default();
        let mut s = session();
        prompt(&mut l, "a");
        ack(&mut l, &mut s, "a");
        prompt(&mut l, "b");
        ack(&mut l, &mut s, "b");
        completed(&mut l, &mut s, "a", false);
        completed(&mut l, &mut s, "unknown", true);
        assert!(l.busy);
        l.apply(&mut s,json!({"type":"prompt_result","id":"b","agentInvoked":true,"status":"aborted","sessionSettled":true}));
        assert_eq!(l.settled_count, 0);
        assert!(l.turn_failed);
        prompt(&mut l, "fresh");
        assert!(!l.turn_failed);
        ack(&mut l, &mut s, "fresh");
        completed(&mut l, &mut s, "fresh", true);
        assert_eq!(l.settled_count, 1);
    }
    #[test]
    fn explicit_approval_and_cancellation() {
        let mut l = Live::default();
        let mut s = session();
        let approval = json!({"type":"extension_ui_request","method":"select","id":"a","approval":true,"options":["Yes once","Deny"]});
        let form = json!({"type":"extension_ui_request","method":"form","id":"b","html":"<form/>"});
        l.apply(&mut s, approval.clone());
        l.apply(&mut s, form.clone());
        l.apply(&mut s, approval.clone());
        assert_eq!(l.requests.len(), 2);
        assert!(validate_answer(&approval, "a", json!({"value":"Guess"})).is_err());
        assert!(validate_answer(&approval, "a", json!({"confirmed":true})).is_err());
        assert_eq!(
            validate_answer(&form, "b", json!({"cancelled":true,"timedOut":true})).unwrap(),
            json!({"type":"extension_ui_response","id":"b","cancelled":true})
        );
        l.apply(
            &mut s,
            json!({"type":"extension_ui_request","method":"cancel","targetId":"b"}),
        );
        assert_eq!(l.requests[0]["id"], "a");
        assert_eq!(l.requests.len(), 1);
    }
    #[test]
    fn dialog_arrival_binding_rejects_cancelled_reused_and_other_connection_ids() {
        let mut live = Live::default();
        let mut s = session();
        let select = json!({"type":"extension_ui_request","method":"select","id":"reuse","options":["once","deny"]});
        live.apply(&mut s, select.clone());
        let first = live.request_binding("reuse").unwrap();
        live.apply(&mut s, select.clone());
        assert_eq!(live.request_binding("reuse").as_ref(), Some(&first));
        live.apply(
            &mut s,
            json!({"type":"extension_ui_request","method":"cancel","targetId":"reuse"}),
        );
        assert!(!live.matches_request(&first));
        live.apply(&mut s, select.clone());
        let second = live.request_binding("reuse").unwrap();
        assert_ne!(first, second);
        assert!(!live.matches_request(&first));
        assert!(live.matches_request(&second));
        let mut other = Live::default();
        other.apply(&mut s, select);
        assert!(!other.matches_request(&second));
        assert!(live.matches_request(&second));
    }
    #[test]
    fn optional_native_ask_capability_falls_back_without_turn_failure() {
        let mut live = Live::default();
        let mut s = session();
        let command = json!({"type":"set_ask_dialog","enabled":true});
        live.record_command("old", &command, false);
        live.apply(&mut s,json!({"type":"response","id":"old","command":"set_ask_dialog","success":false,"error":"unsupported"}));
        assert!(!live.structured_ask && !live.turn_failed && s.messages.is_empty());
        live.record_command("new", &command, false);
        live.apply(&mut s,json!({"type":"response","id":"new","command":"set_ask_dialog","success":true,"data":{"enabled":true}}));
        assert!(live.structured_ask && !live.turn_failed && s.messages.is_empty());
    }
    #[test]
    fn exact_ask_shape_and_no_secret_input() {
        let request = json!({"method":"ask","questions":[{"id":"q","multi":false,"options":[{"label":"test"}]}]});
        assert!(
            validate_answer(
                &request,
                "a",
                json!({"answers":[{"id":"different","selectedOptions":["test"]}]})
            )
            .is_err()
        );
        assert!(
            validate_answer(
                &request,
                "a",
                json!({"answers":[{"id":"q","selectedOptions":["test","test"]}]})
            )
            .is_err()
        );
        assert!(
            validate_answer(
                &request,
                "a",
                json!({"answers":[{"id":"q","selectedOptions":["test"],"customInput":"other"}]})
            )
            .is_err()
        );
        assert!(
            validate_answer(
                &request,
                "a",
                json!({"answers":[{"id":"q","selectedOptions":[],"customInput":"other"}]})
            )
            .is_ok()
        );
        assert!(
            validate_answer(
                &json!({"method":"input","secret":true}),
                "s",
                json!({"value":"secret"})
            )
            .is_err()
        );
    }
    #[test]
    fn correct_response_shape_for_set_model() {
        let mut l = Live::default();
        let mut s = session();
        l.record_command("m", &json!({"type":"set_model"}), true);
        l.apply(&mut s,json!({"type":"response","command":"set_model","id":"m","success":true,"data":{"provider":"p","id":"model"}}));
        assert_eq!(s.model, "p/model");
        assert_eq!(l.current, "p/model");
    }
    #[test]
    fn context_updates_depend_on_verified_rpc_results() {
        let mut s = session();
        s.add("你", "before clear");
        let mut l = Live {
            session_id: s.id.clone(),
            ..Default::default()
        };
        l.record_command("clear-error", &json!({"type":"clear_context"}), true);
        assert!(l.busy);
        l.apply(&mut s,json!({"type":"response","command":"clear_context","id":"clear-error","success":false,"error":"session_busy"}));
        assert!(!s.messages.iter().any(|m| m.role == "上下文重置"));
        assert!(!l.busy);
        l.record_command("clear-ok", &json!({"type":"clear_context"}), true);
        l.apply(&mut s,json!({"type":"response","command":"clear_context","id":"clear-ok","success":true,"data":{"droppedCount":0}}));
        assert_eq!(s.messages[0].text, "before clear");
        assert_eq!(
            s.messages.iter().filter(|m| m.role == "上下文重置").count(),
            1
        );
        assert_eq!(l.session_id, s.id);
        l.record_command("compact-error", &json!({"type":"compact"}), true);
        l.apply(&mut s,json!({"type":"response","command":"compact","id":"compact-error","success":false,"error":"not enough context"}));
        assert!(!s.messages.iter().any(|m| m.role == "上下文压缩"));
        l.record_command("compact-ok", &json!({"type":"compact"}), true);
        l.apply(&mut s,json!({"type":"response","command":"compact","id":"compact-ok","success":true,"data":{"summary":"summary","tokensBefore":4000,"firstKeptEntryId":"entry"}}));
        assert!(s.messages.iter().any(|m| m.role == "上下文压缩"));
        l.record_command("breakdown", &json!({"type":"get_context_breakdown"}), true);
        l.apply(&mut s,json!({"type":"response","command":"get_context_breakdown","id":"breakdown","success":true,"data":{"contextWindow":20000,"categories":[{"label":"user","tokens":200}]}}));
        assert_eq!(l.context_breakdown["contextWindow"], 20000);
        l.record_command("p", &json!({"type":"prompt","message":"next"}), true);
        assert!(l.context_breakdown.is_null());
    }
    #[test]
    fn chunk_sequence_verified_and_bounded() {
        let bytes = serde_json::to_vec(&json!({"type":"notice","message":"你好"})).unwrap();
        let chunk = |index: usize, data: &[u8]| {
            serde_json::to_vec(&json!({
                "type":"rpc_chunk","chunkId":"id","index":index,"count":2,
                "byteLength":bytes.len(),"data":STANDARD.encode(data)
            }))
            .unwrap()
        };
        let first = chunk(0, &bytes[..8]);
        let second = chunk(1, &bytes[8..]);
        let mut d = FrameDecoder::default();
        assert!(d.decode(&first).is_err());
        d.decode(br#"{"type":"response","command":"negotiate_protocol","success":true,"data":{"protocolVersion":2}}"#).unwrap();
        assert!(d.decode(&first).unwrap().is_none());
        assert_eq!(d.decode(&second).unwrap().unwrap()["message"], "你好");
        assert!(d.decode(&second).is_err());
        assert!(d.decode(&first).unwrap().is_none());
        assert!(d.decode(br#"{"type":"ready"}"#).is_err());
    }
    #[test]
    fn physical_frames_are_bounded() {
        let mut reader = BufReader::new(&b"{}\n{}\n"[..]);
        assert!(read_record(&mut reader, 4).unwrap().is_some());
        assert!(read_record(&mut reader, 4).unwrap().is_some());
        assert!(read_record(&mut reader, 4).unwrap().is_none());
        let mut reader = BufReader::new(&b"xxxxxxxx\n"[..]);
        assert!(read_record(&mut reader, 4).is_err());
    }
    #[test]
    #[ignore = "requires a local OMP configuration with a loopback studio/test model"]
    fn local_omp() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session {
            project: dir.path().into(),
            id: uuid::Uuid::new_v4().to_string(),
            readonly: true,
            model: "studio/test".into(),
            ..Default::default()
        };
        let mut agent = Agent::start("", &session).unwrap();
        agent.send(json!({"type":"prompt","message":"hello","images":[],"streamingBehavior":"followUp"})).unwrap();
        for _ in 0..600 {
            agent.poll(&mut session).unwrap();
            if agent.state.settled_count == 1
                && session
                    .messages
                    .iter()
                    .any(|m| m.role == "OMP" && m.text == "Studio connected.")
            {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("No response: {}", session.export())
    }
    #[test]
    fn native_mcp_review_is_correlated_and_cancelable() {
        let mut live = Live::default();
        let mut s = Session {
            id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        live.ready = true;
        live.session_id = s.id.clone();
        live.mcp_runtime = mcp_runtime::Observation::parse(
            &json!({"schema":1,"available":true,"disconnectReview":true,"omitted":0,"servers":[
                {"name":"fixture","origin":"config","transport":"stdio","status":"connected","toolCount":1,
                 "upstream":{"state":"running","links":1,"pid":21}}
            ]}),
        );
        let req = json!({"type":"studio_mcp_disconnect_review","name":"fixture","sessionId":s.id});
        let result = |id: &str, session: &str| {
            json!({"type":"response","id":id,"command":"studio_mcp_disconnect_review",
            "success":true,"data":{"name":"fixture","sessionId":session,"reviewId":uuid::Uuid::new_v4().to_string()}})
        };
        let mut budget = Budget::default();
        let sid = s.id.clone();
        live.apply_with_budget(&mut s, result("unknown", &sid), &mut budget);
        assert!(live.mcp_disconnect_review_id("fixture").is_none());
        live.record_command("cancelled", &req, false);
        live.cancel_mcp_disconnect_review();
        live.apply_with_budget(&mut s, result("cancelled", &sid), &mut budget);
        assert!(live.mcp_disconnect_review_id("fixture").is_none());
        live.record_command("wrong", &req, false);
        live.apply_with_budget(&mut s, result("wrong", "other"), &mut budget);
        assert!(live.mcp_disconnect_review_id("fixture").is_none());
        live.record_command("good", &req, false);
        live.apply_with_budget(&mut s, result("good", &sid), &mut budget);
        let first = live.mcp_disconnect_review_id("fixture").unwrap();
        live.record_command("second", &req, false);
        live.apply_with_budget(&mut s, result("second", &sid), &mut budget);
        assert_ne!(first, live.mcp_disconnect_review_id("fixture").unwrap());
        assert!(live.mcp_disconnect_review_id("other").is_none());
        live.cancel_mcp_disconnect_review();
        assert!(live.mcp_disconnect_review_id("fixture").is_none());
    }

    #[test]
    fn maintenance_review_binds_action_and_name() {
        let mut live = Live::default();
        let mut s = Session {
            id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        live.ready = true;
        live.session_id = s.id.clone();
        live.mcp_runtime = mcp_runtime::Observation::parse(
            &json!({"schema":1,"available":true,"disconnectReview":true,"omitted":0,"servers":[
                {"name":"fixture:local","origin":"config","transport":"stdio","status":"disconnected","toolCount":0,"maintenance":"connect"}
            ]}),
        );
        let req = json!({"type":"studio_mcp_maintenance_review","name":"fixture:local","sessionId":s.id,"action":"connect"});
        let result = |id: &str, action: &str, session: &str| {
            json!({"type":"response","id":id,"command":"studio_mcp_maintenance_review","success":true,
                "data":{"name":"fixture:local","action":action,"sessionId":session,"reviewId":uuid::Uuid::new_v4().to_string()}})
        };
        let mut budget = Budget::default();
        let sid = s.id.clone();
        let action = mcp_runtime::Action::Connect;
        live.record_command("bad", &req, false);
        live.apply_with_budget(&mut s, result("bad", "restart", &sid), &mut budget);
        assert!(live.mcp_action_review_id("fixture:local", action).is_none());
        live.record_command("good", &req, false);
        live.apply_with_budget(&mut s, result("good", "connect", &sid), &mut budget);
        assert!(live.mcp_action_review_id("fixture:local", action).is_some());
        assert!(
            live.mcp_action_review_id("fixture:local", mcp_runtime::Action::Restart)
                .is_none()
        );
        assert!(live.mcp_disconnect_review_id("fixture:local").is_none());
        live.cancel_mcp_disconnect_review();
        assert!(live.mcp_action_review_id("fixture:local", action).is_none());
    }

    #[test]
    #[ignore = "requires verified local OMP v19.9.2, isolated fixture profile/project and loopback keyless model"]
    fn local_omp_mcp_inventory_and_graceful_restart() {
        let runtime = std::env::var("OMP_STUDIO_MCP_TEST_RUNTIME").expect("verified runtime path");
        let project = PathBuf::from(
            std::env::var_os("OMP_STUDIO_MCP_TEST_PROJECT").expect("fixture project"),
        );
        let mut session = Session {
            project,
            id: uuid::Uuid::new_v4().to_string(),
            readonly: false,
            model: "studio/test".into(),
            ..Default::default()
        };
        let mut budget = Budget::default();
        let mut agent = Agent::start(&runtime, &session).unwrap();
        let expect_extension =
            std::env::var("OMP_STUDIO_MCP_EXPECT_EXTENSION").as_deref() == Ok("1");
        if std::env::var("OMP_STUDIO_MCP_EXPECT_CONNECT").as_deref() == Ok("1") {
            assert!(expect_extension);
            let action = mcp_runtime::Action::Connect;
            let root = session.project.parent().expect("synthetic fixture root");
            let gate = root.join("initially-unavailable");
            let marker = root.join("starts");
            let mut eligible = false;
            for tick in 0..450 {
                agent.poll_with_budget(&mut session, &mut budget).unwrap();
                if agent.state.ready && tick % 10 == 0 {
                    agent.refresh_mcp_inventory().unwrap();
                }
                if agent.can_graceful_restart()
                    && agent
                        .state
                        .mcp_runtime
                        .as_ref()
                        .is_some_and(|o| o.may_action("fixture", action))
                {
                    eligible = true;
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            assert!(
                eligible && gate.is_file() && !marker.exists(),
                "known disconnected fixture unavailable"
            );
            std::fs::remove_file(&gate).expect("remove synthetic fixture gate");
            agent
                .request_mcp_action_review(&session, "fixture", action)
                .unwrap();
            let review_id = (0..200)
                .find_map(|_| {
                    agent.poll_with_budget(&mut session, &mut budget).unwrap();
                    let id = agent.state.mcp_action_review_id("fixture", action);
                    if id.is_none() {
                        thread::sleep(Duration::from_millis(100));
                    }
                    id
                })
                .expect("exact connect review");
            assert!(!marker.exists(), "review must not launch fixture");
            agent
                .confirm_mcp_action(&session, "fixture", action, review_id)
                .unwrap();
            let confirmed = (0..300).any(|_| {
                agent.poll_with_budget(&mut session, &mut budget).unwrap();
                if agent.can_graceful_restart()
                    && agent.state.mcp_runtime.as_ref().is_some_and(|o| {
                        o.servers
                            .iter()
                            .any(|row| row.name == "fixture" && row.status == "connected")
                    })
                {
                    return true;
                }
                thread::sleep(Duration::from_millis(100));
                false
            });
            assert!(confirmed && marker.exists());
            assert!(
                agent
                    .state
                    .mcp_disconnect_notice
                    .contains("已获原生连接就绪确认")
            );
            assert!(
                agent
                    .confirm_mcp_action(&session, "fixture", action, review_id)
                    .is_err()
            );
            println!("ACTUAL STUDIO NATIVE MCP REVIEWED CONNECT ADAPTER VERIFIED");
        }
        let mut found = false;
        for tick in 0..400 {
            agent.poll_with_budget(&mut session, &mut budget).unwrap();
            if agent.state.ready && tick % 10 == 0 {
                agent.refresh_mcp_inventory().unwrap();
            }
            if agent.can_graceful_restart()
                && agent.state.mcp_tools_observed
                && agent.state.mcp_commands_observed
                && (!expect_extension
                    || agent.state.mcp_runtime.as_ref().is_some_and(|observation| {
                        observation.available
                            && observation.omitted == 0
                            && observation.servers.iter().any(|row| {
                                row.name == "fixture"
                                    && row.status == "connected"
                                    && row.tool_count == 1
                            })
                    }))
                && agent
                    .state
                    .mcp_top_level_tools
                    .iter()
                    .any(|n| n.starts_with("mcp__fixture") && n.contains("echo"))
                && agent
                    .state
                    .mcp_prompt_names()
                    .iter()
                    .any(|n| n.starts_with("fixture:"))
            {
                found = true;
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(
            found,
            "native MCP tool/prompt metadata missing: {:?} {:?}",
            agent.state.mcp_top_level_tools,
            agent.state.mcp_prompt_names()
        );
        if expect_extension {
            println!("ACTUAL STUDIO NATIVE MCP MANAGER OBSERVATION VERIFIED");
            if std::env::var("OMP_STUDIO_MCP_EXPECT_MAINTENANCE").as_deref() == Ok("1") {
                let action = mcp_runtime::Action::Restart;
                let marker =
                    std::env::var_os("OMP_STUDIO_MCP_TEST_MARKER").expect("fixture start marker");
                let before = std::fs::read(&marker).expect("fixture start recorded");
                agent
                    .request_mcp_action_review(&session, "fixture", action)
                    .unwrap();
                let review_id = (0..200)
                    .find_map(|_| {
                        agent.poll_with_budget(&mut session, &mut budget).unwrap();
                        let id = agent.state.mcp_action_review_id("fixture", action);
                        if id.is_none() {
                            thread::sleep(Duration::from_millis(100));
                        }
                        id
                    })
                    .expect("exact maintenance review received");
                assert_eq!(std::fs::read(&marker).unwrap(), before);
                agent
                    .confirm_mcp_action(&session, "fixture", action, review_id)
                    .unwrap();
                let confirmed = (0..300).any(|_| {
                    agent.poll_with_budget(&mut session, &mut budget).unwrap();
                    if agent.can_graceful_restart()
                        && agent
                            .state
                            .mcp_runtime
                            .as_ref()
                            .is_some_and(|o| o.may_action("fixture", action))
                    {
                        return true;
                    }
                    thread::sleep(Duration::from_millis(100));
                    false
                });
                assert!(confirmed, "native restart not observed");
                assert!(
                    agent
                        .state
                        .mcp_disconnect_notice
                        .contains("已获原生连接就绪确认")
                );
                assert!(
                    std::fs::read(&marker).unwrap().len() > before.len(),
                    "fixture did not relaunch"
                );
                assert!(
                    agent
                        .confirm_mcp_action(&session, "fixture", action, review_id)
                        .is_err()
                );
                println!("ACTUAL STUDIO NATIVE MCP REVIEWED RESTART ADAPTER VERIFIED");
            }
            if std::env::var("OMP_STUDIO_MCP_EXPECT_DISCONNECT").as_deref() == Ok("1") {
                let marker =
                    std::env::var_os("OMP_STUDIO_MCP_TEST_MARKER").expect("fixture start marker");
                let before = std::fs::read(&marker).expect("fixture start recorded");
                agent
                    .request_mcp_disconnect_review(&session, "fixture")
                    .unwrap();
                let review_id = (0..200)
                    .find_map(|_| {
                        agent.poll_with_budget(&mut session, &mut budget).unwrap();
                        let id = agent.state.mcp_disconnect_review_id("fixture");
                        if id.is_none() {
                            thread::sleep(Duration::from_millis(100));
                        }
                        id
                    })
                    .expect("native exact disconnect review received");
                assert_eq!(
                    std::fs::read(&marker).unwrap(),
                    before,
                    "review must not launch a service"
                );
                agent
                    .confirm_mcp_disconnect(&session, "fixture", review_id)
                    .unwrap();
                let confirmed = (0..200).any(|_| {
                    agent.poll_with_budget(&mut session, &mut budget).unwrap();
                    if agent.can_graceful_restart()
                        && agent.state.mcp_runtime.as_ref().is_some_and(|o| {
                            o.servers
                                .iter()
                                .all(|row| row.name != "fixture" || row.status == "disconnected")
                        })
                    {
                        return true;
                    }
                    thread::sleep(Duration::from_millis(100));
                    false
                });
                assert!(confirmed, "disconnect not observed");
                assert!(
                    agent
                        .state
                        .mcp_disconnect_notice
                        .contains("已获原生断开确认")
                );
                assert!(
                    agent
                        .confirm_mcp_disconnect(&session, "fixture", review_id)
                        .is_err()
                );
                assert_eq!(
                    std::fs::read(&marker).unwrap(),
                    before,
                    "disconnect must not launch a service"
                );
                println!("ACTUAL STUDIO NATIVE MCP REVIEWED DISCONNECT ADAPTER VERIFIED");
            }
        } else {
            assert!(
                agent.state.mcp_runtime.is_none(),
                "stock Runtime must not claim the optional extension"
            );
        }
        let native_id = agent.state.session_id.clone();
        agent.begin_graceful_restart().unwrap();
        let mut exited = false;
        for _ in 0..300 {
            if let Some((safe, status)) = agent
                .poll_graceful_restart(&mut session, &mut budget)
                .unwrap()
                .1
            {
                assert!(safe, "graceful exit not verified: {status}");
                exited = true;
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(exited, "OMP did not exit gracefully");
        drop(agent);
        let mut next = Agent::start(&runtime, &session).unwrap();
        for _ in 0..300 {
            next.poll_with_budget(&mut session, &mut budget).unwrap();
            if next.state.ready {
                assert_eq!(next.state.session_id, native_id);
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("same native session did not initialize");
    }
}
