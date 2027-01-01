use crate::data::Session;
use anyhow::{Context, Result, ensure};
use serde_json::{Value as V, json};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, sync_channel},
    thread,
};

pub fn binary(setting: &str) -> PathBuf {
    if !setting.trim().is_empty() {
        return setting.into();
    }
    let exe = if cfg!(windows) { "omp.exe" } else { "omp" };
    let mut locations = vec![];
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        locations.push(PathBuf::from(base).join("omp").join(exe));
    }
    if let Ok(me) = std::env::current_exe() {
        locations.push(me.with_file_name(exe));
    }
    if let Some(home) = dirs::home_dir() {
        for dir in [".local/bin", ".bun/bin", ".omp/bin"] {
            locations.push(home.join(dir).join(exe));
        }
    }
    locations
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| exe.into())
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
pub struct Agent {
    child: Child,
    input: ChildStdin,
    rx: Receiver<V>,
    pub state: Live,
}
#[derive(Default)]
pub struct Live {
    pub ready: bool,
    pub busy: bool,
    pub partial: String,
    pub thinking: String,
    pub requests: VecDeque<V>,
    pub workers: Vec<V>,
    pub models: Vec<String>,
    pub current: String,
    pub diagnostics: VecDeque<String>,
    pub unread: bool,
}
impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Agent {
    pub fn start(path: &str, s: &Session) -> Result<Self> {
        let mut c = command(binary(path));
        c.current_dir(&s.project)
            .args(["--mode", "rpc", "--session-id", &s.id]);
        if s.readonly {
            c.arg("--no-tools").arg("--untrusted-project");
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
            .context("无法启动 omp，请在设置中检查安装位置")?;
        let input = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        let (tx, rx) = sync_channel(512);
        let log = tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if log.send(json!({"type":"stderr","line":line})).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let event = serde_json::from_str(&line)
                    .unwrap_or_else(|_| json!({"type":"stderr","line":line}));
                if tx.send(event).is_err() {
                    break;
                }
            }
        });
        let mut a = Self {
            child,
            input,
            rx,
            state: Live::default(),
        };
        a.send(json!({"type":"get_state"}))?;
        a.send(json!({"type":"set_subagent_subscription","level":"progress"}))?;
        Ok(a)
    }
    pub fn send(&mut self, value: V) -> Result<()> {
        let line = serde_json::to_string(&value)?;
        ensure!(line.len() < 1_000_000, "消息过长，请拆分后发送");
        writeln!(self.input, "{line}")?;
        Ok(())
    }
    pub fn poll(&mut self, s: &mut Session) -> Result<bool> {
        let mut changed = false;
        for _ in 0..256 {
            let Ok(v) = self.rx.try_recv() else { break };
            changed = true;
            if let Some(reply) = self.state.apply(s, v) {
                self.send(reply)?;
            }
        }
        if let Some(status) = self.child.try_wait()? {
            anyhow::bail!(
                "omp 已退出 ({status})\n{}",
                self.state
                    .diagnostics
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        }
        Ok(changed)
    }
}
pub fn string(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn model(v: &V) -> String {
    format!("{}/{}", string(&v["provider"]), string(&v["id"]))
}
fn content(v: &V) -> String {
    if let Some(a) = v.as_array() {
        a.iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        string(v).to_owned()
    }
}
impl Live {
    pub fn apply(&mut self, s: &mut Session, v: V) -> Option<V> {
        let d = &v["data"];
        match string(&v["type"]) {
            "stderr" => {
                if self.diagnostics.len() >= 15 {
                    self.diagnostics.pop_front();
                }
                self.diagnostics.push_back(string(&v["line"]).into());
            }
            "ready" => self.ready = true,
            "response" if v["success"] == false => {
                if v["command"] == "prompt" {
                    self.busy = false;
                }
                s.add("错误", string(&v["error"]));
            }
            "response" => match string(&v["command"]) {
                "get_state" | "set_model" => {
                    if d["model"].is_object() {
                        self.current = model(&d["model"]);
                    }
                }
                "get_subagents" => {
                    self.workers = d["subagents"].as_array().cloned().unwrap_or_default()
                }
                "get_available_models" => {
                    self.models = d["models"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(model)
                        .collect()
                }
                _ => {}
            },
            "agent_start" => self.busy = true,
            "message_update" => {
                let e = &v["assistantMessageEvent"];
                match string(&e["type"]) {
                    "text_delta" => self.partial.push_str(string(&e["delta"])),
                    "thinking_delta" => self.thinking.push_str(string(&e["delta"])),
                    _ => {}
                }
            }
            "message_end" if v["message"]["role"] == "assistant" => {
                let m = &v["message"];
                let mut text = content(&m["content"]);
                if text.is_empty() {
                    text = std::mem::take(&mut self.partial);
                }
                self.partial.clear();
                if !self.thinking.is_empty() {
                    s.add("思考", std::mem::take(&mut self.thinking));
                }
                let tokens = m["usage"]["totalTokens"].as_u64().unwrap_or(0);
                s.tokens += tokens;
                s.cost += m["usage"]["cost"]["total"].as_f64().unwrap_or_default();
                if !text.is_empty() || tokens > 0 {
                    s.add("OMP", text);
                    s.messages.last_mut().unwrap().tokens = tokens;
                }
                if let Some(error) = m["errorMessage"].as_str() {
                    s.add("错误", error);
                }
            }
            "tool_execution_start" => s.add(
                "调用工具",
                format!("{}  {}", string(&v["toolName"]), v["args"]),
            ),
            "tool_execution_end" => s.add(
                if v["isError"] == true {
                    "错误"
                } else {
                    "工具结果"
                },
                content(&v["result"]["content"]),
            ),
            "subagent_lifecycle" => return Some(json!({"type":"get_subagents"})),
            "extension_ui_request" => match string(&v["method"]) {
                "cancel" => self.requests.retain(|r| r["id"] != v["targetId"]),
                "notify" => s.add("通知", string(&v["message"])),
                "select" | "input" | "editor" | "confirm" | "form" | "multiselect" => {
                    self.requests.push_back(v)
                }
                _ => {}
            },
            "agent_end" | "prompt_result" | "session_settled" => {
                self.busy = false;
                self.unread = true;
                if let Some(err) = v["error"].as_str() {
                    s.add("错误", err);
                }
            }
            _ => {}
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream() {
        let mut l = Live::default();
        let mut s = Session::default();
        for v in [
            json!({"type":"agent_start"}),
            json!({"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"hi"}}),
            json!({"type":"message_end","message":{"role":"assistant","content":[{"text":"hi"}],"usage":{"totalTokens":24}}}),
            json!({"type":"agent_end"}),
        ] {
            l.apply(&mut s, v);
        }
        assert_eq!(s.messages.len(), 1);
        assert_eq!(s.tokens, 24);
        assert!(!l.busy);
        assert!(l.partial.is_empty());
    }
    #[test]
    fn approval() {
        let mut l = Live::default();
        let mut s = Session::default();
        assert!(
            l.apply(
                &mut s,
                json!({"type":"extension_ui_request","method":"confirm","id":"a"})
            )
            .is_none()
        );
        assert_eq!(l.requests.len(), 1);
        l.apply(
            &mut s,
            json!({"type":"extension_ui_request","method":"cancel","targetId":"a"}),
        );
        assert!(l.requests.is_empty());
    }
}

#[cfg(test)]
mod smoke {
    use super::*;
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
            if session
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
}
