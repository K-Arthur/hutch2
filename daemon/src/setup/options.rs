//! What first-run setup offers, in one list every client reads: the hosted
//! providers an API key connects, the local servers, and the plan
//! subscriptions with the honest state of each. Clients render this list
//! instead of keeping their own copy, so a provider added to the directory
//! shows up everywhere at once.

use crate::json::Json;
use crate::provider::directory::{DIRECTORY, HostedEntry};
use crate::subscription::catalog::{self as plans, Method};

use super::catalog::{self, LOCAL};

/// Why a plan can or cannot be used for first-run setup today.
pub fn plan_setup_note(id: &str, method: Method) -> &'static str {
    match (id, method) {
        (_, Method::Prohibited) => plans::CLAUDE_REASON,
        (_, Method::PlanKey) => {
            "Connect with the plan's API key. Hutch checks the key against the plan, then runs a real test request."
        }
        ("chatgpt", _) => {
            "Sign-in with ChatGPT works, but Hutch cannot run tasks on a ChatGPT plan yet. Use an API key or a local model for setup."
        }
        _ => "Not connectable during setup.",
    }
}

fn hosted_json(entry: &HostedEntry) -> Json {
    let definition = crate::provider::definition::find(entry.id);
    let mut entries = vec![
        ("id", Json::string(entry.id)),
        ("name", Json::string(entry.display_name)),
        ("kind", Json::string(entry.kind.as_str())),
        ("api_base", Json::string(entry.api_base)),
        ("plan", Json::Bool(entry.plan)),
        ("default_model", Json::from(entry.default_model)),
        ("key_ref", Json::string(catalog::key_ref_for(entry.id))),
        ("leaves_machine", Json::Bool(true)),
    ];
    if let Some(definition) = definition {
        entries.push(("group", Json::string(definition.group.as_str())));
        entries.push(("status", Json::string(definition.status.as_str())));
        entries.push(("protocol", Json::string(definition.protocol.as_str())));
        entries.push(("billing", Json::string(definition.billing.as_str())));
        entries.push((
            "auth_routes",
            Json::Array(
                definition
                    .auth_routes
                    .iter()
                    .map(|route| route.to_json())
                    .collect(),
            ),
        ));
    }
    Json::object(entries)
}

fn local_json(profile: &catalog::LocalProfile) -> Json {
    let definition = crate::provider::definition::find(profile.id);
    let mut entries = vec![
        ("id", Json::string(profile.id)),
        ("name", Json::string(profile.display_name)),
        ("kind", Json::string(profile.kind.as_str())),
        ("api_base", Json::string(profile.api_base)),
        ("leaves_machine", Json::Bool(false)),
    ];
    if let Some(definition) = definition {
        entries.push(("group", Json::string(definition.group.as_str())));
        entries.push(("status", Json::string(definition.status.as_str())));
        entries.push(("protocol", Json::string(definition.protocol.as_str())));
    }
    Json::object(entries)
}

fn plan_json(entry: &plans::Entry) -> Json {
    let setup_provider = match entry.method {
        Method::PlanKey => Json::string(entry.id),
        _ => Json::Null,
    };
    Json::object(vec![
        ("id", Json::string(entry.id)),
        ("name", Json::string(entry.display_name)),
        ("method", Json::string(entry.method.as_str())),
        ("plans", Json::string(entry.plans)),
        ("setup_provider", setup_provider),
        ("can_run_tasks", Json::Bool(entry.method == Method::PlanKey)),
        (
            "note",
            Json::string(plan_setup_note(entry.id, entry.method)),
        ),
    ])
}

/// The whole first-run offer as one JSON document.
pub fn setup_options() -> Json {
    let coding =
        crate::provider::matrix::by_group(crate::provider::matrix::IntegrationGroup::CodingRuntime)
            .into_iter()
            .map(|entry| entry.to_json())
            .collect();
    Json::object(vec![
        (
            "hosted",
            Json::Array(DIRECTORY.iter().map(hosted_json).collect()),
        ),
        ("local", Json::Array(LOCAL.iter().map(local_json).collect())),
        (
            "subscriptions",
            Json::Array(plans::entries().iter().map(plan_json).collect()),
        ),
        ("coding_runtimes", Json::Array(coding)),
        (
            "default_workspace",
            Json::string(catalog::default_workspace().display().to_string()),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(value: &Json, key: &str) -> Vec<String> {
        value
            .get(key)
            .and_then(Json::as_array)
            .expect("list")
            .iter()
            .filter_map(|item| item.get("id").and_then(Json::as_str))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn every_directory_provider_is_offered_once() {
        let options = setup_options();
        let hosted = ids(&options, "hosted");
        assert_eq!(hosted.len(), DIRECTORY.len());
        for entry in DIRECTORY.iter() {
            assert!(
                hosted.iter().any(|id| id == entry.id),
                "{} missing",
                entry.id
            );
        }
        let local_ids = ids(&options, "local");
        assert_eq!(
            local_ids,
            vec!["ollama", "lmstudio", "vllm", "sglang", "ds4", "custom"]
        );
        for id in ["claude-cli", "claude-max-proxy", "gemini-cli"] {
            assert!(
                crate::provider::definition::find(id).is_some(),
                "{id} missing from catalog"
            );
        }
    }

    #[test]
    fn plan_entries_say_which_can_run_setup() {
        let options = setup_options();
        let plans = options
            .get("subscriptions")
            .and_then(Json::as_array)
            .expect("plans");
        let find = |id: &str| {
            plans
                .iter()
                .find(|plan| plan.get("id").and_then(Json::as_str) == Some(id))
                .expect(id)
        };
        let go = find("opencode-go");
        assert_eq!(
            go.get("setup_provider").and_then(Json::as_str),
            Some("opencode-go")
        );
        assert_eq!(go.get("can_run_tasks").and_then(Json::as_bool), Some(true));
        let chatgpt = find("chatgpt");
        assert_eq!(chatgpt.get("setup_provider"), Some(&Json::Null));
        assert_eq!(
            chatgpt.get("can_run_tasks").and_then(Json::as_bool),
            Some(false)
        );
        let claude = find("claude");
        assert_eq!(
            claude.get("method").and_then(Json::as_str),
            Some("prohibited")
        );
        assert!(
            claude
                .get("note")
                .and_then(Json::as_str)
                .is_some_and(|note| note.contains("API key"))
        );
        for plan in plans {
            let setup = plan.get("setup_provider").and_then(Json::as_str);
            if let Some(id) = setup {
                assert!(crate::provider::directory::find(id).is_some(), "{id}");
            }
        }
    }

    #[test]
    fn hosted_entries_carry_no_secret_only_a_reference() {
        let options = setup_options();
        for entry in options
            .get("hosted")
            .and_then(Json::as_array)
            .expect("hosted")
        {
            let key_ref = entry.get("key_ref").and_then(Json::as_str).expect("ref");
            assert!(key_ref.starts_with("keychain:"), "{key_ref}");
            assert_eq!(
                entry.get("leaves_machine").and_then(Json::as_bool),
                Some(true)
            );
        }
    }
}
