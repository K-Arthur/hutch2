use std::path::Path;

use crate::json::Json;
use crate::persistent::{CheckSpec, VerificationPlan};

mod command;
mod confinement;

const MAX_TAIL_CHARS: usize = 2000;

pub(super) struct VerificationOutcome {
    pub passed: bool,
    pub basis: &'static str,
    pub checks: Vec<Json>,
    pub checks_passed: u32,
    pub checks_failed: u32,
    pub summary: String,
}

pub(super) fn evaluate(
    plan: &VerificationPlan,
    workspace: &Path,
    cancelled: &dyn Fn() -> bool,
) -> VerificationOutcome {
    if plan.checks.is_empty() {
        return VerificationOutcome {
            passed: false,
            basis: "unavailable",
            checks: Vec::new(),
            checks_passed: 0,
            checks_failed: 0,
            summary: "No verification checks configured".to_string(),
        };
    }
    let mut checks = Vec::with_capacity(plan.checks.len());
    let mut passed = 0u32;
    let mut failed = 0u32;
    for spec in &plan.checks {
        if cancelled() {
            let item = cancelled_check(spec);
            checks.push(item);
            failed += 1;
            break;
        }
        let item = match spec {
            CheckSpec::Command { argv, timeout_ms } => {
                command::run_command(argv, *timeout_ms, workspace, cancelled)
            }
            CheckSpec::FileExists { path } => check_file(workspace, path),
        };
        if item.get("passed").and_then(Json::as_bool) == Some(true) {
            passed += 1;
        } else {
            failed += 1;
        }
        checks.push(item);
    }
    let total = passed + failed;
    VerificationOutcome {
        passed: failed == 0,
        basis: "deterministic",
        checks,
        checks_passed: passed,
        checks_failed: failed,
        summary: format!("{passed} of {total} checks passed"),
    }
}

fn cancelled_check(spec: &CheckSpec) -> Json {
    check_json(spec, None, false, "verification cancelled".to_string())
}

pub(super) fn check_json(
    spec: &CheckSpec,
    exit_code: Option<i32>,
    passed: bool,
    output_tail: String,
) -> Json {
    match spec {
        CheckSpec::Command { argv, .. } => Json::object(vec![
            ("kind", Json::string("command")),
            (
                "command",
                Json::Array(argv.iter().map(Json::string).collect()),
            ),
            ("path", Json::Null),
            ("exit_code", Json::from(exit_code)),
            ("passed", Json::from(passed)),
            ("output_tail", Json::string(output_tail)),
        ]),
        CheckSpec::FileExists { path } => Json::object(vec![
            ("kind", Json::string("file_exists")),
            ("command", Json::Null),
            ("path", Json::string(path)),
            ("exit_code", Json::Null),
            ("passed", Json::from(passed)),
            ("output_tail", Json::string(output_tail)),
        ]),
    }
}

fn check_file(workspace: &Path, path: &str) -> Json {
    let spec = CheckSpec::FileExists {
        path: path.to_string(),
    };
    let root = match workspace.canonicalize() {
        Ok(root) => root,
        Err(error) => {
            return check_json(
                &spec,
                None,
                false,
                tail(&format!("workspace is unavailable: {error}")),
            );
        }
    };
    let candidate = root.join(path);
    let resolved = match candidate.canonicalize() {
        Ok(resolved) => resolved,
        Err(_) => {
            return check_json(
                &spec,
                None,
                false,
                format!("{path} was not found in the workspace"),
            );
        }
    };
    if !resolved.starts_with(&root) {
        return check_json(
            &spec,
            None,
            false,
            format!("{path} resolves outside the workspace"),
        );
    }
    if !resolved.is_file() {
        return check_json(&spec, None, false, format!("{path} is not a file"));
    }
    check_json(&spec, None, true, format!("{path} exists"))
}

pub(super) fn tail(text: &str) -> String {
    if text.chars().count() <= MAX_TAIL_CHARS {
        return text.to_string();
    }
    let skip = text.chars().count() - MAX_TAIL_CHARS;
    text.chars().skip(skip).collect()
}

#[cfg(test)]
mod tests;
