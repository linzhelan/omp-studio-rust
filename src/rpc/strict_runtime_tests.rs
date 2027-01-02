use super::*;
#[test]
fn production_gate_refuses_before_profile_or_secret_operations() {
    // The reviewed product build may opt in on Windows x64; the Rust test
    // executable itself always remains isolated to explicit fixtures.
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("not-yet-created");
    assert!(!production_available());
    assert!(matches!(
        Manager::production(&missing),
        Err(Failure::Disabled)
    ));
    assert!(!missing.exists());
}
#[test]
fn reviewed_gui_policy_is_windows_x64_non_test_only() {
    assert!(reviewed_gui_build(true, true, false));
    for (reviewed, windows_x64, test_fixture) in [
        (false, false, false),
        (false, false, true),
        (false, true, false),
        (false, true, true),
        (true, false, false),
        (true, false, true),
        (true, true, true),
    ] {
        assert!(!reviewed_gui_build(reviewed, windows_x64, test_fixture));
    }
    assert!(!GUI_ENABLE);
    assert!(!production_available());
}
#[test]
fn exact_status_marker_requires_identity_schema_and_os_vault() {
    let id = "a".repeat(64);
    let good = serde_json::json!({"type":"studio_strict_status","capabilityVersion":1,"profileId":id,
        "status":"ready_for_encrypted_import","keyStorage":"existing_os_vault_verified",
        "capabilities":{"strictImport":true,"rpcModes":["readonly_text","approved_file_read_write"]}});
    let encode = |v: &serde_json::Value| format!("{v}\n");
    assert!(
        verify_status(
            encode(&good).as_bytes(),
            &id,
            VaultProtocol::ExistingStockV1
        )
        .is_ok()
    );
    assert!(
        verify_status(
            good.to_string().as_bytes(),
            &id,
            VaultProtocol::ExistingStockV1
        )
        .is_err()
    );
    for (key, value) in [
        ("profileId", serde_json::json!("other")),
        ("keyStorage", serde_json::json!("plain")),
        ("status", serde_json::json!("unavailable_vault")),
        ("capabilityVersion", serde_json::json!(2)),
        (
            "capabilities",
            serde_json::json!({"strictImport":true,"rpcModes":["approved_file_read_write"]}),
        ),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        assert!(
            verify_status(encode(&bad).as_bytes(), &id, VaultProtocol::ExistingStockV1).is_err()
        );
    }
    let mut extra = good;
    extra["secret"] = serde_json::json!("not-a-marker");
    assert!(
        verify_status(
            encode(&extra).as_bytes(),
            &id,
            VaultProtocol::ExistingStockV1
        )
        .is_err()
    );
}

fn fixture_selection() -> Selection {
    Selection::new(
        "studio",
        "test",
        "https://fixture.example.invalid/v1",
        131072,
        1024,
    )
    .unwrap()
}
#[test]
fn explicit_endpoint_contract_and_nonsecret_route() {
    assert_eq!(
        endpoint("https://API.EXAMPLE.invalid:443/v1/").unwrap(),
        "https://api.example.invalid/v1"
    );
    assert_eq!(
        endpoint("http://127.0.0.1:9090/v1").unwrap(),
        "http://127.0.0.1:9090/v1"
    );
    assert!(endpoint("http://localhost:8080/v1").is_ok());
    assert!(endpoint("http://[::1]:8080/v1").is_ok());
    for raw in [
        "",
        "http://api.example.invalid/v1",
        "http://localhost.evil.invalid",
        "http://2130706433/v1",
        "https://user@api.example.invalid/v1",
        "https://api.example.invalid/v1?key=secret",
        "https://api.example.invalid/v1#x",
        "https://api.example.invalid/a/../v1",
        "https://api.example.invalid/%2e%2e/v1",
        "https://api.example.invalid//v1",
        "https://api.example.invalid/v1\\path",
    ] {
        assert!(endpoint(raw).is_err(), "invalid endpoint accepted");
    }
    assert!(
        Selection::new(
            "studio",
            "test",
            "https://api.example.invalid/v1",
            1024,
            2048
        )
        .is_err()
    );
    assert!(
        Selection::new(
            "studio",
            "test",
            "https://api.example.invalid/v1",
            131072,
            0
        )
        .is_err()
    );
    let chosen = fixture_selection();
    let route = RouteFiles::new(&chosen).unwrap();
    let models: serde_json::Value = serde_json::from_slice(&route.models).unwrap();
    let provider = &models["providers"]["studio"];
    assert_eq!(provider["baseUrl"], chosen.base_url());
    assert_eq!(provider["api"], "openai-completions");
    assert_eq!(provider["auth"], "apiKey");
    assert_eq!(provider["models"][0]["id"], "test");
    assert_eq!(provider["models"][0]["contextWindow"], 131072);
    assert_eq!(provider["models"][0]["maxTokens"], 1024);
    assert!(provider.get("apiKey").is_none() && provider.get("headers").is_none());
    assert_eq!(
        RouteFiles::new(&chosen).unwrap().fingerprint,
        route.fingerprint
    );
}
#[cfg(unix)]
const FAKE: &str = r#"#!/usr/bin/env python3
import json, os, pathlib, sys
a = sys.argv[1:]
agent = pathlib.Path(os.environ["PI_CODING_AGENT_DIR"])
profile = os.environ.get("OMP_STUDIO_STRICT_PROFILE_ID")
db = agent / "agent.db"
scenario = (agent / "fixture-scenario").read_text() if (agent / "fixture-scenario").exists() else ""
key = "synthetic-fixture-KEY-not-real"
assert os.environ.get("OPENAI_API_KEY") is None
assert os.environ.get("OMP_PROFILE") is None
assert all(key not in str(v) for v in [a, list(os.environ.values())])
def emit(v): print(json.dumps(v), flush=True)
if a[:2] == ["auth", "bootstrap"]:
    assert len(a) in (5,6) and a[2:4]==["--require-encryption","--studio-strict-id"]
    dedicated = a[5:] == ["--create-dedicated-vault"]
    assert len(a)==5 or dedicated
    assert profile is None and len(a[4])==64 and not db.exists()
    db.write_text(a[4])
    if dedicated:(agent/"fixture-dedicated-v2").write_text("marker only")
    print("Fresh dedicated encrypted-ready credential database and OS vault slot initialized; no stock vault key was changed." if dedicated else "Fresh empty encrypted-ready credential database initialized; no vault key was changed.",file=sys.stderr)
    sys.exit(0)
assert profile is not None and db.read_text().startswith(profile)
dedicated=(agent/"fixture-dedicated-v2").exists()
version=2 if dedicated else 1
storage="dedicated_os_vault_verified" if dedicated else "existing_os_vault_verified"
if scenario=="stock-status":version,storage=1,"existing_os_vault_verified"
if a == ["auth","studio-strict-status","--require-encryption"]:
    assert sys.stdin.read()==""
    emit({"type":"studio_strict_status","capabilityVersion":version,"profileId":profile,
          "status":"unavailable_vault" if scenario=="vault-loss" else "ready_for_encrypted_import",
          "keyStorage":storage,
          "capabilities":{"strictImport":True,"rpcModes":["readonly_text","approved_file_read_write"]}})
    sys.exit(0)
if a == ["auth","import","--require-encryption","-"]:
    doc=json.load(sys.stdin)
    assert doc=={"version":1,"credentials":[{"provider":"studio","credential":{"type":"api_key","key":key}}]}
    # Synthetic marker only; does not pretend to be a real encrypted vault.
    db.write_text(profile+" imported")
    print("Encrypted API key imported; no credential migration was performed.",file=sys.stderr)
    sys.exit(0)
