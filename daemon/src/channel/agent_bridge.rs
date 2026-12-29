//! `POST /v1/agent-bridge/rpc`: the daemon end of the agent tool bridge.
//!
//! This route is authenticated by the bridge's own credentials, never by the
//! daemon token: the relay ZeroClaw starts does not hold that token, and the
//! daemon token does not open this route.

use std::net::TcpStream;
use std::sync::Arc;

use crate::agent_bridge::{self, BridgeTool, Context, Origin, Runner};
use crate::json::Json;
use crate::mail::MailService;
use crate::media::MediaService;
use crate::policy::PolicyGate;
use crate::studio::StudioService;

use super::{ChannelState, http};

pub(super) const PATH: &str = "/v1/agent-bridge/rpc";

struct Services {
    media: Arc<MediaService>,
    studio: Arc<StudioService>,
    mail: Arc<MailService>,
    app_data: std::path::PathBuf,
    store: Arc<crate::store::Store>,
    sessions: Arc<std::sync::Mutex<std::collections::HashMap<String, crate::skills::SkillSession>>>,
    computer: Arc<crate::computer::Computer>,
    gate: Arc<PolicyGate>,
}

impl Services {
    fn workspace(&self) -> std::path::PathBuf {
        self.gate.files().workspace.clone()
    }
}

impl Runner for Services {
    fn run(
        &self,
        run_id: &str,
        tool: &BridgeTool,
        arguments: &Json,
    ) -> Result<Json, (u16, String, String)> {
        match tool.origin {
            Origin::Media => self.media.call_tool(&tool.name, arguments),
            Origin::Studio => self.studio.call_tool(&tool.name, arguments),
            Origin::Skills => self.run_skill(run_id, &tool.name, arguments),
            Origin::Mail => crate::mail::tools::call(&self.mail, run_id, &tool.name, arguments),
            Origin::Computer => {
                let bot_id = self.run_bot(run_id)?;
                let workspace = self.workspace();
                self.computer
                    .call(run_id, &bot_id, &tool.name, arguments, &workspace)
            }
        }
    }

    fn classify(
        &self,
        run_id: &str,
        tool: &BridgeTool,
        arguments: &Json,
    ) -> Option<Result<crate::computer::classify::Classified, String>> {
        if tool.origin != Origin::Computer {
            return None;
        }
        let workspace = self.workspace();
        Some(
            self.run_bot(run_id)
                .map_err(|(_, _, message)| message)
                .and_then(|bot_id| {
                    self.computer
                        .classify(&bot_id, &tool.name, arguments, &workspace)
                }),
        )
    }

    fn approval_preview(
        &self,
        run_id: &str,
        tool: &BridgeTool,
        _arguments: &Json,
        judged: &crate::computer::classify::Classified,
        prompt: &str,
    ) -> Option<Result<Json, String>> {
        if tool.origin != Origin::Computer {
            return None;
        }
        Some(
            self.run_bot(run_id)
                .map_err(|(_, _, message)| message)
                .and_then(|bot_id| {
                    self.computer
                        .approval_preview(run_id, &bot_id, judged, prompt)
                }),
        )
    }

    fn revalidate(
        &self,
        run_id: &str,
        tool: &BridgeTool,
        arguments: &Json,
        expected: &crate::computer::classify::Classified,
    ) -> Result<(), String> {
        if tool.origin != Origin::Computer {
            return Ok(());
        }
        let bot_id = self.run_bot(run_id).map_err(|(_, _, message)| message)?;
        let workspace = self.workspace();
        self.computer
            .revalidate(&bot_id, &tool.name, arguments, expected, &workspace)
    }
}

impl Services {
    fn run_skill(
        &self,
        run_id: &str,
        name: &str,
        arguments: &Json,
    ) -> Result<Json, (u16, String, String)> {
        match name {
            "skill_catalog" => self.skill_catalog(run_id),
            "skill_use" => self.skill_use(run_id, arguments),
            "skill_read" => self.skill_read(run_id, arguments),
            other => Err((
                404,
                "skill_tool_unknown".to_string(),
                format!("unknown skill tool {other}"),
            )),
        }
    }

