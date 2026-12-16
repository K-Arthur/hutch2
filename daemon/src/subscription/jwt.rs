//! ID token validation: RS256 signature against the provider's published
//! JWKS, then issuer, audience, expiry and nonce, as the provider's sign-in
//! guide requires before any token is trusted.

use crate::json::{self, Json};

use super::encoding::base64url_decode;
use super::rsa::verify_rs256;

const CLOCK_SKEW_SECONDS: i64 = 120;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdClaims {
    pub issuer: String,
    pub subject: String,
    pub email: Option<String>,
    pub expires_at: i64,
}

pub struct Expected<'a> {
    pub issuer: &'a str,
    pub audience: &'a str,
    pub nonce: Option<&'a str>,
    pub now: i64,
}

pub fn validate(token: &str, jwks: &Json, expected: &Expected<'_>) -> Result<IdClaims, String> {
    let (header, payload, signature, signed) = split(token)?;
    let alg = header.get("alg").and_then(Json::as_str);
    if alg != Some("RS256") {
        return Err("ID token is not signed with RS256".to_string());
    }
    let kid = header.get("kid").and_then(Json::as_str);
    let (modulus, exponent) = find_key(jwks, kid)?;
    verify_rs256(&modulus, &exponent, signed.as_bytes(), &signature)
        .map_err(|error| format!("ID token signature rejected: {error}"))?;
    check_claims(&payload, expected)
}

/// Decode the payload without trusting it. Used only to read the identity of
/// a token that was already validated when it was stored.
pub fn unverified_payload(token: &str) -> Result<Json, String> {
    split(token).map(|(_, payload, _, _)| payload)
}

fn split(token: &str) -> Result<(Json, Json, Vec<u8>, String), String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
        return Err("ID token is not a compact JWT".to_string());
    }
    let header = decode_json(parts[0], "header")?;
    let payload = decode_json(parts[1], "payload")?;
    let signature = base64url_decode(parts[2])?;
    Ok((
        header,
        payload,
        signature,
        format!("{}.{}", parts[0], parts[1]),
    ))
}

fn decode_json(part: &str, name: &str) -> Result<Json, String> {
    let bytes = base64url_decode(part).map_err(|error| format!("ID token {name}: {error}"))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("ID token {name} is not UTF-8"))?;
    let value = json::parse(&text).map_err(|error| format!("ID token {name}: {error}"))?;
    if value.as_object().is_none() {
        return Err(format!("ID token {name} is not an object"));
    }
    Ok(value)
}

fn find_key(jwks: &Json, kid: Option<&str>) -> Result<(Vec<u8>, Vec<u8>), String> {
    let keys = jwks
        .get("keys")
        .and_then(Json::as_array)
        .ok_or_else(|| "the provider's JWKS has no keys".to_string())?;
    let candidates: Vec<&Json> = keys
        .iter()
        .filter(|key| key.get("kty").and_then(Json::as_str) == Some("RSA"))
        .filter(|key| {
            key.get("use")
                .and_then(Json::as_str)
                .is_none_or(|value| value == "sig")
        })
        .filter(|key| match kid {
            Some(kid) => key.get("kid").and_then(Json::as_str) == Some(kid),
            None => true,
        })
        .collect();
    let key = match candidates.as_slice() {
        [key] => *key,
        [] => return Err("no published signing key matches the ID token".to_string()),
        _ => return Err("the ID token names no key and several are published".to_string()),
    };
    let field = |name: &str| {
        key.get(name)
            .and_then(Json::as_str)
            .ok_or_else(|| format!("signing key has no {name}"))
            .and_then(base64url_decode)
    };
    Ok((field("n")?, field("e")?))
}

fn check_claims(payload: &Json, expected: &Expected<'_>) -> Result<IdClaims, String> {
    let text = |name: &str| payload.get(name).and_then(Json::as_str);
    let issuer = text("iss").ok_or("ID token has no issuer")?;
    if issuer != expected.issuer {
        return Err(format!(
            "ID token issuer {issuer} is not {}",
            expected.issuer
        ));
    }
    if !audience_matches(payload.get("aud"), expected.audience) {
        return Err("ID token audience is not this sign-in's client".to_string());
    }
    let expires_at = payload
        .get("exp")
        .and_then(Json::as_i64)
        .ok_or("ID token has no expiry")?;
    if expires_at + CLOCK_SKEW_SECONDS < expected.now {
        return Err("ID token has expired".to_string());
    }
    if let Some(nonce) = expected.nonce
        && text("nonce") != Some(nonce)
    {
        return Err("ID token nonce does not match this sign-in".to_string());
    }
    let subject = text("sub")
        .filter(|value| !value.is_empty())
        .ok_or("ID token has no subject")?;
    Ok(IdClaims {
        issuer: issuer.to_string(),
        subject: subject.to_string(),
        email: text("email").map(str::to_string),
        expires_at,
    })
}

fn audience_matches(value: Option<&Json>, audience: &str) -> bool {
    match value {
        Some(Json::String(text)) => text == audience,
        Some(Json::Array(items)) => items.iter().any(|item| item.as_str() == Some(audience)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = include_str!("../../tests/fixtures/subscription/id_tokens.json");

    fn fixtures() -> Json {
        json::parse(FIXTURES).expect("fixtures")
    }

    fn token(name: &str) -> String {
        fixtures()
            .get(name)
            .and_then(Json::as_str)
            .expect(name)
            .to_string()
    }

    fn expected() -> Expected<'static> {
        Expected {
            issuer: "https://auth.openai.com",
            audience: "oaiapp_test_client",
            nonce: Some("test-nonce"),
            now: 1_797_000_100,
        }
    }

    #[test]
    fn accepts_a_token_signed_by_the_published_key() {
        let jwks = fixtures().get("jwks").cloned().expect("jwks");
        let claims = validate(&token("valid"), &jwks, &expected()).expect("valid");
        assert_eq!(claims.subject, "user-test-sub");
        assert_eq!(claims.email.as_deref(), Some("person@example.test"));
        assert_eq!(claims.issuer, "https://auth.openai.com");
    }

    #[test]
    fn rejects_every_tampered_or_mismatched_token() {
        let jwks = fixtures().get("jwks").cloned().expect("jwks");
        let cases = [
            ("tampered", "signature"),
            ("unknown_kid", "no published signing key"),
            ("wrong_nonce", "nonce"),
            ("wrong_audience", "audience"),
            ("wrong_issuer", "issuer"),
            ("expired", "expired"),
        ];
        for (name, reason) in cases {
            let error = validate(&token(name), &jwks, &expected()).expect_err(name);
            assert!(error.contains(reason), "{name}: {error}");
        }
        assert!(validate("a.b", &jwks, &expected()).is_err());
    }
}
