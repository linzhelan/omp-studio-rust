//! Crash/reconnect smoke for the native journal binding. Explicit isolated
//! fixtures only; no production credentials or remotely requested tools.
use super::{Agent, Duration, Instant, Session, V, json, thread};
use std::{fs, path::PathBuf};

fn wait_ready(a: &mut Agent, s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        a.poll(s).expect("native connection");
        assert!(
            a.state.requests.is_empty(),
            "unexpected approval; not answered"
        );
        if a.state.ready && !a.state.busy && a.state.pending.is_empty() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("connection did not settle: {}", a.state.last_status);
}
fn wait_failure(a: &mut Agent, s: &mut Session) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match a.poll(s) {
            Err(error) => return format!("{error:#}"),
            Ok(_) => thread::sleep(Duration::from_millis(15)),
        }
    }
    panic!("expected disconnect; got {}", a.state.last_status);
}
fn send(a: &mut Agent, s: &mut Session, message: &str) {
    a.send(json!({"type":"prompt","message":message,"images":[],"streamingBehavior":"followUp"}))
        .expect("explicit fixture send");
    s.add("你", message);
}
fn wait_turn(a: &mut Agent, s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < deadline {
        a.poll(s).expect("fixture turn");
        assert!(
            a.state.requests.is_empty(),
            "unexpected approval; not answered"
        );
        if !a.state.busy && a.state.settled_count > 0 && a.state.pending.is_empty() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("turn did not settle: {}", a.state.last_status);
}

#[cfg(unix)]
#[test]
#[ignore = "requires python3; synthetic local runtime only"]
fn synthetic_crash_reconnect_never_replays_and_fences_missing_journal() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    let script = project.join("fake-omp");
    // The program writes only into its test cwd. It never accesses APIs or
    // executes commands from stdin. Do not approve its synthetic dialog.
    fs::write(&script, r#"#!/usr/bin/env python3
import json, os, pathlib, sys
project = pathlib.Path.cwd()
sid = sys.argv[sys.argv.index("--session-id") + 1]
journal = project / "native.jsonl"
scenario = (project / "scenario").read_text().strip()
def append(path, data):
    with path.open("a", encoding="utf-8") as out:
        out.write(json.dumps(data) + "\n")
def emit(frame):
    print(json.dumps(frame), flush=True)
append(project / "launches.log", {"scenario": scenario})
emit({"type": "ready", "protocolVersion": 1, "supportedProtocolVersions": [1,2]})
for line in sys.stdin:
    q = json.loads(line)
    cmd = q["type"]
    data = {}
    if cmd == "negotiate_protocol":
        data = {"protocolVersion": 2}
    elif cmd == "get_state":
        data = {"sessionId": sid, "sessionFile": str(journal),
                "isSettled": True, "isStreaming": False,
                "isCompacting": False, "hasPendingAsyncWork": False,
                "queuedMessageCount": 0,
                "messageCount": 2 if journal.exists() else 0}
    elif cmd == "get_session_stats":
        data = {"sessionId": sid, "sessionFile": str(journal)}
    elif cmd == "get_available_commands":
        data = {"commands": []}
    emit({"type": "response", "command": cmd, "id": q.get("id"), "success": True, "data": data})
    if cmd == "extension_ui_response":
        append(project / "responses.log", {"id": q.get("id")})
    if cmd != "prompt":
        continue
    append(project / "prompts.log", q["message"])
    if scenario != "lying_success":
        if not journal.exists():
            append(journal, {"type":"session","id":sid,"cwd":str(project)})
        append(journal, {"type":"message","message":{"role":"user","content":q["message"]}})
    if scenario == "crash":
        emit({"type":"extension_ui_request","method":"confirm","id":"approval-fixture","title":"Synthetic approval", "approval":True})
        os._exit(17)
    emit({"type":"prompt_result","id":q["id"],"status":"completed","agentInvoked":True,"sessionSettled":True})
"#).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let runtime = script.to_str().unwrap();
    fs::write(project.join("scenario"), "crash").unwrap();
    let mut s = Session {
        project: project.clone(),
        id: uuid::Uuid::new_v4().to_string(),
        readonly: true,
        ..Default::default()
    };
    let mut a = Agent::start(runtime, &s).unwrap();
    wait_ready(&mut a, &mut s);
    assert!(
        s.native_session_file.is_none(),
        "lazy path is not a binding"
    );
    send(&mut a, &mut s, "EXPLICIT_FIRST");
    let error = wait_failure(&mut a, &mut s);
    assert!(error.contains("OMP 已退出"), "{error}");
    let file = project.join("native.jsonl").canonicalize().unwrap();
    assert_eq!(s.native_session_file.as_ref(), Some(&file));
    assert!(!a.state.ready && a.state.turn_failed && a.state.requests.is_empty());
    assert_eq!(a.state.settled_count, 0);
    assert!(!project.join("responses.log").exists());
    drop(a);
    let before = fs::read(project.join("prompts.log")).unwrap();
    fs::write(project.join("scenario"), "success").unwrap();
    // Migrate a pre-upgrade record only when the actual old journal is present.
    let mut existing_legacy = s.clone();
    existing_legacy.native_session_file = None;
    let mut existing_agent = Agent::start(runtime, &existing_legacy).unwrap();
    wait_ready(&mut existing_agent, &mut existing_legacy);
    assert_eq!(existing_legacy.native_session_file.as_ref(), Some(&file));
    drop(existing_agent);
    let mut a = Agent::start(runtime, &s).unwrap();
    wait_ready(&mut a, &mut s);
    assert_eq!(fs::read(project.join("prompts.log")).unwrap(), before);
    assert!(a.state.requests.is_empty());
    send(&mut a, &mut s, "EXPLICIT_AFTER_RECONNECT");
    wait_turn(&mut a, &mut s);
    assert_eq!(s.native_session_file.as_ref(), Some(&file));
    let count = fs::read_to_string(project.join("prompts.log")).unwrap();
    assert_eq!(count.lines().count(), 2);
    assert_eq!(
        serde_json::from_str::<V>(count.lines().nth(1).unwrap()).unwrap(),
        "EXPLICIT_AFTER_RECONNECT"
    );
    drop(a);
    let launches = fs::read(project.join("launches.log")).unwrap();
    fs::rename(&file, project.join("backup-fixture.jsonl")).unwrap();
    // A previously verified journal missing: no process may start.
    assert!(Agent::start(runtime, &s).is_err());
    assert_eq!(fs::read(project.join("launches.log")).unwrap(), launches);
    // Same path but wrong native header is also rejected before spawn.
    fs::write(
        &file,
        format!(
            "{}\n",
            json!({"type":"session","id":uuid::Uuid::new_v4().to_string(),"cwd":project})
        ),
    )
    .unwrap();
    assert!(Agent::start(runtime, &s).is_err());
    assert_eq!(fs::read(project.join("launches.log")).unwrap(), launches);
    fs::remove_file(&file).unwrap();
    // A pre-upgrade conversation had no stored binding. Queue an explicit
    // user request during handshake; OMP advertises same UUID + missing file.
    // The handshake must refuse before forwarding that request.
    let mut legacy = s.clone();
    legacy.native_session_file = None;
    let mut a = Agent::start(runtime, &legacy).unwrap();
    send(&mut a, &mut legacy, "MUST_NOT_FORWARD_TO_EMPTY_CONTEXT");
    let error = wait_failure(&mut a, &mut legacy);
    assert!(error.contains("未找到可核验"), "{error}");
    assert!(
        legacy
            .messages
            .iter()
            .any(|m| m.text.contains("确定未写入 RPC"))
    );
    assert!(legacy.native_session_file.is_none());
    assert_eq!(
        fs::read_to_string(project.join("prompts.log")).unwrap(),
        count
    );
    drop(a);
    // A genuinely new session can connect lazily, but cannot publish success
    // from modern OMP if it claims to invoke an agent without saving a journal.
    fs::write(project.join("scenario"), "lying_success").unwrap();
    let mut fresh = Session {
        project: project.clone(),
        id: uuid::Uuid::new_v4().to_string(),
        readonly: true,
        ..Default::default()
    };
    let mut a = Agent::start(runtime, &fresh).unwrap();
    wait_ready(&mut a, &mut fresh);
    send(&mut a, &mut fresh, "NO_JOURNAL");
    let error = wait_failure(&mut a, &mut fresh);
    assert!(error.contains("原生会话文件没有保存"), "{error}");
    assert_eq!(a.state.settled_count, 0);
    assert!(fresh.native_session_file.is_none());
}

#[test]
#[ignore = "run only using scripts/rpc-recovery-smoke.py with a verified local runtime"]
fn official_local_journal_binding_and_crash_recovery() {
    let runtime = std::env::var("OMP_RECOVERY_TEST_RUNTIME").expect("verified fixture runtime");
    let project = PathBuf::from(std::env::var("OMP_RECOVERY_TEST_PROJECT").unwrap());
    let project = project.canonicalize().unwrap();
    let root = project.parent().unwrap();
    assert_eq!(
        std::env::current_dir().unwrap().canonicalize().unwrap(),
        project
    );
    assert_eq!(
        PathBuf::from(std::env::var("PI_CODING_AGENT_DIR").unwrap())
            .canonicalize()
            .unwrap(),
        root.join("agent").canonicalize().unwrap()
    );
    assert_eq!(
        PathBuf::from(std::env::var("HOME").unwrap())
            .canonicalize()
            .unwrap(),
        root.join("home").canonicalize().unwrap()
    );
    for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        assert_eq!(std::env::var(key).unwrap(), "http://127.0.0.1:9");
    }
    let port: u16 = std::env::var("OMP_RECOVERY_FIXTURE_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let models = fs::read_to_string(root.join("agent/models.yml")).unwrap();
    assert!(
        models.contains(&format!("baseUrl: http://127.0.0.1:{port}/v1"))
            && models.contains("auth: none")
    );
    let mut s = Session {
        project,
        id: uuid::Uuid::new_v4().to_string(),
        model: "studio/test".into(),
        readonly: true,
        ..Default::default()
    };
    let mut a = Agent::start(&runtime, &s).unwrap();
    wait_ready(&mut a, &mut s);
    let announced = PathBuf::from(&a.state.session_file);
    assert!(
        !announced.exists(),
        "official lazy journal fixture must be new"
    );
    assert!(s.native_session_file.is_none());
    send(&mut a, &mut s, "RECOVERY_FIXTURE_FIRST");
    wait_turn(&mut a, &mut s);
    let bound = announced.canonicalize().expect("actual native journal");
    assert_eq!(s.native_session_file.as_ref(), Some(&bound));
    assert!(
        s.messages
            .iter()
            .any(|m| m.text.contains("Studio connected."))
    );
    let messages = |file: &PathBuf| {
        fs::read_to_string(file)
            .unwrap()
            .lines()
            .filter_map(|line| serde_json::from_str::<V>(line).ok())
            .filter(|entry| entry["type"] == "message")
            .collect::<Vec<_>>()
    };
    let before = messages(&bound);
    assert_eq!(before.len(), 2);
    // Abrupt OS termination, not a clean app shutdown.
    a.child.kill().unwrap();
    wait_failure(&mut a, &mut s);
    drop(a);
    let mut a = Agent::start(&runtime, &s).unwrap();
    wait_ready(&mut a, &mut s);
    assert_eq!(a.state.session_id, s.id);
    assert_eq!(
        PathBuf::from(&a.state.session_file).canonicalize().unwrap(),
        bound
    );
    assert_eq!(
        messages(&bound),
        before,
        "no automatic replay after reconnect"
    );
    send(&mut a, &mut s, "RECOVERY_FIXTURE_SECOND");
    wait_turn(&mut a, &mut s);
    let after = messages(&bound);
    assert_eq!(after.len(), 4);
    assert_eq!(&after[..2], before.as_slice());
    drop(a);
    fs::rename(&bound, bound.with_extension("removed-fixture")).unwrap();
    assert!(
        Agent::start(&runtime, &s).is_err(),
        "bound journal must never be silently recreated"
    );
    let mut legacy = s.clone();
    legacy.native_session_file = None;
    let mut a = Agent::start(&runtime, &legacy).unwrap();
    send(&mut a, &mut legacy, "RECOVERY_FIXTURE_MUST_NOT_FORWARD");
    let error = wait_failure(&mut a, &mut legacy);
    assert!(error.contains("未找到可核验"), "{error}");
    assert!(legacy.native_session_file.is_none());
    assert_eq!(a.state.settled_count, 0);
    eprintln!(
        "Verified real lazy binding, abrupt crash, same ID/path and native records, explicit second prompt, and fail-closed missing/legacy journal."
    );
}
