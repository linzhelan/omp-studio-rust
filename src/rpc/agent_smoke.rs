//! Actual native runtime smoke. Launched only by scripts/agent-hub-smoke.py
//! with a verified executable, isolated profile, and local deterministic model.
use super::*;
use std::net::{SocketAddr, TcpStream};

fn release(marker: &str) {
    let port: u16 = std::env::var("OMP_AGENT_HUB_FIXTURE_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(3)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "POST /fixture/release/{marker} HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.0 200 "), "{response}");
}

fn known_task(args: &V) -> bool {
    let item = if let Some(tasks) = args["tasks"].as_array() {
        if tasks.len() != 1
            || args["context"] != "Isolated loopback fixture; no tools or file access needed."
        {
            return false;
        }
        if !args
            .as_object()
            .is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "tasks" | "context")))
        {
            return false;
        }
        &tasks[0]
    } else {
        args
    };
    let known = item["task"] == "AGENT_SMOKE_TASK_CHILD"
        || item["steps"] == json!(["AGENT_SMOKE_TASK_CHILD"]);
    known
        && item.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "agent" | "name" | "solutionSpace" | "task" | "steps"
                )
            })
        })
        && item.get("agent").is_none_or(|v| v == "task")
        && item.get("name").is_none_or(|v| v == "FixtureTask")
        && item
            .get("solutionSpace")
            .is_none_or(|v| v == "Only return the given text; no tools or files.")
}

