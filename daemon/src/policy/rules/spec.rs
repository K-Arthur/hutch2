use hutch_policy::{
    ActionClass, RuleState, Scope, ScopeKind, SendException, class_can_have_standing_rule,
    is_expired,
};

use crate::json::Json;

pub const MAX_USES: u32 = 1_000;

#[derive(Clone, Debug)]
pub struct SendExceptionSpec {
    pub thread_id: String,
    pub user_participated: bool,
    pub same_recipients: bool,
    pub attachment_count: u32,
    pub recipients: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct RuleSpec {
    pub action_class: String,
    pub scope_kind: String,
    pub scope_value: String,
    pub expires_at: String,
    pub max_uses: u32,
    pub send_exception: Option<SendExceptionSpec>,
}

#[derive(Clone, Debug)]
pub struct RuleError {
    pub code: &'static str,
    pub message: String,
}

impl RuleError {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RulePatch {
    pub scope_kind: Option<String>,
    pub scope_value: Option<String>,
    pub expires_at: Option<String>,
    pub max_uses: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct RuleView {
    pub id: String,
    pub action_class: ActionClass,
    pub scope: Scope,
    pub expires_at: String,
    pub max_uses: u32,
    pub uses_used: u32,
    pub state: RuleState,
    pub send_exception: Option<SendException>,
    pub created_at: String,
    pub updated_at: String,
    pub revoked_at: Option<String>,
}

impl RuleView {
    pub fn effective_state(&self, now: &str) -> RuleState {
        if self.state != RuleState::Active {
            return self.state;
        }
        if self.uses_used >= self.max_uses {
            return RuleState::Exhausted;
        }
        if is_expired(&self.expires_at, now) {
            return RuleState::Expired;
        }
        RuleState::Active
    }

    pub fn to_standing(&self) -> hutch_policy::StandingRule {
        hutch_policy::StandingRule {
            id: self.id.clone(),
            action_class: self.action_class,
            scope: self.scope.clone(),
            expires_at: self.expires_at.clone(),
            max_uses: self.max_uses,
            uses_used: self.uses_used,
            state: self.state,
            send_exception: self.send_exception.clone(),
        }
    }

