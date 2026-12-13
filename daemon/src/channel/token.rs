use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

const TOKEN_BYTES: usize = 32;

pub(crate) fn resolve(explicit: Option<&str>, app_data: &Path) -> io::Result<String> {
    if let Some(token) = explicit
        && !token.trim().is_empty()
    {
        return Ok(token.trim().to_string());
    }
    if let Ok(token) = std::env::var("HUTCH_CHANNEL_TOKEN")
        && !token.trim().is_empty()
    {
        return Ok(token.trim().to_string());
    }
    let path = app_data.join("state").join("channel-token");
    if let Ok(text) = fs::read_to_string(&path) {
        let token = text.trim();
        if !token.is_empty() {
            return Ok(token.to_string());
        }
    }
    let token = mint();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(token.as_bytes())?;
    file.write_all(b"\n")?;
    Ok(token)
}

pub(crate) fn matches(expected: &str, candidate: &str) -> bool {
    let expected = expected.as_bytes();
    let candidate = candidate.as_bytes();
    if expected.len() != candidate.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in expected.iter().zip(candidate) {
        difference |= left ^ right;
    }
    difference == 0
}

fn mint() -> String {
    if let Some(token) = from_urandom() {
        return token;
    }
    let seed = format!(
        "hutch-channel-{}-{}-{}",
        std::process::id(),
        crate::time::unix_millis(),
        std::env::consts::OS
    );
    crate::sha256::sha256_hex(seed.as_bytes())
}

#[cfg(unix)]
fn from_urandom() -> Option<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    let mut file = fs::File::open("/dev/urandom").ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(crate::sha256::sha256_hex(&bytes))
}

#[cfg(not(unix))]
fn from_urandom() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_only_equal_tokens() {
        assert!(matches("abc", "abc"));
        assert!(!matches("abc", "abd"));
        assert!(!matches("abc", "abcd"));
    }

    #[test]
    fn explicit_token_wins() {
        let dir = std::env::temp_dir().join(format!("hutch-token-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let token = resolve(Some("explicit"), &dir).expect("token");
        assert_eq!(token, "explicit");
    }

    #[test]
    fn mints_and_reuses_a_file_token() {
        let dir = std::env::temp_dir().join(format!(
            "hutch-token-file-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        let first = resolve(None, &dir).expect("token");
        assert_eq!(first.len(), 64);
        let second = resolve(None, &dir).expect("token");
        assert_eq!(first, second);
        let _ = fs::remove_dir_all(dir);
    }
}