assert a[:3]==["--mode","rpc-ui","--session-id"]
session=a[3]
assert a[4:]==["--no-tools","--tools","read,write","--approval-mode","always-ask","--untrusted-project","--no-extensions","--no-skills","--no-rules","--no-context-files","--no-lsp","--no-title","--thinking","off","--model","studio/test"]
assert db.read_text()==profile+" imported"
configured=json.loads((agent/"models.yml").read_text())
assert list(configured["providers"])==["studio"]
provider=configured["providers"]["studio"]
assert provider["api"]=="openai-completions" and provider["auth"]=="apiKey"
assert len(provider["models"])==1 and provider["models"][0]["id"]=="test"
sessions=agent/"sessions"
sessions.mkdir(exist_ok=True)
ready={"type":"ready","protocolVersion":1,"supportedProtocolVersions":[1,2],"maxFrameBytes":1048576,
       "supportsBashExcludeFromContext":False,"studioStrict":{"capabilityVersion":version,"profileId":profile,
       "mode":"approved_file_read_write","provider":"studio","modelId":"test","sessionId":session,
       "activeTools":["read","write"],"keyStorage":storage}}
if scenario=="stock-ready":ready.pop("studioStrict")
if scenario=="wrong-ready":ready["studioStrict"]["profileId"]="b"*64
if scenario=="v1-ready":ready["studioStrict"].update({"capabilityVersion":1,"keyStorage":"existing_os_vault_verified"})
emit(ready)
pending=None
counter=0
for line in sys.stdin:
    q=json.loads(line); kind=q["type"]; rid=q.get("id")
    def response(data=None,success=True):
        emit({"type":"response","command":kind,"id":rid,"success":success,"data":data or {}})
    if kind=="negotiate_protocol":
        assert q=={"type":kind,"id":rid,"protocolVersion":2};response({"protocolVersion":2})
    elif kind=="get_state":
        response({"sessionId":session,"sessionFile":str(sessions/(session+".jsonl")),
            "model":{"provider":"studio","id":"test","api":"openai-responses" if scenario=="wrong-api" else "openai-completions",
            "baseUrl":provider["baseUrl"]+"/unreviewed" if scenario=="wrong-endpoint" else provider["baseUrl"]},"isStreaming":False,"isCompacting":False,
            "hasPendingAsyncWork":False,"isSettled":True,"queuedMessageCount":0,
            "dumpTools":[{"name":"read"},{"name":"write"}]})
    elif kind=="prompt":
        assert set(q)=={"type","id","message"}
        counter+=1
        if scenario=="missing-ack":
            emit({"type":"prompt_result","id":rid,"agentInvoked":True,"status":"completed","sessionSettled":True})
            continue
        response()
        if scenario=="duplicate-ack":
            response()
            continue
        if scenario=="empty-output":
            emit({"type":"notice","level":"warning","source":"strict","message":"Configured model returned no assistant output; strict automatic retry disabled."})
            emit({"type":"prompt_result","id":rid,"agentInvoked":True,"status":"completed","sessionSettled":True})
            continue
        if scenario=="forged-dialog":
            emit({"type":"extension_ui_request","method":"select","approval":True,"id":"dialog-evil","toolCallId":"not-registered","options":["Approve Once","Deny"],"initialIndex":1})
            continue
        emit({"type":"message_start","message":{"role":"assistant","content":[]}})
        emit({"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"Fixture stream."}})
        emit({"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"Fixture stream."}]}})
        call="call-"+str(counter);dialog="dialog-"+str(counter)
        tool="write" if q["message"].startswith("write") else "read"
        args={"path":"out.txt","content":"synthetic edited"} if tool=="write" else {"path":"source.txt"}
        emit({"type":"tool_execution_start","toolName":tool,"toolCallId":call,"args":args})
        emit({"type":"extension_ui_request","method":"select","approval":True,"id":dialog,"toolCallId":call,"options":["Always Approve","Deny"] if scenario=="broad-dialog" else ["Approve Once","Deny"],"initialIndex":1})
        pending=(rid,call,dialog,tool,args)
    elif kind=="extension_ui_response":
        assert pending is not None
        prompt_id,call,dialog,tool,args=pending
        assert rid==dialog
        approve=q.get("value")=="Approve Once" and set(q)=={"type","id","value"}
        if approve and tool=="write":pathlib.Path(args["path"]).write_text(args["content"])
        if not approve:assert q=={"type":kind,"id":rid,"cancelled":True}
        if scenario=="double-dialog":
            emit({"type":"extension_ui_request","method":"select","approval":True,"id":dialog+"-second","toolCallId":call,"options":["Approve Once","Deny"],"initialIndex":1})
            continue
        emit({"type":"tool_execution_end","toolCallId":call,"isError":not approve})
        emit({"type":"prompt_result","id":prompt_id,"agentInvoked":True,"status":"completed","sessionSettled":True})
        pending=None
    elif kind=="abort":
        response()
        if pending is not None:
            prompt_id,call,dialog,tool,args=pending
            emit({"type":"prompt_result","id":prompt_id,"agentInvoked":True,"status":"aborted","sessionSettled":True})
            pending=None
    else:raise AssertionError("unexpected broad command")
"#;
#[cfg(unix)]
pub(super) fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, ReleasePin) {
    fixture_for_protocol(VaultProtocol::ExistingStockV1)
}
#[cfg(unix)]
fn fixture_for_protocol(
    protocol: VaultProtocol,
) -> (tempfile::TempDir, PathBuf, PathBuf, ReleasePin) {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let studio = root.join("studio");
    private_new(&studio).unwrap();
    let base = studio.join(protocol.root_name());
    private_new_for(&base, protocol).unwrap();
    let runtime = base.join("runtime");
    private_new_for(&runtime, protocol).unwrap();
    let executable = runtime.join("fake-omp");
    fs::write(&executable, FAKE).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let pin = ReleasePin {
        mode: RuntimeMode::ReadWrite,
        release: "synthetic-only",
        source_commit: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        file_name: "fake-omp",
        asset_name: "synthetic-test-file",
        release_url: "",
        size: FAKE.len() as u64,
        sha256: Sha256::digest(FAKE.as_bytes()).into(),
        published_provenance_reviewed: false,
        vault_lifecycle_reviewed: false,
        protocol,
    };
    let project = root.join("project");
    private_new(&project).unwrap();
    fs::write(project.join("source.txt"), "read only fixture").unwrap();
    (tmp, studio, project, pin)
}
#[cfg(unix)]
fn new_profile(studio: &Path, project: &Path, pin: ReleasePin) -> Profile {
    let review = Manager::at(studio, pin)
        .unwrap()
        .plan_fresh(project, fixture_selection())
        .unwrap();
    assert!(
        !studio
            .join(pin.protocol.root_name())
            .join("profiles")
            .join(review.profile_id())
            .exists()
    );
    review.confirm_bootstrap().unwrap()
}
#[cfg(unix)]
fn import(p: Profile) -> Profile {
    let mut entry = p.review_import().unwrap().confirm();
    assert!(entry.push("synthetic-fixture-KEY-not-real"));
    entry.submit().unwrap()
}
#[cfg(unix)]
fn next_approval(s: &mut StrictSession) -> Approval {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < end);
        if let Some(Event::Approval(a)) = s.next_event(Duration::from_millis(100)).unwrap() {
            return a;
        }
    }
}
#[cfg(unix)]
fn next_settle(s: &mut StrictSession) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < end);
        if let Some(Event::Settled) = s.next_event(Duration::from_millis(100)).unwrap() {
            return;
        }
    }
}
#[cfg(unix)]
#[test]
#[ignore = "explicit local Python3 synthetic process only; no vault or model API"]
fn actual_managed_strict_contract_rejects_fallback_and_forged_approvals() {
    let (_tmp, studio, project, pin) = fixture();
    let profile = new_profile(&studio, &project, pin);
    let id = profile.manifest.id.clone();
    assert!(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection())
            .is_err()
    ); // exclusive lease
    let path = profile.layout.agent.clone();
    let review = profile.review_import().unwrap();
    let mut entry = review.confirm();
    assert!(entry.push("synthetic-fixture-KEY-not-real"));
    fs::write(path.join("fixture-scenario"), "vault-loss").unwrap();
    assert!(matches!(entry.submit(), Err(Failure::Capability)));
    assert!(
        !fs::read_to_string(path.join("agent.db"))
            .unwrap()
            .contains("imported")
    );
    fs::remove_file(path.join("fixture-scenario")).unwrap();
    let original_model = fs::read(path.join("models.yml")).unwrap();
    let other = Selection::new(
        "studio",
        "test",
        "https://other.example.invalid/v1",
        131072,
        1024,
    )
    .unwrap();
    assert!(matches!(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &other),
        Err(Failure::Profile)
    ));
    let changed = RouteFiles::new(&other).unwrap();
    fs::write(path.join("models.yml"), &changed.models).unwrap();
    assert!(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection())
            .is_err()
    );
    fs::write(path.join("models.yml"), original_model).unwrap();
    let profile = import(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection())
            .unwrap(),
    );
    fn inspect_synthetic(path: &Path) {
        for entry in fs::read_dir(path).unwrap() {
            let p = entry.unwrap().path();
            let m = fs::symlink_metadata(&p).unwrap();
            assert!(!m.file_type().is_symlink());
            if m.is_dir() {
                inspect_synthetic(&p);
            } else {
                assert!(m.len() < 1024 * 1024);
                assert!(
                    !fs::read(&p)
                        .unwrap()
                        .windows(b"synthetic-fixture-KEY-not-real".len())
                        .any(|w| w == b"synthetic-fixture-KEY-not-real")
                );
            }
        }
    }
    inspect_synthetic(path.parent().unwrap());
    let mut session = profile.start_new_session().unwrap();
    assert!(session.prompt("/bash unauthorized").is_err());
    assert!(session.prompt("please @source.txt").is_err());
    session.prompt("read source").unwrap();
    assert!(session.prompt("queued prompt").is_err());
    let approval = next_approval(&mut session);
    assert_eq!(approval.tool(), "read");
    assert_eq!(approval.path(), "source.txt");
    session.answer(approval, true).unwrap();
    next_settle(&mut session);
    session.prompt("write denied").unwrap();
    let approval = next_approval(&mut session);
    assert_eq!(approval.content(), Some("synthetic edited"));
    session.answer(approval, false).unwrap();
    next_settle(&mut session);
    assert!(!project.join("out.txt").exists());
    session.prompt("write explicitly approved").unwrap();
    let approval = next_approval(&mut session);
    session.answer(approval, true).unwrap();
    next_settle(&mut session);
    assert_eq!(
        fs::read_to_string(project.join("out.txt")).unwrap(),
        "synthetic edited"
    );
    session.close().unwrap();
    for mode in ["stock-ready", "wrong-ready", "wrong-endpoint", "wrong-api"] {
        fs::write(path.join("fixture-scenario"), mode).unwrap();
        assert!(matches!(
            Manager::at(&studio, pin)
                .unwrap()
                .open_existing(&id, &project, &fixture_selection())
                .unwrap()
                .start_new_session(),
            Err(Failure::Capability | Failure::Protocol)
        ));
    }
    for mode in ["forged-dialog", "broad-dialog"] {
        fs::write(path.join("fixture-scenario"), mode).unwrap();
        let mut session = Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection())
            .unwrap()
            .start_new_session()
            .unwrap();
        session.prompt("read forged").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            assert!(Instant::now() < deadline);
            match session.next_event(Duration::from_millis(100)) {
                Err(_) => break,
                Ok(Some(Event::Approval(_))) => panic!("unsafe approval displayed"),
                _ => {}
            }
        }
        assert!(session.prompt("never replay").is_err());
    }
}
#[cfg(unix)]
#[test]
#[ignore = "explicit local Python3 synthetic process only; no vault or model API"]
fn refuses_modified_runtime_overlay_and_nonmanaged_profile() {
    let (_tmp, studio, project, pin) = fixture();
    fs::write(project.join(".env"), "SECRET_DO_NOT_READ=fixture").unwrap();
    assert!(
        Manager::at(&studio, pin)
            .unwrap()
            .plan_fresh(&project, fixture_selection())
            .is_err()
    );
    fs::remove_file(project.join(".env")).unwrap();
    let review = Manager::at(&studio, pin)
        .unwrap()
        .plan_fresh(&project, fixture_selection())
        .unwrap();
    let executable = studio.join(ROOT_NAME).join("runtime").join(pin.file_name);
    fs::write(&executable, format!("{FAKE}\n# modified")).unwrap();
    assert!(matches!(review.confirm_bootstrap(), Err(Failure::Identity)));
    assert!(!studio.join(ROOT_NAME).join("profiles").exists());
    fs::write(&executable, FAKE).unwrap();
    let profiles = studio.join(ROOT_NAME).join("profiles");
    private_new(&profiles).unwrap();
    let external = project.join("not-managed-stock-fixture");
    private_new(&external).unwrap();
    fs::write(external.join("sentinel"), "unchanged").unwrap();
    let id = "d".repeat(64);
    std::os::unix::fs::symlink(&external, profiles.join(&id)).unwrap();
    assert!(matches!(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection()),
        Err(Failure::Profile)
    ));
    assert_eq!(
        fs::read_to_string(external.join("sentinel")).unwrap(),
        "unchanged"
    );
}

