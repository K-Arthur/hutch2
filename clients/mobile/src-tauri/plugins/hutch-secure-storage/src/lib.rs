//! Hutch's platform secure storage plugin for the mobile proof app.
//!
//! Android owns an Android Keystore wrapping key and never exposes private
//! key bytes through a command; the Swift counterpart uses the iOS Keychain
//! with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`. This crate exposes
//! the device key's public read, canonical approval signing and opaque
//! credential slots to the app's Rust layer. On non-mobile hosts every call
//! returns an error so the workspace still builds and tests the refusal rules.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime};

#[cfg(any(target_os = "android", target_os = "ios"))]
use tauri::plugin::PluginHandle;

mod models;
pub mod validation;

pub use models::{
    CredentialDeleteResponse, CredentialPutRequest, CredentialPutResponse, CredentialSlotRequest,
    CredentialValueResponse, DeviceKeyPublicResponse, SignApprovalRequest, SignApprovalResponse,
};

const UNAVAILABLE: &str = "secure storage is unavailable on this platform";

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_hutch_secure_storage);

/// The plugin handle managed as app state.
pub struct HutchSecureStorage<R: Runtime> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    handle: PluginHandle<R>,
    /// Keeps the runtime parameter on platforms without a native plugin.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    _runtime: std::marker::PhantomData<fn() -> R>,
}

impl<R: Runtime> HutchSecureStorage<R> {
    fn run<T: serde::de::DeserializeOwned>(
        &self,
        command: &str,
        payload: impl serde::Serialize,
    ) -> Result<T, String> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            self.handle
                .run_mobile_plugin(command, payload)
                .map_err(|error| error.to_string())
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let _ = (command, payload);
            Err(UNAVAILABLE.to_string())
        }
    }
}

fn storage<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<tauri::State<'_, HutchSecureStorage<R>>, String> {
    app.try_state::<HutchSecureStorage<R>>()
        .ok_or_else(|| UNAVAILABLE.to_string())
}

/// Read or create the phone's Ed25519 public key (64 lowercase hex chars).
///
/// The private key never crosses this API; it stays inside the platform
/// keystore wrapper and is never returned to the webview or a log.
pub fn device_key_public<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<DeviceKeyPublicResponse, String> {
    storage(app)?.run("deviceKeyPublic", ())
}

/// Sign one structured approval request after validating its canonical shape.
///
/// Arbitrary payloads are refused before the native plugin runs. The native
/// layer rebuilds the canonical `hutch-approval-v1` message itself and signs
/// only that message.
pub fn sign_approval<R: Runtime>(
    app: &AppHandle<R>,
    request: SignApprovalRequest,
) -> Result<SignApprovalResponse, String> {
    let fields = validation::ApprovalFields {
        approval_id: request.approval_id.clone(),
        decision: request.decision.clone(),
        device_id: request.device_id.clone(),
        timestamp: request.timestamp.clone(),
        nonce: request.nonce.clone(),
    };
    validation::canonical_approval_message(&fields)?;
    storage(app)?.run("signApproval", request)
}

/// Store one opaque credential in the platform keystore by bounded slot name.
pub fn credential_put<R: Runtime>(
    app: &AppHandle<R>,
    slot: String,
    value: String,
) -> Result<CredentialPutResponse, String> {
    validation::validate_slot(&slot)?;
    validation::validate_credential_value(&value)?;
    storage(app)?.run("credentialPut", CredentialPutRequest { slot, value })
}

/// Read one named credential slot, returning `None` when it is not stored.
pub fn credential_get<R: Runtime>(
    app: &AppHandle<R>,
    slot: String,
) -> Result<CredentialValueResponse, String> {
    validation::validate_slot(&slot)?;
    storage(app)?.run("credentialGet", CredentialSlotRequest { slot })
}

/// Remove one named credential slot and report whether it existed.
pub fn credential_delete<R: Runtime>(
    app: &AppHandle<R>,
    slot: String,
) -> Result<CredentialDeleteResponse, String> {
    validation::validate_slot(&slot)?;
    storage(app)?.run("credentialDelete", CredentialSlotRequest { slot })
}

/// Register the secure storage plugin with the app.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("hutch-secure-storage")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            {
                let handle = api.register_android_plugin(
                    "com.hutch.pushproof.secure",
                    "HutchSecureStoragePlugin",
                )?;
                app.manage(HutchSecureStorage { handle });
            }
            #[cfg(target_os = "ios")]
            {
                let handle = api.register_ios_plugin(init_plugin_hutch_secure_storage)?;
                app.manage(HutchSecureStorage { handle });
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                let _ = (app, api);
                app.manage(HutchSecureStorage::<R> {
                    _runtime: std::marker::PhantomData,
                });
            }
            Ok(())
        })
        .build()
}
