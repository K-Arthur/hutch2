pub(crate) mod checks;
pub(crate) mod checks_config;
mod config;
pub(crate) mod diff;
mod finalize;
mod gate;
mod gate_record;
mod gate_retry;
pub(crate) mod permission;
mod process;
mod protocol;
mod record;
mod review;
mod session;
pub(crate) mod settings;
mod trace;

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::store::Store;
use crate::time::unix_millis;

pub use settings::CodingSettings;

#[derive(Clone, Debug)]
pub struct CodingError {
    pub code: &'static str,
    pub message: String,
}

impl CodingError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_request", message)
    }
}

impl fmt::Display for CodingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CodingError {}

pub struct CodingStart {
    pub prompt: String,
    pub bot_id: String,
    pub chat_id: String,
}

pub(super) struct LaneContext {
    pub store: Arc<Store>,
    pub policy: Arc<PolicyGate>,
    pub attribution: Arc<crate::provider::proxy::ProxyAttribution>,
    pub proxy_base: String,
    pub app_data: PathBuf,
    pub settings: CodingSettings,
    pub shutdown: AtomicBool,
}

struct ActiveSession {
    run_id: String,
    control: Sender<session::Control>,
    join: Option<JoinHandle<()>>,
    finished: Arc<AtomicBool>,
}

struct Prepared {
    run_id: String,
    payload: session::StartPayload,
    workspace: PathBuf,
    provider: String,
    model: String,
    config_path: PathBuf,
    config_hash: String,
}

pub struct CodingLane {
    context: Arc<LaneContext>,
    active: Mutex<Option<ActiveSession>>,
    counter: AtomicU64,
}

impl CodingLane {
    pub fn new(
        store: Arc<Store>,
        policy: Arc<PolicyGate>,
        attribution: Arc<crate::provider::proxy::ProxyAttribution>,
        proxy_base: String,
        app_data: PathBuf,
        settings: CodingSettings,
    ) -> Self {
        Self {
            context: Arc::new(LaneContext {
                store,
                policy,
                attribution,
                proxy_base,
                app_data,
                settings,
                shutdown: AtomicBool::new(false),
            }),
            active: Mutex::new(None),
            counter: AtomicU64::new(1),
        }
    }

    pub fn start(&self, request: CodingStart) -> Result<Json, CodingError> {
        validate_request(&request)?;
        self.prune_finished();
        if lock(&self.active).is_some() {
            return Err(CodingError::new(
                "run_active",
                "a coding run is already active",
            ));
        }
        let prepared = self.prepare(&request)?;
        let spawned = session::spawn(Arc::clone(&self.context), prepared.payload.clone());
        let (started, spawned) = self.wait_started(spawned)?;
        let binding = binding_json(&request, &prepared, &started);
        if let Err(error) = record::append_binding(&self.context.store, &prepared.run_id, &binding)
        {
            let _ = spawned.control.send(session::Control::Shutdown);
            let _ = spawned.join.join();
            return Err(error);
        }
        *lock(&self.active) = Some(ActiveSession {
            run_id: prepared.run_id.clone(),
            control: spawned.control,
            join: Some(spawned.join),
            finished: spawned.finished,
        });
        let detail = self
            .context
            .store
            .run(&prepared.run_id)
            .map_err(|error| CodingError::new("backend_error", error.to_string()))?
            .ok_or_else(|| CodingError::new("backend_error", "coding run did not start"))?;
        Ok(detail.run.to_json())
    }

