//! Explicit, isolated OMP model requests and account operations.
//! Protocol: OMP v19.9.2 docs/rpc.md and modes/print-mode.ts.
use crate::rpc;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::{
    io::{BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
const LIMIT: usize = 2 * 1024 * 1024;
const PROBE_PROMPT: &str = "Reply with exactly OK. Do not use tools.";
const PROBE_SYSTEM: &str = "Connection test. Reply only with OK. Do not use tools.";

#[derive(Clone, Debug)]
pub struct LoginProvider {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub authenticated: bool,
}
#[derive(Clone, Debug)]
pub struct Account {
    pub id: u64,
    pub label: String,
    pub oauth: bool,
}
#[derive(Clone, Debug)]
pub struct TestResult {
    pub elapsed_ms: u128,
    pub exact_ok: bool,
}
fn label(v: &V) -> String {
    v.as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(180)
        .collect()
}
fn provider_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn model_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 500
        && !value.starts_with('-')
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}
fn isolated(program: &str, cwd: &std::path::Path) -> Result<Command> {
    let mut command = rpc::command(rpc::resolve_binary(program)?);
    command.current_dir(cwd).args([
        "--untrusted-project",
        "--no-tools",
        "--no-session",
        "--no-extensions",
        "--no-skills",
        "--no-rules",
        "--no-context-files",
        "--no-title",
        "--no-prewalk",
        "--no-lsp",
    ]);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    Ok(command)
}
/// Child lifetime is bounded even when an I/O pipe does not close. Never log
/// output; assistant text, auth metadata, and provider errors can be sensitive.
struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        // The isolated OMP process has its own group on Unix. Stop attached
        // descendants as well, but never claim independently detached jobs stopped.
        #[cfg(unix)]
        if self.0.try_wait().ok().flatten().is_none() {
            if let Ok(pid) = i32::try_from(self.0.id()) {
                unsafe extern "C" {
                    fn kill(pid: i32, sig: i32) -> i32;
                }
                // SAFETY: this is the process group created solely for this child.
                unsafe {
                    kill(-pid, 9);
                }
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn run(
    mut command: Command,
    input: Option<Vec<u8>>,
    cancel: &AtomicBool,
    max: Duration,
) -> Result<Vec<V>> {
    ensure!(!cancel.load(Ordering::Acquire), "已取消");
    let mut worker = Worker(
        command
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("无法启动独立 OMP 进程")?,
    );
    let out = worker.0.stdout.take().context("OMP 输出不可用")?;
    if let Some(mut payload) = input {
        let mut stdin = worker.0.stdin.take().context("OMP 输入不可用")?;
        // Small fixed RPC frames only; neither API keys nor tokens are sent.
        stdin.write_all(&payload).context("写入 OMP RPC 命令失败")?;
        payload.fill(0);
        drop(stdin);
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(out).take((LIMIT + 1) as u64);
        let mut raw = Vec::new();
        let res = reader.read_to_end(&mut raw).map(|_| raw);
        let _ = tx.send(res);
    });
    let start = Instant::now();
    let status = loop {
        ensure!(!cancel.load(Ordering::Acquire), "已取消");
        ensure!(
            start.elapsed() < max,
            "OMP 操作超时，结果未知；如为退出账号，请先刷新列表核对状态"
        );
        if let Some(status) = worker.0.try_wait().context("无法检查 OMP 进程")? {
            break status;
        }
        thread::sleep(Duration::from_millis(40));
    };
    let raw = loop {
        ensure!(!cancel.load(Ordering::Acquire), "已取消");
        ensure!(start.elapsed() < max, "OMP 输出超时，结果未知");
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(data) => break data.context("读取 OMP 输出失败")?,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => bail!("OMP 未返回输出"),
        }
    };
    ensure!(raw.len() <= LIMIT, "OMP 输出超过安全上限");
    // A failed process must never be described as a successful test or operation.
    ensure!(
        status.success(),
        "OMP 请求失败（{}）；请在 OMP 终端查看错误详情",
        status
    );
    let mut records = Vec::new();
    for line in raw.split(|b| *b == b'\n') {
        if line.iter().all(|b| b.is_ascii_whitespace()) {
            continue;
        }
        // Official JSON events are NDJSON. No raw output is shown on parse errors.
        records.push(
            serde_json::from_slice::<V>(line)
                .map_err(|_| anyhow::anyhow!("OMP 返回非标准 JSON 事件"))?,
        );
    }
    Ok(records)
}
fn check_reply(records: &[V], provider: &str, model: &str) -> Result<bool> {
    let last = records
        .iter()
        .rev()
        .find(|v| v["type"] == "message_end" && v["message"]["role"] == "assistant")
        .context("OMP 未返回助手消息；模型目录正常不代表连接成功")?;
    let message = &last["message"];
    ensure!(
        message["provider"].as_str() == Some(provider) && message["model"].as_str() == Some(model),
        "OMP 实际响应的模型与所选模型不一致，不能视为连接成功"
    );
    ensure!(
        matches!(
            message["stopReason"].as_str(),
            Some("stop") | Some("length")
        ),
        "模型未正常完成请求"
    );
    ensure!(
        !records.iter().any(|v| matches!(
            v["type"].as_str(),
            Some("tool_execution_start") | Some("tool_execution_end")
        )),
        "测试中出现意外工具事件，不能视为安全通过"
    );
    let content = message["content"]
        .as_array()
        .context("助手输出格式不支持")?;
    ensure!(
        !content.iter().any(|v| v["type"] == "toolCall"),
        "助手请求了工具，测试无效"
    );
    let answer = content
        .iter()
        .filter(|v| v["type"] == "text")
        .filter_map(|v| v["text"].as_str())
        .collect::<Vec<_>>()
        .join("");
    ensure!(!answer.trim().is_empty(), "模型未返回可见文本");
    Ok(answer.trim().eq_ignore_ascii_case("ok"))
}
pub fn test_model(
    runtime: &str,
    provider: &str,
    model: &str,
    selector: &str,
    cancel: &AtomicBool,
) -> Result<TestResult> {
    ensure!(
        provider_id(provider) && model_id(model) && selector == format!("{provider}/{model}"),
        "仅支持明确的提供商/模型 ID"
    );
    let tmp = tempfile::tempdir().context("无法建立独立测试目录")?;
    let mut command = isolated(runtime, tmp.path())?;
    command.args([
        "--mode",
        "json",
        "--model",
        selector,
        "--thinking",
        "off",
        "--system-prompt",
        PROBE_SYSTEM,
        "--max-time",
        "45s",
        "--max-cost",
        "0.05",
        PROBE_PROMPT,
    ]);
    let start = Instant::now();
    let records = run(command, None, cancel, Duration::from_secs(60))?;
    Ok(TestResult {
        exact_ok: check_reply(&records, provider, model)?,
        elapsed_ms: start.elapsed().as_millis(),
    })
}
fn request(runtime: &str, mut frame: V) -> Result<V> {
    let tmp = tempfile::tempdir().context("无法建立独立账号操作目录")?;
    let mut command = isolated(runtime, tmp.path())?;
    command.args(["--mode", "rpc", "--no-ui"]);
    let id = uuid::Uuid::new_v4().to_string();
    frame["id"] = json!(id);
    let mut payload = serde_json::to_vec(&frame)?;
    payload.push(b'\n');
    let cancel = AtomicBool::new(false);
    let records = run(command, Some(payload), &cancel, Duration::from_secs(45))?;
    let response = records
        .iter()
        .find(|v| v["type"] == "response" && v["id"] == id && v["command"] == frame["type"])
        .context("未收到对应的 OMP RPC 响应")?;
    ensure!(
        response["success"] == true,
        "OMP 账号操作失败；请在官方终端诊断"
    );
    Ok(response["data"].clone())
}
pub fn providers(runtime: &str) -> Result<Vec<LoginProvider>> {
    let data = request(runtime, json!({"type":"get_login_providers"}))?;
    let rows = data["providers"]
        .as_array()
        .context("OMP 提供商列表格式不支持")?;
    Ok(rows
        .iter()
        .filter_map(|v| {
            let id = v["id"].as_str()?;
            if !provider_id(id) {
                return None;
            }
            Some(LoginProvider {
                id: id.to_owned(),
                name: label(&v["name"]),
                available: v["available"].as_bool().unwrap_or(false),
                authenticated: v["authenticated"].as_bool().unwrap_or(false),
            })
        })
        .take(500)
        .collect())
}
pub fn accounts(runtime: &str, provider: &str) -> Result<Vec<Account>> {
    ensure!(provider_id(provider), "提供商 ID 无效");
    let d = request(
        runtime,
        json!({"type":"get_logout_accounts","providerId":provider}),
    )?;
    let rows = d["accounts"].as_array().context("OMP 账号列表格式不支持")?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let id = row["credentialId"].as_u64()?;
            let oauth = match row["type"].as_str()? {
                "oauth" => true,
                "api_key" => false,
                _ => return None,
            };
            let name = if oauth {
                label(&row["label"])
            } else {
                format!("API Key #{id}")
            };
            Some(Account {
                id,
                label: name,
                oauth,
            })
        })
        .take(500)
        .collect())
}
pub fn logout(runtime: &str, provider: &str, account: &Account) -> Result<bool> {
    // Re-list just before the destructive operation. For OAuth, a credential
    // replaced in another process must not silently change its visible identity.
    ensure!(
        accounts(runtime, provider)?
            .iter()
            .any(|a| a.id == account.id && a.oauth == account.oauth && a.label == account.label),
        "该账号已改变，请先刷新列表"
    );
    let data = request(
        runtime,
        json!({"type":"logout","providerId":provider,"credentialId":account.id}),
    )?;
    Ok(data.get("signOutError").is_some_and(|v| !v.is_null()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(provider: &str, model: &str, stop: &str, content: V) -> V {
        json!({"type":"message_end","message":{"role":"assistant","provider":provider,"model":model,"stopReason":stop,"content":content}})
    }
    #[test]
    fn model_test_distinguishes_actual_response_and_wrong_model() {
        let ok = msg(
            "custom",
            "a/b",
            "stop",
            json!([{"type":"text","text":"OK"}]),
        );
        assert!(check_reply(&[ok.clone()], "custom", "a/b").unwrap());
        assert!(check_reply(&[ok.clone()], "custom", "wrong").is_err());
        assert!(
            check_reply(
                &[ok, json!({"type":"tool_execution_start"})],
                "custom",
                "a/b"
            )
            .is_err()
        );
        assert!(check_reply(&[], "custom", "a/b").is_err());
    }
    #[test]
    fn model_test_rejects_error_and_empty_and_keeps_nonexact_response() {
        assert!(
            check_reply(
                &[msg(
                    "p",
                    "m",
                    "error",
                    json!([{"type":"text","text":"secret-looking error"}])
                )],
                "p",
                "m"
            )
            .is_err()
        );
        assert!(
            check_reply(
                &[msg(
                    "p",
                    "m",
                    "stop",
                    json!([{"type":"thinking","thinking":"only reasoning"}])
                )],
                "p",
                "m"
            )
            .is_err()
        );
        assert!(
            !check_reply(
                &[msg(
                    "p",
                    "m",
                    "stop",
                    json!([{"type":"text","text":"Hello"}])
                )],
                "p",
                "m"
            )
            .unwrap()
        );
    }
}
