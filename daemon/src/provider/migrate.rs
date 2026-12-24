//! On-disk contract schema migration for router and provider configuration.
//!
//! C4 moved `contract_version` from 1.0.0 to 1.1.0 without changing the router
//! or provider record shape older builds wrote. Loading any supported legacy
//! version upgrades only that version marker in place, preserves every user
//! field, and is idempotent: a second load sees the current version and does
//! not rewrite the file. Unknown or missing versions stay explicit errors.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::json::Json;
use crate::versions::{C4_CONTRACT_VERSION, C4_LEGACY_CONTRACT_VERSIONS};

use super::types::CONTRACT_VERSION;

static MIGRATION_LOCK: Mutex<()> = Mutex::new(());

/// Serialize migration writes within one process so concurrent loads cannot
/// race on the atomic temporary file.
pub(super) fn lock() -> MutexGuard<'static, ()> {
    MIGRATION_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Say once per file that an upgraded config could not be saved.
pub(super) fn warn_unwritten(path: &Path, error: &str) {
    static WARNED: std::sync::OnceLock<Mutex<std::collections::HashSet<PathBuf>>> =
        std::sync::OnceLock::new();
    let seen = WARNED.get_or_init(|| Mutex::new(std::collections::HashSet::new()));
    let first = seen
        .lock()
        .map(|mut seen| seen.insert(path.to_path_buf()))
        .unwrap_or(true);
    if first {
        eprintln!(
            "hutch-daemon: could not save the upgraded {} ({error}); using the upgraded copy in memory",
            path.display()
        );
    }
}

/// All contract versions accepted on read, legacy first and current last.
pub(super) fn supported_contract_versions() -> Vec<&'static str> {
    let mut versions = C4_LEGACY_CONTRACT_VERSIONS.to_vec();
    versions.push(C4_CONTRACT_VERSION);
    versions
}

fn unsupported_version(version: &str, context: &str) -> String {
    format!(
        "{context}: contract_version {version} is not supported (expected {})",
        supported_contract_versions().join(" or ")
    )
}

/// Reports whether a version is current or a supported legacy version.
pub(super) fn is_supported(version: &str) -> bool {
    version == C4_CONTRACT_VERSION || C4_LEGACY_CONTRACT_VERSIONS.contains(&version)
}

/// Normalizes a supported version to the current write version. Unknown
/// versions are rejected, never silently rewritten.
pub(super) fn normalize_contract_version(version: &str, context: &str) -> Result<String, String> {
    if is_supported(version) {
        Ok(C4_CONTRACT_VERSION.to_string())
    } else {
        Err(unsupported_version(version, context))
    }
}

/// Reports whether a parsed document already carries the current version, or
/// upgrades a known legacy version marker.
pub(super) fn upgrade_contract_version(value: &mut Json, context: &str) -> Result<bool, String> {
    let version = value
        .get("contract_version")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{context}: contract_version must be a string"))?
        .to_string();
    let next = normalize_contract_version(&version, context)?;
    if next == version {
        return Ok(false);
    }
    let Json::Object(entries) = value else {
        return Err(format!("{context} must be an object"));
    };
    if let Some((_, marker)) = entries
        .iter_mut()
        .find(|(name, _)| name == "contract_version")
    {
        *marker = Json::string(next);
    }
    Ok(true)
}

