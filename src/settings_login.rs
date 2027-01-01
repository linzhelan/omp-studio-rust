//! Explicit handoff to the official native OMP login interface.
//! No Studio editor/PTY, clipboard secret collection, OAuth callback handling,
//! credential export, credential file reads, output capture, or network auth.
//! The official runtime owns authentication (including its storage risks).
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intent {
    pub setting: String,
    pub binary: PathBuf,
    pub project: PathBuf,
    pub provider: Option<String>,
}
pub fn valid_provider(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
impl Intent {
    pub fn new(setting: &str, project: &Path, provider: Option<String>) -> Result<Self> {
        ensure!(
            provider.as_deref().is_none_or(valid_provider),
            "提供商 ID 无效"
        );
        let binary = crate::rpc::resolve_binary(setting)?;
        Ok(Self {
            setting: setting.to_owned(),
            binary,
            project: project.to_owned(),
            provider,
        })
    }
    pub fn verify(&self, setting: &str, project: &Path) -> Result<()> {
        ensure!(
            self.setting == setting
                && self.project == project
                && crate::rpc::resolve_binary(setting)? == self.binary
                && self.provider.as_deref().is_none_or(valid_provider),
            "OMP 路径、项目或账号目标已改变，请重新确认"
        );
        Ok(())
    }
    pub fn label(&self) -> &str {
        self.provider.as_deref().unwrap_or("在官方终端选择提供商")
    }
    fn arguments(&self) -> Vec<&str> {
        let mut args = vec!["login"];
        if let Some(provider) = self.provider.as_deref() {
            args.push(provider);
        }
        args
    }
    /// A non-secret, copyable command for an independent system terminal.
    /// This is never fed into a shell or run by Studio.
    pub fn manual_command(&self) -> Result<String> {
        let path = self.binary.to_str().context("运行时路径无法复制为文本")?;
        ensure!(
            !path.chars().any(char::is_control),
            "运行时路径包含控制字符"
        );
        #[cfg(windows)]
        {
            let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
            let mut cmd = format!(
                "Set-Location -LiteralPath $HOME -ErrorAction Stop; & {} login",
                quote(path)
            );
            if let Some(id) = &self.provider {
                cmd.push_str(&format!(" {}", quote(id)));
            }
            Ok(cmd)
        }
        #[cfg(not(windows))]
        {
            let quote = |s: &str| format!("'{}'", s.replace('\'', "'\"'\"'"));
            let mut cmd = format!("cd \"$HOME\" && {} login", quote(path));
            if let Some(id) = &self.provider {
                cmd.push_str(&format!(" {}", quote(id)));
            }
            Ok(cmd)
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Exited(Option<u32>),
    /// The external terminal can still be active. Never claim cancellation
    /// or a credential outcome just because the monitor has stopped.
    Unconfirmed,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinuxTerminal {
    Gnome,
    Konsole,
    Xterm,
}
#[cfg(target_os = "linux")]
fn linux_launcher() -> Option<(LinuxTerminal, PathBuf)> {
    // Only known system-installed terminal executables with known argument
    // semantics, not a project's PATH, command string or shell expansion.
    [
        (LinuxTerminal::Gnome, "/usr/bin/gnome-terminal"),
        (LinuxTerminal::Konsole, "/usr/bin/konsole"),
        (LinuxTerminal::Xterm, "/usr/bin/xterm"),
    ]
    .into_iter()
    .find_map(|(kind, path)| {
        let path = Path::new(path).canonicalize().ok()?;
        let metadata = path.metadata().ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
                return None;
            }
        }
        Some((kind, path))
    })
}
pub fn can_launch() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        linux_launcher().is_some()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        false
    }
}