    fn skill_catalog(&self, run_id: &str) -> Result<Json, (u16, String, String)> {
        let bot_id = self.run_bot(run_id)?;
        let entries = crate::skills::catalog_for_bot(&self.app_data, &self.store, &bot_id)
            .map_err(skill_error)?;
        Ok(Json::Array(
            entries
                .iter()
                .map(|(skill, gate)| skill.summary_json(gate))
                .collect(),
        ))
    }

    fn skill_use(&self, run_id: &str, arguments: &Json) -> Result<Json, (u16, String, String)> {
        let id = required_arg(arguments, "id")?;
        let mut sessions = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let session = sessions.entry(format!("run:{run_id}")).or_default();
        let active = session
            .activate_for_run(&self.app_data, &self.store, run_id, id)
            .map_err(skill_error)?;
        Ok(active.to_json())
    }

    fn skill_read(&self, run_id: &str, arguments: &Json) -> Result<Json, (u16, String, String)> {
        let id = required_arg(arguments, "id")?;
        let path = required_arg(arguments, "path")?;
        let mut sessions = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let session = sessions.entry(format!("run:{run_id}")).or_default();
        let read = session
            .read_reference_for_run(&self.app_data, &self.store, run_id, id, path)
            .map_err(skill_error)?;
        Ok(read.to_json())
    }

    fn run_bot(&self, run_id: &str) -> Result<String, (u16, String, String)> {
        let detail = self
            .store
            .run(run_id)
            .map_err(|error| (500, "store_error".to_string(), error.to_string()))?
            .ok_or_else(|| {
                (
                    404,
                    "run_not_found".to_string(),
                    "run not found".to_string(),
                )
            })?;
        Ok(detail.run.bot_id)
    }
}

fn required_arg<'a>(arguments: &'a Json, key: &str) -> Result<&'a str, (u16, String, String)> {
    arguments
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| (400, "bad_request".to_string(), format!("{key} is required")))
}

fn skill_error(error: String) -> (u16, String, String) {
    let code = error
        .split(':')
        .next()
        .unwrap_or("skill_error")
        .trim()
        .to_string();
    let status = if error.contains("unknown skill") {
        404
    } else if error.starts_with("skill_path_refused") || error.starts_with("skill_binary_refused") {
        400
    } else if error.starts_with("skill_denied") {
        403
    } else {
        409
    };
    (status, code, error)
}

pub(super) fn serve(
    state: &Arc<ChannelState>,
    request: &http::Request,
    stream: &mut TcpStream,
) -> std::io::Result<()> {
    if request.method != "POST" {
        return respond(stream, 405, None);
    }
    let bearer = request
        .header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or("");
    let message = match request.json() {
        Ok(message) => message,
        Err(error) => {
            let body = Json::object(vec![("error", Json::string(error.to_string()))]);
            return respond(stream, 400, Some(&body));
        }
    };
    let services = Services {
        media: Arc::clone(&state.media),
        studio: Arc::clone(&state.studio),
        mail: Arc::clone(&state.mail),
        app_data: state.app_data.clone(),
        store: Arc::clone(&state.store),
        sessions: Arc::clone(&state.skills_sessions),
        computer: Arc::clone(&state.computer),
        gate: Arc::clone(&state.agent_gate),
    };
    let context = Context {
        registry: &state.agent_bridge,
        store: &state.store,
        gate: &state.agent_gate,
        catalog: agent_bridge::catalog(),
        runner: &services,
        app_data: &state.app_data,
    };
    let reply = agent_bridge::handle(&context, bearer, &message);
    respond(stream, reply.status, reply.body.as_ref())
}

fn respond(stream: &mut TcpStream, status: u16, body: Option<&Json>) -> std::io::Result<()> {
    match body {
        Some(body) => http::respond_json(stream, status, body),
        None => http::respond(stream, status, "application/json", b""),
    }
}