/// Actual verified experimental PE, disposable hosted Windows OS vault only.
/// This test cannot be enabled by the production entry point and will refuse
/// to run on a normal Windows machine. The Bun wrapper checks/creates/deletes
/// the initially empty synthetic vault slot; Rust never reads the master key.
#[cfg(windows)]
#[test]
#[ignore = "requires separately reviewed hosted-only v2 bundled artifact and isolated vault fixture"]
fn actual_bundled_windows_dedicated_v2_adapter_read_write_and_vault_loss() {
    run_actual_bundled_windows_adapter(false)
}
#[cfg(windows)]
#[test]
#[ignore = "explicit verified published release, disposable hosted synthetic v2 vault only"]
fn actual_bundled_windows_dedicated_v2_published_install_and_vault_loss() {
    run_actual_bundled_windows_adapter(true)
}
#[cfg(windows)]
fn run_actual_bundled_windows_adapter(published_release: bool) {
    use std::net::{SocketAddr, TcpStream};
    assert!(disposable_hosted(), "fresh hosted Windows runner required");
    assert!(
        !production_available(),
        "experimental test cannot enable production"
    );
    let temp = PathBuf::from(std::env::var("RUNNER_TEMP").unwrap())
        .canonicalize()
        .unwrap();
    let root = PathBuf::from(std::env::var("OMP_STRICT_FIXTURE_ROOT").unwrap())
        .canonicalize()
        .unwrap();
    assert!(
        root.starts_with(&temp) && root != temp,
        "fixture must be runner-local"
    );
    let studio = root.join("studio");
    let project = root.join("project");
    let sha = std::env::var("OMP_STRICT_FIXTURE_SHA").unwrap();
    assert!(sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
    let mut digest = [0u8; 32];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&sha[i * 2..i * 2 + 2], 16).unwrap();
    }
    let size = std::env::var("OMP_STRICT_FIXTURE_BYTES")
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let port = std::env::var("OMP_STRICT_FIXTURE_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let proxy_port = std::env::var("OMP_STRICT_FIXTURE_PROXY_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert!(port != 0 && proxy_port != 0 && port != proxy_port);
    let install_started = Instant::now();
    let pin = if published_release {
        let pin = reviewed_pin().expect("exact reviewed published Windows v2");
        assert_eq!(pin.protocol, VaultProtocol::DedicatedV2);
        assert!(pin.published_provenance_reviewed && pin.vault_lifecycle_reviewed);
        assert_eq!((pin.sha256, pin.size), (digest, size));
        assert_eq!(
            pin.source_commit,
            std::env::var("OMP_STRICT_FIXTURE_COMMIT").unwrap()
        );
        let selected = PathBuf::from(std::env::var("OMP_STRICT_FIXTURE_RELEASE_FILE").unwrap())
            .canonicalize()
            .unwrap();
        assert!(selected.starts_with(&temp));
        let stock = studio.join("omp.exe");
        fs::write(&stock, b"ordinary synthetic marker").unwrap();
        let legacy = studio.join(ROOT_NAME).join("runtime");
        fs::create_dir_all(&legacy).unwrap();
        let legacy_file = legacy.join("omp-windows-x64.exe");
        fs::write(&legacy_file, b"legacy synthetic marker").unwrap();
        assert_eq!(
            Manager::installed_state(&studio),
            RuntimeInstallState::Missing
        );
        assert_eq!(
            Manager::install_verified(&studio, &selected).expect("reviewed published install"),
            RuntimeInstallOutcome::Installed
        );
        assert_eq!(
            Manager::installed_state(&studio),
            RuntimeInstallState::Verified
        );
        assert_eq!(
            Manager::install_verified(&studio, &selected)
                .expect("idempotent reviewed published install"),
            RuntimeInstallOutcome::AlreadyVerified
        );
        assert_eq!(fs::read(&stock).unwrap(), b"ordinary synthetic marker");
        assert_eq!(fs::read(&legacy_file).unwrap(), b"legacy synthetic marker");
        strict_acl::verify_directory(&studio.join(ROOT_NAME_V2), true).unwrap();
        strict_acl::verify_file(
            &studio
                .join(ROOT_NAME_V2)
                .join("runtime")
                .join(pin.file_name),
        )
        .unwrap();
        println!(
            "actual reviewed published v2 Windows release installed, idempotent, v1 and stock untouched"
        );
        pin
    } else {
        let source_commit =
            std::env::var("OMP_STRICT_FIXTURE_COMMIT").expect("exact v2 fixture source identity");
        assert!(source_commit.len() == 40 && source_commit.bytes().all(|b| b.is_ascii_hexdigit()));
        // Test-only provenance passed by checked wrapper; never selectable by the
        // production Manager or exposed as an approved release pin.
        let pin = ReleasePin {
            mode: RuntimeMode::ReadWrite,
            release: "hosted-experimental-dedicated-v2-only",
            source_commit: Box::leak(source_commit.into_boxed_str()),
            file_name: "omp-dedicated-v2-fixture.exe",
            asset_name: "synthetic-test-file",
            release_url: "",
            size,
            sha256: digest,
            published_provenance_reviewed: false,
            vault_lifecycle_reviewed: false,
            protocol: VaultProtocol::DedicatedV2,
        };
        let selected = PathBuf::from(std::env::var("OMP_STRICT_FIXTURE_RELEASE_FILE").unwrap())
            .canonicalize()
            .unwrap();
        assert!(selected.starts_with(&temp));
        assert_eq!(
            install_with_pin(&studio, &selected, pin).unwrap(),
            RuntimeInstallOutcome::Installed
        );
        assert_eq!(
            installed_with_pin(&studio, pin),
            RuntimeInstallState::Verified
        );
        println!("actual v2 fixture PE exact bytes installed, not production pin");
        pin
    };
    println!(
        "hosted fixture verified install phase ms={}",
        install_started.elapsed().as_millis()
    );
    // Only localhost test fixture signals; no master or model key travels
    // through these control requests. They report ownership/absence booleans.
    fn signal(port: u16, path: &str, payload: &str) {
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(3)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(7)))
            .unwrap();
        write!(
            stream,
            "POST {path} HTTP/1.0\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{payload}",
            payload.len()
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200"));
    }
    let bootstrap_started = Instant::now();
    let review = Manager::at(&studio, pin)
        .expect("fixture byte pin")
        .plan_fresh(
            &project,
            Selection::new(
                "studio",
                "test",
                &format!("http://127.0.0.1:{port}/v1"),
                131072,
                1024,
            )
            .expect("explicit loopback route"),
        )
        .expect("dedicated profile review");
    assert!(review.creates_dedicated_vault());
    signal(port, "/fixture/expect-profile", review.profile_id());
    let profile = review
        .confirm_bootstrap()
        .expect("bundled encrypted bootstrap and exact status");
    signal(port, "/fixture/verify-master", "");
    println!("actual v2 dedicated master created natively without stock provisioning");
    println!(
        "actual strict adapter bootstrap/status verified; phase ms={}",
        bootstrap_started.elapsed().as_millis()
    );
    let import_started = Instant::now();
    let reviewed_import = profile
        .review_import()
        .expect("exact preflight before review");
    assert!(reviewed_import.uses_dedicated_vault());
    let mut entry = reviewed_import.confirm();
    assert!(entry.push("synthetic-bundled-adapter-key-not-real"));
    let mut profile = entry
        .submit()
        .expect("actual strict stdin encrypted import");
    println!(
        "actual strict adapter import verified; phase ms={}",
        import_started.elapsed().as_millis()
    );
    let start_started = Instant::now();
    profile
        .install_bundled_fixture_proxy(port, proxy_port)
        .expect("hosted-only closed-loopback proxy");
    let mut session = profile
        .start_new_session()
        .expect("actual strict ready attestation and native state through adapter");
    println!(
        "actual strict adapter ready/profile/session/tools verified; phase ms={}",
        start_started.elapsed().as_millis()
    );

    fn approval(
        session: &mut StrictSession,
        tool: &str,
        path: &str,
        content: Option<&str>,
    ) -> Approval {
        let end = Instant::now() + Duration::from_secs(35);
        loop {
            assert!(Instant::now() < end, "missing strict file approval");
            if let Some(Event::Approval(review)) = session
                .next_event(Duration::from_millis(200))
                .expect("actual native approval event")
            {
                assert_eq!(review.tool(), tool);
                assert_eq!(review.path(), path);
                assert_eq!(review.content(), content);
                return review;
            }
        }
    }
    fn settle(session: &mut StrictSession, marker: Option<&str>) {
        let end = Instant::now() + Duration::from_secs(35);
        let mut found = marker.is_none();
        loop {
            assert!(Instant::now() < end, "strict prompt did not settle");
            match session
                .next_event(Duration::from_millis(200))
                .expect("actual native message/settlement event")
            {
                Some(Event::Message(v)) if v["type"] == "message_end" => {
                    if let Some(m) = marker {
                        // This is a deterministic synthetic fixture response,
                        // not a real provider or log of raw tool/user content.
                        found |= serde_json::to_string(&v["message"]["content"])
                            .unwrap()
                            .contains(m);
                    }
                }
                Some(Event::Settled) => {
                    assert!(found, "expected synthetic model reply missing");
                    return;
                }
                Some(Event::Approval(_)) => panic!("unexpected approval"),
                Some(Event::EmptyOutput) => panic!("unexpected empty output"),
                _ => {}
            }
        }
    }
    session
        .prompt("ADAPTER_TEXT")
        .expect("literal prompt accepted");
    settle(&mut session, Some("Bundled adapter text."));
    {
        session
            .prompt("ADAPTER_EMPTY")
            .expect("explicit empty-response prompt");
        let deadline = Instant::now() + Duration::from_secs(35);
        let mut notices = 0;
        loop {
            assert!(Instant::now() < deadline, "empty response did not settle");
            match session
                .next_event(Duration::from_millis(200))
                .expect("typed empty-output event")
            {
                Some(Event::EmptyOutput) => {
                    notices += 1;
                    assert_eq!(notices, 1)
                }
                Some(Event::Approval(_)) => panic!("empty output caused a file tool"),
                Some(Event::Settled) => break,
                Some(Event::Aborted) => panic!("unexpected empty prompt abort"),
                _ => {}
            }
        }
        assert_eq!(
            notices, 1,
            "empty-output warning was not authentically emitted"
        );
        println!(
            "actual native empty-output warning and terminal settlement verified; next request is explicit"
        );
    }
    session.prompt("ADAPTER_READ").expect("read request");
    let review = approval(&mut session, "read", "source.txt", None);
    session
        .answer(review, true)
        .expect("one-time read approval");
    settle(&mut session, Some("Bundled adapter read."));
    session
        .prompt("ADAPTER_DENY")
        .expect("denied write request");
    let review = approval(
        &mut session,
        "write",
        "denied.txt",
        Some("Must not write denied."),
    );
    session.answer(review, false).expect("explicit deny");
    settle(&mut session, None);
    assert!(!project.join("denied.txt").exists());
    session
        .prompt("ADAPTER_WRITE")
        .expect("approved write request");
    let review = approval(
        &mut session,
        "write",
        "written.txt",
        Some("Bundled adapter write.\n"),
    );
    session
        .answer(review, true)
        .expect("one-time write approval");
    settle(&mut session, None);
    assert_eq!(
        fs::read_to_string(project.join("written.txt")).unwrap(),
        "Bundled adapter write.\n"
    );
    assert_eq!(
        fs::read_to_string(project.join("source.txt")).unwrap(),
        "Bundled fixture source."
    );
    println!("actual strict adapter stream, read/write approval and deny verified");

    session
        .prompt("ADAPTER_LOSS")
        .expect("pending loss request");
    let review = approval(
        &mut session,
        "write",
        "lost.txt",
        Some("Never write after vault loss."),
    );
    // The owned synthetic slot is removed by the same guarded hosted wrapper,
    // never by the adapter or a user-machine command.
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(3)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "POST /fixture/revoke HTTP/1.0\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200"));
    session
        .answer(review, true)
        .expect("explicit approval sent after synthetic vault removal");
    let end = Instant::now() + Duration::from_secs(35);
    let mut disconnected = false;
    loop {
        assert!(
            Instant::now() < end,
            "runtime did not terminate or settle after vault loss"
        );
        match session.next_event(Duration::from_millis(200)) {
            Err(_) => {
                disconnected = true;
                break;
            }
            Ok(Some(Event::Settled | Event::Aborted)) => break,
            Ok(Some(Event::Approval(_))) => panic!("unexpected post-loss approval"),
            _ => {}
        }
    }
    assert!(
        !project.join("lost.txt").exists(),
        "vault loss permitted file mutation"
    );
    if disconnected {
        assert!(
            session.prompt("ADAPTER_POST_LOSS").is_err(),
            "disconnected adapter replayed prompt"
        );
    } else {
        if session.prompt("ADAPTER_POST_LOSS").is_ok() {
            let end = Instant::now() + Duration::from_secs(15);
            loop {
                assert!(
                    Instant::now() < end,
                    "runtime never refused request after vault loss"
                );
                match session.next_event(Duration::from_millis(200)) {
                    Err(_) => break,
                    Ok(Some(Event::Settled | Event::Message(_) | Event::Approval(_))) => {
                        panic!("post-loss request accepted")
                    }
                    _ => {}
                }
            }
        }
    }
    if published_release {
        assert_eq!(
            fs::read(studio.join("omp.exe")).unwrap(),
            b"ordinary synthetic marker"
        );
        assert_eq!(
            fs::read(
                studio
                    .join(ROOT_NAME)
                    .join("runtime")
                    .join("omp-windows-x64.exe")
            )
            .unwrap(),
            b"legacy synthetic marker"
        );
    }
    assert!(!production_available());
    println!(
        "actual bundled strict adapter verified vault loss refused file write and subsequent inference"
    );
}

