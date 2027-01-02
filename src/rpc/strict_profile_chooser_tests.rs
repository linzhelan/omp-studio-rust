use super::super::{
    APPROVED_WINDOWS_X64, Manager, Manifest, ROOT_NAME, ROOT_NAME_V2, ROOT_NAME_V3, ReleasePin,
    RouteFiles, RuntimeMode, Selection, VaultProtocol, install_with_pin, private_new,
    private_new_for, production_available,
};
use super::{MAX_SCAN, ProfileChooser};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn pin() -> ReleasePin {
    // Reviewed metadata only; these tests deliberately install no runtime.
    let p = APPROVED_WINDOWS_X64.unwrap();
    assert_eq!(p.protocol, VaultProtocol::DedicatedV2);
    p
}
fn root() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let canonical = tmp.path().canonicalize().unwrap();
    let studio = canonical.join("studio");
    private_new(&studio).unwrap();
    let base = studio.join(ROOT_NAME_V2);
    private_new_for(&base, pin().protocol).unwrap();
    let profiles = base.join("profiles");
    private_new_for(&profiles, pin().protocol).unwrap();
    (tmp, studio, profiles)
}
fn route(label: &str) -> Selection {
    Selection::new(
        "studio",
        label,
        "https://fixture.example.invalid/v1",
        131072,
        1024,
    )
    .unwrap()
}
fn make_profile(profiles: &Path, id: &str, selection: Selection) -> (PathBuf, Manifest) {
    make_profile_for(profiles, id, selection, pin())
}
fn make_profile_for(
    profiles: &Path,
    id: &str,
    selection: Selection,
    p: ReleasePin,
) -> (PathBuf, Manifest) {
    let root = profiles.join(id);
    private_new_for(&root, p.protocol).unwrap();
    for name in [
        "agent", "home", "config", "cache", "data", "tmp", "natives", "sterile",
    ] {
        private_new_for(&root.join(name), p.protocol).unwrap();
    }
    // Synthetic marker: the chooser must not open/read encrypted DB bytes.
    fs::write(root.join("agent").join("agent.db"), b"synthetic DB marker").unwrap();
    let routes = RouteFiles::new(&selection).unwrap();
    routes.create(&root.join("agent")).unwrap();
    // The project doesn't exist; listing must not resolve/traverse it.
    let project = profiles
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("not-yet-existing-project");
    let manifest = Manifest {
        schema: p.manifest_schema(),
        id: id.to_owned(),
        release: p.release.to_owned(),
        source_commit: p.source_commit.to_owned(),
        digest: p.sha256,
        selection,
        route: routes.fingerprint,
        project,
    };
    write_manifest(&root, &manifest);
    (root, manifest)
}
fn write_manifest(root: &Path, manifest: &Manifest) {
    fs::write(
        root.join("manifest.json"),
        serde_json::to_vec(manifest).unwrap(),
    )
    .unwrap();
}
fn row_index(c: &ProfileChooser, id: &str) -> usize {
    c.rows()
        .iter()
        .position(|r| r.id_suffix() == &id[id.len() - 16..])
        .unwrap()
}

