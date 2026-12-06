use super::*;
use std::os::windows::fs::OpenOptionsExt;

fn url_for(p: &Path) -> String {
    format!("file:///{}", p.to_string_lossy().replace('\\', "/"))
}

fn make_release_zip(dir: &Path, name: &str, bins: &[(&str, &[u8])]) -> (PathBuf, String) {
    let src = dir.join("zip_src");
    std::fs::create_dir_all(&src).unwrap();
    let mut names = Vec::with_capacity(bins.len());
    for (file, bytes) in bins {
        std::fs::write(src.join(file), bytes).unwrap();
        names.push((*file).to_owned());
    }
    let zip_path = crate::archive::compress(&src.to_string_lossy(), &names, name).unwrap();
    let hash = sha256_file(Path::new(&zip_path)).unwrap();
    (PathBuf::from(zip_path), hash)
}

#[test]
fn parses_legacy_and_package_manifests_and_compares_versions() {
    let legacy = r#"{ "version": "0.2.0", "url": "https://x/luna.exe",
        "sha256": "ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789" }"#;
    let m = parse_manifest(legacy).unwrap();
    assert_eq!(m.version, "0.2.0");
    assert_eq!(m.package_url, None);
    assert_eq!(m.package_sha256, None);
    assert_eq!(m.target(), ("https://x/luna.exe", m.sha256.as_str()));

    let dual = r#"{
        "version": "0.2.0",
        "url": "https://x/luna.exe",
        "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
        "package_url": "https://x/luna-0.2.0.zip",
        "package_sha256": "2222222222222222222222222222222222222222222222222222222222222222"
    }"#;
    let d = parse_manifest(dual).unwrap();
    assert_eq!(
        d.target(),
        (
            "https://x/luna-0.2.0.zip",
            "2222222222222222222222222222222222222222222222222222222222222222"
        )
    );
    assert!(parse_manifest(r#"{"version":"1","url":"http://x","sha256":"00"}"#).is_none());
    assert!(is_newer("0.10.0", "0.9.1"));
    assert!(is_newer("v1.0", "0.9"));
    assert!(!is_newer("0.1.0", "0.1.0"));
    assert!(!is_newer("0.1", "0.1.1"));
    assert_eq!(
        version_manifest_url("v0.2.0"),
        "https://github.com/binh-dev-k2/luna-explorer/releases/download/v0.2.0/latest.json"
    );
}

#[test]
fn legacy_manifest_updates_standalone_exe_and_rejects_bad_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let payload = tmp.path().join("luna-new.exe");
    std::fs::write(&payload, b"MZnew version").unwrap();
    let hash = sha256_file(&payload).unwrap();
    let manifest = tmp.path().join("latest.json");
    let body = format!(
        r#"{{"version":"9.0.0","url":"{}","sha256":"{hash}"}}"#,
        url_for(&payload)
    );
    std::fs::write(&manifest, body).unwrap();
    let m = check(&url_for(&manifest), "0.1.0").unwrap().expect("newer");
    assert_eq!(check(&url_for(&manifest), "9.0.0").unwrap(), None);

    let exe = tmp.path().join("luna.exe");
    std::fs::write(&exe, b"MZold version").unwrap();
    apply(&m, &exe).unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"MZnew version");
    assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"MZold version");
    cleanup(&exe);
    assert!(!old_path(&exe).exists());

    let bad = Manifest {
        sha256: "0".repeat(64),
        ..m
    };
    assert!(apply(&bad, &exe).is_err(), "checksum mismatch is refused");
    assert_eq!(std::fs::read(&exe).unwrap(), b"MZnew version");
}