    fn prepare(&self, request: &CodingStart) -> Result<Prepared, CodingError> {
        let bot = crate::bots::config::load_optional(&self.context.app_data, &request.bot_id)
            .map_err(CodingError::invalid)?
            .ok_or_else(|| {
                CodingError::new("unknown_bot", format!("unknown bot {}", request.bot_id))
            })?;
        let workspace = settings::resolve_workspace(&self.context.app_data, &bot.workspace)?;
        let (provider, model) = settings::select_model(&self.context.app_data, &request.bot_id)?;
        let run_id = format!(
            "run-{}-{}",
            unix_millis(),
            self.counter.fetch_add(1, Ordering::SeqCst)
        );
        let dirs = settings::RunDirs::new(&self.context.app_data, &run_id);
        let rendered = config::render(&dirs, &model, &self.context.proxy_base, &workspace)?;
        config::verify_effective(&rendered.path)?;
        let payload = session::StartPayload {
            run_id: run_id.clone(),
            prompt: request.prompt.trim().to_string(),
            bot_id: request.bot_id.clone(),
            chat_id: request.chat_id.clone(),
            workspace: workspace.clone(),
            provider: provider.clone(),
            model: model.clone(),
            routing_chain: vec![format!("{provider}/{model}")],
            routing_index: 0,
            dirs,
            binary: self.context.settings.resolve_binary(),
        };
        Ok(Prepared {
            run_id,
            payload,
            workspace,
            provider,
            model,
            config_path: rendered.path,
            config_hash: rendered.hash,
        })
    }

    fn wait_started(
        &self,
        spawned: session::Spawned,
    ) -> Result<(session::Started, session::Spawned), CodingError> {
        let timeout = self.context.settings.start_timeout + Duration::from_secs(5);
        match spawned.ready.recv_timeout(timeout) {
            Ok(Ok(started)) => Ok((started, spawned)),
            Ok(Err(error)) => {
                let _ = spawned.control.send(session::Control::Shutdown);
                let _ = spawned.join.join();
                Err(error)
            }
            Err(_) => {
                let _ = spawned.control.send(session::Control::Shutdown);
                let _ = spawned.join.join();
                Err(CodingError::new(
                    "backend_error",
                    "OpenCode did not start the coding session in time",
                ))
            }
        }
    }

    pub fn cancel(&self, run_id: &str) -> Result<bool, CodingError> {
        let active = lock(&self.active);
        let Some(session) = active.as_ref() else {
            return Ok(false);
        };
        if session.run_id != run_id {
            return Ok(false);
        }
        session
            .control
            .send(session::Control::Cancel)
            .map_err(|_| {
                CodingError::new("backend_error", "coding session is no longer reachable")
            })?;
        Ok(true)
    }

    pub fn diff(&self, run_id: &str) -> Result<Option<Json>, CodingError> {
        record::projection(&self.context.store, run_id)
            .map_err(|message| CodingError::new("backend_error", message))
    }

    pub fn apply(&self, run_id: &str) -> Result<Json, CodingError> {
        let artifact = self.require_artifact(run_id)?;
        let dirs = settings::RunDirs::new(&self.context.app_data, run_id);
        let workspace = artifact_workspace(&artifact)?;
        let mut changes = diff::change_list_from_artifact(&artifact)?;
        let snapshot = diff::snapshot::load(&dirs.baseline_dir)?;
        diff::apply_changes(&workspace, &dirs, &mut changes, &snapshot)?;
        let resolution = Json::object(vec![
            ("artifact_kind", Json::string("coding_diff_resolution")),
            ("artifact_id", Json::string(artifact_id(&artifact))),
            ("run_id", Json::string(run_id)),
            ("state", Json::string(diff::applied_state(&changes))),
            (
                "files",
                Json::Array(changes.iter().map(diff::FileChange::to_json).collect()),
            ),
            ("resolved_at", Json::string(crate::time::now_rfc3339())),
        ]);
        record::append_resolution(
            &self.context.store,
            run_id,
            artifact_id(&artifact),
            &resolution,
        )?;
        self.diff(run_id)?
            .ok_or_else(|| CodingError::new("backend_error", "artifact disappeared"))
    }

