use crate::json::Json;

pub fn with_run_ended_extras(
    mut payload: Json,
    verification: Option<Json>,
    persistent_steps: Option<u32>,
) -> Json {
    if let Json::Object(entries) = &mut payload {
        if let Some(verification) = verification {
            entries.push(("verification".to_string(), verification));
        }
        if let Some(steps) = persistent_steps {
            entries.push(("persistent_steps".to_string(), Json::from(steps)));
        }
    }
    payload
}

pub fn with_run_started_extras(
    mut payload: Json,
    execution_mode: &str,
    persistent: Option<Json>,
) -> Json {
    if let Json::Object(entries) = &mut payload {
        entries.push(("execution_mode".to_string(), Json::string(execution_mode)));
        if let Some(persistent) = persistent {
            entries.push(("persistent".to_string(), persistent));
        }
    }
    payload
}

pub struct PersistentStep<'a> {
    pub turn: u32,
    pub state_chaining: &'a str,
    pub response_id: Option<&'a str>,
    pub store: bool,
    pub completed: bool,
    pub content: &'a str,
    pub usage: Json,
    pub steps_used: u32,
    pub verified: Option<bool>,
    pub recorded_at: &'a str,
}

pub fn persistent_step(input: &PersistentStep<'_>) -> Json {
    Json::object(vec![
        ("turn", Json::from(input.turn)),
        ("state_chaining", Json::string(input.state_chaining)),
        ("response_id", Json::from(input.response_id)),
        ("store", Json::from(input.store)),
        ("completed", Json::from(input.completed)),
        ("content", Json::string(input.content)),
        ("usage", input.usage.clone()),
        ("steps_used", Json::from(input.steps_used)),
        ("verified", Json::from(input.verified)),
        ("recorded_at", Json::string(input.recorded_at)),
    ])
}

pub struct VerificationCheck<'a> {
    pub attempt: u32,
    pub step: u32,
    pub passed: bool,
    pub basis: &'a str,
    pub checks: Vec<Json>,
    pub summary: &'a str,
    pub recorded_at: &'a str,
}

pub fn verification_check(input: &VerificationCheck<'_>) -> Json {
    Json::object(vec![
        ("attempt", Json::from(input.attempt)),
        ("step", Json::from(input.step)),
        ("passed", Json::from(input.passed)),
        ("basis", Json::string(input.basis)),
        ("checks", Json::Array(input.checks.clone())),
        ("summary", Json::string(input.summary)),
        ("recorded_at", Json::string(input.recorded_at)),
    ])
}
