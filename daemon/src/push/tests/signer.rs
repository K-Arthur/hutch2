use super::super::signer::{JwtSigner, OpenSslSigner, base64url};

#[test]
fn base64url_matches_known_vectors() {
    assert_eq!(base64url(b""), "");
    assert_eq!(base64url(b"f"), "Zg");
    assert_eq!(base64url(b"fo"), "Zm8");
    assert_eq!(base64url(b"foo"), "Zm9v");
    assert_eq!(base64url(&[251, 255, 254]), "-__-");
}

#[test]
fn openssl_signer_reports_failure_without_leaking_the_key() {
    let signer = OpenSslSigner;
    let sentinel = "-----BEGIN PRIVATE KEY-----\nSECRET-SIGNER-MARKER\n-----END PRIVATE KEY-----";
    let error = signer
        .sign_rs256(sentinel, b"message")
        .expect_err("invalid key");
    assert!(!error.contains("SECRET-SIGNER-MARKER"), "{error}");
}
