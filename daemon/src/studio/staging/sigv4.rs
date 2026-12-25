//! AWS Signature Version 4 query-string presigning for S3-compatible object
//! stores (AWS S3, Cloudflare R2, MinIO, Backblaze B2). Only the pieces
//! staging needs exist here: HMAC-SHA256, the signing-key chain and a
//! presigned URL with an unsigned payload and the `host` header signed.

use crate::sha256::digest_bytes;
use crate::subscription::encoding::percent_encode;

const BLOCK: usize = 64;

pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&digest_bytes(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner: Vec<u8> = block.iter().map(|byte| byte ^ 0x36).collect();
    inner.extend_from_slice(message);
    let inner_digest = digest_bytes(&inner);
    let mut outer: Vec<u8> = block.iter().map(|byte| byte ^ 0x5c).collect();
    outer.extend_from_slice(&inner_digest);
    digest_bytes(&outer)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The credentials and scope one signature is made for.
pub struct Scope<'a> {
    pub access_key_id: &'a str,
    pub secret_access_key: &'a str,
    pub region: &'a str,
    pub service: &'a str,
}

/// The request being presigned. `path` is the already-joined, unescaped
/// object path that starts with `/`; each segment is escaped here.
pub struct Target<'a> {
    pub method: &'a str,
    pub host: &'a str,
    pub path: &'a str,
}

pub fn signing_key(secret: &str, date: &str, region: &str, service: &str) -> [u8; 32] {
    let seed = format!("AWS4{secret}");
    let date_key = hmac_sha256(seed.as_bytes(), date.as_bytes());
    let region_key = hmac_sha256(&date_key, region.as_bytes());
    let service_key = hmac_sha256(&region_key, service.as_bytes());
    hmac_sha256(&service_key, b"aws4_request")
}

pub fn encode_path(path: &str) -> String {
    path.split('/')
        .map(percent_encode)
        .collect::<Vec<_>>()
        .join("/")
}

/// Build the `?query` of a presigned URL. `amz_date` is `YYYYMMDDTHHMMSSZ`.
pub fn presign_query(
    scope: &Scope<'_>,
    target: &Target<'_>,
    amz_date: &str,
    expires_seconds: u64,
) -> String {
    let day = &amz_date[..8];
    let credential = format!(
        "{}/{day}/{}/{}/aws4_request",
        scope.access_key_id, scope.region, scope.service
    );
    let mut pairs = [
        ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
        ("X-Amz-Credential", credential),
        ("X-Amz-Date", amz_date.to_string()),
        ("X-Amz-Expires", expires_seconds.to_string()),
        ("X-Amz-SignedHeaders", "host".to_string()),
    ];
    pairs.sort_by(|left, right| left.0.cmp(right.0));
    let canonical_query = pairs
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encode(key), percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let canonical = format!(
        "{}\n{}\n{canonical_query}\nhost:{}\n\nhost\nUNSIGNED-PAYLOAD",
        target.method,
        encode_path(target.path),
        target.host
    );
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{day}/{}/{}/aws4_request\n{}",
        scope.region,
        scope.service,
        hex(&digest_bytes(canonical.as_bytes()))
    );
    let key = signing_key(scope.secret_access_key, day, scope.region, scope.service);
    let signature = hex(&hmac_sha256(&key, to_sign.as_bytes()));
    format!("{canonical_query}&X-Amz-Signature={signature}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231_case_two() {
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex(&mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn hmac_hashes_keys_longer_than_one_block() {
        let long = [0xaau8; 131];
        let mac = hmac_sha256(
            &long,
            b"Test Using Larger Than Block-Size Key - Hash Key First",
        );
        assert_eq!(
            hex(&mac),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn signing_key_matches_the_aws_documented_chain() {
        let key = signing_key(
            "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            "20150830",
            "us-east-1",
            "iam",
        );
        assert_eq!(
            hex(&key),
            "c4afb1cc5771d871763a393e44b703571b55cc28424d1a5e86da6ed3c154a4b9"
        );
    }

    #[test]
    fn presigned_get_matches_the_aws_documented_example() {
        let scope = Scope {
            access_key_id: "AKIAIOSFODNN7EXAMPLE",
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            region: "us-east-1",
            service: "s3",
        };
        let target = Target {
            method: "GET",
            host: "examplebucket.s3.amazonaws.com",
            path: "/test.txt",
        };
        let query = presign_query(&scope, &target, "20130524T000000Z", 86400);
        assert!(query.ends_with(
            "&X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
        ));
        assert!(query.starts_with("X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request"));
    }

    #[test]
    fn object_paths_escape_each_segment_but_keep_slashes() {
        assert_eq!(encode_path("/b/a b/c+d.mp4"), "/b/a%20b/c%2Bd.mp4");
    }
}
