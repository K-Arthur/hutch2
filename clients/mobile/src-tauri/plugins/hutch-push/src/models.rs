//! Wire shapes shared with the Android push bridge.
//!
//! Field names are camelCase on the wire because the Kotlin `@InvokeArg`
//! classes declare camelCase properties. The channel token travels from the
//! webview into Android storage; the FCM token travels the other way and is
//! held in Rust state, never returned to the webview.

use serde::{Deserialize, Serialize};

/// The loopback transport and bearer credential the action receiver uses.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureRequest {
    pub base_url: String,
    pub channel_token: String,
}

/// Whether the bridge stored the transport and whether the system will post.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureResponse {
    pub configured: bool,
    pub notifications_enabled: bool,
}

/// Store the paired device id in app-private bridge storage for signed
/// decisions from the cold lock-screen receiver.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceIdRequest {
    pub device_id: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceIdResponse {
    pub configured: bool,
}

/// The paired phone public key as 64 lowercase hex characters. The private key
/// never leaves the Android app-private key store.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PublicKeyResponse {
    pub public_key: String,
}

/// One signed approval decision sent from the Rust command or the proof app.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecideRequest {
    pub base_url: String,
    pub channel_token: String,
    pub approval_id: String,
    pub decision: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct DecideResponse {
    pub status: i32,
    pub body: String,
}

/// The FCM registration token, consumed by the Rust app layer only.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegisterPushResponse {
    pub token: String,
}

/// An approval notification posted by the native side.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowApprovalRequest {
    pub approval_id: String,
    pub title: String,
    pub body: String,
    pub action_class: String,
    pub summary: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ShowApprovalResponse {
    pub shown: bool,
}

/// The last native action outcome, already redacted for display.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct LastActionResult {
    pub result: Option<String>,
}

/// Non-secret bridge state read back for the shell session migration.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStateResponse {
    pub base_url: Option<String>,
    pub device_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_use_the_android_camel_case_keys() {
        let value = serde_json::to_value(ConfigureRequest {
            base_url: "http://127.0.0.1:8787".to_string(),
            channel_token: "channel-token".to_string(),
        })
        .expect("configure request json");
        assert_eq!(value["baseUrl"], "http://127.0.0.1:8787");
        assert_eq!(value["channelToken"], "channel-token");
        assert!(value.get("base_url").is_none());
        assert!(value.get("channel_token").is_none());

        let value = serde_json::to_value(ShowApprovalRequest {
            approval_id: "approval-1".to_string(),
            title: "title".to_string(),
            body: "body".to_string(),
            action_class: "shell".to_string(),
            summary: "summary".to_string(),
            expires_at: "2026-12-16T12:00:00Z".to_string(),
        })
        .expect("show request json");
        assert_eq!(value["approvalId"], "approval-1");
        assert_eq!(value["actionClass"], "shell");
        assert_eq!(value["expiresAt"], "2026-12-16T12:00:00Z");
    }

    #[test]
    fn pairing_and_decision_models_use_camel_case() {
        let value = serde_json::to_value(DeviceIdRequest {
            device_id: "dev-abc".to_string(),
        })
        .expect("device id json");
        assert_eq!(value["deviceId"], "dev-abc");
        let value = serde_json::to_value(DecideRequest {
            base_url: "http://127.0.0.1:8787".to_string(),
            channel_token: "token".to_string(),
            approval_id: "approval-1".to_string(),
            decision: "deny".to_string(),
        })
        .expect("decide json");
        assert_eq!(value["baseUrl"], "http://127.0.0.1:8787");
        assert_eq!(value["approvalId"], "approval-1");
        let key: PublicKeyResponse =
            serde_json::from_str(r#"{"publicKey":"00ff"}"#).expect("public key");
        assert_eq!(key.public_key, "00ff");
        let result: DecideResponse =
            serde_json::from_str(r#"{"status":200,"body":"{}"}"#).expect("decide response");
        assert_eq!(result.status, 200);
    }

    #[test]
    fn responses_read_the_kotlin_keys() {
        let configured: ConfigureResponse =
            serde_json::from_str(r#"{"configured":true,"notificationsEnabled":false}"#)
                .expect("configure response");
        assert!(configured.configured);
        assert!(!configured.notifications_enabled);

        let last: LastActionResult =
            serde_json::from_str(r#"{"result":null}"#).expect("last result");
        assert_eq!(last.result, None);
        let bridge: BridgeStateResponse =
            serde_json::from_str(r#"{"baseUrl":"http://127.0.0.1:8787","deviceId":"dev-1"}"#)
                .expect("bridge state");
        assert_eq!(bridge.base_url.as_deref(), Some("http://127.0.0.1:8787"));
        assert_eq!(bridge.device_id.as_deref(), Some("dev-1"));
    }
}
