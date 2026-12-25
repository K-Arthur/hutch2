use hutch_daemon::provider::SecretRequest;

#[test]
fn platform_token_slots_are_keychain_account_slots_only() {
    assert!(
        SecretRequest::new(
            "platform_tokens.store",
            "keychain:hutch/youtube/acct_yt_1",
            Some("token-json")
        )
        .is_ok()
    );
    assert!(SecretRequest::new("platform_tokens.resolve", "env:YOUTUBE_TOKEN", None).is_err());
    assert!(SecretRequest::new("platform_tokens.resolve", "keychain:hutch/youtube", None).is_err());
    assert!(
        SecretRequest::new(
            "platform_tokens.resolve",
            "keychain:hutch/unknown/acct_1",
            None
        )
        .is_err()
    );
    assert!(
        SecretRequest::new(
            "platform_tokens.present",
            "keychain:hutch/tiktok/acct-tt-1",
            None
        )
        .is_ok()
    );
}
