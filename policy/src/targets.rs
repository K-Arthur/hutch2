use crate::config::{AllowEntry, DomainEntry};
use crate::input::CheckInput;
use crate::matching::{
    ParsedUrl, command_is_confined, command_matches, domain_matches, is_private_host, path_matches,
    path_within, target_host,
};
use crate::model::{
    ActionClass, MatchedRule, MatchedRuleKind, ReasonCode, Scope, ScopeKind, TargetKind,
};
use crate::outcome::{Outcome, allow, deny, park};
use crate::rules::send_denial;

pub(crate) fn read_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    match action.target.kind {
        TargetKind::Path => read_path_outcome(input),
        TargetKind::Url | TargetKind::Domain => {
            let Some(url) = target_host(action) else {
                return fail_closed(input, "the read URL could not be parsed");
            };
            if let Some(outcome) = domain_block(input, &url) {
                return outcome;
            }
            allow(
                ReasonCode::AllowedReadOnly,
                MatchedRule::new(MatchedRuleKind::Allowlist),
                format!("read of allowlisted host {}", url.host),
            )
        }
        TargetKind::App => app_outcome(input),
        _ => park(
            ReasonCode::ParkPolicyUnavailable,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            "this read has no typed target the policy can decide",
        ),
    }
}

fn read_path_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    let workspace = &input.request.context.workspace;
    if path_within(&action.target.value, workspace, workspace) {
        return allow(
            ReasonCode::AllowedReadOnly,
            MatchedRule::new(MatchedRuleKind::Allowlist).with_scope(Scope {
                kind: ScopeKind::Path,
                value: workspace.clone(),
            }),
            "read inside the workspace",
        );
    }
    if let Some(entry) = path_entry(input, &action.target.value) {
        return allow(
            ReasonCode::AllowedByAllowlist,
            entry_rule(entry, ScopeKind::Path),
            format!("read of allowlisted path {}", entry.value),
        );
    }
    deny(
        ReasonCode::DeniedOutsideWorkspace,
        MatchedRule::new(MatchedRuleKind::Allowlist),
        "the read path is outside the workspace and no path allowlist covers it",
    )
}

pub(crate) fn path_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    if action.target.kind != TargetKind::Path {
        return fail_closed(input, "a write or delete did not carry a path target");
    }
    let workspace = &input.request.context.workspace;
    match path_entry(input, &action.target.value) {
        Some(entry) if entry.auto_allow => allow(
            ReasonCode::AllowedByAllowlist,
            entry_rule(entry, ScopeKind::Path),
            format!("allowlisted path {}", entry.value),
        ),
        Some(entry) => park(
            ReasonCode::ParkNewConsequentialAction,
            entry_rule(entry, ScopeKind::Path),
            format!(
                "{} on an allowlisted path still needs approval",
                action.class
            ),
        ),
        None if action.class == ActionClass::Write
            && !path_within(&action.target.value, workspace, workspace) =>
        {
            park(
                ReasonCode::ParkNewConsequentialAction,
                MatchedRule::new(MatchedRuleKind::FailClosed),
                format!(
                    "write target {} is outside workspace {} and parks for approval",
                    action.target.value, workspace
                ),
            )
        }
        None => deny(
            ReasonCode::DeniedOutsideWorkspace,
            MatchedRule::new(MatchedRuleKind::Allowlist),
            format!(
                "{} target {} matches no path allowlist in workspace {}",
                action.class, action.target.value, workspace
            ),
        ),
    }
}

pub(crate) fn domain_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    let Some(url) = target_host(action) else {
        return fail_closed(input, "a network action did not carry a parseable URL");
    };
    if let Some(outcome) = domain_block(input, &url) {
        return outcome;
    }
    let Some(entry) = domain_entry(input, &url.host) else {
        return deny(
            ReasonCode::DeniedOutsideWorkspace,
            MatchedRule::new(MatchedRuleKind::Allowlist),
            format!("host {} is not allowlisted", url.host),
        );
    };
    if entry.auto_allow {
        allow(
            ReasonCode::AllowedByAllowlist,
            domain_rule(entry),
            format!("allowlisted host {}", url.host),
        )
    } else {
        park(
            ReasonCode::ParkNewConsequentialAction,
            domain_rule(entry),
            format!("network access to {} needs approval", url.host),
        )
    }
}

fn domain_block(input: &CheckInput<'_>, url: &ParsedUrl) -> Option<Outcome> {
    if let Some(grants) = input.allowed_domains
        && !grants.iter().any(|grant| grant.covers(&url.host))
    {
        let bot = input
            .request
            .actor
            .bot_id
            .as_deref()
            .unwrap_or("this assistant");
        return Some(deny(
            ReasonCode::DeniedOutsideWorkspace,
            MatchedRule::new(MatchedRuleKind::Allowlist),
            format!(
                "host {} is not in {bot}'s allowed sites; a site must be on both lists",
                url.host
            ),
        ));
    }
    let entry = domain_entry(input, &url.host);
    match entry {
        None => Some(deny(
            ReasonCode::DeniedOutsideWorkspace,
            MatchedRule::new(MatchedRuleKind::Allowlist),
            if is_private_host(&url.host) {
                format!(
                    "private host {} is blocked by default and is not allowlisted",
                    url.host
                )
            } else {
                format!("host {} is not allowlisted", url.host)
            },
        )),
        Some(entry) if is_private_host(&url.host) && !entry.private => Some(deny(
            ReasonCode::DeniedOutsideWorkspace,
            domain_rule(entry),
            format!(
                "private host {} is blocked unless an allowlist entry marks it private",
                url.host
            ),
        )),
        Some(_) => None,
    }
}

