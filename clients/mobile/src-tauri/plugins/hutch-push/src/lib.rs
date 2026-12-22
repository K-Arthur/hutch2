//! The native Android push bridge for the Hutch proof app.
//!
//! Android owns FCM receipt, notification display and the lock-screen action
//! receiver; this crate exposes those to the app's Rust commands. On other
//! platforms the bridge is absent and every call returns an error, so the
//! workspace checks still build the crate on the host.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime};

#[cfg(target_os = "android")]
use tauri::plugin::PluginHandle;

mod models;
mod surface_models;

pub use models::{
    BridgeStateResponse, ClearOutboxResponse, ConfigureResponse, ConfirmRequest, ConfirmResponse,
    DecideRequest, DecideResponse, DeviceIdRequest, DeviceIdResponse, FlushOutboxResponse,
    LastActionResult, PendingApprovalResponse, PublicKeyResponse, RegisterPushResponse,
    ShowApprovalRequest, ShowApprovalResponse,
};
pub use surface_models::{
    PendingSurfaceResponse, ResolveSurfaceRequest, ResolvedSurface, SurfaceAck,
    SurfaceUpdateRequest,
};

const UNAVAILABLE: &str = "the native push bridge is unavailable on this platform";

/// Result of enrolling this paired phone for relay push.
#[derive(Debug, Clone, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EnrolRelayResponse {
    pub enrolled: bool,
    pub detail: String,
}

/// The plugin handle managed as app state.
pub struct HutchPush<R: Runtime> {
    #[cfg(target_os = "android")]
    handle: PluginHandle<R>,
    /// Keeps the runtime parameter on platforms without a native bridge.
    #[cfg(not(target_os = "android"))]
    _runtime: std::marker::PhantomData<fn() -> R>,
}

impl<R: Runtime> HutchPush<R> {
    fn run<T: serde::de::DeserializeOwned>(
        &self,
        command: &str,
        payload: impl serde::Serialize,
    ) -> Result<T, String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin(command, payload)
                .map_err(|error| error.to_string())
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (command, payload);
            Err(UNAVAILABLE.to_string())
        }
    }
}

fn bridge<R: Runtime>(app: &AppHandle<R>) -> Result<tauri::State<'_, HutchPush<R>>, String> {
    app.try_state::<HutchPush<R>>()
        .ok_or_else(|| UNAVAILABLE.to_string())
}

/// Store the loopback transport for the native action receiver.
pub fn configure<R: Runtime>(
    app: &AppHandle<R>,
    base_url: String,
    channel_token: String,
) -> Result<ConfigureResponse, String> {
    bridge(app)?.run(
        "configure",
        models::ConfigureRequest {
            base_url,
            channel_token,
        },
    )
}

/// Store the paired device id for the native decision signer.
pub fn set_device_id<R: Runtime>(
    app: &AppHandle<R>,
    device_id: String,
) -> Result<DeviceIdResponse, String> {
    bridge(app)?.run("setDeviceId", models::DeviceIdRequest { device_id })
}

/// Read the non-secret transport and device id already stored by S3.1b/S3.2.
pub fn bridge_state<R: Runtime>(app: &AppHandle<R>) -> Result<BridgeStateResponse, String> {
    bridge(app)?.run("bridgeState", ())
}

/// Read or create the phone's Ed25519 public key (64 lowercase hex chars).
pub fn public_key<R: Runtime>(app: &AppHandle<R>) -> Result<PublicKeyResponse, String> {
    bridge(app)?.run("publicKey", ())
}

/// Sign and send one approval decision from the phone's device key.
pub fn decide_signed<R: Runtime>(
    app: &AppHandle<R>,
    request: DecideRequest,
) -> Result<DecideResponse, String> {
    bridge(app)?.run("decideSigned", request)
}

/// Run the platform confirmation prompt (biometric or device credential) for
/// one in-app approval decision. The prompt never signs or sends anything.
pub fn confirm_it_is_you<R: Runtime>(
    app: &AppHandle<R>,
    request: ConfirmRequest,
) -> Result<ConfirmResponse, String> {
    bridge(app)?.run("confirmItIsYou", request)
}

/// Drain any decisions persisted by the cold lock-screen receiver's outbox.
pub fn flush_decision_outbox<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<FlushOutboxResponse, String> {
    bridge(app)?.run("flushOutbox", ())
}

/// Drop the cold-decision outbox when this phone is unpaired.
pub fn clear_decision_outbox<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<ClearOutboxResponse, String> {
    bridge(app)?.run("clearOutbox", ())
}

/// Take the approval id from a notification body tap, if one is waiting.
pub fn take_pending_approval<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<PendingApprovalResponse, String> {
    bridge(app)?.run("takePendingApproval", ())
}

/// Fetch the FCM registration token from the native side.
pub fn register_push<R: Runtime>(app: &AppHandle<R>) -> Result<RegisterPushResponse, String> {
    bridge(app)?.run("registerPush", ())
}

/// Post an approval notification with Approve and Deny broadcast actions.
pub fn show_approval<R: Runtime>(
    app: &AppHandle<R>,
    request: ShowApprovalRequest,
) -> Result<ShowApprovalResponse, String> {
    bridge(app)?.run("showApproval", request)
}

/// Register this paired phone's relay subscription and mint its endpoint.
pub fn enrol_relay<R: Runtime>(app: &AppHandle<R>) -> Result<EnrolRelayResponse, String> {
    bridge(app)?.run("enrolRelay", ())
}

/// Read the last native action outcome for the proof screen.
pub fn last_action_result<R: Runtime>(app: &AppHandle<R>) -> Result<LastActionResult, String> {
    bridge(app)?.run("lastActionResult", ())
}

/// Update the promoted notification, widget and Live Activity snapshot.
pub fn update_surfaces<R: Runtime>(
    app: &AppHandle<R>,
    request: SurfaceUpdateRequest,
) -> Result<SurfaceAck, String> {
    bridge(app)?.run("updateSurfaces", request)
}

/// Mark the last surface snapshot stale without inventing new counts.
pub fn mark_surfaces_stale<R: Runtime>(app: &AppHandle<R>) -> Result<SurfaceAck, String> {
    bridge(app)?.run("markSurfacesStale", ())
}

/// Clear every surface snapshot and surface HMAC key on unpair.
pub fn clear_surfaces<R: Runtime>(app: &AppHandle<R>) -> Result<SurfaceAck, String> {
    bridge(app)?.run("clearSurfaces", ())
}

/// Take one opaque surface route captured from a notification or widget tap.
pub fn take_pending_surface<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<PendingSurfaceResponse, String> {
    bridge(app)?.run("takePendingSurface", ())
}

/// Match an opaque surface ref against raw candidates inside native code.
pub fn resolve_surface_ref<R: Runtime>(
    app: &AppHandle<R>,
    kind: String,
    reference: String,
    candidates: Vec<String>,
) -> Result<ResolvedSurface, String> {
    let joined = candidates.join("\n");
    bridge(app)?.run(
        "resolveSurfaceRef",
        ResolveSurfaceRequest {
            kind,
            reference,
            candidates: joined,
        },
    )
}

/// Register the bridge with the app.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("hutch-push")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            {
                let handle =
                    api.register_android_plugin("com.hutch.pushproof.push", "HutchPushPlugin")?;
                app.manage(HutchPush { handle });
            }
            #[cfg(not(target_os = "android"))]
            {
                let _ = (app, api);
                app.manage(HutchPush::<R> {
                    _runtime: std::marker::PhantomData,
                });
            }
            Ok(())
        })
        .build()
}
