//! Experimental fail-closed OMP credential import adapter. Production remains
//! disabled until a separately audited, Windows-verified patched runtime and
//! its credential lifecycle are deliberately pinned. No generic import fallback.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroize;

const KEY_LIMIT: usize = 8192;
const JSON_LIMIT: usize = 16384;
const OUTPUT_LIMIT: usize = 4096;
const PROCESS_TIMEOUT: Duration = Duration::from_secs(45);
const VERSION: &str = "19.9.2";
const IMPORT_ARGS: &[&str] = &["auth", "import", "--require-encryption", "-"];
const SYNTHETIC_PROBE:&[u8]=br#"{"version":1,"credentials":[{"provider":"studio-capability-probe","credential":{"type":"api_key","key":"not-a-real-studio-probe-key"}}]}"#;
// BOTH gates must be deliberately revised after actual isolated Windows vault
// success/failure, artifact provenance, and safe subsequent lifecycle review.
// No environment, config, downloaded manifest, developer switch or stock
// runtime version can set them.
const VERIFIED_WINDOWS_PIN: Option<[u8; 32]> = None;
const LIFECYCLE_APPROVED: bool = false;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Disabled,
    Identity,
    Capability,
    Profile,
    Input,
    Launch,
    Vault,
    Schema,
    Plaintext,
    Ambiguous,
    Refused,
    Unconfirmed,
}
impl Failure {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Disabled => "严格加密录入暂未通过 Windows 发布与生命周期验证；未采集秘密。",
            Self::Identity => "运行时不是已批准的固定二进制，未启动导入。",
            Self::Capability => "运行时未返回严格加密协议标记，未发送秘密。",
            Self::Profile => "无法确认本地目标配置或存在环境覆盖，未发送秘密。",
            Self::Input => "仅接受符合要求的单个字面 API Key 和服务商 ID。",
            Self::Launch => "无法安全启动或约束运行时，未发送秘密。",
            Self::Vault => "现有 OS 凭据库主密钥不可用或已改变；严格导入已拒绝。",
            Self::Schema => "需要现有已初始化 OMP v9 凭据库；未创建、迁移或恢复。",
            Self::Plaintext => "存在未封存凭据；严格导入已拒绝，未迁移。",
            Self::Ambiguous => "目标现有记录禁用、不明确或不可读取；未替换。",
            Self::Refused => "运行时拒绝严格加密导入；未自动改用其他方式。",
            Self::Unconfirmed => {
                "导入结果无法确认，请先由 OMP 核对状态再决定；不会自动重试或回退。"
            }
        }
    }
}
type Result<T> = std::result::Result<T, Failure>;