#[test]
fn public_listing_is_explicit_bounded_and_no_runtime_vault_or_project_access() {
    let (_tmp, studio, profiles) = root();
    assert!(!production_available());
    let id1 = "a".repeat(64);
    let id2 = "b".repeat(64);
    let (one, m1) = make_profile(&profiles, &id1, route("secret-looking-fixture-route"));
    let (_two, m2) = make_profile(&profiles, &id2, route("another-fixture-model"));
    let legacy = studio.join(ROOT_NAME).join("profiles").join("c".repeat(64));
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("legacy-marker"), b"do not touch").unwrap();
    #[cfg(windows)]
    let db_guard = {
        use std::os::windows::fs::OpenOptionsExt;
        // Exclusive DB content handle: metadata-only chooser must not
        // acquire a credential DB read handle or inspect its bytes.
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(one.join("agent").join("agent.db"))
            .unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            one.join("agent").join("agent.db"),
            fs::Permissions::from_mode(0o000),
        )
        .unwrap();
    }
    let c = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert_eq!(c.rows().len(), 2);
    assert_eq!(c.omitted_count(), 0);
    for r in c.rows() {
        assert_eq!(r.id_suffix().len(), 16);
        assert!(!r.status_text().contains("secret-looking-fixture-route"));
        assert!(r.status_text().contains("凭据未检查"));
    }
    let reviewed = c.choose(row_index(&c, &id1)).unwrap();
    assert_eq!(reviewed.profile_id(), id1);
    assert_eq!(reviewed.project(), m1.project.as_path());
    assert_eq!(reviewed.selection(), &m1.selection);
    let (id, project, selection) = c.choose(row_index(&c, &id2)).unwrap().into_parts();
    assert_eq!(id, id2);
    assert_eq!(project, m2.project);
    assert_eq!(selection, m2.selection);
    assert!(!m1.project.exists());
    assert!(!studio.join(ROOT_NAME_V2).join("runtime").exists());
    assert!(!one.join("studio.lock").exists());
    assert_eq!(
        fs::read(legacy.join("legacy-marker")).unwrap(),
        b"do not touch"
    );
    #[cfg(windows)]
    drop(db_guard);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            one.join("agent").join("agent.db"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
    }
    assert_eq!(
        fs::read(one.join("agent").join("agent.db")).unwrap(),
        b"synthetic DB marker"
    );
    #[cfg(windows)]
    assert_eq!(
        ProfileChooser::enumerate_explicit(&studio)
            .unwrap()
            .rows()
            .len(),
        2
    );
    #[cfg(not(windows))]
    assert!(matches!(
        ProfileChooser::enumerate_explicit(&studio),
        Err(super::super::Failure::Disabled)
    ));
}
#[test]
fn omits_invalid_schema_release_route_oversize_overlay_and_hardlinks_without_repair() {
    let (tmp, studio, profiles) = root();
    let (_ok, _) = make_profile(&profiles, &"1".repeat(64), route("good"));
    let (bad, mut m) = make_profile(&profiles, &"2".repeat(64), route("bad-schema"));
    m.schema = 2;
    write_manifest(&bad, &m);
    let (bad, mut m) = make_profile(&profiles, &"3".repeat(64), route("bad-pin"));
    m.digest = [0; 32];
    write_manifest(&bad, &m);
    let (bad, _) = make_profile(&profiles, &"4".repeat(64), route("tampered-route"));
    fs::write(bad.join("agent").join("models.yml"), b"unknown route data").unwrap();
    let (bad, _) = make_profile(&profiles, &"5".repeat(64), route("oversize"));
    fs::write(bad.join("manifest.json"), vec![b'x'; 8193]).unwrap();
    let (bad, _) = make_profile(&profiles, &"6".repeat(64), route("overlay"));
    fs::write(bad.join("agent").join(".env"), b"synthetic overlay").unwrap();
    let (bad, _) = make_profile(&profiles, &"7".repeat(64), route("linked-manifest"));
    let external = tmp.path().join("not-a-scoped-file");
    fs::hard_link(bad.join("manifest.json"), &external).unwrap();
    fs::write(profiles.join("not-an-id"), b"ignore").unwrap();
    let c = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert_eq!(c.rows().len(), 1);
    assert_eq!(c.omitted_count(), 7);
    assert_eq!(fs::read(profiles.join("not-an-id")).unwrap(), b"ignore");
    assert!(external.exists());
    assert_eq!(
        fs::read(
            profiles
                .join("4".repeat(64))
                .join("agent")
                .join("models.yml")
        )
        .unwrap(),
        b"unknown route data"
    );
    assert!(!studio.join(ROOT_NAME_V2).join("runtime").exists());
}
#[test]
fn explicit_choice_rechecks_manifest_route_directory_and_parent_identity() {
    let (_tmp, studio, profiles) = root();
    let id = "d".repeat(64);
    let (profile, manifest) = make_profile(&profiles, &id, route("unchanged"));
    let c = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert!(c.choose(0).is_ok());
    let manifest_path = profile.join("manifest.json");
    let original = fs::read(&manifest_path).unwrap();
    let mut differently_serialized = original.clone();
    differently_serialized.push(b' ');
    fs::write(&manifest_path, differently_serialized).unwrap();
    assert!(
        c.choose(0).is_err(),
        "changed manifest snapshot must be re-listed"
    );
    fs::write(&manifest_path, &original).unwrap();
    let config = profile.join("agent").join("config.yml");
    let before = fs::read(&config).unwrap();
    fs::write(&config, b"tampered config").unwrap();
    assert!(c.choose(0).is_err());
    fs::write(&config, before).unwrap();
    assert!(c.choose(0).is_ok());
    fs::rename(&profile, profiles.join("old-profile-copy")).unwrap();
    let (_new, _) = make_profile(&profiles, &id, manifest.selection.clone());
    assert!(
        c.choose(0).is_err(),
        "identical manifest in new directory is not the listed identity"
    );
    let again = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert_eq!(again.rows().len(), 1);
    let base = profiles.parent().unwrap();
    fs::rename(&profiles, base.join("old-profiles-copy")).unwrap();
    private_new_for(&profiles, pin().protocol).unwrap();
    make_profile(&profiles, &id, manifest.selection);
    assert!(
        again.choose(0).is_err(),
        "replaced parent scope must be re-listed"
    );
}
#[test]
fn missing_tree_and_scan_limit_fail_without_creating_or_partial_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let canonical = tmp.path().canonicalize().unwrap();
    let studio = canonical.join("studio");
    private_new(&studio).unwrap();
    let empty = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert!(empty.rows().is_empty());
    assert!(!studio.join(ROOT_NAME_V2).exists());
    assert!(empty.choose(0).is_err());
    let (_tmp, studio, profiles) = root();
    for i in 0..=MAX_SCAN {
        fs::write(profiles.join(format!("invalid-{i}")), b"").unwrap();
    }
    assert!(ProfileChooser::with_pin(&studio, pin()).is_err());
    assert_eq!(fs::read_dir(&profiles).unwrap().count(), MAX_SCAN + 1);
}
#[test]
fn duplicate_opaque_display_suffix_is_not_ambiguous_or_revealed() {
    let (_tmp, studio, profiles) = root();
    let id1 = format!("{}{}", "a".repeat(48), "f".repeat(16));
    let id2 = format!("{}{}", "b".repeat(48), "f".repeat(16));
    make_profile(&profiles, &id1, route("one"));
    make_profile(&profiles, &id2, route("two"));
    let c = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert!(c.rows().is_empty());
    assert_eq!(c.omitted_count(), 2);
    assert!(c.choose(0).is_err());
}
#[cfg(unix)]
#[test]
fn symlink_profile_and_public_route_are_not_followed() {
    let (_tmp, studio, profiles) = root();
    let (good, _) = make_profile(&profiles, &"a".repeat(64), route("good"));
    std::os::unix::fs::symlink(&good, profiles.join("b".repeat(64))).unwrap();
    let (bad, _) = make_profile(&profiles, &"c".repeat(64), route("bad"));
    let model = bad.join("agent").join("models.yml");
    fs::remove_file(&model).unwrap();
    std::os::unix::fs::symlink(good.join("agent").join("models.yml"), &model).unwrap();
    let c = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert_eq!(c.rows().len(), 1);
    assert_eq!(c.omitted_count(), 2);
    assert!(
        fs::symlink_metadata(model)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::rename(&profiles, profiles.with_extension("original")).unwrap();
    std::os::unix::fs::symlink(profiles.with_extension("original"), &profiles).unwrap();
    assert!(ProfileChooser::with_pin(&studio, pin()).is_err());
}
#[cfg(windows)]
#[test]
fn broad_existing_acl_is_omitted_and_unsafe_parent_is_refused_without_rewriting() {
    use super::super::strict_acl;
    let (_tmp, studio, profiles) = root();
    make_profile(&profiles, &"a".repeat(64), route("good"));
    let bad = profiles.join("b".repeat(64));
    strict_acl::create_broad_test_directory(&bad).unwrap();
    fs::write(bad.join("marker"), b"unchanged").unwrap();
    let c = ProfileChooser::with_pin(&studio, pin()).unwrap();
    assert_eq!(c.rows().len(), 1);
    assert_eq!(c.omitted_count(), 1);
    assert!(strict_acl::verify_directory(&bad, true).is_err());
    assert_eq!(fs::read(bad.join("marker")).unwrap(), b"unchanged");
    fs::rename(&profiles, profiles.with_extension("original")).unwrap();
    strict_acl::create_broad_test_directory(&profiles).unwrap();
    assert!(ProfileChooser::with_pin(&studio, pin()).is_err());
    assert!(strict_acl::verify_directory(&profiles, true).is_err());
    assert!(!studio.join(ROOT_NAME_V2).join("runtime").exists());
}

#[test]
fn v3_separate_scope_schema_chooser_and_cross_mode_existing_refusal() {
    use sha2::{Digest, Sha256};
    let (_tmp, studio, v2_profiles) = root();
    let v3_base = studio.join(ROOT_NAME_V3);
    private_new_for(&v3_base, pin().protocol).unwrap();
    let v3_profiles = v3_base.join("profiles");
    private_new_for(&v3_profiles, pin().protocol).unwrap();
    let bytes2 = b"isolated-v2-test-data";
    let bytes3 = b"isolated-v3-test-data";
    let v2 = ReleasePin {
        file_name: "v2-fixture.exe",
        size: bytes2.len() as u64,
        sha256: Sha256::digest(bytes2).into(),
        ..pin()
    };
    let v3 = ReleasePin {
        mode: RuntimeMode::ExactEditV3,
        file_name: "v3-fixture.exe",
        release: "synthetic-v3-only",
        source_commit: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        size: bytes3.len() as u64,
        sha256: Sha256::digest(bytes3).into(),
        ..v2
    };
    assert_ne!(v2.scope_root(), v3.scope_root());
    assert_eq!(v2.manifest_schema(), 3);
    assert_eq!(v3.manifest_schema(), 4);
    assert_eq!(v2.protocol, v3.protocol); // same native vault status only.
    let id2 = "a".repeat(64);
    let id3 = "b".repeat(64);
    let (_r2, m2) = make_profile_for(&v2_profiles, &id2, route("v2-route"), v2);
    let (_r3, m3) = make_profile_for(&v3_profiles, &id3, route("v3-route"), v3);
    let (_copied2, _) =
        make_profile_for(&v3_profiles, &"c".repeat(64), route("wrong-v2-in-v3"), v2);
    let (_copied3, _) =
        make_profile_for(&v2_profiles, &"d".repeat(64), route("wrong-v3-in-v2"), v3);
    let c2 = ProfileChooser::with_pin(&studio, v2).unwrap();
    let c3 = ProfileChooser::with_pin(&studio, v3).unwrap();
    assert_eq!(c2.rows().len(), 1);
    assert_eq!(c3.rows().len(), 1);
    assert_eq!(c2.choose(0).unwrap().profile_id(), id2);
    assert_eq!(c3.choose(0).unwrap().profile_id(), id3);
    assert_eq!(c2.omitted_count(), 1);
    assert_eq!(c3.omitted_count(), 1);
    assert!(ProfileChooser::enumerate_explicit_for(&studio, RuntimeMode::ExactEditV3).is_err());
    let parent = studio.parent().unwrap();
    let source2 = parent.join("candidate2.exe");
    let source3 = parent.join("candidate3.exe");
    fs::write(&source2, bytes2).unwrap();
    fs::write(&source3, bytes3).unwrap();
    install_with_pin(&studio, &source2, v2).unwrap();
    install_with_pin(&studio, &source3, v3).unwrap();
    let project = parent.join("valid-project");
    private_new(&project).unwrap();
    // Both installations are data-only fixtures. The wrong ID cannot be
    // found in the mode-specific scope and is refused before native status.
    assert!(
        Manager::at(&studio, v2)
            .unwrap()
            .open_existing(&id3, &project, &m3.selection)
            .is_err()
    );
    assert!(
        Manager::at(&studio, v3)
            .unwrap()
            .open_existing(&id2, &project, &m2.selection)
            .is_err()
    );
    assert!(Manager::production_for(&studio, RuntimeMode::ExactEditV3).is_err());
    assert!(!super::super::production_available_for(
        RuntimeMode::ExactEditV3
    ));
    assert_eq!(
        fs::read(v2_profiles.join(id2).join("agent").join("agent.db")).unwrap(),
        b"synthetic DB marker"
    );
    assert_eq!(
        fs::read(v3_profiles.join(id3).join("agent").join("agent.db")).unwrap(),
        b"synthetic DB marker"
    );
}
