//! Authentication route definitions for media providers.

use crate::provider::auth::AuthKind;
use crate::provider::matrix::{AuthRoute, AuthStatus, BillingMode};

pub(super) const OPENAI_ROUTES: &[AuthRoute] = &[openai_route()];
pub(super) const GOOGLE_ROUTES: &[AuthRoute] = &[google_route()];
pub(super) const XAI_ROUTES: &[AuthRoute] = &[xai_route()];
pub(super) const MINIMAX_ROUTES: &[AuthRoute] = &[minimax_route()];
pub(super) const FAL_ROUTES: &[AuthRoute] = &[fal_route()];
pub(super) const RUNWAY_ROUTES: &[AuthRoute] = &[runway_route()];
pub(super) const PIXVERSE_ROUTES: &[AuthRoute] = &[pixverse_route()];
pub(super) const DEEPGRAM_ROUTES: &[AuthRoute] = &[deepgram_route()];
pub(super) const ELEVENLABS_ROUTES: &[AuthRoute] = &[elevenlabs_route()];
pub(super) const COMFY_ROUTES: &[AuthRoute] = &[AuthRoute::new(
    AuthKind::None,
    "Local ComfyUI endpoint",
    AuthStatus::Supported,
    BillingMode::Local,
    "Runs on the operator's machine; loopback HTTP only, with an optional bearer token stored by reference. No cloud billing.",
)];

pub(super) const fn openai_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "OpenAI Platform API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Platform key billed to the OpenAI project; Sora video, Images, Audio and chat image input share it.",
    )
}
pub(super) const fn google_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "Gemini API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Google AI Studio key sent as x-goog-api-key against the native Gemini API.",
    )
}
pub(super) const fn xai_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "xAI API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "xAI key billed per call; consumer SuperGrok OAuth is not used for media.",
    )
}
pub(super) const fn minimax_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "MiniMax API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "MiniMax open-platform key; international and China hosts are separate accounts.",
    )
}
pub(super) const fn fal_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "fal API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "fal key sent as 'Key <key>' to the queue API; the selected model decides billing.",
    )
}
pub(super) const fn runway_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "Runway API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Runway API key with the required X-Runway-Version header; billed per task.",
    )
}
pub(super) const fn pixverse_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "PixVerse API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "PixVerse OpenAPI key sent as API-KEY with a per-request trace id.",
    )
}
pub(super) const fn deepgram_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "Deepgram API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "Deepgram key sent as 'Token <key>'; usage is metered per audio minute or character.",
    )
}
pub(super) const fn elevenlabs_route() -> AuthRoute {
    AuthRoute::new(
        AuthKind::ApiKey,
        "ElevenLabs API key",
        AuthStatus::Supported,
        BillingMode::PayAsYouGo,
        "ElevenLabs key sent as xi-api-key; subscription quota and character usage are provider-side.",
    )
}