#[test]
fn reviewed_release_is_install_only_until_gui_gate() {
    assert!(!production_available());
    if cfg!(all(windows, target_arch = "x86_64")) {
        let release = reviewed_runtime_release().unwrap();
        assert_eq!(release.tag(), "experimental-omp-v19.9.2-strict-phase14");
        assert_eq!(release.file_name(), "omp-windows-x64.exe");
        assert_eq!(
            release.installed_file_name(),
            "omp-dedicated-v2-windows-x64.exe"
        );
        assert_eq!(
            release.managed_destination_label(),
            "strict-managed-v2/runtime/omp-dedicated-v2-windows-x64.exe"
        );
        assert_eq!(
            release.source_commit(),
            "11a7a7ea65c56281d63f6ec72007992420fcb251"
        );
        assert_eq!(
            release.release_url(),
            "https://github.com/linzhelan/omp-studio-rust/releases/tag/experimental-omp-v19.9.2-strict-phase14"
        );
        assert_eq!(release.size(), 394700800);
        assert_eq!(
            release.sha256(),
            "8c37b4c3886e4028fd36d5273634584b4e98912448009428db0702554ea8174f"
        );
    } else {
        assert!(reviewed_runtime_release().is_none());
    }
}
#[test]
fn install_verifies_before_creating_and_never_overwrites() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let studio = root.join("studio");
    private_new(&studio).unwrap();
    let stock = studio.join("omp.exe");
    fs::write(&stock, b"stock ordinary runtime").unwrap();
    let bytes = b"synthetic executable bytes";
    let input = root.join("selected.exe");
    fs::write(&input, b"wrong bytes").unwrap();
    let pin = ReleasePin {
        mode: RuntimeMode::ReadWrite,
        release: "synthetic-install-only",
        source_commit: "1111111111111111111111111111111111111111",
        file_name: "omp-strict.exe",
        asset_name: "synthetic-test-file",
        release_url: "",
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
        published_provenance_reviewed: false,
        vault_lifecycle_reviewed: false,
        protocol: VaultProtocol::ExistingStockV1,
    };
    assert_eq!(
        installed_with_pin(&studio, pin),
        RuntimeInstallState::Missing
    );
    assert!(matches!(
        install_with_pin(&studio, &input, pin),
        Err(Failure::Identity)
    ));
    assert!(!studio.join(ROOT_NAME).exists());
    fs::write(&input, bytes).unwrap();
    assert_eq!(
        install_with_pin(&studio, &input, pin).unwrap(),
        RuntimeInstallOutcome::Installed
    );
    assert_eq!(
        installed_with_pin(&studio, pin),
        RuntimeInstallState::Verified
    );
    assert_eq!(
        install_with_pin(&studio, &input, pin).unwrap(),
        RuntimeInstallOutcome::AlreadyVerified
    );
    let target = studio.join(ROOT_NAME).join("runtime").join(pin.file_name);
    fs::write(&target, b"unknown existing bytes").unwrap();
    assert_eq!(
        installed_with_pin(&studio, pin),
        RuntimeInstallState::Rejected
    );
    assert!(matches!(
        install_with_pin(&studio, &input, pin),
        Err(Failure::Identity)
    ));
    assert_eq!(fs::read(&target).unwrap(), b"unknown existing bytes");
    assert_eq!(fs::read(&stock).unwrap(), b"stock ordinary runtime");
    assert!(!studio.join(ROOT_NAME).join("profiles").exists());
    let left: Vec<_> = fs::read_dir(target.parent().unwrap()).unwrap().collect();
    assert_eq!(left.len(), 1);
}
#[cfg(unix)]
#[test]
fn install_rejects_symlink_source_and_destination() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let studio = root.join("studio");
    private_new(&studio).unwrap();
    let bytes = b"synthetic executable bytes";
    let input = root.join("selected.exe");
    fs::write(&input, bytes).unwrap();
    let source_link = root.join("link.exe");
    std::os::unix::fs::symlink(&input, &source_link).unwrap();
    let pin = ReleasePin {
        mode: RuntimeMode::ReadWrite,
        release: "synthetic-install-only",
        source_commit: "1111111111111111111111111111111111111111",
        file_name: "omp-strict.exe",
        asset_name: "synthetic-test-file",
        release_url: "",
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
        published_provenance_reviewed: false,
        vault_lifecycle_reviewed: false,
        protocol: VaultProtocol::ExistingStockV1,
    };
    assert!(install_with_pin(&studio, &source_link, pin).is_err());
    let base = studio.join(ROOT_NAME);
    std::os::unix::fs::symlink(&root, &base).unwrap();
    assert_eq!(
        installed_with_pin(&studio, pin),
        RuntimeInstallState::Rejected
    );
    assert!(install_with_pin(&studio, &input, pin).is_err());
    assert!(!root.join("runtime").exists());
}