    pub fn to_json(&self, now: &str) -> Json {
        let exception = match &self.send_exception {
            Some(exception) => Json::object(vec![
                ("thread_id", Json::string(&exception.thread_id)),
                ("user_participated", Json::from(exception.user_participated)),
                ("same_recipients", Json::from(exception.same_recipients)),
                ("attachment_count", Json::from(exception.attachment_count)),
            ]),
            None => Json::Null,
        };
        Json::object(vec![
            ("id", Json::string(&self.id)),
            ("action_class", Json::string(self.action_class.as_str())),
            (
                "scope",
                Json::object(vec![
                    ("kind", Json::string(self.scope.kind.as_str())),
                    ("value", Json::string(&self.scope.value)),
                ]),
            ),
            ("state", Json::string(self.effective_state(now).as_str())),
            ("expires_at", Json::string(&self.expires_at)),
            ("max_uses", Json::from(self.max_uses)),
            ("uses_used", Json::from(self.uses_used)),
            ("send_exception", exception),
            ("created_at", Json::string(&self.created_at)),
            ("updated_at", Json::string(&self.updated_at)),
            ("revoked_at", Json::from(self.revoked_at.clone())),
        ])
    }
}

pub(super) fn validate(
    spec: &RuleSpec,
    now: &str,
) -> Result<(ActionClass, Scope, Option<SendException>), RuleError> {
    let action_class = ActionClass::parse(&spec.action_class).ok_or_else(|| {
        RuleError::new(
            "invalid_standing_rule",
            format!("unknown action class {}", spec.action_class),
        )
    })?;
    if !class_can_have_standing_rule(action_class) {
        return Err(RuleError::new(
            "denied_barred_class",
            format!(
                "{} is a barred action class; no standing rule may authorise it",
                action_class
            ),
        ));
    }
    if !(1..=MAX_USES).contains(&spec.max_uses) {
        return Err(RuleError::new(
            "invalid_standing_rule",
            format!("max_uses must be between 1 and {MAX_USES}"),
        ));
    }
    if spec.expires_at.is_empty() || is_expired(&spec.expires_at, now) {
        return Err(RuleError::new(
            "invalid_standing_rule",
            "a new rule needs an expiry in the future",
        ));
    }
    let scope_kind = parse_scope_kind(&spec.scope_kind)?;
    if spec.scope_value.is_empty() {
        return Err(RuleError::new(
            "invalid_standing_rule",
            "scope_value must not be empty",
        ));
    }
    let scope = Scope {
        kind: scope_kind,
        value: spec.scope_value.clone(),
    };
    let send_exception = if action_class == ActionClass::Send {
        Some(validate_send(spec, &scope)?)
    } else {
        if spec.send_exception.is_some() {
            return Err(RuleError::new(
                "invalid_standing_rule",
                "only a send rule carries a thread exception",
            ));
        }
        None
    };
    Ok((action_class, scope, send_exception))
}

fn validate_send(spec: &RuleSpec, scope: &Scope) -> Result<SendException, RuleError> {
    let Some(exception) = &spec.send_exception else {
        return Err(RuleError::new(
            "denied_send_not_reply",
            "a new send cannot be given a standing rule; bind the rule to an existing thread",
        ));
    };
    if exception.thread_id.is_empty() {
        return Err(RuleError::new(
            "denied_send_not_reply",
            "a send rule needs an existing thread",
        ));
    }
    if !exception.user_participated {
        return Err(RuleError::new(
            "denied_send_not_reply",
            "the user has not sent in or approved a send in this thread",
        ));
    }
    if exception.attachment_count > 0 {
        return Err(RuleError::new(
            "denied_attachment_in_reply",
            "a reply with an attachment needs a fresh approval",
        ));
    }
    if !exception.same_recipients || exception.recipients.len() != 1 {
        return Err(RuleError::new(
            "denied_send_not_reply",
            "a new, changed or bulk recipient set cannot be given a standing rule",
        ));
    }
    if scope.kind != ScopeKind::Sender || scope.value != exception.recipients[0] {
        return Err(RuleError::new(
            "denied_send_not_reply",
            "a send rule must be scoped to the thread's existing recipient",
        ));
    }
    Ok(SendException {
        thread_id: exception.thread_id.clone(),
        user_participated: true,
        same_recipients: true,
        attachment_count: 0,
    })
}

pub(super) fn parse_scope_kind(value: &str) -> Result<ScopeKind, RuleError> {
    match value {
        "app" => Ok(ScopeKind::App),
        "path" => Ok(ScopeKind::Path),
        "domain" => Ok(ScopeKind::Domain),
        "sender" => Ok(ScopeKind::Sender),
        "action_class" => Ok(ScopeKind::ActionClass),
        other => Err(RuleError::new(
            "invalid_standing_rule",
            format!("unknown scope kind {other}"),
        )),
    }
}

pub(super) fn created_event(view: &RuleView, spec: &RuleSpec, actor: &str) -> Json {
    Json::object(vec![
        ("event", Json::string("created")),
        ("rule_id", Json::string(&view.id)),
        ("action_class", Json::string(view.action_class.as_str())),
        ("scope", scope_json(&view.scope)),
        ("expires_at", Json::string(&view.expires_at)),
        ("max_uses", Json::from(view.max_uses)),
        ("uses_delta", Json::from(0u32)),
        ("send_exception", send_spec_json(&spec.send_exception, true)),
        ("actor", Json::string(actor)),
        ("decision_id", Json::Null),
        ("patch", Json::Null),
        ("reason_code", Json::Null),
        ("message", Json::Null),
    ])
}

pub(super) fn edited_event(view: &RuleView, patch: &RulePatch, actor: &str) -> Json {
    let patch = Json::object(vec![
        ("scope_kind", Json::from(patch.scope_kind.clone())),
        ("scope_value", Json::from(patch.scope_value.clone())),
        ("expires_at", Json::from(patch.expires_at.clone())),
        ("max_uses", Json::from(patch.max_uses)),
    ]);
    Json::object(vec![
        ("event", Json::string("edited")),
        ("rule_id", Json::string(&view.id)),
        ("action_class", Json::Null),
        ("scope", scope_json(&view.scope)),
        ("expires_at", Json::string(&view.expires_at)),
        ("max_uses", Json::from(view.max_uses)),
        ("uses_delta", Json::from(0u32)),
        ("send_exception", Json::Null),
        ("actor", Json::string(actor)),
        ("decision_id", Json::Null),
        ("patch", patch),
        ("reason_code", Json::Null),
        ("message", Json::Null),
    ])
}

pub(super) fn used_event(rule_id: &str, decision_id: &str) -> Json {
    Json::object(vec![
        ("event", Json::string("used")),
        ("rule_id", Json::string(rule_id)),
        ("action_class", Json::Null),
        ("scope", Json::Null),
        ("expires_at", Json::Null),
        ("max_uses", Json::Null),
        ("uses_delta", Json::from(1u32)),
        ("send_exception", Json::Null),
        ("actor", Json::Null),
        ("decision_id", Json::string(decision_id)),
        ("patch", Json::Null),
        ("reason_code", Json::Null),
        ("message", Json::Null),
    ])
}

pub(super) fn revoked_event(rule_id: &str, actor: &str) -> Json {
    Json::object(vec![
        ("event", Json::string("revoked")),
        ("rule_id", Json::string(rule_id)),
        ("action_class", Json::Null),
        ("scope", Json::Null),
        ("expires_at", Json::Null),
        ("max_uses", Json::Null),
        ("uses_delta", Json::from(0u32)),
        ("send_exception", Json::Null),
        ("actor", Json::string(actor)),
        ("decision_id", Json::Null),
        ("patch", Json::Null),
        ("reason_code", Json::Null),
        ("message", Json::Null),
    ])
}

pub(super) fn refused_event(spec: &RuleSpec, error: &RuleError) -> Json {
    let action_class = match ActionClass::parse(&spec.action_class) {
        Some(class) => Json::string(class.as_str()),
        None => Json::Null,
    };
    let scope = match parse_scope_kind(&spec.scope_kind) {
        Ok(kind) if !spec.scope_value.is_empty() => Json::object(vec![
            ("kind", Json::string(kind.as_str())),
            ("value", Json::string(&spec.scope_value)),
        ]),
        _ => Json::Null,
    };
    let expires_at = if spec.expires_at.is_empty() {
        Json::Null
    } else {
        Json::string(&spec.expires_at)
    };
    let max_uses = if (1..=MAX_USES).contains(&spec.max_uses) {
        Json::from(spec.max_uses)
    } else {
        Json::Null
    };
    let message = if error.message.is_empty() {
        "rule refused".to_string()
    } else {
        error.message.clone()
    };
    Json::object(vec![
        ("event", Json::string("refused")),
        ("rule_id", Json::Null),
        ("action_class", action_class),
        ("scope", scope),
        ("expires_at", expires_at),
        ("max_uses", max_uses),
        ("uses_delta", Json::from(0u32)),
        (
            "send_exception",
            send_spec_json(&spec.send_exception, false),
        ),
        ("actor", Json::Null),
        ("decision_id", Json::Null),
        ("patch", Json::Null),
        ("reason_code", Json::string(error.code)),
        ("message", Json::string(message)),
    ])
}

fn scope_json(scope: &Scope) -> Json {
    Json::object(vec![
        ("kind", Json::string(scope.kind.as_str())),
        ("value", Json::string(&scope.value)),
    ])
}

pub(super) fn send_spec_json(
    exception: &Option<SendExceptionSpec>,
    allow_recipients: bool,
) -> Json {
    let Some(exception) = exception else {
        return Json::Null;
    };
    if exception.thread_id.is_empty() {
        return Json::Null;
    }
    let mut entries = vec![
        ("thread_id", Json::string(&exception.thread_id)),
        ("user_participated", Json::from(exception.user_participated)),
        ("same_recipients", Json::from(exception.same_recipients)),
        ("attachment_count", Json::from(exception.attachment_count)),
    ];
    if allow_recipients && !exception.recipients.is_empty() {
        entries.push((
            "recipients",
            Json::Array(exception.recipients.iter().map(Json::string).collect()),
        ));
    }
    Json::object(entries)
}
