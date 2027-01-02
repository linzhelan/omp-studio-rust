//! Actual native MCP review handlers. Never start a runtime or MCP service.
use super::{McpMutation, Scope, Section};
use crate::{Page::Settings, Store, Studio, StudioAssets, V, home};
use anyhow::{Result, ensure};
use gpui::{
    AnyWindowHandle, Application, AsyncApp, Bounds, Entity, Timer, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use serde_json::json;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

async fn wait_panel(
    handle: AnyWindowHandle,
    studio: &Entity<Studio>,
    cx: &mut AsyncApp,
    durable: bool,
) -> Result<()> {
    for _ in 0..140 {
        Timer::after(Duration::from_millis(100)).await;
        let done = handle.update(cx, |_, _, cx| {
            studio.update(cx, |s, _| {
                if durable {
                    s.save();
                }
                !s.settings_panel.busy
                    && s.settings_panel.inventory.is_some()
                    && (!durable || (s.save_thread.is_none() && !s.dirty))
            })
        })?;
        if done {
            return Ok(());
        }
    }
    anyhow::bail!("isolated native MCP settings operation did not complete")
}
fn read_native(path: &Path) -> Result<V> {
    serde_json::from_slice(&std::fs::read(path)?)
        .map_err(|_| anyhow::anyhow!("synthetic MCP configuration invalid"))
}
#[test]
#[ignore = "run only with a fresh explicitly isolated native GUI test profile"]
fn actual_native_mcp_review_stale_guards() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_MCP_REVIEW_TEST_ROOT")
            .expect("explicit isolated test root required"),
    );
    assert!(root.is_absolute() && root.is_dir());
    let studio_dir = root.join("studio");
    let agent_dir = root.join("agent");
    assert_eq!(home(), studio_dir, "do not use regular user profile");
    assert_eq!(
        std::env::var_os("PI_CODING_AGENT_DIR").map(PathBuf::from),
        Some(agent_dir.clone())
    );
    assert!(
        !studio_dir.exists() && !agent_dir.exists(),
        "requires fresh isolated root"
    );
    std::fs::create_dir(&agent_dir).unwrap();
    let project = root.join("project");
    std::fs::create_dir(&project).unwrap();
    let project = project.canonicalize().unwrap();
    std::fs::create_dir(project.join(".omp")).unwrap();
    let path = project.join(".omp/mcp.json");
    let global = agent_dir.join("mcp.json");
    let original = json!({"mcpServers":{
        "target":{"command":"never-launch-synthetic-mcp","enabled":false,"args":["--fixture"],"env":{"TOKEN":"SYNTHETIC_TARGET_ONLY"}},
        "other":{"command":"never-launch-other-mcp","enabled":false,"headers":{"X":"SYNTHETIC_OTHER_ONLY"}}
    },"nativeExtra":{"keep":true}});
    std::fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let global_original =
        br#"{"mcpServers":{"target":{"command":"global-synthetic","enabled":false}}}"#;
    std::fs::write(&global, global_original).unwrap();
    let mut store = Store::default();
    store.runtime = root
        .join("missing-synthetic-runtime")
        .to_string_lossy()
        .into_owned();
    store.update_watch.enabled = false;
    store.readonly = true;
    store.visit(project.clone());
    store.restore_session_on_startup = true;
    let session = store.create(&project);
    store.last_session = Some(store.sessions[session].id.clone());
    store.save(&studio_dir).unwrap();
    let success = Arc::new(AtomicBool::new(false));
    let finished = success.clone();
    Application::new().with_assets(StudioAssets).run(move |cx| {
        gpui_component::init(cx);
        crate::composer_keys::bind(cx);
        Theme::change(ThemeMode::Light, None, cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(740.)), cx);
        let slot = Rc::new(RefCell::new(None));
        let copy = slot.clone();
        let handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Studio synthetic MCP review probe".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |w, cx| {
                    let studio = cx.new(|cx| Studio::new(w, cx));
                    *copy.borrow_mut() = Some(studio.clone());
                    cx.new(|cx| Root::new(studio, w, cx))
                },
            )
            .unwrap();
        let handle: AnyWindowHandle = handle.into();
        let studio = slot.borrow_mut().take().unwrap();
        cx.activate(true);
        cx.spawn(async move |cx| {
            let result = async {
                Timer::after(Duration::from_millis(500)).await;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| {
                        s.page = Settings;
                        s.settings_panel.section = Section::Mcp;
                        s.settings_panel.scope = Scope::Project;
                        s.refresh_settings();
                        cx.notify();
                    })
                })?;
                wait_panel(handle, &studio, cx, true).await?;
                let initial = std::fs::read(&path)?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .mcps
                            .iter()
                            .find(|r| r.name == "target" && r.scope == Scope::Project)
                            .unwrap()
                            .clone();
                        ensure!(
                            s.agents.is_empty() && !row.enabled,
                            "unexpected initial state"
                        );
                        s.review_mcp_mutation(&row, McpMutation::Enable)?;
                        ensure!(
                            s.settings_panel.confirm_mcp.is_some()
                                && std::fs::read(&path)? == initial,
                            "review wrote before confirmation"
                        );
                        s.settings_panel.confirm_mcp = None;
                        ensure!(
                            s.confirm_mcp_mutation().is_err(),
                            "cancelled review accepted"
                        );
                        s.review_mcp_mutation(&row, McpMutation::Enable)?;
                        s.confirm_mcp_mutation()?;
                        Ok(())
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                let after = read_native(&path)?;
                ensure!(
                    after["mcpServers"]["target"]["enabled"] == true
                        && after["mcpServers"]["target"]["env"]
                            == original["mcpServers"]["target"]["env"]
                        && after["mcpServers"]["other"] == original["mcpServers"]["other"],
                    "enable changed wrong fields"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .mcps
                            .iter()
                            .find(|r| r.name == "target" && r.scope == Scope::Project)
                            .unwrap()
                            .clone();
                        s.review_mcp_mutation(&row, McpMutation::Disable)?;
                        std::fs::write(
                            &global,
                            br#"{"enabledServers":["target"],"mcpServers":{}}"#,
                        )?;
                        s.confirm_mcp_mutation()
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                ensure!(
                    read_native(&path)? == after,
                    "stale effective override wrote config"
                );
                std::fs::write(&global, global_original)?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .mcps
                            .iter()
                            .find(|r| r.name == "target" && r.scope == Scope::Project)
                            .unwrap()
                            .clone();
                        s.review_mcp_mutation(&row, McpMutation::Delete)?;
                        let mut changed = after.clone();
                        changed["mcpServers"]["target"]["args"] = json!(["new-fixture"]);
                        std::fs::write(&path, serde_json::to_vec(&changed)?)?;
                        s.confirm_mcp_mutation()
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                let changed = read_native(&path)?;
                ensure!(
                    changed["mcpServers"]["target"]["args"] == json!(["new-fixture"]),
                    "stale delete changed config"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| {
                        s.refresh_settings();
                        cx.notify();
                    })
                })?;
                wait_panel(handle, &studio, cx, false).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .mcps
                            .iter()
                            .find(|r| r.name == "target" && r.scope == Scope::Project)
                            .unwrap()
                            .clone();
                        s.review_mcp_mutation(&row, McpMutation::Disable)?;
                        s.confirm_mcp_mutation()
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                ensure!(
                    read_native(&path)?["mcpServers"]["target"]["enabled"] == false,
                    "explicit disable not saved"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .mcps
                            .iter()
                            .find(|r| r.name == "target" && r.scope == Scope::Project)
                            .unwrap()
                            .clone();
                        s.review_mcp_mutation(&row, McpMutation::Delete)?;
                        s.confirm_mcp_mutation()
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                let final_value = read_native(&path)?;
                ensure!(
                    final_value["mcpServers"].get("target").is_none()
                        && final_value["mcpServers"]["other"] == original["mcpServers"]["other"]
                        && final_value["nativeExtra"] == original["nativeExtra"]
                        && std::fs::read(&global)? == global_original,
                    "unrelated definitions changed"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        ensure!(
                            s.agents.is_empty() && s.settings_panel.active_mcp.is_none(),
                            "unexpected runtime/probe"
                        );
                        Ok(())
                    })
                })??;
                ensure!(
                    !agent_dir.join("agent.db").exists(),
                    "unexpected account DB"
                );
                Ok::<(), anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => {
                    finished.store(true, Ordering::Release);
                    println!("ACTUAL NATIVE MCP REVIEW HANDLERS VERIFIED");
                }
                Err(e) => eprintln!("isolated native MCP fixture failed: {e:#}"),
            }
            let _ = handle.update(cx, |_, w, _| w.remove_window());
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "actual native MCP fixture failed"
    );
}
