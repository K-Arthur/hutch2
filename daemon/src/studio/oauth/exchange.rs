//! Turn an authorization code into a stored account: the provider's token
//! reply, the signed-in identity and the body `accounts::upsert_account`
//! persists (tokens land in the OS keychain there, never in a file).

use crate::json::Json;
use crate::provider::{HttpRequest, HttpTransport};
use crate::studio::StudioService;
use crate::studio::publisher::{bearer_headers, form_post};
use crate::studio::util::slug;

use super::apps::App;
use super::profile::Profile;

pub struct Job {
    pub profile: &'static Profile,
    pub app: App,
    pub redirect_uri: String,
    pub verifier: Option<String>,
    pub account_id: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug)]
pub struct Failure {
    pub code: String,
    pub message: String,
}

impl Failure {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    refresh_expires_in: Option<u64>,
    scopes: Vec<String>,
    external_id: Option<String>,
}

struct Identity {
    external_id: String,
    handle: Option<String>,
}

fn form_headers() -> Vec<(String, String)> {
    vec![
        (
            "Content-Type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        ),
        ("Cache-Control".to_string(), "no-cache".to_string()),
    ]
}

fn rejection(platform: &str, status: u16, body: &Json) -> Failure {
    let reason = ["error_description", "error_message", "error"]
        .iter()
        .find_map(|key| body.get(key).and_then(Json::as_str))
        .unwrap_or("no reason given");
    let code = if (400..500).contains(&status) {
        "oauth_rejected"
    } else {
        "provider_unavailable"
    };
    let reason: String = reason.chars().take(160).collect();
    Failure::new(
        code,
        format!("{platform} refused the sign-in (HTTP {status}): {reason}"),
    )
}

fn token_reply(platform: &str, status: u16, body: &Json) -> Result<Tokens, Failure> {
    if status != 200 {
        return Err(rejection(platform, status, body));
    }
    let root = body
        .get("data")
        .and_then(Json::as_array)
        .and_then(<[Json]>::first)
        .unwrap_or(body);
    let access_token = root
        .get("access_token")
        .and_then(Json::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Failure::new("token_missing", format!("{platform} sent no access token")))?;
    let text = |key: &str| root.get(key).and_then(Json::as_str).map(str::to_string);
    let scope_text = text("scope")
        .or_else(|| text("permissions"))
        .unwrap_or_default();
    let scopes = scope_text
        .split([' ', ','])
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect();
    let external = text("open_id").or_else(|| {
        root.get("user_id").map(|value| {
            value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_string)
        })
    });
    Ok(Tokens {
        access_token: access_token.to_string(),
        refresh_token: text("refresh_token").filter(|token| !token.is_empty()),
        expires_in: root.get("expires_in").and_then(Json::as_u64),
        refresh_expires_in: root.get("refresh_expires_in").and_then(Json::as_u64),
        scopes,
        external_id: external,
    })
}

fn post_form(
    transport: &dyn HttpTransport,
    job: &Job,
    fields: &[(&str, &str)],
) -> Result<Tokens, Failure> {
    let platform = job.profile.label;
    let (status, body) = form_post(transport, job.profile.token_url, form_headers(), fields)
        .map_err(|err| Failure::new("transport_error", err.message))?;
    token_reply(platform, status, &body)
}

fn authorization_fields<'a>(job: &'a Job, code: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut fields = vec![
        (job.profile.client_param, job.app.client_id.as_str()),
        ("client_secret", job.app.client_secret.as_str()),
        ("code", code),
        ("grant_type", "authorization_code"),
        ("redirect_uri", job.redirect_uri.as_str()),
    ];
    if let Some(verifier) = &job.verifier {
        fields.push(("code_verifier", verifier.as_str()));
    }
    fields
}

fn exchange_tokens(
    transport: &dyn HttpTransport,
    job: &Job,
    code: &str,
) -> Result<Tokens, Failure> {
    let short = post_form(transport, job, &authorization_fields(job, code))?;
    if job.profile.platform != "instagram" {
        return Ok(short);
    }
    let url = format!(
        "https://graph.instagram.com/access_token?grant_type=ig_exchange_token&client_secret={}&access_token={}",
        crate::subscription::encoding::percent_encode(&job.app.client_secret),
        crate::subscription::encoding::percent_encode(&short.access_token)
    );
    let request = HttpRequest {
        method: "GET".to_string(),
        url,
        headers: Vec::new(),
        body: None,
    };
    let reply = transport.send(&request).map_err(|_| {
        Failure::new(
            "transport_error",
            "Instagram long-lived token request failed",
        )
    })?;
    let body = crate::json::parse(&reply.body).unwrap_or(Json::Null);
    let mut long = token_reply("Instagram", reply.status, &body)?;
    long.external_id = short.external_id;
    long.scopes = short.scopes;
    Ok(long)
}

fn get_json(
    transport: &dyn HttpTransport,
    url: &str,
    token: &str,
    platform: &str,
) -> Result<Json, Failure> {
    let request = HttpRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: bearer_headers(token, vec![]),
        body: None,
    };
    let reply = transport.send(&request).map_err(|_| {
        Failure::new(
            "transport_error",
            format!("{platform} profile request failed"),
        )
    })?;
    let body = crate::json::parse(&reply.body).unwrap_or(Json::Null);
    if reply.status == 200 {
        Ok(body)
    } else {
        Err(rejection(platform, reply.status, &body))
    }
}