pub(super) fn is_current(value: &Json) -> bool {
    value
        .get("contract_version")
        .and_then(Json::as_str)
        .is_some_and(|version| version == CONTRACT_VERSION)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::store_config::{
        load_config, load_provider_file, load_router_config, provider_path, router_path,
        write_provider_record, write_router_config,
    };
    use super::super::{parse_provider_record, parse_router_config};
    use super::*;

    const OLD_PROVIDER: &str = include_str!("../../../contracts/conformance/v1.4-c4.json");

    fn temp_dir(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "hutch-migrate-{name}-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        std::fs::create_dir_all(path.join("providers")).expect("temp dir");
        path
    }

    fn write_old_fixture(dir: &std::path::Path) -> String {
        let c4 = crate::json::parse(OLD_PROVIDER).expect("c4 json");
        let provider = c4.as_array().expect("array")[0].clone();
        let record = parse_provider_record(&provider).expect("old provider");
        std::fs::write(
            dir.join("providers/openrouter.json"),
            format!("{provider}\n"),
        )
        .expect("provider file");
        let router = format!(
            r#"{{"contract_version":"1.0.0","provider_order":["openrouter"],"difficulty_rules":[{{"id":"standard","difficulty":"standard","tier":"balanced","provider":"openrouter","model":"{}","reason":"legacy"}}],"bots":{{"default":{{"sticky":true,"provider":"openrouter","model":"{}"}}}},"pinned_notes":{{}},"context_management":{{"condense_threshold_fraction":0.6}}}}"#,
            record.models[0].id, record.models[0].id
        );
        std::fs::write(router_path(dir), format!("{router}\n")).expect("router file");
        router
    }

    #[test]
    fn old_router_and_provider_migrate_on_load_preserving_user_settings() {
        let dir = temp_dir("legacy");
        let original_router = write_old_fixture(&dir);
        let config = load_config(&dir).expect("legacy config loads");
        assert_eq!(config.router.contract_version, CONTRACT_VERSION);
        assert_eq!(
            config.router.bots["default"].model.as_deref(),
            Some("vendor/cheap")
        );
        let router_text = std::fs::read_to_string(router_path(&dir)).expect("router");
        let router_value = crate::json::parse(&router_text).expect("router json");
        assert_eq!(
            router_value.get("contract_version").and_then(Json::as_str),
            Some(CONTRACT_VERSION)
        );
        assert_eq!(
            router_value
                .get("context_management")
                .and_then(|value| value.get("condense_threshold_fraction"))
                .and_then(Json::as_f64),
            Some(0.6)
        );
        assert!(router_text.contains("provider_order"));
        assert!(router_text.contains("\"default\""));
        assert_ne!(router_text, original_router);
        let provider_text =
            std::fs::read_to_string(provider_path(&dir, "openrouter")).expect("provider");
        let provider_value = crate::json::parse(&provider_text).expect("provider json");
        assert_eq!(
            provider_value
                .get("contract_version")
                .and_then(Json::as_str),
            Some(CONTRACT_VERSION)
        );
        assert_eq!(
            provider_value
                .get("provider")
                .and_then(|provider| provider.get("auth"))
                .and_then(|auth| auth.get("credential_ref"))
                .and_then(Json::as_str),
            Some("env:OPENROUTER_API_KEY")
        );
        let again = load_config(&dir).expect("second load");
        assert_eq!(again.router.contract_version, CONTRACT_VERSION);
        assert_eq!(
            std::fs::read_to_string(router_path(&dir)).expect("router"),
            router_text
        );
    }

    /// After the upgrade the file cannot be saved: a folder sits where the
    /// atomic write wants its temporary file, so creating it fails for every
    /// account, root included. (Permission bits would not stop root, and a test
    /// that relied on them would have to skip itself.) The load must still work
    /// from the upgraded copy in memory and leave the files as they were.
    #[test]
    fn a_config_that_cannot_be_saved_still_loads_from_the_upgraded_copy() {
        let dir = temp_dir("unwritable");
        let original_router = write_old_fixture(&dir);
        let original_provider =
            std::fs::read_to_string(provider_path(&dir, "openrouter")).expect("provider");
        for target in [router_path(&dir), provider_path(&dir, "openrouter")] {
            let temporary = target.with_extension(format!("tmp-{}", std::process::id()));
            std::fs::create_dir(&temporary).expect("a folder where the temporary file goes");
        }
        let config = load_config(&dir).expect("a config that cannot be saved must still load");
        assert_eq!(config.router.contract_version, CONTRACT_VERSION);
        assert_eq!(
            std::fs::read_to_string(router_path(&dir))
                .expect("router")
                .trim_end(),
            original_router,
            "nothing could be written, so the file is as it was"
        );
        assert_eq!(
            std::fs::read_to_string(provider_path(&dir, "openrouter")).expect("provider"),
            original_provider
        );
    }

    #[test]
    fn migrated_router_renders_the_proxy_config_for_the_selected_model() {
        let dir = temp_dir("render");
        write_old_fixture(&dir);
        let rendered = super::super::zeroclaw::render(&dir, "http://127.0.0.1:9999/v1")
            .expect("render")
            .expect("rendered config");
        assert!(rendered.text.contains("model = \"vendor/cheap\""));
        assert!(rendered.text.contains("context_window = 200000"));
        assert!(rendered.text.contains("http://127.0.0.1:9999/v1"));
    }

    #[test]
    fn an_empty_providers_directory_renders_the_seed_instead_of_failing() {
        let dir = temp_dir("empty-providers");
        let rendered =
            super::super::zeroclaw::render(&dir, "http://127.0.0.1:9999/v1").expect("render");
        assert!(
            rendered.is_none(),
            "empty providers must use the seed config"
        );
        let seed = super::super::zeroclaw::render_seed("http://127.0.0.1:9999/v1");
        assert!(seed.text.contains("deepseek/deepseek-v4.1-flash-1017"));
        assert!(seed.text.contains("http://127.0.0.1:9999/v1"));
    }

    #[test]
    fn unknown_contract_version_is_a_clear_error_and_file_untouched() {
        let dir = temp_dir("unknown");
        let text = r#"{"contract_version":"9.9.9","provider_order":[],"difficulty_rules":[],"bots":{},"pinned_notes":{}}"#;
        std::fs::write(router_path(&dir), text).expect("router");
        let error = load_router_config(&dir).expect_err("unknown version");
        assert!(error.contains("9.9.9"), "{error}");
        assert!(error.contains("not supported"), "{error}");
        assert_eq!(
            std::fs::read_to_string(router_path(&dir)).expect("router"),
            text
        );
    }

    #[test]
    fn writers_emit_the_current_contract_version() {
        let dir = temp_dir("writers");
        let old_provider = crate::json::parse(OLD_PROVIDER).expect("c4 json");
        let record =
            parse_provider_record(&old_provider.as_array().expect("array")[0]).expect("record");
        write_provider_record(&dir, &record).expect("write provider");
        let text = std::fs::read_to_string(provider_path(&dir, "openrouter")).expect("provider");
        assert!(
            text.contains(&format!("\"contract_version\":\"{CONTRACT_VERSION}\"")),
            "{text}"
        );
        let old_router = r#"{"contract_version":"1.0.0","provider_order":["openrouter"],"difficulty_rules":[{"id":"standard","difficulty":"standard","tier":"balanced","provider":"openrouter","model":"vendor/cheap","reason":"legacy"}],"bots":{},"pinned_notes":{}}"#;
        let router =
            parse_router_config(&crate::json::parse(old_router).expect("json")).expect("router");
        write_router_config(&dir, &router).expect("write router");
        let written = std::fs::read_to_string(router_path(&dir)).expect("router");
        assert!(
            written.contains(&format!("\"contract_version\":\"{CONTRACT_VERSION}\"")),
            "{written}"
        );
        load_provider_file(&provider_path(&dir, "openrouter")).expect("provider loads");
    }

    /// A migration reads a file, upgrades it and writes it back while holding
    /// the lock. A save that did not take the same lock could land between the
    /// read and the write-back and then be overwritten by the older, upgraded
    /// copy. So a save must wait while a migration holds the lock.
    #[test]
    fn a_save_waits_for_a_migration_in_progress() {
        use std::sync::mpsc;
        use std::time::Duration;

        let dir = temp_dir("save-waits");
        let old_provider = crate::json::parse(OLD_PROVIDER).expect("c4 json");
        let record =
            parse_provider_record(&old_provider.as_array().expect("array")[0]).expect("record");
        let guard = lock();
        let (done, finished) = mpsc::channel();
        let (about_to_save, running) = mpsc::channel();
        let saver = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                about_to_save.send(()).expect("signal");
                write_provider_record(&dir, &record).expect("save");
                let _ = done.send(());
            })
        };
        // Only start the clock once the saver is running, so a thread that has
        // not been scheduled yet cannot look like one blocked on the lock.
        running.recv().expect("the saver started");
        assert_eq!(
            finished.recv_timeout(Duration::from_millis(300)),
            Err(mpsc::RecvTimeoutError::Timeout),
            "the save went ahead (or died) while a migration held the lock"
        );
        assert!(
            !provider_path(&dir, "openrouter").exists(),
            "the file was written under the migration's lock"
        );
        drop(guard);
        finished
            .recv_timeout(Duration::from_secs(10))
            .expect("the save finishes once the migration is done");
        saver.join().expect("saver thread");
        assert!(provider_path(&dir, "openrouter").exists());
    }
}
