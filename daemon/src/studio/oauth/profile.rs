//! Per-provider OAuth settings for the loopback sign-in: where to send the
//! user, which scopes to ask for and how each provider wants PKCE encoded.
//! Client credentials are the user's own (bring-your-own app); nothing here
//! is a secret.

use crate::sha256::digest_bytes;
use crate::subscription::encoding::{base64url, percent_encode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pkce {
    /// Instagram's login does not document PKCE.
    Off,
    /// RFC 7636 S256: base64url of the SHA-256 digest.
    Base64Url,
    /// TikTok documents the S256 challenge as the hex SHA-256 digest.
    Hex,
}

pub struct Profile {
    pub platform: &'static str,
    pub label: &'static str,
    pub authorize_url: &'static str,
    pub token_url: &'static str,
    pub client_param: &'static str,
    pub scopes: &'static [&'static str],
    pub scope_separator: &'static str,
    pub pkce: Pkce,
    pub extra: &'static [(&'static str, &'static str)],
}

const YOUTUBE: Profile = Profile {
    platform: "youtube",
    label: "YouTube",
    authorize_url: "https://accounts.google.com/o/oauth2/v2/auth",
    token_url: "https://oauth2.googleapis.com/token",
    client_param: "client_id",
    scopes: &[
        "https://www.googleapis.com/auth/youtube.upload",
        "https://www.googleapis.com/auth/youtube.readonly",
    ],
    scope_separator: " ",
    pkce: Pkce::Base64Url,
    extra: &[("access_type", "offline"), ("prompt", "consent")],
};

const INSTAGRAM: Profile = Profile {
    platform: "instagram",
    label: "Instagram",
    authorize_url: "https://www.instagram.com/oauth/authorize",
    token_url: "https://api.instagram.com/oauth/access_token",
    client_param: "client_id",
    scopes: &[
        "instagram_business_basic",
        "instagram_business_content_publish",
    ],
    scope_separator: ",",
    pkce: Pkce::Off,
    extra: &[],
};

const TIKTOK: Profile = Profile {
    platform: "tiktok",
    label: "TikTok",
    authorize_url: "https://www.tiktok.com/v2/auth/authorize/",
    token_url: "https://open.tiktokapis.com/v2/oauth/token/",
    client_param: "client_key",
    scopes: &["user.info.basic", "video.upload", "video.publish"],
    scope_separator: ",",
    pkce: Pkce::Hex,
    extra: &[],
};

pub fn profile(platform: &str) -> Option<&'static Profile> {
    match platform {
        "youtube" => Some(&YOUTUBE),
        "instagram" => Some(&INSTAGRAM),
        "tiktok" => Some(&TIKTOK),
        _ => None,
    }
}

pub fn supported() -> [&'static str; 3] {
    ["youtube", "instagram", "tiktok"]
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The `code_challenge` for a verifier, or `None` when the provider has no PKCE.
pub fn challenge(pkce: Pkce, verifier: &str) -> Option<String> {
    let digest = digest_bytes(verifier.as_bytes());
    match pkce {
        Pkce::Off => None,
        Pkce::Base64Url => Some(base64url(&digest)),
        Pkce::Hex => Some(hex(&digest)),
    }
}

/// The URL the user opens in a browser to approve access.
pub fn authorize_url(
    profile: &Profile,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: Option<&str>,
) -> String {
    let scope = profile.scopes.join(profile.scope_separator);
    let mut pairs: Vec<(&str, String)> = vec![
        (profile.client_param, client_id.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("response_type", "code".to_string()),
        ("scope", scope),
        ("state", state.to_string()),
    ];
    if let Some(value) = challenge {
        pairs.push(("code_challenge", value.to_string()));
        pairs.push(("code_challenge_method", "S256".to_string()));
    }
    pairs.extend(
        profile
            .extra
            .iter()
            .map(|(key, value)| (*key, (*value).to_string())),
    );
    let query = pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}?{query}", profile.authorize_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_7636_appendix_b_challenge_matches() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge(Pkce::Base64Url, verifier).as_deref(),
            Some("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        );
    }

    #[test]
    fn tiktok_challenge_is_the_hex_digest_and_instagram_has_none() {
        let hex_digest = challenge(Pkce::Hex, "abc").expect("hex");
        assert_eq!(
            hex_digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(challenge(Pkce::Off, "abc"), None);
    }

    #[test]
    fn authorize_urls_use_each_providers_parameter_names() {
        let tiktok = profile("tiktok").expect("tiktok");
        let url = authorize_url(
            tiktok,
            "ck",
            "http://127.0.0.1:9/callback",
            "st",
            Some("ch"),
        );
        assert!(url.starts_with("https://www.tiktok.com/v2/auth/authorize/?client_key=ck&"));
        assert!(url.contains("scope=user.info.basic%2Cvideo.upload%2Cvideo.publish"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A9%2Fcallback"));
        assert!(url.contains("code_challenge=ch&code_challenge_method=S256"));
        let youtube = profile("youtube").expect("youtube");
        let url = authorize_url(
            youtube,
            "id",
            "http://127.0.0.1:9/callback",
            "st",
            Some("ch"),
        );
        assert!(url.contains("access_type=offline&prompt=consent"));
        assert!(url.contains("youtube.upload%20https%3A%2F%2Fwww.googleapis.com"));
        let instagram = profile("instagram").expect("instagram");
        let url = authorize_url(instagram, "id", "http://127.0.0.1:9/callback", "st", None);
        assert!(!url.contains("code_challenge"));
    }

    #[test]
    fn unsupported_platforms_have_no_profile() {
        assert!(profile("x").is_none());
        assert_eq!(supported().len(), 3);
    }
}