fn identity(
    transport: &dyn HttpTransport,
    job: &Job,
    tokens: &Tokens,
) -> Result<Identity, Failure> {
    let token = tokens.access_token.as_str();
    match job.profile.platform {
        "youtube" => youtube_identity(transport, token),
        "tiktok" => tiktok_identity(transport, token, tokens),
        _ => instagram_identity(transport, token, tokens),
    }
}

fn youtube_identity(transport: &dyn HttpTransport, token: &str) -> Result<Identity, Failure> {
    let url = "https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true";
    let body = get_json(transport, url, token, "YouTube")?;
    let channel = body
        .get("items")
        .and_then(Json::as_array)
        .and_then(<[Json]>::first)
        .ok_or_else(|| {
            Failure::new(
                "no_channel",
                "This Google account has no YouTube channel to publish to",
            )
        })?;
    let snippet = channel.get("snippet");
    let pick = |key: &str| {
        snippet
            .and_then(|item| item.get(key))
            .and_then(Json::as_str)
    };
    Ok(Identity {
        external_id: channel
            .get("id")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string(),
        handle: pick("customUrl")
            .or_else(|| pick("title"))
            .map(str::to_string),
    })
}

fn tiktok_identity(
    transport: &dyn HttpTransport,
    token: &str,
    tokens: &Tokens,
) -> Result<Identity, Failure> {
    let url = "https://open.tiktokapis.com/v2/user/info/?fields=open_id,display_name";
    let body = get_json(transport, url, token, "TikTok")?;
    let user = body.get("data").and_then(|data| data.get("user"));
    let pick = |key: &str| user.and_then(|item| item.get(key)).and_then(Json::as_str);
    let open_id = pick("open_id")
        .map(str::to_string)
        .or_else(|| tokens.external_id.clone());
    Ok(Identity {
        external_id: open_id
            .ok_or_else(|| Failure::new("no_account", "TikTok did not identify the account"))?,
        handle: pick("display_name").map(str::to_string),
    })
}

fn instagram_identity(
    transport: &dyn HttpTransport,
    token: &str,
    tokens: &Tokens,
) -> Result<Identity, Failure> {
    let url = "https://graph.instagram.com/v26.0/me?fields=user_id,username";
    let body = get_json(transport, url, token, "Instagram")?;
    let user_id = body
        .get("user_id")
        .map(|value| {
            value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_string)
        })
        .or_else(|| tokens.external_id.clone());
    Ok(Identity {
        external_id: user_id
            .ok_or_else(|| Failure::new("no_account", "Instagram did not identify the account"))?,
        handle: body
            .get("username")
            .and_then(Json::as_str)
            .map(|name| format!("@{name}")),
    })
}

fn required_scope(platform: &str) -> &'static str {
    match platform {
        "youtube" => "https://www.googleapis.com/auth/youtube.upload",
        "tiktok" => "video.upload",
        _ => "instagram_business_content_publish",
    }
}

fn check_scopes(job: &Job, tokens: &Tokens) -> Result<(), Failure> {
    let needed = required_scope(job.profile.platform);
    if tokens.scopes.is_empty() || tokens.scopes.iter().any(|scope| scope == needed) {
        return Ok(());
    }
    Err(Failure::new(
        "scope_missing",
        format!(
            "{} was approved without the publish permission. Connect again and keep every permission ticked.",
            job.profile.label
        ),
    ))
}

fn account_id_for(job: &Job, external_id: &str) -> String {
    if let Some(id) = &job.account_id {
        return id.clone();
    }
    let prefix = match job.profile.platform {
        "youtube" => "yt",
        "instagram" => "ig",
        _ => "tt",
    };
    format!("{prefix}_{}", slug(external_id, "account"))
}

/// Run the whole exchange and return the `accounts` upsert body.
pub fn complete(service: &StudioService, job: &Job, code: &str) -> Result<Json, Failure> {
    let transport = service.transport.as_ref();
    let tokens = exchange_tokens(transport, job, code)?;
    check_scopes(job, &tokens)?;
    let who = identity(transport, job, &tokens)?;
    let account_id = account_id_for(job, &who.external_id);
    let label = job.label.clone().unwrap_or_else(|| {
        format!(
            "{} · {}",
            job.profile.label,
            who.handle.as_deref().unwrap_or(&account_id)
        )
    });
    let bundle = Json::object(vec![
        ("access_token", Json::string(&tokens.access_token)),
        ("refresh_token", Json::from(tokens.refresh_token.clone())),
        ("token_type", Json::string("Bearer")),
        ("expires_in", Json::from(tokens.expires_in)),
        ("refresh_expires_in", Json::from(tokens.refresh_expires_in)),
        ("client_id", Json::string(&job.app.client_id)),
        ("client_secret", Json::string(&job.app.client_secret)),
        ("external_account_id", Json::string(&who.external_id)),
        (
            "scopes",
            Json::Array(tokens.scopes.iter().map(Json::string).collect()),
        ),
    ]);
    Ok(Json::object(vec![
        ("platform", Json::string(job.profile.platform)),
        ("account_id", Json::string(account_id)),
        ("label", Json::string(label)),
        ("handle", Json::from(who.handle)),
        ("external_account_id", Json::string(&who.external_id)),
        ("tokens", bundle),
    ]))
}
