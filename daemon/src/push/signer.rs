//! RS256 assertion signing for the FCM OAuth2 token exchange.
//!
//! The daemon adds no crypto crate: openssl signs the JWT assertion in a
//! subprocess, mirroring how `SystemHttp` shells out to curl for HTTPS. The
//! private key is written to a 0600 temporary file only for the lifetime of
//! the signing call and is removed by a drop guard; error messages never
//! include the key.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

pub trait JwtSigner: Send + Sync {
    fn sign_rs256(&self, private_key_pem: &str, message: &[u8]) -> Result<Vec<u8>, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OpenSslSigner;

static KEY_COUNTER: AtomicU64 = AtomicU64::new(1);

impl JwtSigner for OpenSslSigner {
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
                .map_err(|_| "openssl could not read the FCM assertion".to_string())?;
        }
        let output = child
            .wait_with_output()
            .map_err(|error| format!("openssl did not finish: {error}"))?;
        if !output.status.success() {
            return Err("openssl could not sign the FCM assertion".to_string());
        }
        if output.stdout.is_empty() {
            return Err("openssl returned an empty FCM signature".to_string());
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
            "hutch-fcm-key-{}-{}-{counter}.pem",
            std::process::id(),
            crate::time::unix_millis()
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
            .map_err(|_| "cannot create the temporary FCM signing key".to_string())?;
        let key = Self { path };
        file.write_all(pem.as_bytes())
            .and_then(|_| file.write_all(b"\n"))
            .map_err(|_| "cannot write the temporary FCM signing key".to_string())?;
        Ok(key)
    }
}

impl Drop for TempKey {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Unpadded base64url (RFC 4648 section 5) without a dependency.
pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = *chunk.get(1).unwrap_or(&0);
        let third = *chunk.get(2).unwrap_or(&0);
        out.push(ALPHABET[(first >> 2) as usize] as char);
        out.push(ALPHABET[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(third & 0x3f) as usize] as char);
        }
    }
    out
}