pub(super) fn production_enabled() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
        && LIFECYCLE_APPROVED
        && VERIFIED_WINDOWS_PIN.is_some()
}
/// Fixed storage: no Clone, Debug, serde, shared input state, or history.
pub(super) struct Secret {
    bytes: Box<[u8]>,
    len: usize,
}
impl Secret {
    pub(super) fn empty() -> Self {
        Self {
            bytes: vec![0; KEY_LIMIT].into_boxed_slice(),
            len: 0,
        }
    }
    pub(super) fn len(&self) -> usize {
        self.len
    }
    pub(super) fn push(&mut self, text: &str) -> bool {
        // This experimental editor deliberately accepts printable ASCII only.
        // No IME, clipboard, selection, revealing, or undo history.
        if text.is_empty()
            || !text.bytes().all(|b| (32..=126).contains(&b))
            || text.len() > KEY_LIMIT - self.len
        {
            return false;
        }
        self.bytes[self.len..self.len + text.len()].copy_from_slice(text.as_bytes());
        self.len += text.len();
        true
    }
    pub(super) fn erase(&mut self) {
        if self.len > 0 {
            self.len -= 1;
            self.bytes[self.len].zeroize();
        }
    }
    pub(super) fn clear(&mut self) {
        self.bytes.zeroize();
        self.len = 0;
    }
    fn literal(&self) -> &str {
        // ASCII-only push above, so no allocation or fallible error containing text.
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
    }
}
fn provider_valid(provider: &str) -> bool {
    provider.len() <= 128
        && provider
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && provider
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}
/// Serialized stdin only. Preallocated fixed memory, no JSON Value or owned
/// secret String; serde writes borrowed strings into this zeroized buffer.
struct Document {
    bytes: Box<[u8]>,
    len: usize,
}
impl Document {
    fn new() -> Self {
        Self {
            bytes: vec![0; JSON_LIMIT].into_boxed_slice(),
            len: 0,
        }
    }
    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let mut d = Self::new();
        d.write_all(bytes).map_err(|_| Failure::Input)?;
        Ok(d)
    }
    fn data(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
impl Drop for Document {
    fn drop(&mut self) {
        self.bytes.zeroize();
        self.len = 0;
    }
}
impl Write for Document {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if data.len() > JSON_LIMIT - self.len {
            return Err(std::io::Error::other("bounded document"));
        }
        self.bytes[self.len..self.len + data.len()].copy_from_slice(data);
        self.len += data.len();
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn encode(provider: &str, key: &Secret) -> Result<Document> {
    let literal = key.literal();
    if !provider_valid(provider)
        || literal.len() < 8
        || literal.starts_with('!')
        || literal.trim() != literal
        || provider.contains(literal)
    {
        return Err(Failure::Input);
    }
    #[derive(Serialize)]
    struct Credential<'a> {
        r#type: &'static str,
        key: &'a str,
    }
    #[derive(Serialize)]
    struct Entry<'a> {
        provider: &'a str,
        credential: Credential<'a>,
    }
    #[derive(Serialize)]
    struct Envelope<'a> {
        version: u8,
        credentials: [Entry<'a>; 1],
    }
    let envelope = Envelope {
        version: 1,
        credentials: [Entry {
            provider,
            credential: Credential {
                r#type: "api_key",
                key: literal,
            },
        }],
    };
    let mut out = Document::new();
    serde_json::to_writer(&mut out, &envelope).map_err(|_| Failure::Input)?;
    Ok(out)
}
fn digest(file: &mut File) -> Result<[u8; 32]> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| Failure::Identity)?;
    let mut hash = Sha256::new();
    let mut b = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut b).map_err(|_| Failure::Identity)?;
        if n == 0 {
            break;
        }
        hash.update(&b[..n]);
    }
    Ok(hash.finalize().into())
}
fn locked_read(path: &Path) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Deny write and delete sharing for the verified executable while its
        // capability and eventual import are used, including across the dialog.
        opts.share_mode(1);
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| Failure::Identity)?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(Failure::Identity);
    }
    opts.open(path).map_err(|_| Failure::Identity)
}
struct VerifiedRuntime {
    path: PathBuf,
    pin: [u8; 32],
    lock: File,
}
impl VerifiedRuntime {
    fn verify(path: &Path, pin: [u8; 32]) -> Result<Self> {
        if !path.is_absolute() {
            return Err(Failure::Identity);
        }
        let path = path.canonicalize().map_err(|_| Failure::Identity)?;
        let mut lock = locked_read(&path)?;
        if digest(&mut lock)? != pin {
            return Err(Failure::Identity);
        }
        Ok(Self { path, pin, lock })
    }
    fn recheck(&mut self) -> Result<()> {
        if self.path.canonicalize().map_err(|_| Failure::Identity)? != self.path
            || digest(&mut self.lock)? != self.pin
        {
            return Err(Failure::Identity);
        }
        let mut current = locked_read(&self.path)?;
        if digest(&mut current)? != self.pin {
            return Err(Failure::Identity);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Empty,
    Version,
    Input,
    Vault,
    Schema,
    Plaintext,
    Ambiguous,
    Refusal,
    Write,
    Success,
    Unknown,
    Overflow,
}
fn marker(bytes: &[u8]) -> Marker {
    let mut bytes = bytes;
    while bytes.last().is_some_and(|b| matches!(*b, b'\r' | b'\n')) {
        bytes = &bytes[..bytes.len() - 1];
    }
    if bytes == VERSION.as_bytes() {
        return Marker::Version;
    }
    match bytes {
        b""=>Marker::Empty,
        b"error: Expected one literal API key and a valid provider identifier."=>Marker::Input,
        b"error: Existing OS-vault master key unavailable or changed; encrypted import refused."=>Marker::Vault,
        b"error: An existing initialized OMP v9 credential database is required. No creation, migration or recovery was attempted."=>Marker::Schema,
        b"error: Existing unsealed credentials are present. No migration or encrypted import was attempted."=>Marker::Plaintext,
        b"error: Existing API-key records are disabled, ambiguous or unreadable. No replacement was attempted."=>Marker::Ambiguous,
        b"error: Strict encrypted import refused."=>Marker::Refusal,
        b"error: Encrypted import failed. No plaintext fallback was used; verify database state before retrying."=>Marker::Write,
        b"Encrypted API key imported; no credential migration was performed."=>Marker::Success,
        _=>Marker::Unknown,
    }
}
fn pipe_marker(mut input: impl Read) -> Marker {
    // Child output is potentially secret. Do not decode it as text, log it,
    // return it, or put it in an error. Zeroize both output and scratch.
    let mut output = zeroize::Zeroizing::new([0u8; OUTPUT_LIMIT]);
    let mut scratch = zeroize::Zeroizing::new([0u8; 512]);
    let mut len = 0;
    loop {
        let Ok(n) = input.read(&mut scratch[..]) else {
            return Marker::Unknown;
        };
        if n == 0 {
            return marker(&output[..len]);
        }
        if n > OUTPUT_LIMIT - len {
            return Marker::Overflow;
        }
        output[len..len + n].copy_from_slice(&scratch[..n]);
        scratch[..n].zeroize();
        len += n;
    }
}
struct Environment {
    cwd: PathBuf,
    vars: Vec<(OsString, OsString)>,
}
impl Environment {
    fn new(cwd: PathBuf) -> Self {
        Self { cwd, vars: vec![] }
    }
    fn set(&mut self, k: &str, v: impl Into<OsString>) {
        self.vars.push((k.into(), v.into()));
    }
    fn network_denial(&mut self) {
        for key in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            self.set(key, "http://127.0.0.1:9");
        }
        self.set("NO_PROXY", "localhost,127.0.0.1");
        self.set("no_proxy", "localhost,127.0.0.1");
    }
}
fn os_paths(env: &mut Environment) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::System::SystemInformation::{
            GetSystemDirectoryW, GetWindowsDirectoryW,
        };
        // Query the operating system, not a potentially redirected PATH or
        // SystemRoot value inherited from a shell or project.
        let mut buffer = [0u16; 32768];
        let n = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if n == 0 || n >= buffer.len() {
            return Err(Failure::Profile);
        }
        let root = PathBuf::from(OsString::from_wide(&buffer[..n]));
        let n = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if n == 0 || n >= buffer.len() {
            return Err(Failure::Profile);
        }
        let system = PathBuf::from(OsString::from_wide(&buffer[..n]));
        if !root.is_absolute() || !root.is_dir() || !system.is_absolute() || !system.is_dir() {
            return Err(Failure::Profile);
        }
        env.set("SystemRoot", root.as_os_str());
        env.set("WINDIR", root.as_os_str());
        env.set("ComSpec", system.join("cmd.exe").into_os_string());
        env.set(
            "PATH",
            std::env::join_paths([system, root]).map_err(|_| Failure::Profile)?,
        );
    }
    #[cfg(not(windows))]
    {
        env.set("PATH", "/usr/bin:/bin");
    }
    Ok(())
}
fn make_dir(root: &Path, name: &str) -> Result<PathBuf> {
    let path = root.join(name);
    std::fs::create_dir(&path).map_err(|_| Failure::Profile)?;
    Ok(path)
}
fn isolated_probe_env(root: &Path) -> Result<Environment> {
    let mut env = Environment::new(root.to_owned());
    os_paths(&mut env)?;
    let home = make_dir(root, "home")?;
    let agent = make_dir(root, "agent")?;
    let config = make_dir(root, "config")?;
    let data = make_dir(root, "data")?;
    let cache = make_dir(root, "cache")?;
    let temp = make_dir(root, "temp")?;
    let natives = make_dir(root, "natives")?;
    for k in ["HOME", "USERPROFILE"] {
        env.set(k, home.as_os_str());
    }
    for k in ["APPDATA", "XDG_CONFIG_HOME"] {
        env.set(k, config.as_os_str());
    }
    for k in ["LOCALAPPDATA", "XDG_DATA_HOME"] {
        env.set(k, data.as_os_str());
    }
    env.set("XDG_CACHE_HOME", cache.into_os_string());
    for k in ["TEMP", "TMP", "TMPDIR"] {
        env.set(k, temp.as_os_str());
    }
    env.set("PI_CODING_AGENT_DIR", agent.into_os_string());
    env.set("PI_NATIVES_DIR", natives.into_os_string());
    // Patched source explicitly bars real vault access in a test process.
    env.set("NODE_ENV", "test");
    env.set("BUN_ENV", "test");
    env.set("CI", "1");
    env.network_denial();
    Ok(env)
}
#[cfg(windows)]
fn env_present(name: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{ERROR_ENVVAR_NOT_FOUND, GetLastError, SetLastError},
        System::Environment::GetEnvironmentVariableW,
    };
    let name = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    // Query existence without retrieving a broker token or master key value.
    unsafe {
        SetLastError(0);
        let n = GetEnvironmentVariableW(name.as_ptr(), std::ptr::null_mut(), 0);
        n != 0 || GetLastError() != ERROR_ENVVAR_NOT_FOUND
    }
}
#[cfg(windows)]
fn check_profile_overrides(profile: &Path) -> Result<()> {
    // Do not strip an override and silently change the user's selected policy.
    for name in [
        "OMP_AUTH_ENCRYPT",
        "OMP_AUTH_BROKER_URL",
        "OMP_AUTH_BROKER_TOKEN",
        "OMP_AUTH_BROKER_ACCOUNT_POOL_FILE",
        "OMP_AUTH_BROKER_SNAPSHOT_TTL_MS",
        "OMP_AUTH_MASTER_KEY",
    ] {
        if env_present(name) {
            return Err(Failure::Profile);
        }
    }
    if let Some(path) = std::env::var_os("PI_CODING_AGENT_DIR") {
        if Path::new(&path)
            .canonicalize()
            .map_err(|_| Failure::Profile)?
            != profile
        {
            return Err(Failure::Profile);
        }
    }
    Ok(())
}
#[cfg(windows)]
fn real_profile_env(root: &Path, profile: &Path) -> Result<Environment> {
    check_profile_overrides(profile)?;
    let mut env = Environment::new(root.to_owned());
    os_paths(&mut env)?;
    let user = PathBuf::from(std::env::var_os("USERPROFILE").ok_or(Failure::Profile)?);
    if !user.is_absolute() || !user.is_dir() {
        return Err(Failure::Profile);
    }
    env.set("USERPROFILE", user.as_os_str());
    env.set("HOME", user.as_os_str());
    for key in ["APPDATA", "LOCALAPPDATA"] {
        let p = PathBuf::from(std::env::var_os(key).ok_or(Failure::Profile)?);
        if !p.is_absolute() || !p.is_dir() {
            return Err(Failure::Profile);
        }
        env.set(key, p.into_os_string());
    }
    let temp = make_dir(root, "temp")?;
    let natives = make_dir(root, "natives")?;
    for key in ["TEMP", "TMP", "TMPDIR"] {
        env.set(key, temp.as_os_str());
    }
    env.set("PI_CODING_AGENT_DIR", profile.as_os_str());
    env.set("PI_NATIVES_DIR", natives.into_os_string());
    env.network_denial();
    Ok(env)
}
#[cfg(not(windows))]
fn check_profile_overrides(_: &Path) -> Result<()> {
    Err(Failure::Disabled)
}
#[cfg(not(windows))]
fn real_profile_env(_: &Path, _: &Path) -> Result<Environment> {
    Err(Failure::Disabled)
}