    pub fn discard(&self, run_id: &str) -> Result<Json, CodingError> {
        let artifact = self.require_artifact(run_id)?;
        let dirs = settings::RunDirs::new(&self.context.app_data, run_id);
        let workspace = artifact_workspace(&artifact)?;
        let changes = diff::change_list_from_artifact(&artifact)?;
        diff::discard_changes(&workspace, &dirs, &changes)?;
        let raw = Json::object(vec![
            ("artifact_kind", Json::string("coding_diff_discarded")),
            ("artifact_id", Json::string(artifact_id(&artifact))),
            ("run_id", Json::string(run_id)),
            ("state", Json::string("discarded")),
            ("discarded_at", Json::string(crate::time::now_rfc3339())),
        ]);
        record::append_discard(&self.context.store, run_id, artifact_id(&artifact), &raw)?;
        self.diff(run_id)?
            .ok_or_else(|| CodingError::new("backend_error", "artifact disappeared"))
    }

    pub fn shutdown(&self) {
        self.context.shutdown.store(true, Ordering::SeqCst);
        let active = lock(&self.active).take();
        if let Some(mut active) = active {
            let _ = active.control.send(session::Control::Shutdown);
            if let Some(join) = active.join.take() {
                let _ = join.join();
            }
        }
    }

    fn prune_finished(&self) {
        let mut guard = lock(&self.active);
        let finished = guard.as_ref().is_some_and(|session| {
            session.finished.load(Ordering::SeqCst)
                || self
                    .context
                    .store
                    .run(&session.run_id)
                    .ok()
                    .flatten()
                    .is_some_and(|detail| detail.run.terminal)
        });
        if finished
            && let Some(mut session) = guard.take()
            && let Some(join) = session.join.take()
        {
            let _ = join.join();
        }
    }

    fn require_artifact(&self, run_id: &str) -> Result<Json, CodingError> {
        self.prune_finished();
        if lock(&self.active)
            .as_ref()
            .is_some_and(|session| session.run_id == run_id)
        {
            return Err(CodingError::new(
                "run_active",
                "the coding session is still running",
            ));
        }
        self.diff(run_id)?
            .ok_or_else(|| CodingError::new("not_found", "no coding diff artifact for this run"))
    }
}

impl Drop for CodingLane {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn validate_request(request: &CodingStart) -> Result<(), CodingError> {
    if request.prompt.trim().is_empty() {
        return Err(CodingError::invalid("prompt must not be empty"));
    }
    if request.bot_id.trim().is_empty() {
        return Err(CodingError::invalid("bot_id must not be empty"));
    }
    if request.chat_id.trim().is_empty() {
        return Err(CodingError::invalid("chat_id must not be empty"));
    }
    Ok(())
}

fn binding_json(request: &CodingStart, prepared: &Prepared, started: &session::Started) -> Json {
    Json::object(vec![
        ("binding_kind", Json::string("coding_run_binding")),
        ("run_id", Json::string(&prepared.run_id)),
        ("bot_id", Json::string(&request.bot_id)),
        ("chat_id", Json::string(&request.chat_id)),
        (
            "workspace",
            Json::string(prepared.workspace.to_string_lossy()),
        ),
        ("backend", Json::string("opencode")),
        ("provider", Json::string(&prepared.provider)),
        ("model", Json::string(&prepared.model)),
        ("session_id", Json::string(&started.session_id)),
        ("pid", Json::from(started.pid)),
        (
            "config_path",
            Json::string(prepared.config_path.to_string_lossy()),
        ),
        ("config_sha256", Json::string(&prepared.config_hash)),
    ])
}

fn artifact_workspace(artifact: &Json) -> Result<PathBuf, CodingError> {
    artifact
        .get("workspace")
        .and_then(Json::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| CodingError::new("backend_error", "artifact has no workspace"))
}

fn artifact_id(artifact: &Json) -> &str {
    artifact
        .get("artifact_id")
        .and_then(Json::as_str)
        .unwrap_or("diff")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
