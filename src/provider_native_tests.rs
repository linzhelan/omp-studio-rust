//! Actual native Studio settings entry smoke: no model or runtime, isolated files.
use super::Auth;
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
    anyhow::bail!("isolated native provider settings operation did not complete")
}
fn read_models(path: &Path) -> Result<V> {
    serde_yaml::from_slice(&std::fs::read(path)?)
        .map_err(|_| anyhow::anyhow!("synthetic model configuration invalid"))
}
#[test]
#[ignore = "run only with a fresh explicitly isolated native GUI test profile"]
fn actual_native_provider_review_and_dependency_guards() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_PROVIDER_TEST_ROOT")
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
    let path = agent_dir.join("models.yml");
    let original = json!({"providers":{
        "target":{"baseUrl":"https://fixture.example.invalid/v1","api":"openai-completions","auth":"apiKey","apiKey":"SYNTHETIC_TARGET_ENV","models":[{"id":"one","name":"Old"},{"id":"two"}]},
        "other":{"baseUrl":"https://other.example.invalid/v1","api":"openai-completions","auth":"apiKey","apiKey":"SYNTHETIC_OTHER_ENV","models":[{"id":"other"}]}
    },"nativeExtra":{"keep":true}});
    std::fs::write(&path, serde_yaml::to_string(&original).unwrap()).unwrap();
    let mut store = Store::default();
    store.runtime = root
        .join("missing-synthetic-runtime")
        .to_string_lossy()
        .into_owned();
    store.update_watch.enabled = false;
    store.readonly = true;
    store.model = "target/one".into();
    store.model_favorites = vec!["target/one".into(), "other/other".into()];
    store.restore_session_on_startup = true;
    store.visit(project.clone());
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
                        title: Some("Studio synthetic provider lifecycle probe".into()),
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
                        s.settings_panel.select_models();
                        s.refresh_settings();
                        cx.notify();
                    })
                })?;
                wait_panel(handle, &studio, cx, true).await?;
                let initial = std::fs::read(&path)?;
                // Actual native Studio methods are the same handlers invoked
                // by the model settings buttons; no synthetic network or Agent.
                handle.update(cx, |_, w, cx| {
                    studio.update(cx, |s, cx| -> Result<()> {
                        ensure!(
                            s.save_enabled && s.store.model == "target/one" && s.agents.is_empty(),
                            "isolated Studio state mismatch"
                        );
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .providers
                            .iter()
                            .find(|p| p.id == "target")
                            .unwrap()
                            .clone();
                        s.edit_provider(&row, None, w, cx)?;
                        s.set("provider_url", "https://changed.example.invalid/v1", w, cx);
                        s.settings_panel.provider_auth = Auth::None;
                        s.review_provider_save(cx)?;
                        ensure!(
                            s.settings_panel
                                .provider_save_pending
                                .as_ref()
                                .is_some_and(|p| p.changes_route),
                            "route change not reviewed"
                        );
                        ensure!(
                            s.apply_provider().is_err(),
                            "default route change was not blocked"
                        );
                        s.settings_panel.provider_save_pending = None;
                        // Explicit model-only edit can preserve a default identity.
                        s.edit_provider(&row, Some(0), w, cx)?;
                        s.set("provider_label", "Reviewed", w, cx);
                        s.review_provider_save(cx)?;
                        ensure!(
                            s.settings_panel.provider_save_pending.is_some()
                                && std::fs::read(&path)? == initial,
                            "review wrote configuration before confirmation"
                        );
                        s.apply_provider()?;
                        ensure!(
                            s.settings_panel.provider_write_active(),
                            "provider mutation latch absent"
                        );
                        let count = s.store.sessions[session].messages.len();
                        let send = s.dispatch(session, "Synthetic must not send".into(), false);
                        ensure!(
                            send.is_err()
                                && s.agents.is_empty()
                                && s.store.sessions[session].messages.len() == count,
                            "dispatch escaped provider write latch"
                        );
                        ensure!(
                            s.set_default_provider_model("other/other", w, cx).is_err(),
                            "default changed during provider write"
                        );
                        Ok(())
                    })
                })??;
                wait_panel(handle, &studio, cx, true).await?;
                let after = read_models(&path)?;
                ensure!(
                    after["providers"]["target"]["models"][0]["name"] == "Reviewed",
                    "actual provider edit not saved"
                );
                ensure!(
                    after["providers"]["target"]["apiKey"] == "SYNTHETIC_TARGET_ENV"
                        && after["providers"]["other"] == original["providers"]["other"],
                    "unrelated or retained auth changed"
                );
                handle.update(cx, |_, w, cx| {
                    studio.update(cx, |s, cx| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .providers
                            .iter()
                            .find(|p| p.id == "target")
                            .unwrap()
                            .clone();
                        s.review_provider_delete(&row)?;
                        ensure!(
                            s.provider_impact("target").default,
                            "default dependency not visible"
                        );
                        ensure!(
                            s.remove_configured_provider().is_err(),
                            "default provider deletion not blocked"
                        );
                        s.settings_panel.confirm_provider = None;
                        s.set_default_provider_model("other/other", w, cx)?;
                        Ok(())
                    })
                })??;
                wait_panel(handle, &studio, cx, true).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .providers
                            .iter()
                            .find(|p| p.id == "target")
                            .unwrap()
                            .clone();
                        s.review_provider_delete(&row)?;
                        Ok(())
                    })
                })??;
                let mut external = read_models(&path)?;
                external["providers"]["target"]["baseUrl"] =
                    json!("https://changed.example.invalid/v1");
                let external_bytes = serde_yaml::to_string(&external)?.into_bytes();
                std::fs::write(&path, &external_bytes)?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| s.remove_configured_provider())
                })??;
                wait_panel(handle, &studio, cx, true).await?;
                ensure!(
                    std::fs::read(&path)? == external_bytes,
                    "stale provider review overwrote externally changed route"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| {
                        s.refresh_settings();
                        cx.notify();
                    })
                })?;
                wait_panel(handle, &studio, cx, true).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        let row = s
                            .settings_panel
                            .inventory
                            .as_ref()
                            .unwrap()
                            .providers
                            .iter()
                            .find(|p| p.id == "target")
                            .unwrap()
                            .clone();
                        s.review_provider_delete(&row)?;
                        ensure!(
                            s.provider_impact("target").histories == 1
                                && s.provider_impact("target").favorites == 1,
                            "impact omitted history/favorites"
                        );
                        s.remove_configured_provider()?;
                        Ok(())
                    })
                })??;
                wait_panel(handle, &studio, cx, true).await?;
                let final_value = read_models(&path)?;
                ensure!(
                    final_value["providers"].get("target").is_none()
                        && final_value["providers"]["other"] == original["providers"]["other"]
                        && final_value["nativeExtra"] == original["nativeExtra"],
                    "reviewed deletion changed unrelated native config"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        ensure!(
                            s.store.model == "other/other"
                                && s.store.sessions[session].model == "target/one"
                                && s.store.model_favorites.contains(&"target/one".to_owned())
                                && s.agents.is_empty()
                                && !s.settings_panel.provider_write_active(),
                            "history/favorite/default or latch state changed incorrectly"
                        );
                        Ok(())
                    })
                })??;
                ensure!(
                    !agent_dir.join("agent.db").exists(),
                    "account DB unexpectedly created"
                );
                Ok::<(), anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => {
                    finished.store(true, Ordering::Release);
                    println!("ACTUAL NATIVE PROVIDER LIFECYCLE HANDLERS VERIFIED");
                }
                Err(e) => eprintln!("isolated native provider fixture failed: {e:#}"),
            }
            let _ = handle.update(cx, |_, w, _| w.remove_window());
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "actual native provider lifecycle fixture failed"
    );
}
