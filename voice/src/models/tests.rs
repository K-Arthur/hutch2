use super::*;

fn temp_root(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("hutch-voice-models-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn catalog_has_pinned_models_with_checksums() {
    let catalog = catalog();
    assert_eq!(catalog.version, 1);
    assert!(catalog.models.len() >= 2);
    for entry in &catalog.models {
        assert_eq!(entry.sha256.len(), 64);
        assert!(entry.bytes > 0);
        assert!(entry.url.starts_with("https://"));
        assert!(!entry.license.is_empty());
    }
    assert!(find_model("missing").is_none());
}

#[test]
fn install_rejects_unknown_and_bad_checksum_and_cleans_artifacts() {
    let root = temp_root("bad");
    let error = install_model(&root, "nope", None, |_| {}).expect_err("unknown");
    assert_eq!(error.code, "voice_model_unknown");

    let entry = find_model("tts-kokoro-int8-multi-lang-v1_1").expect("entry");
    let fake = root.join("fake.tar.bz2");
    fs::write(&fake, b"not the pinned archive").expect("write");
    let error = install_model(&root, &entry.id, Some(&fake), |_| {}).expect_err("checksum");
    assert_eq!(error.code, "voice_model_checksum_failed");
    let tmp = tmp_dir(&root);
    let leftovers: Vec<_> = fs::read_dir(&tmp)
        .map(|entries| entries.flatten().collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
}

#[test]
fn archive_listing_rejects_path_traversal() {
    let root = temp_root("traversal");
    fs::write(root.join("stub"), b"x").expect("stub");
    let archive_path = root.join("evil.tar");
    let status = std::process::Command::new("tar")
        .args(["-cf"])
        .arg(&archive_path)
        .args(["--transform", "s|stub|../escape|", "-C"])
        .arg(&root)
        .arg("stub")
        .output()
        .expect("tar");
    assert!(status.status.success(), "tar failed: {:?}", status);
    let error = archive::list_entries(&archive_path, archive::ArchiveFormat::Tar)
        .expect_err("traversal must be rejected");
    assert!(error.contains("escapes"), "{error}");
}

#[test]
fn archive_extracts_common_root_and_strips_it() {
    let root = temp_root("extract");
    let source = root.join("src");
    fs::create_dir_all(source.join("model-1")).expect("dirs");
    fs::write(source.join("model-1/data.bin"), b"payload").expect("write");
    let archive_path = root.join("model.tar");
    let status = std::process::Command::new("tar")
        .args(["-cf"])
        .arg(&archive_path)
        .args(["-C"])
        .arg(&source)
        .arg("model-1")
        .output()
        .expect("tar");
    assert!(status.status.success());
    let dest = root.join("out");
    fs::create_dir_all(&dest).expect("dest");
    archive::extract(&archive_path, archive::ArchiveFormat::Tar, &dest).expect("extract");
    assert_eq!(fs::read(dest.join("data.bin")).expect("read"), b"payload");
}
