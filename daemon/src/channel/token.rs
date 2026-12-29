use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

const TOKEN_BYTES: usize = 32;

/// The token this launch was given by `--token` or `HUTCH_CHANNEL_TOKEN`, if any.
/// It belongs to whoever set it; without one the token file is used.
fn given(explicit: Option<&str>) -> Option<String> {
    let usable = |text: &str| (!text.trim().is_empty()).then(|| text.trim().to_string());
    explicit.and_then(usable).or_else(|| {
        std::env::var("HUTCH_CHANNEL_TOKEN")
            .ok()
            .and_then(|text| usable(&text))
    })
}

pub(crate) fn resolve(explicit: Option<&str>, app_data: &Path) -> io::Result<String> {
    if let Some(token) = given(explicit) {
        return Ok(token);
    }
    let path = app_data.join("state").join("channel-token");
    if let Some(token) = stored_token(&path) {
        return Ok(token);
    }
    let token = mint();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    write_new_token(&path, &token)
}

/// True when `resolve` would use the token file, so another client that can read
/// that file can talk to this daemon. A token from `--token` or the environment
/// belongs to whoever set it.
pub(crate) fn is_shared(explicit: Option<&str>) -> bool {
    given(explicit).is_none()
}

fn write_new_token(path: &Path, token: &str) -> io::Result<String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(path) {
        Ok(mut file) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(token.as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            Ok(token.to_string())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            // Another daemon may be between creating the file and writing it.
            for _ in 0..100 {
                if let Some(existing) = stored_token(path) {
                    return Ok(existing);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            // Still no token. Replace the file only if it is verifiably empty
            // (a daemon died between create and write, or someone ran
            // `touch`). Anything else is not ours to overwrite.
            match fs::read(path) {
                Ok(bytes) if bytes.iter().all(u8::is_ascii_whitespace) => {
                    replace_empty(path, token)
                }
                Ok(_) => Err(io::Error::other(
                    "the channel token file exists but is not a readable token (not UTF-8?); \
                     fix or remove it",
                )),
                Err(error) => Err(io::Error::new(
                    error.kind(),
                    format!("cannot read the channel token file: {error}"),
                )),
            }
        }
        Err(error) => Err(error),
    }
}

fn stored_token(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let token = text.trim();
    (!token.is_empty()).then(|| token.to_string())
}

/// Swap an empty token file for one holding `token`, with one atomic rename so
/// a reader never sees a half-written file. Returns what the file holds
/// afterwards, which is another daemon's token if one replaced it first.
fn replace_empty(path: &Path, token: &str) -> io::Result<String> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(token.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(io::Error::new(
            error.kind(),
            format!("cannot replace the empty channel token file: {error}"),
        ));
    }
    stored_token(path).ok_or_else(|| io::Error::other("the channel token file is empty"))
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

/// A fresh 64-hex-character token from the operating system's random source,
/// the same on every platform. There is deliberately no fallback: a token
/// derived from the process id and the clock can be guessed by any local
/// program, and this token is what guards the daemon's channel and approvals.
pub(crate) fn mint() -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes)
        .expect("the system random source is unavailable; refusing to make a guessable token");
    crate::sha256::sha256_hex(&bytes)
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
    fn minted_tokens_are_random_hex_and_never_repeat() {
        let first = mint();
        let second = mint();
        assert_eq!(first.len(), 64);
        assert!(
            first.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "{first}"
        );
        assert_ne!(
            first, second,
            "two mints in the same process and millisecond"
        );
    }

    #[test]
    fn explicit_token_wins() {
        let dir = std::env::temp_dir().join(format!("hutch-token-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let token = resolve(Some("explicit"), &dir).expect("token");
        assert_eq!(token, "explicit");
    }

    #[test]
    fn an_empty_token_file_is_replaced_not_fatal() {
        let dir = std::env::temp_dir().join(format!(
            "hutch-token-empty-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        let state = dir.join("state");
        fs::create_dir_all(&state).expect("state dir");
        let path = state.join("channel-token");
        // What a daemon killed between create and write leaves behind.
        fs::write(&path, "").expect("empty file");
        let first = resolve(None, &dir).expect("an empty file must not stop the daemon");
        assert_eq!(first.len(), 64);
        assert_eq!(fs::read_to_string(&path).expect("file").trim(), first);
        let second = resolve(None, &dir).expect("token");
        assert_eq!(first, second, "the replacement is now the stored token");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_token_file_that_is_not_empty_is_never_replaced() {
        let dir = std::env::temp_dir().join(format!(
            "hutch-token-odd-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        let state = dir.join("state");
        fs::create_dir_all(&state).expect("state dir");
        let path = state.join("channel-token");
        // Not a token we can read, but not empty either: someone's data.
        let odd: &[u8] = b"\xff\xfe not utf-8";
        fs::write(&path, odd).expect("odd file");
        let error = resolve(None, &dir).expect_err("an unreadable token file is reported");
        assert!(error.to_string().contains("channel token file"), "{error}");
        assert_eq!(
            fs::read(&path).expect("file"),
            odd,
            "the file was left alone"
        );
        let _ = fs::remove_dir_all(dir);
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

    #[test]
    fn concurrent_first_resolution_agrees_on_one_token() {
        let dir = std::env::temp_dir().join(format!(
            "hutch-token-race-{}-{}",
            std::process::id(),
            crate::time::unix_millis()
        ));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let dir = dir.clone();
                std::thread::spawn(move || resolve(None, &dir).expect("token"))
            })
            .collect();
        let tokens: Vec<String> = handles
            .into_iter()
            .map(|handle| handle.join().expect("thread"))
            .collect();
        assert!(tokens.iter().all(|token| token == &tokens[0]), "{tokens:?}");
        assert_eq!(
            fs::read_to_string(dir.join("state").join("channel-token"))
                .expect("token file")
                .trim(),
            tokens[0]
        );
        let _ = fs::remove_dir_all(dir);
    }
}
