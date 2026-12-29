//! The secret operation allowlist: an unlisted operation is refused before the
//! backend runs, each inventoried operation still works, and references outside
//! an operation's slot family are refused.

use std::sync::Mutex;

use hutch_daemon::provider::{
    CredentialStore, SecretAction, SecretReply, SecretRequest, allowlist_operations,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Call {
    operation: &'static str,
    action: SecretAction,
    reference: String,
    secret: Option<String>,
}

#[derive(Default)]
struct RecordingStore {
    calls: Mutex<Vec<Call>>,
}

impl RecordingStore {
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().expect("calls").clone()
    }

    fn clear(&self) {
        self.calls.lock().expect("calls").clear();
    }

    fn last(&self) -> Call {
        self.calls().into_iter().last().expect("one backend call")
    }

    fn assert_called(&self, operation: &str, action: SecretAction, reference: &str) {
        let call = self.last();
        assert_eq!(call.operation, operation);
        assert_eq!(call.action, action);
        assert_eq!(call.reference, reference);
    }
}

impl CredentialStore for RecordingStore {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let reference = request.reference().to_string();
        let secret = request.secret().map(str::to_string);
        self.calls.lock().expect("calls").push(Call {
            operation: request.operation(),
            action: request.action(),
            reference: reference.clone(),
            secret,
        });
        Ok(match request.action() {
            SecretAction::Resolve => SecretReply::Value(format!("value:{reference}")),
            SecretAction::Store => SecretReply::Stored,
            SecretAction::Remove => SecretReply::Removed(true),
            SecretAction::Present => SecretReply::Present(true),
        })
    }
}

#[test]
fn allowlist_is_the_named_inventory_only() {
    assert_eq!(
        allowlist_operations(),
        vec![
            "provider_key.resolve",
            "provider_key.store",
            "provider_key.remove",
            "provider_key.present",
            "plan_key.resolve",
            "plan_key.store",
            "plan_key.remove",
            "chatgpt_tokens.resolve",
            "chatgpt_tokens.store",
            "chatgpt_tokens.remove",
            "fcm_credential.resolve",
            "channel_credential.resolve",
            "channel_credential.remove",
            "platform_tokens.resolve",
            "platform_tokens.store",
            "platform_tokens.remove",
            "platform_tokens.present",
            "videogen_key.resolve",
            "videogen_key.store",
            "videogen_key.remove",
            "videogen_key.present",
            "mcp_credential.resolve",
            "mcp_credential.store",
            "mcp_credential.remove",
            "mcp_credential.present",
            "publisher_key.resolve",
            "publisher_key.store",
            "publisher_key.present",
            "mail_credential.resolve",
            "mail_credential.store",
            "mail_credential.remove",
            "mail_credential.present",
        ]
    );
}

#[test]
fn videogen_key_operations_round_trip_and_refuse_unknown_slots() {
    let store = RecordingStore::default();
    let reference = "keychain:hutch/videogen/xai";
    store
        .videogen_key_store(reference, "xai-secret-key")
        .expect("store");
    store.assert_called("videogen_key.store", SecretAction::Store, reference);
    assert_eq!(
        store.videogen_key_resolve(reference).expect("resolve"),
        format!("value:{reference}")
    );
    store.assert_called("videogen_key.resolve", SecretAction::Resolve, reference);
    assert!(store.videogen_key_present(reference).expect("present"));
    store.assert_called("videogen_key.present", SecretAction::Present, reference);
    assert!(store.videogen_key_remove(reference).expect("remove"));
    store.assert_called("videogen_key.remove", SecretAction::Remove, reference);
    assert!(
        store
            .videogen_key_resolve("keychain:hutch/videogen/other")
            .is_err()
    );
    assert!(store.videogen_key_resolve("env:XAI_API_KEY").is_ok());
    assert!(
        store
            .provider_key_resolve("keychain:hutch/videogen/xai")
            .is_err()
    );
}

