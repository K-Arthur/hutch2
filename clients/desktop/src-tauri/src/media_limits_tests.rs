use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::write_max_jobs;

fn app_data(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("hutch-media-limits-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("app data");
    dir
}

fn read(dir: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(dir.join("media/config.json")).expect("config"))
        .expect("json")
}

#[test]
fn creates_the_media_config_when_there_is_none() {
    let dir = app_data("create");
    write_max_jobs(&dir, 3).expect("written");
    assert_eq!(read(&dir), json!({ "max_jobs": 3 }));
}

#[test]
fn keeps_every_other_key_in_an_existing_config() {
    let dir = app_data("merge");
    fs::create_dir_all(dir.join("media")).expect("media");
    fs::write(
        dir.join("media/config.json"),
        r#"{"hw":"cpu","queue_limit":8,"max_jobs":1}"#,
    )
    .expect("seed");
    write_max_jobs(&dir, 4).expect("written");
    assert_eq!(
        read(&dir),
        json!({ "hw": "cpu", "queue_limit": 8, "max_jobs": 4 })
    );
}

#[test]
fn a_config_that_cannot_be_read_is_never_overwritten() {
    let dir = app_data("broken");
    fs::create_dir_all(dir.join("media")).expect("media");
    fs::write(dir.join("media/config.json"), "{not json").expect("seed");
    let error = write_max_jobs(&dir, 2).expect_err("refused");
    assert!(error.contains("media config"), "{error}");
    assert_eq!(
        fs::read_to_string(dir.join("media/config.json")).expect("still there"),
        "{not json"
    );
}

#[test]
fn only_one_to_four_is_accepted() {
    let dir = app_data("range");
    for bad in [0, 5, 200] {
        assert!(write_max_jobs(&dir, bad).is_err(), "{bad} must be refused");
    }
    assert!(
        !dir.join("media/config.json").exists(),
        "nothing is written for a refused value"
    );
}
