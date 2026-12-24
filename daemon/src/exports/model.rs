use crate::json::Json;
use crate::store::RunView;
use crate::versions::{EXPORT_SCHEMA, EXPORT_SCHEMA_VERSION};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Markdown,
    Json,
}

impl ExportFormat {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "markdown" => Some(Self::Markdown),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Json => "json",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Markdown => "text/markdown; charset=utf-8",
            Self::Json => "application/json; charset=utf-8",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub assistant_id: String,
    pub assistant_name: String,
}

impl Default for SessionInfo {
    fn default() -> Self {
        Self {
            id: "session".to_string(),
            title: "Untitled session".to_string(),
            kind: "chat".to_string(),
            assistant_id: "default".to_string(),
            assistant_name: "Hutch".to_string(),
        }
    }
}

impl SessionInfo {
    pub fn from_run(run: &RunView) -> Self {
        Self {
            id: run
                .session_id
                .clone()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| run.run_id.clone()),
            title: "Hutch session".to_string(),
            kind: "chat".to_string(),
            assistant_id: if run.bot_id.trim().is_empty() {
                "default".to_string()
            } else {
                run.bot_id.clone()
            },
            assistant_name: "Hutch".to_string(),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("title", Json::string(&self.title)),
            ("kind", Json::string(&self.kind)),
            ("assistant_id", Json::string(&self.assistant_id)),
            ("assistant_name", Json::string(&self.assistant_name)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct ExportRequest {
    pub format: ExportFormat,
    pub run_ids: Vec<String>,
    pub session: SessionInfo,
    pub allow_live_private: bool,
}

#[derive(Clone, Debug)]
pub struct ExportOutcome {
    pub format: ExportFormat,
    pub filename: String,
    pub content: String,
    pub run_ids: Vec<String>,
    pub record_count: usize,
    pub exported_at: String,
}

impl ExportOutcome {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("schema_version", Json::string(EXPORT_SCHEMA_VERSION)),
            ("export_schema", Json::string(EXPORT_SCHEMA)),
            ("format", Json::string(self.format.as_str())),
            ("content_type", Json::string(self.format.content_type())),
            ("filename", Json::string(&self.filename)),
            ("content", Json::string(&self.content)),
            (
                "run_ids",
                Json::Array(self.run_ids.iter().cloned().map(Json::String).collect()),
            ),
            ("record_count", Json::from(self.record_count)),
            ("exported_at", Json::string(&self.exported_at)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct ExportError {
    pub code: &'static str,
    pub message: String,
    pub status: u16,
    pub retryable: bool,
    pub details: Option<Json>,
}

impl ExportError {
    pub fn new(code: &'static str, message: impl Into<String>, status: u16) -> Self {
        Self {
            code,
            message: message.into(),
            status,
            retryable: false,
            details: None,
        }
    }

    pub fn with_details(mut self, details: Json) -> Self {
        self.details = Some(details);
        self
    }

    pub fn retryable(mut self) -> Self {
        self.retryable = true;
        self
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new("invalid_request", message, 400)
    }

    pub fn invalid_format() -> Self {
        Self::new("invalid_format", "format must be markdown or json", 400)
    }

    pub fn run_ids_required() -> Self {
        Self::new("run_ids_required", "run_ids must be a non-empty array", 400)
    }

    pub fn too_many_runs() -> Self {
        Self::new("too_many_runs", "at most 200 run ids are allowed", 400)
    }

    pub fn invalid_run_id(message: impl Into<String>) -> Self {
        Self::new("invalid_run_id", message, 400)
    }

    pub fn invalid_session(message: impl Into<String>) -> Self {
        Self::new("invalid_session", message, 400)
    }

    pub fn run_not_found(run_id: &str) -> Self {
        Self::new("run_not_found", format!("run {run_id} was not found"), 404)
            .with_details(Json::object(vec![("run_id", Json::string(run_id))]))
    }

    pub fn private_not_exportable(message: impl Into<String>) -> Self {
        Self::new("private_run_not_exportable", message, 403)
    }

    pub fn scrub_unavailable() -> Self {
        Self::new(
            "scrub_unavailable",
            "the secret scrub could not run, so nothing was exported",
            503,
        )
        .retryable()
    }

    pub fn too_large() -> Self {
        Self::new(
            "export_too_large",
            "the exported transcript exceeds the 32 MiB limit",
            422,
        )
    }

    pub fn store_error(message: impl Into<String>) -> Self {
        Self::new("backend_error", message, 502).retryable()
    }
}