pub fn run(intent: &Intent, stop: &AtomicBool) -> Result<Outcome> {
    ensure!(!stop.load(Ordering::Acquire), "已取消打开官方登录");
    // Resolve again in the worker, immediately prior to starting the exact
    // executable the user confirmed. Do not select a new PATH fallback.
    ensure!(
        crate::rpc::resolve_binary(&intent.setting)? == intent.binary
            && intent.provider.as_deref().is_none_or(valid_provider),
        "OMP 安装路径或目标已改变"
    );
    let cwd = tempfile::Builder::new()
        .prefix("omp-studio-login-")
        .tempdir()
        .context("无法建立独立登录目录")?;
    let result = run_native(intent, cwd.path(), stop, Duration::from_secs(900));
    // The user's separate system terminal may still use the temporary cwd if
    // the monitor is cancelled/times out or its exit state cannot be read.
    // Never remove that directory underneath an independently running OMP.
    if !matches!(result, Ok(Outcome::Exited(_))) {
        let _ = cwd.keep();
    }
    result
}

#[cfg(target_os = "linux")]
fn terminal_command(
    intent: &Intent,
    cwd: &Path,
    kind: LinuxTerminal,
    program: &Path,
) -> std::process::Command {
    use std::process::{Command, Stdio};
    let mut command = Command::new(program);
    command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match kind {
        LinuxTerminal::Gnome => {
            command
                .arg("--wait")
                .arg("--working-directory")
                .arg(cwd)
                .arg("--");
        }
        LinuxTerminal::Konsole => {
            command.arg("--nofork").arg("--workdir").arg(cwd).arg("-e");
        }
        LinuxTerminal::Xterm => {
            command.arg("-e");
        }
    }
    command.arg(&intent.binary).args(intent.arguments());
    command
}
#[cfg(target_os = "linux")]
fn wait_terminal(
    mut child: std::process::Child,
    stop: &AtomicBool,
    max: Duration,
) -> Result<Outcome> {
    let began = Instant::now();
    loop {
        if let Some(status) = child.try_wait().context("无法确认独立终端状态")? {
            return Ok(Outcome::Exited(
                status.code().and_then(|n| u32::try_from(n).ok()),
            ));
        }
        if stop.load(Ordering::Acquire) || began.elapsed() >= max {
            // Drop monitoring only. Closing/revoking the browser auth belongs
            // to the user; the terminal command may have already stored data.
            return Ok(Outcome::Unconfirmed);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}
#[cfg(target_os = "linux")]
fn run_native(intent: &Intent, cwd: &Path, stop: &AtomicBool, max: Duration) -> Result<Outcome> {
    let (kind, program) =
        linux_launcher().context("未找到受支持的独立系统终端，请复制官方命令手动打开")?;
    let child = terminal_command(intent, cwd, kind, &program)
        .spawn()
        .context("无法打开独立系统终端")?;
    wait_terminal(child, stop, max)
}

#[cfg(windows)]
fn run_native(intent: &Intent, cwd: &Path, stop: &AtomicBool, max: Duration) -> Result<Outcome> {
    use std::{mem, os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            CREATE_NEW_CONSOLE, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION,
            STARTUPINFOW, WaitForSingleObject,
        },
    };
    // lpApplicationName is separate from the mutable command line, so
    // whitespace in the absolute executable path cannot select another
    // executable. Valid Win32 filenames cannot contain quotes or nul.
    let exe: Vec<u16> = intent.binary.as_os_str().encode_wide().collect();
    ensure!(
        !exe.is_empty() && !exe.contains(&0) && !exe.contains(&(b'"' as u16)),
        "无效的 OMP 文件路径"
    );
    let mut app = exe.clone();
    app.push(0);
    let mut line = vec![b'"' as u16];
    line.extend(exe);
    line.push(b'"' as u16);
    for argument in intent.arguments() {
        line.push(b' ' as u16);
        line.extend(argument.encode_utf16());
    }
    line.push(0);
    let mut directory: Vec<u16> = cwd.as_os_str().encode_wide().collect();
    ensure!(!directory.contains(&0), "登录目录无效");
    directory.push(0);
    // STARTF_USESTDHANDLES intentionally NOT set, bInheritHandles=FALSE.
    // CREATE_NEW_CONSOLE lets Windows create independent native console
    // input and output handles; no Studio pipe/PTY/transcript ever sees
    // the CLI readline input (which may echo provider secrets).
    let mut startup: STARTUPINFOW = unsafe { mem::zeroed() };
    startup.cb = mem::size_of::<STARTUPINFOW>() as u32;
    let mut info: PROCESS_INFORMATION = unsafe { mem::zeroed() };
    ensure!(!stop.load(Ordering::Acquire), "已取消打开官方登录");
    // SAFETY: application, mutable command line, cwd and initialized structs
    // live for the call; optional security/environment pointers are null.
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            CREATE_NEW_CONSOLE,
            ptr::null(),
            directory.as_ptr(),
            &startup,
            &mut info,
        )
    };
    ensure!(
        ok != 0,
        "无法打开独立 Windows 登录窗口；请复制官方命令手动打开"
    );
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }
    let process = Handle(info.hProcess);
    drop(Handle(info.hThread));
    let began = Instant::now();
    loop {
        let waited = unsafe { WaitForSingleObject(process.0, 150) };
        if waited == WAIT_OBJECT_0 {
            let mut code = 0u32;
            let ok = unsafe { GetExitCodeProcess(process.0, &mut code) };
            return Ok(Outcome::Exited((ok != 0).then_some(code)));
        }
        ensure!(waited == WAIT_TIMEOUT, "无法确认独立登录窗口状态");
        if stop.load(Ordering::Acquire) || began.elapsed() >= max {
            // Handle closes, but the separate user-owned login console is
            // not force-killed; Studio cannot promise remote cancellation.
            return Ok(Outcome::Unconfirmed);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn run_native(
    _intent: &Intent,
    _cwd: &Path,
    _stop: &AtomicBool,
    _max: Duration,
) -> Result<Outcome> {
    anyhow::bail!("该平台尚未验证自动打开独立系统终端；请复制官方命令手动打开")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_arguments_are_exact_and_never_a_shell_command() {
        assert!(valid_provider("openai-codex"));
        for bad in [
            "",
            "--help",
            "foo;bar",
            "foo bar",
            "abc\n",
            "../path",
            "https://host",
        ] {
            assert!(!valid_provider(bad));
        }
        let i = Intent {
            setting: String::new(),
            binary: PathBuf::from("/fixture/omp runtime"),
            project: PathBuf::from("/fixture/project"),
            provider: Some("openai-codex".into()),
        };
        assert_eq!(i.arguments(), vec!["login", "openai-codex"]);
        assert!(i.manual_command().unwrap().contains("login"));
    }
    #[test]
    fn confirmation_is_bound_to_path_project_and_safe_provider() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join(if cfg!(windows) { "omp.exe" } else { "omp" });
        std::fs::write(&exe, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let setting = exe.to_str().unwrap();
        let intent = Intent::new(setting, d.path(), Some("openai-codex".into())).unwrap();
        assert!(intent.verify(setting, d.path()).is_ok());
        assert!(intent.verify(setting, &d.path().join("other")).is_err());
        assert!(Intent::new(setting, d.path(), Some("--help".into())).is_err());
        assert!(intent.verify("changed", d.path()).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn isolated_terminal_argv_and_exit_observation_are_not_auth_success() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let d = tempfile::tempdir().unwrap();
        let marker = d.path().join("args");
        let fake = d.path().join("terminal");
        // Synthetic wrapper records argv/cwd only; stdout contains a fake
        // sentinel intentionally discarded by the handoff.
        fs::write(&fake,format!("#!/bin/sh\nprintf '%s\\n' \"$PWD\" \"$@\" > '{}'\nprintf SHOULD_NOT_CAPTURE\nexit 0\n",marker.display())).unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
        let intent = Intent {
            setting: String::new(),
            binary: d.path().join("omp with space"),
            project: d.path().join("not cwd"),
            provider: Some("openai-codex".into()),
        };
        let child = terminal_command(&intent, d.path(), LinuxTerminal::Xterm, &fake)
            .spawn()
            .unwrap();
        assert_eq!(
            wait_terminal(child, &AtomicBool::new(false), Duration::from_secs(3)).unwrap(),
            Outcome::Exited(Some(0))
        );
        let lines = fs::read_to_string(marker).unwrap();
        assert_eq!(
            lines.lines().collect::<Vec<_>>(),
            vec![
                d.path().to_str().unwrap(),
                "-e",
                intent.binary.to_str().unwrap(),
                "login",
                "openai-codex"
            ]
        );
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn stopping_monitor_does_not_claim_to_cancel_the_native_login() {
        let d = tempfile::tempdir().unwrap();
        let marker = d.path().join("finished");
        let fake = d.path().join("terminal");
        use std::{fs, os::unix::fs::PermissionsExt};
        fs::write(
            &fake,
            format!(
                "#!/bin/sh\nsleep 0.25\nprintf complete > '{}'\n",
                marker.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
        let i = Intent {
            setting: String::new(),
            binary: d.path().join("omp"),
            project: d.path().to_owned(),
            provider: None,
        };
        let child = terminal_command(&i, d.path(), LinuxTerminal::Xterm, &fake)
            .spawn()
            .unwrap();
        assert_eq!(
            wait_terminal(child, &AtomicBool::new(true), Duration::from_secs(3)).unwrap(),
            Outcome::Unconfirmed
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while !marker.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            marker.exists(),
            "monitor cancellation must not be reported as provider cancel"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_real_separate_console_has_no_inherited_output_and_exact_args() {
        // Tiny synthetic executable, never a real OMP credential flow.
        // The child verifies its stdin/out/err are actual console handles,
        // writes only argv and cwd to our test marker, prints fake output to
        // its new console, and exits 7. Studio captures no terminal stream.
        use std::{fs, process::Command};
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("fixture.rs");
        let executable = dir.path().join("login fixture.exe");
        fs::write(&source,r#"
use std::{ffi::c_void,fs,env};
#[link(name="kernel32")]
unsafe extern "system" {
    fn GetStdHandle(kind:u32)->*mut c_void;
    fn GetConsoleMode(handle:*mut c_void, mode:*mut u32)->i32;
}
fn main(){
    let mut console=true;
    for kind in [-10i32,-11,-12] {
        let mut mode=0u32;
        if unsafe{GetConsoleMode(GetStdHandle(kind as u32),&mut mode)}==0 {console=false;}
    }
    let args:Vec<_>=env::args().skip(1).collect();
    let cwd=env::current_dir().unwrap();
    fs::write("fixture-result.txt",format!("{}\n{}\n{}",console,cwd.display(),args.join("\n"))).unwrap();
    println!("SYNTHETIC CONSOLE OUTPUT; no secret or OAUTH");
    std::process::exit(7);
}
"#).unwrap();
        let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let status = Command::new(compiler)
            .arg("--crate-name")
            .arg("login_fixture")
            .arg("--edition")
            .arg("2024")
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "native login console fixture compile failed"
        );
        let i = Intent {
            setting: String::new(),
            binary: executable,
            project: dir.path().join("not-used-project"),
            provider: Some("openai-codex".into()),
        };
        let outcome = run_native(
            &i,
            dir.path(),
            &AtomicBool::new(false),
            Duration::from_secs(30),
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Exited(Some(7)));
        let data = fs::read_to_string(dir.path().join("fixture-result.txt")).unwrap();
        let lines: Vec<_> = data.lines().collect();
        assert_eq!(
            lines.first().copied(),
            Some("true"),
            "all standard streams must be native console handles"
        );
        assert_eq!(
            Path::new(lines[1]).canonicalize().unwrap(),
            dir.path().canonicalize().unwrap()
        );
        assert_eq!(&lines[2..], &["login", "openai-codex"]);
    }
}