#[test]
fn versioned_vault_status_and_bootstrap_are_exact() {
    let id = "a".repeat(64);
    let protocol = VaultProtocol::DedicatedV2;
    let argv = protocol.bootstrap_args(&id);
    assert_eq!(argv.len(), 6);
    assert_eq!(argv[5], "--create-dedicated-vault");
    assert_ne!(protocol.boot_ok(), VaultProtocol::ExistingStockV1.boot_ok());
    let good = serde_json::json!({"type":"studio_strict_status","capabilityVersion":2,"profileId":id,
        "status":"ready_for_encrypted_import","keyStorage":"dedicated_os_vault_verified",
        "capabilities":{"strictImport":true,"rpcModes":["readonly_text","approved_file_read_write"]}});
    let encode = |v: &serde_json::Value| format!("{v}\n");
    assert!(verify_status(encode(&good).as_bytes(), &id, protocol).is_ok());
    assert!(
        verify_status(
            encode(&good).as_bytes(),
            &id,
            VaultProtocol::ExistingStockV1
        )
        .is_err()
    );
    let mut crossed = good.clone();
    crossed["keyStorage"] = serde_json::json!("existing_os_vault_verified");
    assert!(verify_status(encode(&crossed).as_bytes(), &id, protocol).is_err());
    crossed["capabilityVersion"] = serde_json::json!(1);
    assert!(verify_status(encode(&crossed).as_bytes(), &id, protocol).is_err());
}
#[cfg(unix)]
#[test]
#[ignore = "explicit local Python3 synthetic process only; not OS vault proof"]
fn dedicated_v2_protocol_refuses_v1_markers_and_manifest() {
    let (_tmp, studio, project, pin) = fixture_for_protocol(VaultProtocol::DedicatedV2);
    let v1pin = ReleasePin {
        protocol: VaultProtocol::ExistingStockV1,
        ..pin
    };
    let review = Manager::at(&studio, pin)
        .unwrap()
        .plan_fresh(&project, fixture_selection())
        .unwrap();
    assert!(review.creates_dedicated_vault());
    let profile = review.confirm_bootstrap().unwrap();
    assert_eq!(profile.manifest.schema, 3);
    let id = profile.manifest.id.clone();
    let path = profile.layout.agent.clone();
    drop(profile);
    assert!(Manager::at(&studio, v1pin).is_err());
    let manifest_path = studio
        .join(ROOT_NAME_V2)
        .join("profiles")
        .join(&id)
        .join("manifest.json");
    let original = fs::read(&manifest_path).unwrap();
    let mut modified: serde_json::Value = serde_json::from_slice(&original).unwrap();
    modified["schema"] = serde_json::json!(2);
    fs::write(&manifest_path, serde_json::to_vec(&modified).unwrap()).unwrap();
    assert!(matches!(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection()),
        Err(Failure::Profile)
    ));
    fs::write(&manifest_path, original).unwrap();
    fs::write(path.join("fixture-scenario"), "stock-status").unwrap();
    assert!(matches!(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection()),
        Err(Failure::Capability)
    ));
    fs::remove_file(path.join("fixture-scenario")).unwrap();
    let profile = import(
        Manager::at(&studio, pin)
            .unwrap()
            .open_existing(&id, &project, &fixture_selection())
            .unwrap(),
    );
    fs::write(path.join("fixture-scenario"), "v1-ready").unwrap();
    assert!(matches!(
        profile.start_new_session(),
        Err(Failure::Capability)
    ));
    fs::remove_file(path.join("fixture-scenario")).unwrap();
    let profile = Manager::at(&studio, pin)
        .unwrap()
        .open_existing(&id, &project, &fixture_selection())
        .unwrap();
    let mut session = profile.start_new_session().unwrap();
    session.prompt("write a synthetic fixture").unwrap();
    let approval = next_approval(&mut session);
    assert_eq!(approval.tool(), "write");
    session.answer(approval, false).unwrap();
    next_settle(&mut session);
    assert!(!project.join("out.txt").exists());
    session.close().unwrap();
}

