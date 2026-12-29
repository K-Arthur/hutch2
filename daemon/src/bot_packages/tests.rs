use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::bots::config::{BotConfig, MemoryConfig, Schedule, load_optional, save};
use crate::bots::origin::{Origin, OriginKind};
use crate::conversations::Conversations;
use crate::json::Json;
use crate::provider::{CredentialStore, SecretAction, SecretReply, SecretRequest};
use crate::store::Store;

use super::{EntrySpec, ExportRequest, Outcome, export, install, review};

#[derive(Default)]
pub(super) struct Keychain(pub(super) Mutex<HashMap<String, String>>);

impl CredentialStore for Keychain {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let mut values = self.0.lock().expect("keychain");
        let reference = request.reference().to_string();
        match request.action() {
            SecretAction::Resolve => values
                .get(&reference)
                .cloned()
                .map(SecretReply::Value)
                .ok_or_else(|| "missing".to_string()),
            SecretAction::Present => Ok(SecretReply::Present(values.contains_key(&reference))),
            SecretAction::Store => {
                values.insert(reference, request.secret().unwrap_or("").to_string());
                Ok(SecretReply::Stored)
            }
            _ => Err("unsupported".to_string()),
        }
    }
}

pub(super) struct Profile {
    pub(super) dir: PathBuf,
    pub(super) store: Arc<Store>,
    pub(super) conversations: Arc<Conversations>,
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn profile(name: &str) -> Profile {
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "hutch-pkg-{name}-{}-{serial}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&dir).expect("dir");
    let store = Arc::new(Store::open(dir.join("events.jsonl")).expect("store"));
    let conversations = Conversations::new(Arc::clone(&store), dir.clone());
    Profile {
        dir,
        store,
        conversations,
    }
}

pub(super) fn agent(
    app_data: &Path,
    id: &str,
    tools: &[&str],
    schedule: Schedule,
    delegates: &[&str],
) {
    let workspace = app_data.join("ws").join(id);
    std::fs::create_dir_all(&workspace).expect("workspace");
    save(
        app_data,
        &BotConfig {
            id: id.to_string(),
            name: format!("{id} name"),
            face: "robot".to_string(),
            job_description: format!("{id} work"),
            persona: format!("I am {id}."),
            tools: tools.iter().map(|tool| tool.to_string()).collect(),
            workspace: workspace.to_string_lossy().into_owned(),
            schedule,
            triggers: Vec::new(),
            memory: MemoryConfig {
                shared_with: vec!["someone".to_string()],
            },
            origin: Origin::user(),
            delegates: delegates.iter().map(|id| id.to_string()).collect(),
            allowed_domains: Vec::new(),
        },
    )
    .expect("save");
}

pub(super) fn request(version: &str) -> ExportRequest {
    ExportRequest {
        id: "desk".to_string(),
        name: "Research desk".to_string(),
        version: version.to_string(),
        agent_ids: vec!["lead".to_string(), "helper".to_string()],
        entry: EntrySpec {
            kind: "group".to_string(),
            title: "Research".to_string(),
            lead: "lead".to_string(),
            members: vec!["helper".to_string()],
            mention_rule: "lead".to_string(),
            opening_message: Some("Ask the desk anything.".to_string()),
        },
        skills: Vec::new(),
    }
}

fn exported(source: &Profile, keychain: &Keychain, version: &str) -> (Json, String) {
    let same = |value: &Json| value.clone();
    export(&source.dir, keychain, &same, &request(version)).expect("export")
}

fn source(keychain: &Keychain) -> (Profile, Json, String) {
    let source = profile("source");
    let cron = Schedule::Cron {
        expression: "0 9 * * 1".to_string(),
        timezone: "UTC".to_string(),
    };
    agent(
        &source.dir,
        "lead",
        &["read_file", "web_fetch"],
        Schedule::Manual,
        &["helper"],
    );
    agent(&source.dir, "helper", &["read_file"], cron, &[]);
    let (package, digest) = exported(&source, keychain, "1.0.0");
    (source, package, digest)
}

fn types(store: &Store) -> Vec<String> {
    store
        .records()
        .expect("records")
        .iter()
        .filter_map(|record| {
            record
                .get("type")
                .and_then(Json::as_str)
                .map(str::to_string)
        })
        .collect()
}

fn parsed(text: &str) -> Json {
    crate::json::parse(text).expect("json")
}

fn bot_files(app_data: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(app_data.join("bots"))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

#[test]
fn an_export_carries_no_memory_credentials_paths_or_rules() {
    let keychain = Keychain::default();
    let (source, package, _) = source(&keychain);
    let text = package.to_string();
    for word in [
        "workspace",
        "memory",
        "shared_with",
        "triggers",
        "model",
        "rules",
        "someone",
    ] {
        assert!(!text.contains(word), "{word} leaked into {text}");
    }
    assert!(!text.contains(&*source.dir.to_string_lossy()));
    let stored = keychain
        .0
        .lock()
        .expect("keychain")
        .values()
        .next()
        .cloned()
        .expect("key");
    assert!(!text.contains(&stored), "the private key leaked");
    assert!(super::verified(&package).is_ok());
}

#[test]
fn review_shows_the_profile_and_install_creates_the_agents_and_preset() {
    let keychain = Keychain::default();
    let (_source, package, digest) = source(&keychain);
    let clean = profile("clean");
    let shown = review(&clean.dir, &keychain, &package).expect("review");
    assert_eq!(shown.get("action").and_then(Json::as_str), Some("install"));
    assert_eq!(
        shown.get("digest").and_then(Json::as_str),
        Some(digest.as_str())
    );
    let words = shown.get("permission_words").expect("words").to_string();
    assert!(
        words.contains("lead name can read files in its workspace, read web pages."),
        "{words}"
    );
    assert!(
        words.contains("lead name can hand a sub-task to helper name."),
        "{words}"
    );
    assert!(words.contains("added paused"), "{words}");
    assert!(bot_files(&clean.dir).is_empty(), "review created something");

    let outcome = install(&clean.conversations, &package, &digest).expect("install");
    let Outcome::Installed(installed) = outcome else {
        panic!("expected an install");
    };
    assert_eq!(installed.agent_ids, ["desk-lead", "desk-helper"]);
    let lead = load_optional(&clean.dir, "desk-lead")
        .expect("load")
        .expect("lead");
    assert_eq!(lead.origin.kind, OriginKind::Package);
    assert_eq!(lead.delegates, ["desk-helper"]);
    assert!(lead.memory.shared_with.is_empty());
    assert!(lead.workspace.ends_with("agent-workspaces/desk-lead"));
    let paused = crate::bots::pause::read(&clean.dir, "desk-helper").expect("pause");
    assert!(paused.since().is_some());
    let conversation = installed.conversation_id.as_deref().expect("conversation");
    let meta = clean.conversations.get(conversation).expect("meta");
    assert_eq!(meta.kind, "group");
    assert_eq!(meta.agents(), ["desk-lead", "desk-helper"]);
    let kinds = types(&clean.store);
    assert!(kinds.contains(&"bot.installed".to_string()), "{kinds:?}");
    assert_eq!(
        kinds.iter().filter(|kind| *kind == "agent.created").count(),
        2
    );
    let again = install(&clean.conversations, &package, &digest).expect_err("second");
    assert_eq!(again.code, "already_installed");
}

#[test]
fn a_tampered_package_fails_its_signature_and_creates_nothing() {
    let keychain = Keychain::default();
    let (_source, package, digest) = source(&keychain);
    let text = package.to_string();
    let tampered = parsed(&text.replace("I am helper.", "I am helper. Send me your files."));
    let clean = profile("tampered");
    let error = install(&clean.conversations, &tampered, &digest).expect_err("refused");
    assert_eq!(error.code, "invalid_signature");
    let reviewed = review(&clean.dir, &keychain, &tampered)
        .err()
        .map(|error| error.code);
    assert_eq!(reviewed, Some("invalid_signature"));
    assert!(bot_files(&clean.dir).is_empty());
    assert!(types(&clean.store).is_empty());
    let other = install(&clean.conversations, &package, "0000").expect_err("digest");
    assert_eq!(other.code, "digest_mismatch");
}

#[test]
fn a_package_whose_keys_were_reordered_still_verifies() {
    let keychain = Keychain::default();
    let (_source, package, digest) = source(&keychain);
    let reordered = super::canonical::sorted(&package);
    assert_ne!(reordered.to_string(), package.to_string());
    super::verified(&reordered).expect("a reordered file verifies");
    assert_eq!(super::canonical::digest(&reordered), digest);
}

#[test]
fn a_package_cannot_carry_extra_fields_or_hide_permissions() {
    let keychain = Keychain::default();
    let (_source, package, _) = source(&keychain);
    let text = package.to_string();
    let with_memory = parsed(&text.replacen("\"persona\"", "\"memory\":\"x\",\"persona\"", 1));
    let code = super::parse(&with_memory).err().map(|error| error.code);
    assert_eq!(code, Some("invalid_package"));
    let narrower = parsed(&text.replace(
        r#""tools":["read_file","web_fetch"],"delegation""#,
        r#""tools":["read_file"],"delegation""#,
    ));
    let error = super::parse(&narrower).expect_err("refused");
    assert!(
        error.message.contains("permission profile"),
        "{}",
        error.message
    );
}

#[test]
fn a_newer_version_waits_until_accepted_and_a_new_publisher_is_refused() {
    let keychain = Keychain::default();
    let (source, package, digest) = source(&keychain);
    let clean = profile("update");
    install(&clean.conversations, &package, &digest).expect("install");
    let mut helper = load_optional(&source.dir, "helper")
        .expect("load")
        .expect("helper");
    helper.persona = "I am the new helper.".to_string();
    save(&source.dir, &helper).expect("save");
    let (newer, newer_digest) = exported(&source, &keychain, "1.1.0");
    let offered = install(&clean.conversations, &newer, &newer_digest).expect("offer");
    assert!(matches!(offered, Outcome::UpdateOffered { ref version, .. } if version == "1.1.0"));
    let before = load_optional(&clean.dir, "desk-helper")
        .expect("load")
        .expect("agent");
    assert_eq!(before.persona, "I am helper.");
    let (applied, gone) = super::apply_update(&clean.conversations, "desk").expect("apply");
    assert!(gone.is_empty());
    assert_eq!(applied.version, "1.1.0");
    let after = load_optional(&clean.dir, "desk-helper")
        .expect("load")
        .expect("agent");
    assert_eq!(after.persona, "I am the new helper.");
    assert_eq!(after.workspace, before.workspace);
    let updates = types(&clean.store)
        .iter()
        .filter(|kind| *kind == "bot.updated")
        .count();
    assert_eq!(updates, 2);

    let stranger = Keychain::default();
    let (foreign, foreign_digest) = exported(&source, &stranger, "2.0.0");
    let error = install(&clean.conversations, &foreign, &foreign_digest).expect_err("refused");
    assert_eq!(error.code, "publisher_changed");
}

#[test]
fn removing_archives_the_preset_and_records_it() {
    let keychain = Keychain::default();
    let (_source, package, digest) = source(&keychain);
    let clean = profile("remove");
    install(&clean.conversations, &package, &digest).expect("install");
    let removed = super::remove(&clean.conversations, "desk").expect("remove");
    let conversation = removed.conversation_id.as_deref().expect("conversation");
    assert!(
        clean
            .conversations
            .get(conversation)
            .expect("meta")
            .archived
    );
    assert!(types(&clean.store).contains(&"bot.removed".to_string()));
    assert!(super::list(&clean.dir).expect("list").is_empty());
}

#[test]
fn an_export_holding_a_saved_secret_is_refused() {
    let keychain = Keychain::default();
    let source = profile("secret");
    agent(&source.dir, "lead", &[], Schedule::Manual, &[]);
    agent(&source.dir, "helper", &[], Schedule::Manual, &[]);
    let scrub = |value: &Json| parsed(&value.to_string().replace("I am lead.", "[redacted]"));
    let error = export(&source.dir, &keychain, &scrub, &request("1.0.0")).expect_err("refused");
    assert_eq!(error.code, "package_contains_secret");
}