fn wait(
    a: &mut Agent,
    s: &mut Session,
    allow_fixture_task: bool,
    mut condition: impl FnMut(&Agent, &Session) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(50);
    while Instant::now() < deadline {
        a.poll(s)
            .unwrap_or_else(|e| panic!("native adapter poll failed: {e:#}"));
        if let Some(req) = a.state.requests.front().cloned() {
            let known = allow_fixture_task
                && req["approval"] == true
                && req["method"] == "select"
                && a.state.active_tools.iter().any(|t| {
                    t["toolCallId"] == req["toolCallId"]
                        && t["toolName"] == "task"
                        && known_task(&t["args"])
                });
            if !known {
                a.respond(&req["id"], json!({"cancelled":true})).unwrap();
                panic!("Unexpected native approval cancelled without approval");
            }
            let options = req["options"].as_array().unwrap();
            let value = ["Approve Once", "Approve"]
                .into_iter()
                .find(|v| options.iter().any(|o| o.as_str() == Some(*v)))
                .expect("one-off fixture task approval");
            a.respond(&req["id"], json!({"value":value})).unwrap();
        }
        if condition(a, s) {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "native adapter timeout: status={} workers={:?} logs={:?}",
        a.state.last_status, a.state.workers, a.state.diagnostics
    );
}
fn prompt(a: &mut Agent, message: &str) {
    a.send(json!({"type":"prompt","message":message,"images":[],"streamingBehavior":"followUp"}))
        .unwrap();
}
fn running_id(a: &Agent, marker: &str) -> Option<String> {
    a.state.workers.iter().find_map(|w| {
        let id = w["id"].as_str()?;
        let (_, output) = a.state.worker_output(id)?;
        (matches!(string(&w["status"]), "running" | "pending") && output.contains(marker))
            .then(|| id.to_owned())
    })
}
fn terminal(a: &Agent, id: &str, status: &str) -> bool {
    a.state
        .workers
        .iter()
        .any(|w| w["id"] == id && w["status"] == status)
}

#[test]
#[ignore = "launch only with scripts/agent-hub-smoke.py --studio-test-binary"]
fn local_agent_hub() {
    let runtime = std::env::var("OMP_AGENT_HUB_TEST_RUNTIME").expect("isolated fixture runtime");
    let project = PathBuf::from(
        std::env::var("OMP_AGENT_HUB_TEST_PROJECT").expect("isolated fixture project"),
    );
    assert_eq!(
        project.canonicalize().unwrap(),
        std::env::current_dir().unwrap().canonicalize().unwrap()
    );
    let root = project.parent().expect("isolated fixture root");
    let agent_dir = PathBuf::from(
        std::env::var("PI_CODING_AGENT_DIR").expect("isolated fixture agent profile"),
    );
    assert_eq!(
        agent_dir.canonicalize().unwrap(),
        root.join("agent").canonicalize().unwrap()
    );
    assert_eq!(
        PathBuf::from(std::env::var("HOME").unwrap())
            .canonicalize()
            .unwrap(),
        root.join("home").canonicalize().unwrap()
    );
    let port: u16 = std::env::var("OMP_AGENT_HUB_FIXTURE_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let models = std::fs::read_to_string(agent_dir.join("models.yml")).unwrap();
    assert!(
        models.contains(&format!("baseUrl: http://127.0.0.1:{port}/v1"))
            && models.contains("auth: none")
    );
    for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        assert_eq!(std::env::var(key).unwrap(), "http://127.0.0.1:9");
    }
    let mut s = Session {
        project,
        id: uuid::Uuid::new_v4().to_string(),
        model: "studio/test".into(),
        readonly: false,
        follow_runtime_approval: false,
        ..Default::default()
    };
    let mut a = Agent::start(&runtime, &s).unwrap();
    wait(&mut a, &mut s, false, |a, _| {
        a.state.ready && a.state.worker_subscription() == Some(true)
    });
    prompt(&mut a, "AGENT_SMOKE_PARENT");
    wait(&mut a, &mut s, false, |a, s| {
        !a.state.busy
            && s.messages
                .iter()
                .any(|m| m.text.contains("Parent fixture connected."))
    });

    prompt(&mut a, "/tan AGENT_SMOKE_CHILD");
    wait(&mut a, &mut s, false, |a, _| {
        running_id(a, "Native tange").is_some()
    });
    let child = running_id(&a, "Native tange").unwrap();
    assert_eq!(a.state.worker_output(&child).unwrap().0, "正在接收原生文本");
    a.send(json!({"type":"get_subagents"})).unwrap();
    wait(&mut a, &mut s, false, |a, _| {
        !a.state.worker_roster_pending()
    });
    assert!(
        a.state
            .workers
            .iter()
            .any(|w| w["id"] == child && workers::running(w))
    );
    a.send(json!({"type":"get_subagent_messages","subagentId":child,"fromByte":0}))
        .unwrap();
    wait(&mut a, &mut s, false, |a, _| {
        !a.state.worker_busy(&child) && a.state.worker_note(&child).is_some()
    });
    let from = a.state.worker_offset(&child);
    a.send(json!({"type":"steer_subagent","subagentId":child,"message":"AGENT_SMOKE_STEER"}))
        .unwrap();
    release("AGENT_SMOKE_CHILD");
    wait(&mut a, &mut s, false, |a, _| {
        !a.state.worker_busy(&child) && terminal(a, &child, "completed")
    });
    assert!(a.state.worker_note(&child).unwrap().contains("已接受"));
    assert_eq!(a.state.worker_output(&child).unwrap().0, "最近原生回复");
    a.send(json!({"type":"get_subagent_messages","subagentId":child,"fromByte":from}))
        .unwrap();
    wait(&mut a, &mut s, false, |a, _| !a.state.worker_busy(&child));
    assert!(
        a.state.worker_messages[&child]
            .iter()
            .any(|m| string(&m["content"]).contains("AGENT_SMOKE_STEER"))
    );
    a.send(json!({"type":"get_subagents"})).unwrap();
    wait(&mut a, &mut s, false, |a, _| {
        !a.state.worker_roster_pending()
    });
    assert!(
        terminal(&a, &child, "completed"),
        "running-only refresh erased real terminal child"
    );
    let timeline = a
        .state
        .worker_observations(&child)
        .expect("connected child observation history");
    assert!(
        timeline
            .rows
            .iter()
            .any(|r| r.status == "running" && r.source == workers::ObservationSource::Lifecycle)
    );
    assert!(
        timeline
            .rows
            .iter()
            .any(|r| r.status == "completed" && r.source == workers::ObservationSource::Lifecycle)
    );
    assert_eq!(timeline.rows.back().unwrap().status, "completed");
    assert!(
        timeline
            .rows
            .iter()
            .zip(timeline.rows.iter().skip(1))
            .all(|(a, b)| a.received <= b.received)
    );
    println!("PASS actual native child observation history preserves accepted lifecycle evidence");
    println!("PASS adapter live raw text / steer ack and transcript / terminal roster retention");

    prompt(&mut a, "/tan AGENT_SMOKE_CANCEL");
    wait(&mut a, &mut s, false, |a, _| {
        running_id(a, "Cancellation").is_some()
    });
    let cancel = running_id(&a, "Cancellation").unwrap();
    a.send(json!({"type":"set_paused","paused":true})).unwrap();
    wait(&mut a, &mut s, false, |a, _| {
        !a.state.worker_pause_pending() && a.state.state_data["paused"] == true
    });
    a.send(json!({"type":"set_paused","paused":false})).unwrap();
    wait(&mut a, &mut s, false, |a, _| {
        !a.state.worker_pause_pending() && a.state.state_data["paused"] == false
    });
    a.send(json!({"type":"cancel_subagent","subagentId":cancel}))
        .unwrap();
    wait(&mut a, &mut s, false, |a, _| {
        !a.state.worker_busy(&cancel) && terminal(a, &cancel, "aborted")
    });
    release("AGENT_SMOKE_CANCEL");
    assert!(a.state.worker_note(&cancel).unwrap().contains("确认"));
    assert!(
        a.send(json!({"type":"cancel_subagent","subagentId":cancel}))
            .is_err()
    );
    println!("PASS adapter process pause/resume / cancel acknowledged / stale control blocked");

    prompt(&mut a, "AGENT_SMOKE_TASK");
    wait(&mut a, &mut s, true, |a, _| {
        running_id(a, "Native task ").is_some()
    });
    let child = running_id(&a, "Native task ").unwrap();
    let row = a.state.workers.iter().find(|w| w["id"] == child).unwrap();
    let parent = row["parentToolCallId"]
        .as_str()
        .expect("native parent tool ID");
    let parent_record = a
        .state
        .worker_parent_tool(parent)
        .expect("actual parent tool start/end retained");
    assert_eq!(parent_record["toolName"], "task");
    assert!(matches!(
        string(&parent_record["status"]),
        "running" | "returned"
    ));
    release("AGENT_SMOKE_TASK_CHILD");
    wait(&mut a, &mut s, true, |a, _| {
        terminal(a, &child, "completed") && !a.state.busy
    });
    assert_eq!(a.state.worker_output(&child).unwrap().0, "最近原生回复");
    println!("PASS adapter actual task parentToolCallId / live child / completion");
}