pub(crate) fn send_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    if let Some(url) = target_host(action)
        && let Some(outcome) = domain_block(input, &url)
    {
        return outcome;
    }
    if let Some((reason, text)) = send_denial(input) {
        return deny(reason, MatchedRule::new(MatchedRuleKind::FailClosed), text);
    }
    park(
        ReasonCode::ParkNewConsequentialAction,
        MatchedRule::new(MatchedRuleKind::FailClosed),
        "a new send needs a person; a standing rule may only cover an existing reply",
    )
}

pub(crate) fn command_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    if action.target.kind != TargetKind::Command {
        return fail_closed(input, "an execute action did not carry a command target");
    }
    let command = &action.target.value;
    let class = action.class;
    let Some(entry) = input
        .config
        .allowlists
        .commands
        .iter()
        .find(|entry| entry.covers(class) && command_matches(entry, command))
    else {
        return deny(
            ReasonCode::DeniedOutsideWorkspace,
            MatchedRule::new(MatchedRuleKind::Allowlist),
            format!("command {command} is not explicitly allowlisted"),
        );
    };
    if !command_is_confined(
        command,
        &input.request.context.workspace,
        &input.config.allowlists.paths,
    ) {
        return deny(
            ReasonCode::DeniedOutsideWorkspace,
            entry_rule(entry, ScopeKind::Path),
            format!("command {command} touches a path outside the allowed roots"),
        );
    }
    if entry.auto_allow {
        allow(
            ReasonCode::AllowedByAllowlist,
            entry_rule(entry, ScopeKind::Path),
            format!("allowlisted command {}", entry.value),
        )
    } else {
        park(
            ReasonCode::ParkNewConsequentialAction,
            entry_rule(entry, ScopeKind::Path),
            format!("command {} still needs supervised approval", entry.value),
        )
    }
}

pub(crate) fn pay_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    let Some(amount) = action.amount else {
        return deny(
            ReasonCode::DeniedUnknownCost,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            "a pay action with no known amount is refused",
        );
    };
    if amount.pico().is_none() {
        return deny(
            ReasonCode::DeniedUnknownCost,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            "a pay action whose amount is not Hutch-computed is refused",
        );
    }
    park(
        ReasonCode::ParkNewConsequentialAction,
        MatchedRule::new(MatchedRuleKind::FailClosed),
        "a pay action parks for a person; no standing rule may authorise it",
    )
}

pub(crate) fn scoped_outcome(input: &CheckInput<'_>) -> Outcome {
    match input.request.action.target.kind {
        TargetKind::App => app_outcome(input),
        TargetKind::Path => path_outcome(input),
        TargetKind::Url | TargetKind::Domain => domain_outcome(input),
        _ => fail_closed(input, "install/configure has no typed target"),
    }
}

pub(crate) fn app_outcome(input: &CheckInput<'_>) -> Outcome {
    let action = &input.request.action;
    if action.target.kind != TargetKind::App {
        return fail_closed(input, "an app action did not carry an app target");
    }
    match input
        .config
        .allowlists
        .apps
        .iter()
        .find(|entry| entry.covers(action.class) && entry.value == action.target.value)
    {
        Some(entry) if action.class == ActionClass::Read || entry.auto_allow => allow(
            ReasonCode::AllowedByAllowlist,
            entry_rule(entry, ScopeKind::App),
            format!("allowlisted app {}", entry.value),
        ),
        Some(entry) => park(
            ReasonCode::ParkNewConsequentialAction,
            entry_rule(entry, ScopeKind::App),
            format!("app {} needs approval", entry.value),
        ),
        None => deny(
            ReasonCode::DeniedOutsideWorkspace,
            MatchedRule::new(MatchedRuleKind::Allowlist),
            format!("app {} is not allowlisted", action.target.value),
        ),
    }
}

fn fail_closed(input: &CheckInput<'_>, text: impl Into<String>) -> Outcome {
    if input.request.action.class == ActionClass::Read {
        park(
            ReasonCode::ParkPolicyUnavailable,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            text,
        )
    } else {
        deny(
            ReasonCode::DeniedPolicyUnavailable,
            MatchedRule::new(MatchedRuleKind::FailClosed),
            text,
        )
    }
}

fn path_entry<'a>(input: &'a CheckInput<'_>, value: &str) -> Option<&'a AllowEntry> {
    let class = input.request.action.class;
    input.config.allowlists.paths.iter().find(|entry| {
        entry.covers(class) && path_matches(entry, value, &input.request.context.workspace)
    })
}

fn domain_entry<'a>(input: &'a CheckInput<'_>, host: &str) -> Option<&'a DomainEntry> {
    let class = input.request.action.class;
    input
        .config
        .allowlists
        .domains
        .iter()
        .find(|entry| entry.covers(class) && domain_matches(entry, host))
}

fn entry_rule(entry: &AllowEntry, kind: ScopeKind) -> MatchedRule {
    MatchedRule::new(MatchedRuleKind::Allowlist)
        .with_id(&entry.id)
        .with_scope(Scope {
            kind,
            value: entry.value.clone(),
        })
}

fn domain_rule(entry: &DomainEntry) -> MatchedRule {
    MatchedRule::new(MatchedRuleKind::Allowlist)
        .with_id(&entry.id)
        .with_scope(Scope {
            kind: ScopeKind::Domain,
            value: entry.value.clone(),
        })
}
