//! Windows Credential Manager for the desktop app's keys. The names match the
//! daemon's (`daemon/src/provider/credentials/keychain_windows.rs`): service
//! `Hutch`, account `<service>/<provider>[/<bot>]`, so a key saved here is the
//! key the daemon reads.

use keyring::{Entry, Error};

const SERVICE: &str = "Hutch";

fn entry(slot: &str) -> Result<Entry, String> {
    Entry::new(SERVICE, slot)
        .map_err(|error| format!("Credential Manager has no name for {slot}: {error}"))
}

pub fn exists(slot: &str) -> bool {
    entry(slot)
        .and_then(|entry| entry.get_password().map_err(|error| error.to_string()))
        .is_ok_and(|secret| !secret.is_empty())
}

pub fn store(slot: &str, secret: &str) -> Result<(), String> {
    entry(slot)?
        .set_password(secret)
        .map_err(|error| format!("Credential Manager could not store the credential: {error}"))
}

pub fn remove(slot: &str) -> Result<bool, String> {
    match entry(slot)?.delete_credential() {
        Ok(()) => Ok(true),
        Err(Error::NoEntry) => Ok(false),
        Err(error) => Err(format!(
            "Credential Manager could not remove the credential: {error}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_and_daemon_share_one_credential_name() {
        let slot = format!("hutch-test/desktop-{}", std::process::id());
        let _ = remove(&slot);
        assert!(!exists(&slot));
        store(&slot, "sk-desktop").expect("store");
        assert!(exists(&slot));
        let daemon_view = Entry::new("Hutch", &slot).expect("entry");
        assert_eq!(daemon_view.get_password().expect("read"), "sk-desktop");
        assert!(remove(&slot).expect("remove"));
        assert!(!exists(&slot));
    }
}
