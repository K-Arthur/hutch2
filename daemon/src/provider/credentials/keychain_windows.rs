//! Windows Credential Manager through the `keyring` crate. Each slot is a
//! generic credential for this Windows user, named `<slot>.Hutch` (for
//! example `hutch/openrouter.Hutch`), so it shows under Windows Credentials
//! in Control Panel and can be removed there.

use keyring::{Entry, Error};

use super::keychain_tool::Slot;

pub(crate) const WINDOWS_SERVICE: &str = "Hutch";

fn entry(slot: &Slot<'_>, reference: &str) -> Result<Entry, String> {
    Entry::new(WINDOWS_SERVICE, &slot.file_key())
        .map_err(|error| format!("credential {reference} has no Credential Manager name: {error}"))
}

pub(crate) fn lookup(slot: &Slot<'_>, reference: &str) -> Result<String, String> {
    match entry(slot, reference)?.get_password() {
        Ok(secret) if !secret.is_empty() => Ok(secret),
        Ok(_) => Err(format!("credential {reference} is empty")),
        Err(Error::NoEntry) => Err(format!(
            "credential {reference} is not available in the OS keychain"
        )),
        Err(error) => Err(format!(
            "credential {reference} could not be read from Credential Manager: {error}"
        )),
    }
}

pub(crate) fn store(slot: &Slot<'_>, reference: &str, secret: &str) -> Result<(), String> {
    entry(slot, reference)?
        .set_password(secret)
        .map_err(|error| {
            format!("credential {reference} could not be stored in Credential Manager: {error}")
        })
}

pub(crate) fn clear(slot: &Slot<'_>, reference: &str) -> Result<bool, String> {
    match entry(slot, reference)?.delete_credential() {
        Ok(()) => Ok(true),
        Err(Error::NoEntry) => Ok(false),
        Err(error) => Err(format!(
            "credential {reference} could not be removed from Credential Manager: {error}"
        )),
    }
}

pub(crate) fn present(slot: &Slot<'_>) -> bool {
    lookup(slot, "the credential").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_round_trips_through_credential_manager() {
        let provider = format!("windows-test-{}", std::process::id());
        let slot = Slot {
            service: "hutch-test",
            provider: &provider,
            bot: None,
        };
        let reference = "keychain:hutch-test/windows-test";
        let _ = clear(&slot, reference);
        assert!(!present(&slot));
        store(&slot, reference, "sk-windows-round-trip").expect("store");
        assert!(present(&slot));
        assert_eq!(
            lookup(&slot, reference).expect("lookup"),
            "sk-windows-round-trip"
        );
        store(&slot, reference, "sk-replaced").expect("replace");
        assert_eq!(lookup(&slot, reference).expect("lookup"), "sk-replaced");
        assert!(clear(&slot, reference).expect("clear"));
        assert!(!clear(&slot, reference).expect("clear again"));
        assert!(lookup(&slot, reference).is_err());
    }
}