#[test]
fn dual_manifest_uses_package_for_new_client_and_exe_for_v010_updater() {
    let tmp = tempfile::tempdir().unwrap();
    let standalone = tmp.path().join("luna.exe");
    std::fs::write(&standalone, b"MZ-standalone-0.2.0").unwrap();
    let exe_hash = sha256_file(&standalone).unwrap();
    let (zip, zip_hash) = make_release_zip(
        tmp.path(),
        "luna-0.2.0.zip",
        &[
            ("luna.exe", b"MZ-zip-luna-0.2.0"),
            ("luna-admin.exe", b"MZ-zip-admin-0.2.0"),
            ("luna-launcher.exe", b"MZ-zip-launcher-0.2.0"),
        ],
    );
    let manifest = tmp.path().join("latest.json");
    let json = format!(
        r#"{{"version":"0.2.0","url":"{}","sha256":"{exe_hash}","package_url":"{}","package_sha256":"{zip_hash}"}}"#,
        url_for(&standalone),
        url_for(&zip)
    );
    std::fs::write(&manifest, &json).unwrap();

    // New client reads package_* and swaps all 3 binaries from the zip.
    let parsed = check(&url_for(&manifest), "0.1.0").unwrap().unwrap();
    let inst_new = tmp.path().join("client_new");
    std::fs::create_dir_all(&inst_new).unwrap();
    for n in BINS {
        std::fs::write(inst_new.join(n), b"MZ-old").unwrap();
    }
    apply(&parsed, &inst_new.join("luna.exe")).unwrap();
    assert_eq!(
        std::fs::read(inst_new.join("luna.exe")).unwrap(),
        b"MZ-zip-luna-0.2.0"
    );
    assert_eq!(
        std::fs::read(inst_new.join("luna-admin.exe")).unwrap(),
        b"MZ-zip-admin-0.2.0"
    );
    assert_eq!(
        std::fs::read(inst_new.join("luna-launcher.exe")).unwrap(),
        b"MZ-zip-launcher-0.2.0"
    );

    // Exact simulation of the v0.1.0 updater: reads only version/url/sha256 and writes `luna.exe`.
    let old_url = field(&json, "url").unwrap();
    let old_sha = field(&json, "sha256").unwrap().to_ascii_lowercase();
    let inst_old = tmp.path().join("client_v010");
    std::fs::create_dir_all(&inst_old).unwrap();
    let old_exe = inst_old.join("luna.exe");
    std::fs::write(&old_exe, b"MZ-v010").unwrap();
    let old_new = old_exe.with_extension("new");
    download(&old_url, &old_new).unwrap();
    assert_eq!(sha256_file(&old_new).as_deref(), Some(old_sha.as_str()));
    std::fs::rename(&old_exe, old_path(&old_exe)).unwrap();
    std::fs::rename(&old_new, &old_exe).unwrap();
    let got = std::fs::read(&old_exe).unwrap();
    assert!(got.starts_with(b"MZ"), "legacy client must receive PE exe");
    assert!(
        !got.starts_with(b"PK"),
        "legacy client must not receive zip"
    );
    assert_eq!(got, b"MZ-standalone-0.2.0");
}

#[test]
fn repair_helpers_adds_missing_helpers_matching_current_version_via_swap_batch() {
    let tmp = tempfile::tempdir().unwrap();
    let (zip, zip_hash) = make_release_zip(
        tmp.path(),
        "luna-0.2.0.zip",
        &[
            ("luna.exe", b"MZ-zip-luna-0.2.0"),
            ("luna-admin.exe", b"MZ-zip-admin-0.2.0"),
            ("luna-launcher.exe", b"MZ-zip-launcher-0.2.0"),
        ],
    );
    let standalone = tmp.path().join("luna.exe");
    std::fs::write(&standalone, b"MZ-standalone-0.2.0").unwrap();
    let exe_hash = sha256_file(&standalone).unwrap();
    let manifest = tmp.path().join("latest.json");
    std::fs::write(
        &manifest,
        format!(
            r#"{{"version":"0.2.0","url":"{}","sha256":"{exe_hash}","package_url":"{}","package_sha256":"{zip_hash}"}}"#,
            url_for(&standalone),
            url_for(&zip)
        ),
    )
    .unwrap();

    // Simulate upgraded v0.1.0 -> v0.2.0 install dir containing only luna.exe.
    let inst = tmp.path().join("upgraded");
    std::fs::create_dir_all(&inst).unwrap();
    let exe = inst.join("luna.exe");
    std::fs::write(&exe, b"MZ-installed-0.2.0").unwrap();
    assert_eq!(missing_helpers(&exe), HELPERS.to_vec());

    // Mismatched version must be rejected cleanly.
    assert!(repair_helpers(&url_for(&manifest), "0.3.0", &exe).is_err());
    assert_eq!(missing_helpers(&exe), HELPERS.to_vec());

    let added = repair_helpers(&url_for(&manifest), "0.2.0", &exe).unwrap();
    assert_eq!(added, HELPERS.to_vec());
    assert!(missing_helpers(&exe).is_empty());
    assert_eq!(std::fs::read(&exe).unwrap(), b"MZ-installed-0.2.0");
    assert_eq!(
        std::fs::read(inst.join("luna-admin.exe")).unwrap(),
        b"MZ-zip-admin-0.2.0"
    );
    assert_eq!(
        std::fs::read(inst.join("luna-launcher.exe")).unwrap(),
        b"MZ-zip-launcher-0.2.0"
    );
    assert!(!old_path(&exe).exists());
}