#[test]
fn platform_token_operations_round_trip_through_the_named_methods() {
    let store = RecordingStore::default();
    let reference = "keychain:hutch/youtube/acct_yt_1";
    store
        .platform_tokens_store(reference, "token-json")
        .expect("store");
    store.assert_called("platform_tokens.store", SecretAction::Store, reference);
    assert_eq!(
        store.platform_tokens_resolve(reference).expect("resolve"),
        format!("value:{reference}")
    );
    store.assert_called("platform_tokens.resolve", SecretAction::Resolve, reference);
    assert!(store.platform_tokens_present(reference).expect("present"));
    store.assert_called("platform_tokens.present", SecretAction::Present, reference);
    assert!(store.platform_tokens_remove(reference).expect("remove"));
    store.assert_called("platform_tokens.remove", SecretAction::Remove, reference);
}

#[test]
fn unlisted_operations_are_refused_before_the_backend_runs() {
    let store = RecordingStore::default();
    for operation in [
        "keychain.export",
        "vault.unlock",
        "provider_key.delete",
        "secrets.list",
        "provider_key.resolve.all",
        "",
    ] {
        let error = store
            .invoke(operation, "keychain:hutch/openrouter", None)
            .expect_err("refused");
        assert!(
            error.contains("is not on the allowlist"),
            "{operation}: {error}"
        );
    }
    assert!(
        store.calls().is_empty(),
        "refusal must not reach the backend"
    );
}

#[test]
fn provider_operations_still_work() {
    let store = RecordingStore::default();

    assert_eq!(
        store
            .provider_key_resolve("keychain:hutch/openrouter")
            .expect("resolve"),
        "value:keychain:hutch/openrouter"
    );
    store.assert_called(
        "provider_key.resolve",
        SecretAction::Resolve,
        "keychain:hutch/openrouter",
    );

    store.clear();
    store
        .provider_key_store("keychain:hutch/openrouter/bot-a", "sk-bot-a")
        .expect("store");
    let call = store.last();
    assert_eq!(call.operation, "provider_key.store");
    assert_eq!(call.secret.as_deref(), Some("sk-bot-a"));

    store.clear();
    assert!(
        store
            .provider_key_remove("keychain:hutch/openrouter")
            .expect("remove")
    );
    store.assert_called(
        "provider_key.remove",
        SecretAction::Remove,
        "keychain:hutch/openrouter",
    );

    store.clear();
    assert!(
        store
            .provider_key_present("env:OPENROUTER_TEST")
            .expect("present")
    );
    store.assert_called(
        "provider_key.present",
        SecretAction::Present,
        "env:OPENROUTER_TEST",
    );
}

#[test]
fn plan_operations_still_work() {
    let store = RecordingStore::default();
    for provider in ["opencode-go", "commandcode"] {
        let reference = format!("keychain:hutch/{provider}");
        store.clear();
        assert_eq!(
            store.plan_key_resolve(&reference).expect("plan resolve"),
            format!("value:{reference}")
        );
        store.assert_called("plan_key.resolve", SecretAction::Resolve, &reference);

        store.clear();
        store
            .plan_key_store(&reference, "plan-key")
            .expect("plan store");
        store.assert_called("plan_key.store", SecretAction::Store, &reference);

        store.clear();
        assert!(store.plan_key_remove(&reference).expect("plan remove"));
        store.assert_called("plan_key.remove", SecretAction::Remove, &reference);
    }
}