#[cfg(windows)]
#[test]
fn dedicated_v2_protects_new_acl_from_broad_parent_and_rejects_existing_broad_acl() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let studio = root.join("synthetic-broad-parent");
    strict_acl::create_broad_test_directory(&studio).unwrap();
    let pin = ReleasePin {
        mode: RuntimeMode::ReadWrite,
        release: "synthetic-acl-only",
        source_commit: "1111111111111111111111111111111111111111",
        file_name: "omp-dedicated-v2-fixture.exe",
        asset_name: "test.exe",
        release_url: "",
        size: 12,
        sha256: Sha256::digest(b"fixture-test").into(),
        published_provenance_reviewed: false,
        vault_lifecycle_reviewed: false,
        protocol: VaultProtocol::DedicatedV2,
    };
    let source = root.join("fixture-selected.exe");
    fs::write(&source, b"fixture-test").unwrap();
    assert_eq!(
        installed_with_pin(&studio, pin),
        RuntimeInstallState::Missing
    );
    assert_eq!(
        install_with_pin(&studio, &source, pin).unwrap(),
        RuntimeInstallOutcome::Installed
    );
    let base = studio.join(ROOT_NAME_V2);
    strict_acl::verify_directory(&base, true).unwrap();
    strict_acl::verify_directory(&base.join("runtime"), true).unwrap();
    strict_acl::verify_file(&base.join("runtime").join(pin.file_name)).unwrap();
    let profiles = base.join("profiles");
    private_dir_for(&profiles, pin.protocol).unwrap();
    let id = "a".repeat(64);
    let mut layout = Layout::at(profiles.join(id), pin.protocol);
    layout.create().unwrap();
    layout.verify_dirs().unwrap();
    let native_dir = layout.home.join(".omp");
    fs::create_dir(&native_dir).unwrap();
    strict_acl::verify_directory(&native_dir, false).unwrap();
    let inherited_db = layout.agent.join("agent.db");
    fs::write(&inherited_db, b"synthetic no credentials").unwrap();
    strict_acl::verify_file(&inherited_db).unwrap();
    layout.verify_dirs().unwrap();
    // Journal files must be inside the scoped native session directory
    // chain and inherit the same two-principal ACL.
    let sessions = layout.agent.join("sessions");
    fs::create_dir(&sessions).unwrap();
    let good = sessions.join("native-session");
    fs::create_dir(&good).unwrap();
    let journal = good.join("fixture.jsonl");
    fs::write(&journal, b"synthetic no message data").unwrap();
    layout.session_journal = Some(journal);
    layout.verify_dirs().unwrap();
    let broad = sessions.join("unexpected-broad");
    strict_acl::create_broad_test_directory(&broad).unwrap();
    layout.session_journal = Some(broad.join("fixture.jsonl"));
    assert!(layout.verify_dirs().is_err());
    assert!(strict_acl::verify_directory(&broad, false).is_err());
    // Broad existing v2 root rejected; no overwrite, permission repair, or
    // stock root creation. Repeat check must still reject unchanged DACL.
    let other = root.join("other");
    private_new(&other).unwrap();
    let unsafe_base = other.join(ROOT_NAME_V2);
    strict_acl::create_broad_test_directory(&unsafe_base).unwrap();
    let preserve = unsafe_base.join("existing-marker");
    fs::write(&preserve, b"do not rewrite").unwrap();
    assert_eq!(
        installed_with_pin(&other, pin),
        RuntimeInstallState::Rejected
    );
    assert!(install_with_pin(&other, &source, pin).is_err());
    assert!(strict_acl::verify_directory(&unsafe_base, true).is_err());
    assert_eq!(fs::read(&preserve).unwrap(), b"do not rewrite");
    assert!(!unsafe_base.join("runtime").exists());
    assert!(!other.join(ROOT_NAME).exists());
}

