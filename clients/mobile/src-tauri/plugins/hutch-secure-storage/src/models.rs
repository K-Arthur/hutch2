//! Wire shapes shared with the native secure storage plugin.
//!
//! Field names are camelCase on the wire because the Kotlin and Swift
//! `@InvokeArg` and `Decodable` classes declare camelCase properties. No
//! response carries private key bytes: the device key stays behind the
//! platform keystore and only its public key and signatures cross the bridge.

use serde::{Deserialize, Serialize};

/// The paired phone's Ed25519 public key as 64 lowercase hex characters.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceKeyPublicResponse {
    pub public_key: String,
}

/// Structured fields for one canonical `hutch-approval-v1` signature.
///
/// The native plugin builds the canonical message itself and validates every
/// field, so a caller cannot submit an arbitrary payload to sign.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignApprovalRequest {
    pub approval_id: String,
    pub decision: String,
    pub device_id: String,
    pub timestamp: String,
    pub nonce: String,
}

/// The hex-encoded Ed25519 signature over the canonical approval message.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct SignApprovalResponse {
    pub signature: String,
}

/// Store one opaque credential in the platform keystore.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CredentialPutRequest {
    pub slot: String,
    pub value: String,
}

/// Read or remove one named credential slot.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CredentialSlotRequest {
    pub slot: String,
}

/// The stored credential value, absent when the slot does not exist.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct CredentialValueResponse {
    pub value: Option<String>,
}

/// Whether a named credential slot existed before the delete.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct CredentialDeleteResponse {
    pub deleted: bool,
}

/// Confirmation that one named credential slot was stored.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct CredentialPutResponse {
    pub stored: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_request_uses_camel_case_keys() {
        let value = serde_json::to_value(SignApprovalRequest {
            approval_id: "approval-1".to_string(),
            decision: "approve_once".to_string(),
            device_id: "dev-abc".to_string(),
            timestamp: "1797485542839".to_string(),
            nonce: "0123456789abcdef0123456789abcdef".to_string(),
        })
        .expect("sign request json");
        assert_eq!(value["approvalId"], "approval-1");
        assert_eq!(value["deviceId"], "dev-abc");
        assert_eq!(value["decision"], "approve_once");
        assert!(value.get("approval_id").is_none());
    }

    #[test]
    fn responses_read_the_native_keys() {
        let public: DeviceKeyPublicResponse =
            serde_json::from_str(r#"{"publicKey":"00ff"}"#).expect("public key");
        assert_eq!(public.public_key, "00ff");
        let signed: SignApprovalResponse =
            serde_json::from_str(r#"{"signature":"ab"}"#).expect("signature");
        assert_eq!(signed.signature, "ab");
        let missing: CredentialValueResponse =
            serde_json::from_str("{}").expect("missing credential");
        assert_eq!(missing.value, None);
        let present: CredentialValueResponse =
            serde_json::from_str(r#"{"value":"token"}"#).expect("present credential");
        assert_eq!(present.value.as_deref(), Some("token"));
        let deleted: CredentialDeleteResponse =
            serde_json::from_str(r#"{"deleted":true}"#).expect("delete");
        assert!(deleted.deleted);
    }
}