#[test]
fn subscription_and_fcm_operations_still_work() {
    let store = RecordingStore::default();

    assert_eq!(
        store
            .chatgpt_tokens_resolve("keychain:hutch/chatgpt")
            .expect("tokens resolve"),
        "value:keychain:hutch/chatgpt"
    );
    store.assert_called(
        "chatgpt_tokens.resolve",
        SecretAction::Resolve,
        "keychain:hutch/chatgpt",
    );

    store.clear();
    store
        .chatgpt_tokens_store("keychain:hutch/chatgpt", "{\"token\":\"x\"}")
        .expect("tokens store");
    store.assert_called(
        "chatgpt_tokens.store",
        SecretAction::Store,
        "keychain:hutch/chatgpt",
    );

    store.clear();
    assert!(
        store
            .chatgpt_tokens_remove("keychain:hutch/chatgpt")
            .expect("tokens remove")
    );
    store.assert_called(
        "chatgpt_tokens.remove",
        SecretAction::Remove,
        "keychain:hutch/chatgpt",
    );

    for reference in ["env:HUTCH_FCM_SERVICE_ACCOUNT", "keychain:hutch/fcm"] {
        store.clear();
        assert_eq!(
            store.fcm_credential_resolve(reference).expect("fcm"),
            format!("value:{reference}")
        );
        store.assert_called("fcm_credential.resolve", SecretAction::Resolve, reference);
    }
}

#[test]
fn channel_operations_still_work() {
    let store = RecordingStore::default();

    for reference in [
        "keychain:hutch/telegram/bot-token",
        "keychain:hutch/email/password",
        "env:TELEGRAM_TOKEN",
    ] {
        store.clear();
        assert_eq!(
            store
                .channel_credential_resolve(reference)
                .expect("channel resolve"),
            format!("value:{reference}")
        );
        store.assert_called(
            "channel_credential.resolve",
            SecretAction::Resolve,
            reference,
        );
    }

    store.clear();
    assert!(
        store
            .channel_credential_remove("keychain:hutch/telegram/bot-token")
            .expect("channel remove")
    );
    store.assert_called(
        "channel_credential.remove",
        SecretAction::Remove,
        "keychain:hutch/telegram/bot-token",
    );
}

#[test]
fn references_outside_the_operation_family_are_refused() {
    let store = RecordingStore::default();
    let cases = [
        ("provider_key.resolve", "keychain:login/keyring", None),
        ("provider_key.resolve", "keychain:hutch/chatgpt", None),
        (
            "provider_key.resolve",
            "keychain:hutch/openrouter/extra/bot",
            None,
        ),
        ("provider_key.resolve", "keychain:hutch/", None),
        ("provider_key.resolve", "plain-reference", None),
        ("provider_key.resolve", "env:", None),
        ("provider_key.resolve", "env:PATH/../HOME", None),
        ("plan_key.resolve", "keychain:hutch/anthropic", None),
        ("plan_key.resolve", "keychain:hutch/opencode-go/bot", None),
        ("plan_key.resolve", "env:OPENCODE_GO", None),
        ("chatgpt_tokens.resolve", "keychain:hutch/openrouter", None),
        ("chatgpt_tokens.resolve", "env:CHATGPT_TOKENS", None),
        ("fcm_credential.resolve", "keychain:hutch/openrouter", None),
        ("fcm_credential.resolve", "keychain:hutch/fcm/bot", None),
        (
            "channel_credential.resolve",
            "keychain:hutch/slack/token",
            None,
        ),
        ("channel_credential.remove", "env:../BAD", None),
        ("provider_key.store", "keychain:hutch/openrouter", None),
        ("provider_key.store", "keychain:hutch/openrouter", Some("")),
        (
            "provider_key.resolve",
            "keychain:hutch/openrouter",
            Some("secret"),
        ),
        (
            "plan_key.remove",
            "keychain:hutch/commandcode",
            Some("secret"),
        ),
    ];
    for (operation, reference, secret) in cases {
        let error = store
            .invoke(operation, reference, secret)
            .expect_err("refused");
        assert!(!error.is_empty(), "{operation} {reference}");
    }
    assert!(
        store.calls().is_empty(),
        "refusals must not reach the backend"
    );
}

#[test]
fn debug_output_never_prints_a_secret() {
    let request = SecretRequest::new(
        "provider_key.store",
        "keychain:hutch/openrouter",
        Some("sk-super-secret-marker"),
    )
    .expect("valid request");
    let debug = format!("{request:?}");
    assert!(!debug.contains("sk-super-secret-marker"), "{debug}");
    assert!(debug.contains("<redacted>"), "{debug}");
}