#[cfg(unix)]
#[test]
#[ignore = "explicit synthetic local adapter child; no real secret or model"]
fn strict_prompt_receipt_and_decided_call_cannot_be_replayed() {
    for scenario in ["missing-ack", "duplicate-ack", "double-dialog"] {
        let (_tmp, studio, project, pin) = fixture();
        let profile = import(new_profile(&studio, &project, pin));
        fs::write(profile.layout.agent.join("fixture-scenario"), scenario).unwrap();
        let mut session = profile.start_new_session().unwrap();
        session.prompt("read fixture").unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let mut accepted = 0;
        let mut decided = false;
        loop {
            assert!(
                Instant::now() < end,
                "synthetic receipt/call boundary timed out"
            );
            match session.next_event(Duration::from_millis(100)) {
                Ok(Some(Event::PromptAccepted)) => {
                    accepted += 1;
                    assert_eq!(accepted, 1, "duplicate receipt surfaced");
                }
                Ok(Some(Event::Approval(a))) if scenario == "double-dialog" && !decided => {
                    assert_eq!(accepted, 1);
                    session.answer(a, false).unwrap();
                    decided = true;
                }
                Ok(Some(Event::Approval(_))) => panic!("replayed/invalid approval surfaced"),
                Ok(Some(Event::Settled)) => panic!("unacknowledged or replayed request settled"),
                Ok(_) => {}
                Err(Failure::Protocol) => break,
                Err(e) => panic!("unexpected adapter failure: {:?}", e),
            }
        }
        assert_eq!(accepted, usize::from(scenario != "missing-ack"));
        assert_eq!(decided, scenario == "double-dialog");
        assert!(session.prompt("cannot replay").is_err());
        assert!(!project.join("out.txt").exists());
    }
}

#[test]
fn actual_masked_key_must_not_appear_in_public_route() {
    let key = b"secret-fixture-key";
    for route in [
        Selection::new(
            "secret-fixture-key",
            "test",
            "https://example.invalid/v1",
            131072,
            1024,
        )
        .unwrap(),
        Selection::new(
            "studio",
            "prefix-secret-fixture-key",
            "https://example.invalid/v1",
            131072,
            1024,
        )
        .unwrap(),
        Selection::new(
            "studio",
            "test",
            "https://example.invalid/v1/secret-fixture-key",
            131072,
            1024,
        )
        .unwrap(),
        Selection::new(
            "studio",
            "test",
            "https://SECRET-FIXTURE-KEY.example.invalid/v1",
            131072,
            1024,
        )
        .unwrap(),
    ] {
        assert!(public_route_contains_secret(&route, key));
    }
    let combined = Selection::new(
        "provider-secret",
        "fixture-key",
        "https://example.invalid/v1",
        131072,
        1024,
    )
    .unwrap();
    assert!(public_route_contains_secret(
        &combined,
        b"secret/fixture-key"
    ));
    assert!(!public_route_contains_secret(&fixture_selection(), key));
    assert!(
        !Failure::RouteContainsSecret
            .label()
            .contains("secret-fixture-key")
    );
}
#[cfg(unix)]
#[test]
#[ignore = "synthetic local profile subprocess only; no real key/vault"]
fn masked_key_in_existing_public_route_refused_before_subprocess_and_no_rewrite() {
    let (_tmp, studio, project, pin) = fixture_for_protocol(VaultProtocol::DedicatedV2);
    let key = "synthetic-fixture-KEY-not-real";
    let route = Selection::new(
        "studio",
        "test",
        &format!("https://example.invalid/v1/{key}"),
        131072,
        1024,
    )
    .unwrap();
    let profile = Manager::at(&studio, pin)
        .unwrap()
        .plan_fresh(&project, route)
        .unwrap()
        .confirm_bootstrap()
        .unwrap();
    let agent = profile.layout.agent.clone();
    let original = fs::read(agent.join("models.yml")).unwrap();
    let mut entry = profile.review_import().unwrap().confirm();
    assert!(entry.push(key));
    // If the host accidentally spawned a fresh status subprocess first,
    // the synthetic vault loss would give Capability instead of RouteContainsSecret.
    fs::write(agent.join("fixture-scenario"), "vault-loss").unwrap();
    assert!(matches!(entry.submit(), Err(Failure::RouteContainsSecret)));
    assert!(
        !fs::read_to_string(agent.join("agent.db"))
            .unwrap()
            .contains("imported")
    );
    assert_eq!(fs::read(agent.join("models.yml")).unwrap(), original);
}

