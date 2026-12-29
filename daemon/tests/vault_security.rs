mod vault_support;

use hutch_daemon::vault::{Principal, SecretKind};
use vault_support::{bot_input, grants, input, open, scratch};

const SECRET_MARKER: &str = "sk-secret-marker-51c9";

#[test]
fn bots_resolve_only_their_own_or_shared_records_with_a_live_capability() {
    let dir = scratch("bot-caps");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            bot_input("alpha", "alpha-key", SECRET_MARKER),
        )
        .expect("create");
    let alpha = Principal::Bot("alpha".to_string());
    let beta = Principal::Bot("beta".to_string());
    let reference = "vault:bot/alpha/alpha-key";
    let denied = vault
        .resolve_value(&alpha, reference, None, "test")
        .expect_err("no capability");
    assert_eq!(denied.code(), "vault_access_denied");
    let wrong = vault
        .mint_capability(beta.clone(), &[reference.to_string()], 60, Some("beta"))
        .expect("mint");
    assert!(!vault.capability_allows(&wrong.id, &alpha, reference));
    let cross = vault
        .resolve_value(&beta, reference, Some(&wrong.id), "test")
        .expect_err("cross-bot capability");
    assert_eq!(cross.code(), "vault_access_denied");
    let capability = vault
        .mint_capability(alpha.clone(), &[reference.to_string()], 60, Some("run"))
        .expect("mint alpha");
    assert_eq!(
        vault
            .resolve_value(&alpha, reference, Some(&capability.id), "test")
            .expect("resolve"),
        SECRET_MARKER
    );
    assert!(vault.revoke_capability(&capability.id));
    let after_revoke = vault
        .resolve_value(&alpha, reference, Some(&capability.id), "test")
        .expect_err("revoked");
    assert_eq!(after_revoke.code(), "vault_access_denied");
    vault
        .update(
            &Principal::User,
            "alpha-key",
            grants(vec![hutch_daemon::vault::Grant::Bot("beta".to_string())]),
        )
        .expect("grant beta");
    let beta_cap = vault
        .mint_capability(beta.clone(), &[reference.to_string()], 60, None)
        .expect("mint beta");
    assert_eq!(
        vault
            .resolve_value(&beta, reference, Some(&beta_cap.id), "test")
            .expect("shared resolve"),
        SECRET_MARKER
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_run_capabilities_are_run_scoped_and_revocable() {
    let dir = scratch("agent-caps");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            bot_input("alpha", "agent-key", "agent-secret"),
        )
        .expect("create");
    let run_one = Principal::Agent {
        run_id: "run-1".to_string(),
        bot_id: "alpha".to_string(),
    };
    let run_two = Principal::Agent {
        run_id: "run-2".to_string(),
        bot_id: "alpha".to_string(),
    };
    let reference = "vault:bot/alpha/agent-key";
    let cap = vault
        .mint_capability(run_one.clone(), &[reference.to_string()], 60, Some("run-1"))
        .expect("mint");
    assert_eq!(
        vault
            .resolve_value(&run_one, reference, Some(&cap.id), "tool")
            .expect("resolve"),
        "agent-secret"
    );
    let wrong_run = vault
        .resolve_value(&run_two, reference, Some(&cap.id), "tool")
        .expect_err("capability bound to another run");
    assert_eq!(wrong_run.code(), "vault_access_denied");
    assert_eq!(vault.revoke_run_capabilities("run-1"), 1);
    let revoked = vault
        .resolve_value(&run_one, reference, Some(&cap.id), "tool")
        .expect_err("run capability revoked");
    assert_eq!(revoked.code(), "vault_access_denied");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn capability_ttl_bounds_and_expiry_are_enforced() {
    let dir = scratch("cap-ttl");
    let vault = open(&dir);
    vault
        .create(&Principal::User, bot_input("alpha", "key", "value"))
        .expect("create");
    let alpha = Principal::Bot("alpha".to_string());
    let reference = "vault:bot/alpha/key";
    assert!(
        vault
            .mint_capability(alpha.clone(), &[reference.to_string()], 0, None)
            .is_err()
    );
    assert!(vault.mint_capability(alpha.clone(), &[], 60, None).is_err());
    let short = vault
        .mint_capability(alpha.clone(), &[reference.to_string()], 1, None)
        .expect("short");
    std::thread::sleep(std::time::Duration::from_millis(1_150));
    let expired = vault
        .resolve_value(&alpha, reference, Some(&short.id), "test")
        .expect_err("expired capability");
    assert_eq!(expired.code(), "vault_access_denied");
    assert!(
        vault
            .mint_capability(Principal::User, &[reference.to_string()], 60, None)
            .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn service_operations_bind_kind_owner_and_presence() {
    let dir = scratch("service");
    let vault = open(&dir);
    vault
        .create(
            &Principal::User,
            input("openai", SecretKind::ProviderKey, "provider-secret"),
        )
        .expect("create");
    let resolved = vault
        .resolve_service(
            "provider",
            "provider_key",
            "vault:user/openai",
            "provider_key.resolve",
        )
        .expect("service resolve");
    assert_eq!(resolved, "provider-secret");
    assert!(
        vault
            .credential_present("provider", "provider_key", "vault:user/openai")
            .expect("present")
    );
    let kind_mismatch = vault
        .resolve_service("mcp", "mcp_credential", "vault:user/openai", "mcp")
        .expect_err("kind mismatch");
    assert_eq!(kind_mismatch.code(), "vault_access_denied");
    let unknown_family = vault
        .resolve_service("provider", "nope", "vault:user/openai", "x")
        .expect_err("unknown family");
    assert_eq!(unknown_family.code(), "vault_invalid_request");
    vault
        .credential_store("mcp", "mcp_credential", "vault:user/github", "mcp-token")
        .expect("credential store");
    assert_eq!(
        vault
            .resolve_service("mcp", "mcp_credential", "vault:user/github", "x")
            .expect("mcp resolve"),
        "mcp-token"
    );
    let wrong_owner = vault
        .credential_store("mcp", "mcp_credential", "vault:bot/alpha/github", "other")
        .expect_err("owner mismatch");
    assert_eq!(wrong_owner.code(), "vault_access_denied");
    assert!(
        vault
            .credential_remove("mcp", "mcp_credential", "vault:user/github")
            .expect("remove")
    );
    assert!(
        !vault
            .credential_present("mcp", "mcp_credential", "vault:user/github")
            .expect("gone")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