#[test]
fn zip_update_rolls_back_all_binaries_when_swap_fails_midway() {
    let tmp = tempfile::tempdir().unwrap();
    let (zip, hash) = make_release_zip(
        tmp.path(),
        "luna-0.3.0.zip",
        &[
            ("luna.exe", b"MZ-new-luna"),
            ("luna-admin.exe", b"MZ-new-admin"),
            ("luna-launcher.exe", b"MZ-new-launcher"),
        ],
    );
    let inst = tmp.path().join("install");
    std::fs::create_dir_all(&inst).unwrap();
    std::fs::write(inst.join("luna.exe"), b"old-luna").unwrap();
    std::fs::write(inst.join("luna-admin.exe"), b"old-admin").unwrap();
    std::fs::write(inst.join("luna-launcher.exe"), b"old-launcher").unwrap();

    // Hold an unshared lock on luna-admin.exe so Pass 1 fails after renaming luna.exe.
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(inst.join("luna-admin.exe"))
        .unwrap();
    let m = Manifest {
        version: "0.3.0".to_owned(),
        url: "https://unused.example/luna.exe".to_owned(),
        sha256: "0".repeat(64),
        package_url: Some(url_for(&zip)),
        package_sha256: Some(hash),
    };
    let err = apply(&m, &inst.join("luna.exe")).unwrap_err();
    drop(lock);
    assert!(matches!(err, CoreError::AccessDenied(_)));
    assert_eq!(std::fs::read(inst.join("luna.exe")).unwrap(), b"old-luna");
    assert_eq!(
        std::fs::read(inst.join("luna-admin.exe")).unwrap(),
        b"old-admin"
    );
    assert_eq!(
        std::fs::read(inst.join("luna-launcher.exe")).unwrap(),
        b"old-launcher"
    );
    assert!(!old_path(&inst.join("luna.exe")).exists());

    // Direct Pass 2 failure: staged luna-admin.exe is missing, so placed luna.exe is rolled back.
    let stage = tmp.path().join("stage_partial");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("luna.exe"), b"new-luna").unwrap();
    std::fs::write(stage.join("luna-launcher.exe"), b"new-launcher").unwrap();
    assert!(swap_batch(&inst, &stage, &BINS).is_err());
    assert_eq!(std::fs::read(inst.join("luna.exe")).unwrap(), b"old-luna");
    assert_eq!(
        std::fs::read(inst.join("luna-admin.exe")).unwrap(),
        b"old-admin"
    );
    assert_eq!(
        std::fs::read(inst.join("luna-launcher.exe")).unwrap(),
        b"old-launcher"
    );
    for name in BINS {
        assert!(!old_path(&inst.join(name)).exists());
    }
}

#[test]
fn zip_update_rejects_archive_missing_helper_binary() {
    let tmp = tempfile::tempdir().unwrap();
    let (zip, hash) = make_release_zip(tmp.path(), "incomplete.zip", &[("luna.exe", b"new-luna")]);
    let inst = tmp.path().join("install");
    std::fs::create_dir_all(&inst).unwrap();
    std::fs::write(inst.join("luna.exe"), b"old-luna").unwrap();
    let m = Manifest {
        version: "0.4.0".to_owned(),
        url: "https://unused.example/luna.exe".to_owned(),
        sha256: "0".repeat(64),
        package_url: Some(url_for(&zip)),
        package_sha256: Some(hash),
    };
    assert!(apply(&m, &inst.join("luna.exe")).is_err());
    assert_eq!(std::fs::read(inst.join("luna.exe")).unwrap(), b"old-luna");
}