#[cfg(unix)]
#[test]
#[ignore = "explicit local synthetic empty-output notice; no actual model or vault"]
fn typed_empty_output_notice_requires_real_terminal_settlement() {
    let (_tmp, studio, project, pin) = fixture_for_protocol(VaultProtocol::DedicatedV2);
    let profile = import(new_profile(&studio, &project, pin));
    fs::write(
        profile.layout.agent.join("fixture-scenario"),
        "empty-output",
    )
    .unwrap();
    let mut session = profile.start_new_session().unwrap();
    session.prompt("explicit empty fixture").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut notices = 0;
    loop {
        assert!(Instant::now() < deadline);
        match session.next_event(Duration::from_millis(100)).unwrap() {
            Some(Event::EmptyOutput) => {
                notices += 1;
                assert_eq!(notices, 1)
            }
            Some(Event::Approval(_)) => panic!("empty prompt produced approval"),
            Some(Event::Settled) => break,
            _ => {}
        }
    }
    assert_eq!(notices, 1);
    session.close().unwrap();
}

#[cfg(windows)]
fn lease_test_pin(path: &Path) -> ReleasePin {
    let mut f = scoped_file(path).unwrap();
    let size = f.metadata().unwrap().len();
    ReleasePin {
        mode: RuntimeMode::ReadWrite,
        release: "synthetic-windows-lease-only",
        source_commit: "1111111111111111111111111111111111111111",
        file_name: "lease-test.exe",
        asset_name: "test.exe",
        release_url: "",
        size,
        sha256: hash_file(&mut f, size).unwrap(),
        published_provenance_reviewed: false,
        vault_lifecycle_reviewed: false,
        protocol: VaultProtocol::DedicatedV2,
    }
}
#[cfg(windows)]
fn lease_test_paths() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let studio = root.join("synthetic-studio");
    private_new(&studio).unwrap();
    let base = studio.join(ROOT_NAME_V2);
    private_new_for(&base, VaultProtocol::DedicatedV2).unwrap();
    let dir = base.join("runtime");
    private_new_for(&dir, VaultProtocol::DedicatedV2).unwrap();
    (temp, base, dir.join("lease-test.exe"))
}
#[cfg(windows)]
#[test]
fn windows_immutable_lease_blocks_writes_renames_and_allows_verified_child() {
    let (_tmp, base, path) = lease_test_paths();
    fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
    let alias = base.join("runtime").join("test-hardlink.exe");
    fs::hard_link(&path, &alias).unwrap();
    let pin = lease_test_pin(&path);
    let mut runtime = Runtime::verify(&base, pin).unwrap();
    runtime.recheck().unwrap();
    assert!(OpenOptions::new().write(true).open(&path).is_err());
    assert!(OpenOptions::new().write(true).open(&alias).is_err());
    assert!(fs::remove_file(&path).is_err());
    assert!(fs::rename(&path, path.with_extension("moved")).is_err());
    let dir = path.parent().unwrap();
    assert!(fs::rename(dir, base.join("runtime-moved")).is_err());
    assert!(fs::rename(&base, base.with_extension("moved")).is_err());
    runtime.recheck().unwrap();
    // Actual copied Studio test PE: --list lists libtest names, executes no
    // tests, no model/vault/stock profile and no interactive shell.
    let mut child = Command::new(child_path(&path).unwrap());
    child
        .arg("--list")
        .env_clear()
        .current_dir(&base)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    os_paths(&mut child).unwrap();
    assert!(child.status().unwrap().success());
    runtime.recheck().unwrap();
    drop(runtime);
    fs::remove_file(&alias).unwrap();
    let mut f = OpenOptions::new().write(true).open(&path).unwrap();
    f.write_all(b"modified").unwrap();
    f.sync_all().unwrap();
    drop(f);
    assert!(Runtime::verify(&base, pin).is_err());
    println!(
        "Windows actual verified test PE spawned while no-write/delete lease held; hardlink/write/rename/remove refused and changed bytes rejected after lease release"
    );
}
#[cfg(windows)]
#[test]
fn windows_immutable_lease_rejects_existing_writable_mapping() {
    use std::{os::windows::io::AsRawHandle, ptr::null};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Memory::{
            CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
        },
    };
    let (_temp, base, path) = lease_test_paths();
    fs::write(&path, b"synthetic mapping data").unwrap();
    let pin = lease_test_pin(&path);
    let write = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    assert!(
        Runtime::verify(&base, pin).is_err(),
        "active writer must block lease"
    );
    let mapping =
        unsafe { CreateFileMappingW(write.as_raw_handle(), null(), PAGE_READWRITE, 0, 0, null()) };
    assert!(!mapping.is_null());
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, 0) };
    if view.Value.is_null() {
        unsafe {
            CloseHandle(mapping);
        };
        panic!("synthetic writable mapping failed");
    }
    drop(write);
    let refused = Runtime::verify(&base, pin).is_err();
    unsafe {
        UnmapViewOfFile(view);
        CloseHandle(mapping);
    }
    assert!(
        refused,
        "write-access mapping survived original handle; lease must refuse"
    );
    assert!(Runtime::verify(&base, pin).is_ok());
    println!("Windows actual existing writable handle and mapping both refused lease");
}
#[cfg(windows)]
#[test]
fn windows_immutable_lease_measured_vs_repeated_hash() {
    let (_temp, base, path) = lease_test_paths();
    let mut f = File::create(&path).unwrap();
    let block = vec![0x53u8; 1024 * 1024];
    for _ in 0..96 {
        f.write_all(&block).unwrap();
    }
    f.sync_all().unwrap();
    drop(f);
    let pin = lease_test_pin(&path);
    let mut runtime = Runtime::verify(&base, pin).unwrap();
    let start = Instant::now();
    for _ in 0..3 {
        let mut current = scoped_file(&path).unwrap();
        assert_eq!(hash_file(&mut current, pin.size).unwrap(), pin.sha256);
        assert_eq!(hash_file(&mut runtime.lock, pin.size).unwrap(), pin.sha256);
    }
    let repeated = start.elapsed();
    let start = Instant::now();
    for _ in 0..3 {
        runtime.recheck().unwrap();
    }
    let lease = start.elapsed();
    println!(
        "Windows same 96MiB fixture 3 old double hashes: {} ms; 3 ACL+file/directory identity lease checks: {} ms",
        repeated.as_millis(),
        lease.as_millis()
    );
    assert!(lease < repeated, "no measured speedup");
}

#[test]
fn public_v3_asset_pin_is_distinct_but_app_gates_remain_disabled() {
    let v2 = APPROVED_WINDOWS_X64.unwrap();
    let v3 = REVIEWED_WINDOWS_X64_V3.unwrap();
    assert_eq!(v3.mode, RuntimeMode::ExactEditV3);
    assert_eq!(v3.scope_root(), ROOT_NAME_V3);
    assert_eq!(v3.manifest_schema(), 4);
    assert_eq!(v2.scope_root(), ROOT_NAME_V2);
    assert_eq!(v2.manifest_schema(), 3);
    assert_eq!(v3.protocol, v2.protocol);
    assert_ne!(v2.sha256, v3.sha256);
    assert_ne!(v2.file_name, v3.file_name);
    assert!(reviewed_runtime_release_for(RuntimeMode::ExactEditV3).is_none());
    assert!(!production_available_for(RuntimeMode::ExactEditV3));
    let temp = tempfile::tempdir().unwrap();
    let absent = temp.path().join("must-not-be-created");
    assert!(matches!(
        Manager::install_verified_for(&absent, &absent, RuntimeMode::ExactEditV3),
        Err(Failure::Disabled)
    ));
    assert!(matches!(
        Manager::production_for(&absent, RuntimeMode::ExactEditV3),
        Err(Failure::Disabled)
    ));
    assert!(!absent.exists());
}
