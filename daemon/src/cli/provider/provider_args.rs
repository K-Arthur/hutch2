//! Fetch option assembly for the provider CLI.

use hutch_daemon::provider::{AuthMethod, FetchOptions, ModelSpec, ProviderKind};

use super::super::options::Options;

pub(super) fn fetch_options(
    options: &Options,
    provider_id: &str,
    kind: Option<ProviderKind>,
    models: Vec<ModelSpec>,
) -> Result<FetchOptions, String> {
    Ok(FetchOptions {
        provider_id: provider_id.to_string(),
        kind,
        display_name: options.value("display-name").map(str::to_string),
        api_base: options.value("api-base").map(str::to_string),
        auth_method: options
            .value("auth-method")
            .map(AuthMethod::parse)
            .transpose()?,
        credential_ref: options.value("credential-ref").map(str::to_string),
        models,
        sort: options.value("sort").map(str::to_string),
        region: options.value("region").map(str::to_string),
        organization: options.value("organization").map(str::to_string),
        project: options.value("project").map(str::to_string),
        api_version: options.value("api-version").map(str::to_string),
        headers: options.headers()?,
    })
}
