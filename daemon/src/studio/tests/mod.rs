//! Unit-test support for Creator Studio adapters and secret scrubbing.

mod hardening;
mod oauth;
mod oauth_apps;
mod phase4_common;
mod phase4_publishers;
mod phase4_tokens;
mod platform_settings;
mod platform_settings_extra;
mod preflight;
mod publishers;
mod secrets;
mod settings;
mod staging;

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::json::{self, Json};
use crate::provider::credentials::{CredentialStore, SecretAction, SecretReply, SecretRequest};
use crate::provider::{BinaryHttpRequest, HttpRequest, HttpResponse, HttpTransport};
use crate::store::Store;
use crate::studio::StudioService;

static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Reply {
    pub fn ok(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn status(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

#[derive(Clone, Debug)]
pub struct Recorded {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

pub struct FakeTransport {
    replies: Mutex<VecDeque<Reply>>,
    requests: Mutex<Vec<Recorded>>,
}

impl FakeTransport {
    pub fn new(replies: Vec<Reply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    pub fn recorded(&self) -> Vec<Recorded> {
        self.requests.lock().expect("requests").clone()
    }

    fn next(&self, record: Recorded) -> Reply {
        self.requests.lock().expect("requests").push(record);
        self.replies
            .lock()
            .expect("replies")
            .pop_front()
            .unwrap_or_else(|| Reply::ok("{}"))
    }
}

impl HttpTransport for FakeTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let reply = self.next(Recorded {
            method: request.method.clone(),
            url: request.url.clone(),
            headers: request.headers.clone(),
            body: request.body.clone().unwrap_or_default(),
        });
        Ok(HttpResponse {
            status: reply.status,
            body: reply.body,
        })
    }

    fn send_bytes_with_headers(
        &self,
        request: &BinaryHttpRequest,
    ) -> Result<(HttpResponse, Vec<(String, String)>), String> {
        let reply = self.next(Recorded {
            method: request.method.clone(),
            url: request.url.clone(),
            headers: request.headers.clone(),
            body: String::from_utf8_lossy(&request.body).to_string(),
        });
        Ok((
            HttpResponse {
                status: reply.status,
                body: reply.body,
            },
            reply.headers,
        ))
    }
}

pub struct FakeCredentials {
    values: Mutex<BTreeMap<String, String>>,
}

impl FakeCredentials {
    pub fn new() -> Self {
        Self {
            values: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn stored(&self, reference: &str) -> Option<String> {
        self.values.lock().expect("values").get(reference).cloned()
    }
}

impl CredentialStore for FakeCredentials {
    fn execute(&self, request: SecretRequest) -> Result<SecretReply, String> {
        let mut values = self.values.lock().expect("values");
        let reference = request.reference().to_string();
        match request.action() {
            SecretAction::Resolve => values
                .get(&reference)
                .cloned()
                .map(SecretReply::Value)
                .ok_or_else(|| format!("credential {reference} is absent")),
            SecretAction::Store => {
                let secret = request.secret().unwrap_or("").to_string();
                values.insert(reference, secret);
                Ok(SecretReply::Stored)
            }
            SecretAction::Remove => Ok(SecretReply::Removed(values.remove(&reference).is_some())),
            SecretAction::Present => Ok(SecretReply::Present(values.contains_key(&reference))),
        }
    }
}

pub struct TestContext {
    pub service: StudioService,
    pub app_data: PathBuf,
    pub workspace: PathBuf,
    pub transport: Arc<FakeTransport>,
    pub credentials: Arc<FakeCredentials>,
}

impl Drop for TestContext {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.app_data);
    }
}

struct Parts {
    root: PathBuf,
    app_data: PathBuf,
    workspace: PathBuf,
    store: Arc<Store>,
    credentials: Arc<FakeCredentials>,
    transport: Arc<FakeTransport>,
}

fn parts(name: &str, replies: Vec<Reply>) -> Parts {
    let sequence = NEXT.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!(
        "hutch-studio-unit-{name}-{}-{sequence}",
        std::process::id()
    ));
    let app_data = root.join("app-data");
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&app_data).expect("app data");
    std::fs::create_dir_all(&workspace).expect("workspace");
    Parts {
        store: Arc::new(
            Store::open(app_data.join("transcript").join("events.jsonl")).expect("store"),
        ),
        credentials: Arc::new(FakeCredentials::new()),
        transport: Arc::new(FakeTransport::new(replies)),
        root,
        app_data,
        workspace,
    }
}

fn service_of(parts: &Parts) -> StudioService {
    StudioService::with_transport(
        parts.app_data.clone(),
        parts.workspace.clone(),
        parts.store.clone(),
        parts.credentials.clone(),
        parts.transport.clone(),
    )
}

pub fn context(name: &str, replies: Vec<Reply>) -> TestContext {
    let parts = parts(name, replies);
    TestContext {
        service: service_of(&parts),
        app_data: parts.app_data,
        workspace: parts.workspace,
        transport: parts.transport,
        credentials: parts.credentials,
    }
}

/// A context whose service is shared, for flows that run on their own thread.
pub struct SharedContext {
    pub service: Arc<StudioService>,
    pub app_data: PathBuf,
    pub transport: Arc<FakeTransport>,
    pub credentials: Arc<FakeCredentials>,
    root: PathBuf,
}

impl Drop for SharedContext {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub fn shared_context(name: &str, replies: Vec<Reply>) -> SharedContext {
    let parts = parts(name, replies);
    SharedContext {
        service: Arc::new(service_of(&parts)),
        app_data: parts.app_data,
        transport: parts.transport,
        credentials: parts.credentials,
        root: parts.root,
    }
}

pub fn media_file(ctx: &TestContext, relative: &str, bytes: &[u8]) -> Json {
    let path = ctx.workspace.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(&path, bytes).expect("media");
    Json::object(vec![
        ("path", Json::string(relative)),
        ("sha256", Json::string(crate::sha256::sha256_hex(bytes))),
        ("duration_us", Json::from(34_000_000u64)),
        ("width", Json::from(1080u64)),
        ("height", Json::from(1920u64)),
        ("file_size_bytes", Json::from(bytes.len() as u64)),
    ])
}

pub fn ready_short(
    ctx: &TestContext,
    platform: &str,
    mode: &str,
    account_id: Option<&str>,
) -> (String, String) {
    let plan = ctx
        .service
        .create_plan(&Json::object(vec![(
            "campaign",
            Json::object(vec![("name", Json::string("Unit"))]),
        )]))
        .expect("plan");
    let plan_id = plan
        .get("plan_id")
        .and_then(Json::as_str)
        .expect("id")
        .to_string();
    let media = media_file(ctx, "renders/short.mp4", b"vertical-video-bytes");
    let mut fields = vec![
        ("platform", Json::string(platform)),
        ("publish_mode", Json::string(mode)),
        (
            "copy",
            Json::object(vec![("title", Json::string("Unit cut"))]),
        ),
        ("media", media),
    ];
    if let Some(account_id) = account_id {
        fields.push(("account_id", Json::string(account_id)));
    }
    let item = ctx
        .service
        .add_item(&plan_id, &Json::object(fields))
        .expect("item");
    let item_id = item
        .get("item_id")
        .and_then(Json::as_str)
        .expect("item id")
        .to_string();
    approve_ready(ctx, &plan_id, &item_id);
    (plan_id, item_id)
}

fn approve_ready(ctx: &TestContext, plan_id: &str, item_id: &str) {
    ctx.service.submit_item(plan_id, item_id).expect("submit");
    let slot = Json::object(vec![(
        "scheduled_for",
        Json::string("2099-01-01T00:00:00Z"),
    )]);
    ctx.service
        .schedule_item(plan_id, item_id, &slot)
        .expect("schedule");
    let approval = Json::object(vec![
        ("approved", Json::from(true)),
        ("decided_by", Json::string("unit")),
    ]);
    ctx.service
        .approve_item(plan_id, item_id, &approval)
        .expect("approve");
}

pub fn connect_youtube(ctx: &TestContext, access: &str, refresh: &str) -> Json {
    let tokens = Json::object(vec![
        ("access_token", Json::string(access)),
        ("refresh_token", Json::string(refresh)),
        ("client_id", Json::string("client-id")),
        ("client_secret", Json::string("client-secret")),
        ("expires_in", Json::from(3600u64)),
    ]);
    let fields = vec![
        ("platform", Json::string("youtube")),
        ("account_id", Json::string("acct_yt_1")),
        ("label", Json::string("YouTube unit")),
        ("tokens", tokens),
    ];
    crate::studio::accounts::upsert_account(&ctx.service, &Json::object(fields)).expect("account")
}

pub fn plan_json(ctx: &TestContext, plan_id: &str) -> Json {
    let text = std::fs::read_to_string(
        ctx.app_data
            .join("studio")
            .join("plans")
            .join(format!("{plan_id}.json")),
    )
    .expect("plan file");
    json::parse(&text).expect("plan json")
}
