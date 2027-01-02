//! Actual native Skill activation review handlers. Never start a runtime or run a skill.
use super::{Scope, Section, SkillRow};
use crate::{Page::Settings, Store, Studio, StudioAssets, home};
use anyhow::{Result, ensure};
use gpui::{
    AnyWindowHandle, Application, AsyncApp, Bounds, Entity, Timer, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use gpui_component::{Root, Theme, ThemeMode};
use std::{
    cell::RefCell,
    path::PathBuf,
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
    anyhow::bail!("isolated native Skill activation operation did not complete")
}
fn selected(s: &Studio) -> SkillRow {
    s.settings_panel
        .inventory
        .as_ref()
        .unwrap()
        .skills
        .iter()
        .find(|r| r.name == "target" && r.native == Some(Scope::Project) && !r.enabled)
        .unwrap()
        .clone()
}
#[test]
#[ignore = "run only with a fresh explicitly isolated native GUI test profile"]
fn actual_native_skill_activation_review() {
    let root = PathBuf::from(
        std::env::var_os("OMP_STUDIO_SKILL_ACTIVATION_TEST_ROOT")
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
    let source = project.join(".omp/.studio-disabled-skills/target");
    let destination = project.join(".omp/skills/target");
    let global = agent_dir.join(".studio-disabled-skills/target");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&global).unwrap();
    let skill_text =
        "---\nname: fixture-command\ndescription: Synthetic fixture only\n---\nInert fixture";
    std::fs::write(source.join("SKILL.md"), skill_text).unwrap();
    std::fs::write(source.join("companion.sh"), "# synthetic companion").unwrap();
    std::fs::write(global.join("SKILL.md"), skill_text).unwrap();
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
                        title: Some("Studio synthetic Skill activation probe".into()),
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
                        s.settings_panel.section = Section::Skills;
                        s.settings_panel.scope = Scope::Project;
                        s.refresh_settings();
                        cx.notify();
                    })
                })?;
                wait_panel(handle, &studio, cx, true).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| s.review_skill_activation(selected(s), cx))
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| -> Result<()> {
                        let p = s
                            .settings_panel
                            .skill_activation_ready
                            .as_ref()
                            .expect("actual review missing");
                        ensure!(
                            p.review.command_name() == "fixture-command"
                                && p.review.stats().0 == 2
                                && source.exists()
                                && !destination.exists(),
                            "review changed directory or metadata mismatch"
                        );
                        s.change_settings_scope(Scope::User, cx)?;
                        s.change_settings_scope(Scope::Project, cx)?;
                        ensure!(
                            s.apply_selected_skill_activation(cx).is_err(),
                            "changed scope retained approval"
                        );
                        s.review_skill_activation(selected(s), cx)
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| -> Result<()> {
                        s.cancel_skill_activation();
                        ensure!(
                            s.apply_selected_skill_activation(cx).is_err(),
                            "cancelled approval accepted"
                        );
                        s.review_skill_activation(selected(s), cx)
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                std::fs::write(source.join("companion.sh"), "# changed fixture companion")?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| s.apply_selected_skill_activation(cx))
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                ensure!(
                    source.exists() && !destination.exists(),
                    "stale companion activated"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| s.review_skill_activation(selected(s), cx))
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                std::fs::write(
                    source.join("SKILL.md"),
                    skill_text.replace("fixture-command", "new-fixture-command"),
                )?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| s.apply_selected_skill_activation(cx))
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                ensure!(
                    source.exists() && !destination.exists(),
                    "stale metadata activated"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| s.review_skill_activation(selected(s), cx))
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                std::fs::create_dir_all(&destination)?;
                std::fs::write(destination.join("keep"), "unrelated")?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| s.apply_selected_skill_activation(cx))
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                ensure!(
                    source.exists()
                        && std::fs::read_to_string(destination.join("keep"))? == "unrelated",
                    "destination collision modified unrelated files"
                );
                std::fs::remove_dir_all(&destination)?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| {
                        s.refresh_settings();
                        cx.notify();
                    })
                })?;
                wait_panel(handle, &studio, cx, false).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| s.review_skill_activation(selected(s), cx))
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, cx| -> Result<()> {
                        ensure!(
                            s.settings_panel
                                .skill_activation_ready
                                .as_ref()
                                .is_some_and(|p| p.review.command_name() == "new-fixture-command"),
                            "actual refreshed command mismatch"
                        );
                        s.apply_selected_skill_activation(cx)
                    })
                })??;
                wait_panel(handle, &studio, cx, false).await?;
                ensure!(
                    !source.exists()
                        && destination.is_dir()
                        && std::fs::read_to_string(destination.join("companion.sh"))?
                            == "# changed fixture companion"
                        && std::fs::read_to_string(global.join("SKILL.md"))? == skill_text,
                    "confirmed activation or unrelated global definition mismatch"
                );
                handle.update(cx, |_, _, cx| {
                    studio.update(cx, |s, _| -> Result<()> {
                        ensure!(
                            s.agents.is_empty()
                                && s.settings_panel.skill_activation_ready.is_none(),
                            "unexpected runtime or reused approval"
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
                    println!("ACTUAL NATIVE SKILL ACTIVATION REVIEW VERIFIED");
                }
                Err(e) => eprintln!("isolated native Skill fixture failed: {e:#}"),
            }
            let _ = handle.update(cx, |_, w, _| w.remove_window());
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(
        success.load(Ordering::Acquire),
        "actual native Skill activation fixture failed"
    );
}
