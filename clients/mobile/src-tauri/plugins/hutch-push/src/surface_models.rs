//! Wire shapes shared with the Android surface bridge for S3.6.
//!
//! Raw ids cross from Rust only as transient arguments; native code turns
//! them into HMAC references before storing a snapshot or OS intent extra.
//! The content-free snapshot itself never includes prompts, replies, bot
//! names, summaries, commands, targets or approval options.

use serde::{Deserialize, Serialize};

/// Raw references and content-free state the Rust tracker sends to native.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceUpdateRequest {
    pub approval_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_status: Option<String>,
    pub cost_known: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    pub spent_today_known: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent_today_usd: Option<f64>,
}

/// A surface tap captured by the native layer: an HMAC-kind and opaque ref.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PendingSurfaceResponse {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub reference: Option<String>,
}

/// Resolve one opaque surface ref against candidate raw ids natively.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveSurfaceRequest {
    pub kind: String,
    pub reference: String,
    pub candidates: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ResolvedSurface {
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct SurfaceAck {
    pub updated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_update_uses_camel_case_and_omits_empty_fields() {
        let value = serde_json::to_value(SurfaceUpdateRequest {
            approval_count: 1,
            approval_id: Some("hutch-approval-1".to_string()),
            run_id: None,
            run_status: Some("needs_you".to_string()),
            cost_known: true,
            cost_usd: Some(0.12),
            spent_today_known: false,
            spent_today_usd: None,
        })
        .expect("surface update json");
        assert_eq!(value["approvalCount"], 1);
        assert_eq!(value["runStatus"], "needs_you");
        assert!(value.get("runId").is_none());
        assert!(value.get("approval_id").is_none());
        let pending: PendingSurfaceResponse = serde_json::from_str("{}").expect("empty");
        assert_eq!(pending.kind, None);
        let resolved: ResolvedSurface =
            serde_json::from_str(r#"{"id":"run-1"}"#).expect("resolved");
        assert_eq!(resolved.id.as_deref(), Some("run-1"));
    }
}
