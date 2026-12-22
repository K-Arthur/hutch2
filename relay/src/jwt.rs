//! JWT signing helpers for FCM (RS256 via openssl) and APNs (ES256 via p256).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::Signer;
use p256::pkcs8::DecodePrivateKey;

static KEY_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Unpadded base64url encoding.
pub fn base64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// RS256 signer used by the FCM service-account assertion.
pub trait RsaSigner: Send + Sync {
    fn sign_rs256(&self, private_key_pem: &str, message: &[u8]) -> Result<Vec<u8>, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OpenSslRsaSigner;

impl RsaSigner for OpenSslRsaSigner {
    fn sign_rs256(&self, private_key_pem: &str, message: &[u8]) -> Result<Vec<u8>, String> {
        let key = TempKey::write(private_key_pem)?;
        let mut child = Command::new("openssl")
            .args(["dgst", "-sha256", "-sign"])
            .arg(&key.path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("openssl could not start: {error}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(message)
                .map_err(|_| "openssl could not read the assertion".to_string())?;
        }
        let output = child
            .wait_with_output()
            .map_err(|error| format!("openssl did not finish: {error}"))?;
        if !output.status.success() || output.stdout.is_empty() {
            return Err("openssl could not sign the assertion".to_string());
        }
        Ok(output.stdout)
    }
}

struct TempKey {
    path: PathBuf,
}

impl TempKey {
    fn write(pem: &str) -> Result<Self, String> {
        let counter = KEY_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "hutch-relay-key-{}-{}-{counter}.pem",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&path)
            .map_err(|_| "cannot create the temporary signing key".to_string())?;
        let key = Self { path };
        file.write_all(pem.as_bytes())
            .and_then(|_| file.write_all(b"\n"))
            .map_err(|_| "cannot write the temporary signing key".to_string())?;
        Ok(key)
    }
}

impl Drop for TempKey {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Build an ES256 APNs provider token and return its raw R||S signature.
pub fn sign_es256(
    private_key_pem: &str,
    key_id: &str,
    team_id: &str,
    issued_at: u64,
) -> Result<String, String> {
    let signing_key = SigningKey::from_pkcs8_pem(private_key_pem)
        .map_err(|_| "the APNs private key is not a PKCS#8 P-256 key".to_string())?;
    let header = serde_json::json!({"alg": "ES256", "kid": key_id});
    let claims = serde_json::json!({"iss": team_id, "iat": issued_at});
    let header = base64url(header.to_string().as_bytes());
    let claims = base64url(claims.to_string().as_bytes());
    let signing_input = format!("{header}.{claims}");
    let signature: p256::ecdsa::Signature = signing_key.sign(signing_input.as_bytes());
    let raw = signature.to_bytes();
    if raw.len() != 64 {
        return Err("the APNs signature has an unexpected length".to_string());
    }
    Ok(format!("{signing_input}.{}", base64url(&raw)))
}
