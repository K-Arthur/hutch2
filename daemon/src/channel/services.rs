//! Service construction shared by the channel start path.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub(super) struct ChannelServices {
    pub(super) voice: Arc<crate::voice::VoiceService>,
    pub(super) media: Arc<crate::media::MediaService>,
    pub(super) studio: Arc<crate::studio::StudioService>,
    pub(super) mcp: Arc<crate::mcp::McpRegistry>,
    pub(super) scrubber: Arc<crate::scrub::SecretScrubber>,
    pub(super) vault: Result<Arc<crate::vault::Vault>, String>,
    pub(super) mail: Arc<crate::mail::MailService>,
}

pub(super) fn build_services(
    app_data: &Path,
    policy: &Arc<crate::policy::snapshot::PolicySnapshot>,
    store: &Arc<crate::store::Store>,
    gate: Arc<crate::policy::PolicyGate>,
    stop: Arc<AtomicBool>,
    credentials: Arc<dyn crate::provider::CredentialStore>,
) -> ChannelServices {
    let scrubber = Arc::new(crate::scrub::SecretScrubber::new(
        app_data,
        Arc::clone(&credentials),
    ));
    let mcp = Arc::new(crate::mcp::McpRegistry::new(
        app_data.to_path_buf(),
        policy.files().workspace.clone(),
        Arc::clone(&credentials),
        Arc::clone(&scrubber),
    ));
    let vault = crate::vault::Vault::open(app_data)
        .map(Arc::new)
        .map_err(|error| format!("vault {}: {error}", error.code()));
    let media = Arc::new(crate::media::MediaService::new(
        app_data.to_path_buf(),
        Arc::clone(policy),
        Arc::clone(store),
    ));
    media.recover_generations();
    let mail = Arc::new(crate::mail::MailService::new(
        app_data.to_path_buf(),
        Arc::clone(store),
        gate,
        credentials,
        Arc::new(crate::provider::SystemHttp),
        stop,
    ));
    ChannelServices {
        voice: Arc::new(crate::voice::VoiceService::new(app_data.to_path_buf())),
        media,
        studio: Arc::new(crate::studio::StudioService::with_policy_and_transport(
            app_data.to_path_buf(),
            policy.files().workspace.clone(),
            Arc::clone(store),
            Arc::clone(policy),
            Arc::new(crate::provider::SystemCredentials::for_app_data(app_data)),
            Arc::new(crate::provider::SystemHttp),
        )),
        mcp,
        scrubber,
        vault,
        mail,
    }
}