#[cfg(windows)]
struct Containment(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl Containment {
    fn assign(child: &Child) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(Failure::Launch);
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(job, child.as_raw_handle().cast()) == 0
            {
                CloseHandle(job);
                return Err(Failure::Launch);
            }
            Ok(Self(job))
        }
    }
    fn stop(&self) {
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1);
        }
    }
}
#[cfg(windows)]
impl Drop for Containment {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
#[cfg(unix)]
struct Containment(u32);
#[cfg(unix)]
impl Containment {
    fn assign(child: &Child) -> Result<Self> {
        Ok(Self(child.id()))
    }
    fn stop(&self) {
        if let Ok(pid) = i32::try_from(self.0) {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}
#[cfg(not(any(windows, unix)))]
struct Containment;
#[cfg(not(any(windows, unix)))]
impl Containment {
    fn assign(_: &Child) -> Result<Self> {
        Err(Failure::Launch)
    }
    fn stop(&self) {}
}

#[derive(Clone, Copy)]
struct Execution {
    code: Option<i32>,
    stdin_ok: bool,
    stdout: Marker,
    stderr: Marker,
}
fn invoke(
    path: &Path,
    args: &[&str],
    env: &Environment,
    payload: Option<Document>,
    timeout: Duration,
) -> Result<Execution> {
    let mut cmd = Command::new(path);
    cmd.args(args)
        .current_dir(&env.cwd)
        .env_clear()
        .envs(env.vars.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|_| Failure::Launch)?;
    let job = match Containment::assign(&child) {
        Ok(v) => v,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    // Never write a secret before the process is contained.
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let (tx, rx) = mpsc::channel();
    let (tx2, rx2) = mpsc::channel();
    let (tx3, rx3) = mpsc::channel();
    let reader1 = thread::Builder::new().spawn(move || {
        let _ = tx.send(pipe_marker(stdout));
    });
    let reader2 = thread::Builder::new().spawn(move || {
        let _ = tx2.send(pipe_marker(stderr));
    });
    if reader1.is_err() || reader2.is_err() {
        job.stop();
        let _ = child.kill();
        let _ = child.wait();
        return Err(Failure::Launch);
    }
    if thread::Builder::new()
        .spawn(move || {
            let ok = payload
                .as_ref()
                .is_none_or(|p| stdin.write_all(p.data()).is_ok());
            drop(stdin);
            drop(payload);
            let _ = tx3.send(ok);
        })
        .is_err()
    {
        job.stop();
        let _ = child.kill();
        let _ = child.wait();
        return Err(Failure::Launch);
    }
    let started = Instant::now();
    let mut exit = None;
    let mut out = None;
    let mut err = None;
    let mut written = None;
    loop {
        if out.is_none() {
            out = rx.try_recv().ok();
        }
        if err.is_none() {
            err = rx2.try_recv().ok();
        }
        if written.is_none() {
            written = rx3.try_recv().ok();
        }
        if matches!(out, Some(Marker::Overflow))
            || matches!(err, Some(Marker::Overflow))
            || started.elapsed() > timeout
        {
            break;
        }
        if exit.is_none() {
            match child.try_wait() {
                Ok(v) => exit = v,
                Err(_) => break,
            }
        }
        if let (Some(exit), Some(stdout), Some(stderr), Some(stdin_ok)) = (exit, out, err, written)
        {
            return Ok(Execution {
                code: exit.code(),
                stdin_ok,
                stdout,
                stderr,
            });
        }
        thread::sleep(Duration::from_millis(10));
    }
    job.stop();
    let _ = child.kill();
    let _ = child.wait();
    // The Windows job / Unix process-group close drops inherited pipe ends;
    // wait a bounded grace period for the zeroizing writer to release its bytes.
    if written.is_none() {
        let _ = rx3.recv_timeout(Duration::from_secs(2));
    }
    Err(Failure::Unconfirmed)
}
fn verify_capability(runtime: &mut VerifiedRuntime) -> Result<()> {
    runtime.recheck()?;
    let temp = tempfile::tempdir().map_err(|_| Failure::Capability)?;
    let env = isolated_probe_env(temp.path()).map_err(|_| Failure::Capability)?;
    let version = invoke(&runtime.path, &["--version"], &env, None, PROCESS_TIMEOUT)
        .map_err(|_| Failure::Capability)?;
    if version.code != Some(0)
        || version.stdout != Marker::Version
        || version.stderr != Marker::Empty
    {
        return Err(Failure::Capability);
    }
    let bad = invoke(
        &runtime.path,
        IMPORT_ARGS,
        &env,
        Some(Document::from_bytes(b"{}")?),
        PROCESS_TIMEOUT,
    )
    .map_err(|_| Failure::Capability)?;
    if bad.code != Some(1)
        || !bad.stdin_ok
        || bad.stdout != Marker::Empty
        || bad.stderr != Marker::Input
    {
        return Err(Failure::Capability);
    }
    let synthetic = invoke(
        &runtime.path,
        IMPORT_ARGS,
        &env,
        Some(Document::from_bytes(SYNTHETIC_PROBE)?),
        PROCESS_TIMEOUT,
    )
    .map_err(|_| Failure::Capability)?;
    if synthetic.code != Some(1)
        || !synthetic.stdin_ok
        || synthetic.stdout != Marker::Empty
        || synthetic.stderr != Marker::Vault
        || temp
            .path()
            .join("agent/agent.db")
            .try_exists()
            .map_err(|_| Failure::Capability)?
    {
        return Err(Failure::Capability);
    }
    Ok(())
}
fn interpret(e: Execution) -> Result<()> {
    if !e.stdin_ok || e.stdout != Marker::Empty {
        return Err(Failure::Unconfirmed);
    }
    if e.code == Some(0) && e.stderr == Marker::Success {
        return Ok(());
    }
    if e.code != Some(1) {
        return Err(Failure::Unconfirmed);
    }
    Err(match e.stderr {
        Marker::Input => Failure::Input,
        Marker::Vault => Failure::Vault,
        Marker::Schema => Failure::Schema,
        Marker::Plaintext => Failure::Plaintext,
        Marker::Ambiguous => Failure::Ambiguous,
        Marker::Refusal => Failure::Refused,
        _ => Failure::Unconfirmed,
    })
}
/// No secret entry is possible without this single-use capability, and a
/// second explicit consent step consumes it before allocating a Secret.
pub(super) struct ReadyImport {
    runtime: VerifiedRuntime,
    profile: PathBuf,
    provider: String,
    _temp: tempfile::TempDir,
    env: Environment,
    production: bool,
}
impl ReadyImport {
    pub(super) fn provider(&self) -> &str {
        &self.provider
    }
    pub(super) fn profile(&self) -> &Path {
        &self.profile
    }
    pub(super) fn runtime_path(&self) -> &Path {
        &self.runtime.path
    }
    pub(super) fn confirm(self) -> ConfirmedImport {
        ConfirmedImport(self)
    }
}
pub(super) struct ConfirmedImport(ReadyImport);
impl ConfirmedImport {
    pub(super) fn submit(self, secret: Secret) -> Result<()> {
        let mut ready = self.0;
        ready.runtime.recheck()?;
        if ready.production {
            check_profile_overrides(&ready.profile)?;
        }
        // Re-read profile identity immediately before creating stdin; never
        // open its DB, keyring, or inspect existing keys here.
        if ready.profile.canonicalize().map_err(|_| Failure::Profile)? != ready.profile {
            return Err(Failure::Profile);
        }
        let document = encode(&ready.provider, &secret)?;
        drop(secret);
        let result = invoke(
            &ready.runtime.path,
            IMPORT_ARGS,
            &ready.env,
            Some(document),
            PROCESS_TIMEOUT,
        )?;
        interpret(result)
    }
}
pub(super) fn prepare(runtime: &Path, profile: &Path, provider: &str) -> Result<ReadyImport> {
    if !production_enabled() {
        return Err(Failure::Disabled);
    }
    let pin = VERIFIED_WINDOWS_PIN.ok_or(Failure::Disabled)?;
    if !provider_valid(provider) || !profile.is_absolute() {
        return Err(Failure::Profile);
    }
    let profile = profile.canonicalize().map_err(|_| Failure::Profile)?;
    if !profile.is_dir() {
        return Err(Failure::Profile);
    }
    let mut runtime = VerifiedRuntime::verify(runtime, pin)?;
    verify_capability(&mut runtime)?;
    let temp = tempfile::tempdir().map_err(|_| Failure::Profile)?;
    let env = real_profile_env(temp.path(), &profile)?;
    Ok(ReadyImport {
        runtime,
        profile,
        provider: provider.into(),
        _temp: temp,
        env,
        production: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_single_literal_document_and_bounds() {
        let mut secret = Secret::empty();
        assert!(secret.push("literal \"quote\" \\ marker"));
        let document = encode("my-provider", &secret).unwrap();
        assert_eq!(document.data(),br#"{"version":1,"credentials":[{"provider":"my-provider","credential":{"type":"api_key","key":"literal \"quote\" \\ marker"}}]}"#);
        secret.clear();
        assert_eq!(secret.len(), 0);
        assert!(secret.bytes.iter().all(|&b| b == 0));
        for invalid in ["!command-123", " leading-key", "trailing-key ", "short"] {
            secret.clear();
            assert!(secret.push(invalid));
            assert!(matches!(
                encode("my-provider", &secret),
                Err(Failure::Input)
            ));
        }
        secret.clear();
        assert!(!secret.push("not\u{0000}valid"));
        assert!(!secret.push("非ASCII"));
        assert!(secret.push(&"\"".repeat(KEY_LIMIT)));
        assert!(!secret.push("X"));
        // JSON escaping of all quotes can exceed the strict bound.
        assert!(matches!(
            encode("my-provider", &secret),
            Err(Failure::Input)
        ));
        secret.erase();
        assert_eq!(secret.bytes[KEY_LIMIT - 1], 0);
        assert!(!provider_valid("provider?key"));
        assert!(!provider_valid("a b"));
    }
    #[test]
    fn output_never_exposes_unknown_secret_or_looks_like_success_by_substring() {
        let secret = b"fake-sensitive-key-test-123";
        assert_eq!(pipe_marker(&secret[..]), Marker::Unknown);
        assert_eq!(pipe_marker(&b"Encrypted API key imported; no credential migration was performed.\nfake-sensitive-key-test-123"[..]),Marker::Unknown);
        let result = interpret(Execution {
            code: Some(0),
            stdin_ok: true,
            stdout: Marker::Unknown,
            stderr: Marker::Success,
        });
        assert_eq!(result, Err(Failure::Unconfirmed));
        assert!(!Failure::Unconfirmed.label().contains("fake-sensitive"));
        assert_eq!(marker(b"error: Existing OS-vault master key unavailable or changed; encrypted import refused.\r\n"),Marker::Vault);
        assert_eq!(
            interpret(Execution {
                code: Some(1),
                stdin_ok: true,
                stdout: Marker::Empty,
                stderr: Marker::Vault
            }),
            Err(Failure::Vault)
        );
        assert_eq!(
            interpret(Execution {
                code: Some(1),
                stdin_ok: true,
                stdout: Marker::Empty,
                stderr: Marker::Write
            }),
            Err(Failure::Unconfirmed)
        );
        assert_eq!(
            interpret(Execution {
                code: Some(0),
                stdin_ok: false,
                stdout: Marker::Empty,
                stderr: Marker::Success
            }),
            Err(Failure::Unconfirmed)
        );
    }
    #[cfg(unix)]
    mod subprocess {
        use super::*;
        use std::os::unix::fs::PermissionsExt;
        const EXPECTED: &str = r#"{"version":1,"credentials":[{"provider":"fixture","credential":{"type":"api_key","key":"fake-key-123456"}}]}"#;
        struct Fixture {
            root: tempfile::TempDir,
            exe: PathBuf,
            pin: [u8; 32],
        }
        fn fixture(suffix: &str, probe: bool) -> Fixture {
            let root = tempfile::tempdir().unwrap();
            let exe = root.path().join("fixture-omp");
            let probe_checks = if probe {
                format!(
                    r#"if [ "$doc" = '{{}}' ]; then
  printf '%s\n' 'error: Expected one literal API key and a valid provider identifier.' >&2
  exit 1
fi
if [ "$doc" = '{}' ]; then
  # Never use a real profile for the synthetic capability handshake.
  [ "$NODE_ENV" = test ] && [ "$BUN_ENV" = test ] && [ "$HOME" != "" ] || exit 4
  printf '%s\n' 'error: Existing OS-vault master key unavailable or changed; encrypted import refused.' >&2
  exit 1
fi
"#,
                    std::str::from_utf8(SYNTHETIC_PROBE).unwrap()
                )
            } else {
                String::new()
            };
            let script = format!(
                r#"#!/bin/sh
if [ "$#" = 1 ] && [ "$1" = --version ]; then printf '19.9.2\n'; exit 0; fi
[ "$#" = 4 ] && [ "$1" = auth ] && [ "$2" = import ] && [ "$3" = --require-encryption ] && [ "$4" = - ] || exit 5
doc="$(cat)"
{probe_checks}
[ "$doc" = '{EXPECTED}' ] || exit 6
# The only fixture marker must be stdin, not argv or an environment value.
case "$(env)" in *fake-key-123456*) exit 7;; esac
{suffix}
"#
            );
            std::fs::write(&exe, script).unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
            let pin = digest(&mut File::open(&exe).unwrap()).unwrap();
            Fixture { root, exe, pin }
        }
        fn ready(f: &Fixture) -> ReadyImport {
            let mut runtime = VerifiedRuntime::verify(&f.exe, f.pin).unwrap();
            verify_capability(&mut runtime).unwrap();
            let profile = f.root.path().join("destination");
            std::fs::create_dir(&profile).unwrap();
            let temp = tempfile::tempdir().unwrap();
            let mut env = Environment::new(temp.path().to_owned());
            os_paths(&mut env).unwrap();
            env.set("PI_CODING_AGENT_DIR", profile.as_os_str());
            ReadyImport {
                runtime,
                profile,
                provider: "fixture".into(),
                _temp: temp,
                env,
                production: false,
            }
        }
        fn fake_secret() -> Secret {
            let mut s = Secret::empty();
            assert!(s.push("fake-key-123456"));
            s
        }
        #[test]
        fn production_gate_blocks_even_a_correct_fake_runtime() {
            let f = fixture("exit 0", true);
            assert!(!production_enabled());
            assert!(matches!(
                prepare(&f.exe, f.root.path(), "fixture"),
                Err(Failure::Disabled)
            ));
        }
        #[test]
        fn fixed_digest_and_exact_capability_refuse_stock_or_changed_executable() {
            let f = fixture("exit 0", false);
            assert!(matches!(
                VerifiedRuntime::verify(&f.exe, [0; 32]),
                Err(Failure::Identity)
            ));
            let mut trusted = VerifiedRuntime::verify(&f.exe, f.pin).unwrap();
            assert_eq!(verify_capability(&mut trusted), Err(Failure::Capability));
            std::fs::write(&f.exe, b"changed executable").unwrap();
            assert_eq!(trusted.recheck(), Err(Failure::Identity));
        }
        #[test]
        fn exact_stdin_and_single_consent_real_subprocess() {
            let f = fixture(
                "printf '%s\\n' 'Encrypted API key imported; no credential migration was performed.' >&2; exit 0",
                true,
            );
            let ready = ready(&f);
            assert_eq!(ready.provider(), "fixture");
            assert_eq!(ready.confirm().submit(fake_secret()), Ok(()));
        }
        #[test]
        fn unexpected_secret_echo_is_sanitized_and_not_success() {
            let f = fixture("printf '%s\\n' \"$doc\" >&2; exit 0", true);
            assert_eq!(
                ready(&f).confirm().submit(fake_secret()),
                Err(Failure::Unconfirmed)
            );
        }
        #[test]
        fn hung_or_excessive_output_is_uncertain_and_bounded() {
            let f = fixture("sleep 30", true);
            let r = ready(&f);
            let doc = encode("fixture", &fake_secret()).unwrap();
            let before = Instant::now();
            assert!(matches!(
                invoke(
                    &r.runtime.path,
                    IMPORT_ARGS,
                    &r.env,
                    Some(doc),
                    Duration::from_millis(100)
                ),
                Err(Failure::Unconfirmed)
            ));
            assert!(before.elapsed() < Duration::from_secs(5));
            let f = fixture("head -c 8192 /dev/zero >&2; exit 0", true);
            assert_eq!(
                ready(&f).confirm().submit(fake_secret()),
                Err(Failure::Unconfirmed)
            );
        }
    }
}
