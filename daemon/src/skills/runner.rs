use std::path::Path;
use std::sync::Arc;

use hutch_policy::{Action, ActionClass, Target, TargetKind};

use crate::json::Json;
use crate::policy::PolicyGate;
use crate::store::Store;
use crate::tools::{CallResult, ProposedCall, ToolExecution, ToolHost};

use super::gate::{gate_status, record_refusal};
use super::loader::load_skill;
use super::model::{Skill, SkillScript};

pub struct ScriptTask<'a> {
    pub app_data: &'a Path,
    pub store: Arc<Store>,
    pub gate: Arc<PolicyGate>,
    pub run_id: &'a str,
    pub skill_id: &'a str,
    pub script_name: &'a str,
    pub args: &'a [String],
}

pub fn invoke_script(task: ScriptTask<'_>) -> Result<CallResult, String> {
    let skill = load_skill(task.app_data, task.skill_id)?;
    let status = gate_status(&task.store, &skill)?;
    if !status.passed {
        let reason = format!(
            "skill {} first-use gate has not been passed for digest {}",
            skill.id, skill.digest
        );
        record_refusal(
            &task.store,
            Some(task.run_id),
            &skill.id,
            Some(task.script_name),
            &reason,
        );
        return Err(reason);
    }
    let script = skill
        .script(task.script_name)
        .ok_or_else(|| format!("skill {} has no script {}", skill.id, task.script_name))?
        .clone();
    let detail = task
        .store
        .run(task.run_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("run {} is not in the transcript store", task.run_id))?;
    let workspace = workspace_for(&task, &detail.run.bot_id)?;
    let command = command_string(&skill, &script, &task)?;
    let action = build_action(&skill, &script, &command, &task, &detail.run.prompt);
    let host = ToolHost::new(Arc::clone(&task.store), Arc::clone(&task.gate));
    let call = ProposedCall {
        run_id: task.run_id.to_string(),
        tool_call_id: host.mint_call_id("skill"),
        tool_name: script.tool_name.clone(),
        source_ref: "hutch:skills".to_string(),
        raw_input: raw_input(&skill, &script, &task, &command),
        action,
        summary: format!(
            "skill {} script {} ({})",
            skill.id, script.name, script.class
        ),
        receipt_target: format!("skill:{}:{}", skill.id, script.name),
    };
    host.run(&call, || {
        execute_script(
            &skill,
            &script,
            &workspace,
            task.args,
            &command,
            &call.receipt_target,
        )
    })
}

fn workspace_for(task: &ScriptTask<'_>, bot_id: &str) -> Result<String, String> {
    let bot = crate::bots::config::load_optional(task.app_data, bot_id)
        .map_err(|error| format!("bot config: {error}"))?;
    Ok(match bot {
        Some(bot) => {
            let path = Path::new(&bot.workspace);
            if path.is_absolute() {
                bot.workspace
            } else {
                task.app_data
                    .join(&bot.workspace)
                    .to_string_lossy()
                    .to_string()
            }
        }
        None => task.gate.files().workspace.to_string_lossy().to_string(),
    })
}

fn command_string(
    skill: &Skill,
    script: &SkillScript,
    task: &ScriptTask<'_>,
) -> Result<String, String> {
    let script_path = skill.path.join(&script.path);
    let mut parts = Vec::new();
    if let Some(interpreter) = &script.interpreter {
        parts.push(interpreter.clone());
    }
    parts.push(script_path.to_string_lossy().to_string());
    parts.extend(task.args.iter().cloned());
    Ok(parts.join(" "))
}

fn build_action(
    skill: &Skill,
    script: &SkillScript,
    command: &str,
    task: &ScriptTask<'_>,
    prompt: &str,
) -> Action {
    let (kind, value) = target_for(skill, script, command, task);
    Action {
        class: script.class,
        tool: script.tool_name.clone(),
        target: Target {
            kind,
            value,
            display: Some(format!("skill {} script {}", skill.id, script.name)),
        },
        intent: prompt.to_string(),
        content_summary: Some(format!("skill {} script {}", skill.id, script.name)),
        recipients: Vec::new(),
        attachments: Vec::new(),
        amount: None,
        reversible: matches!(
            script.class,
            ActionClass::Read | ActionClass::Write | ActionClass::Network
        ),
    }
}

fn target_for(
    skill: &Skill,
    script: &SkillScript,
    command: &str,
    task: &ScriptTask<'_>,
) -> (TargetKind, String) {
    let script_path = skill.path.join(&script.path).to_string_lossy().to_string();
    let first_arg = task.args.first().cloned();
    match script.class {
        ActionClass::Execute => (TargetKind::Command, command.to_string()),
        ActionClass::Read | ActionClass::Write | ActionClass::Delete => {
            (TargetKind::Path, first_arg.unwrap_or(script_path))
        }
        ActionClass::Network => match first_arg {
            Some(value) if value.contains("://") => (TargetKind::Url, value),
            Some(value) => (TargetKind::Domain, value),
            None => (TargetKind::Other, script.tool_name.clone()),
        },
        ActionClass::Install | ActionClass::Configure => (
            TargetKind::App,
            first_arg.unwrap_or_else(|| skill.id.clone()),
        ),
        _ => (TargetKind::Other, script.tool_name.clone()),
    }
}

fn raw_input(skill: &Skill, script: &SkillScript, task: &ScriptTask<'_>, command: &str) -> Json {
    Json::object(vec![
        ("skill_id", Json::string(&skill.id)),
        ("script", Json::string(&script.name)),
        ("script_path", Json::string(&script.path)),
        ("class", Json::string(script.class.as_str())),
        (
            "args",
            Json::Array(task.args.iter().map(Json::string).collect()),
        ),
        ("command", Json::string(command)),
        (
            "card",
            Json::object(vec![
                (
                    "title",
                    Json::string(format!("Skill script: {}", script.tool_name)),
                ),
                ("skill", Json::string(&skill.id)),
                ("script", Json::string(&script.name)),
                ("class", Json::string(script.class.as_str())),
            ]),
        ),
    ])
}

fn execute_script(
    skill: &Skill,
    script: &SkillScript,
    workspace: &str,
    args: &[String],
    command: &str,
    target: &str,
) -> Result<ToolExecution, String> {
    let (program, program_args) = program_and_args(skill, script, args)?;
    let skill_id = std::path::PathBuf::from(&skill.id);
    let env: [(&str, &Path); 3] = [
        ("HUTCH_SKILL_ID", &skill_id),
        ("HUTCH_SKILL_DIR", &skill.path),
        ("HUTCH_WORKSPACE", Path::new(workspace)),
    ];
    let output = super::script_exec::run(
        &program,
        &program_args,
        workspace,
        &env,
        super::script_exec::TIMEOUT,
    )
    .map_err(|error| format!("cannot run script {}: {error}", script.name))?;
    let (output_text, status) = combine_output(&output);
    Ok(ToolExecution {
        output: output_text,
        content: Vec::new(),
        status,
        command: Some(command.to_string()),
        target: Some(target.to_string()),
        costs: Vec::new(),
    })
}

fn program_and_args(
    skill: &Skill,
    script: &SkillScript,
    args: &[String],
) -> Result<(String, Vec<String>), String> {
    let script_path = skill.path.join(&script.path);
    match &script.interpreter {
        Some(interpreter) => {
            let mut values = vec![script_path.to_string_lossy().to_string()];
            values.extend(args.iter().cloned());
            Ok((interpreter.clone(), values))
        }
        None => {
            if !is_executable(&script_path) {
                return Err(format!(
                    "script {} has no interpreter and is not executable",
                    script.path
                ));
            }
            Ok((script_path.to_string_lossy().to_string(), args.to_vec()))
        }
    }
}

fn combine_output(output: &super::script_exec::Finished) -> (String, &'static str) {
    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    if output.truncated {
        text.push_str("\n[output cut at 1 MiB]");
    }
    let status = if output.code == Some(0) {
        "completed"
    } else {
        let code = match (output.timed_out, output.code) {
            (true, _) => "a timeout; it was stopped".to_string(),
            (false, Some(code)) => code.to_string(),
            (false, None) => "signal".to_string(),
        };
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("script exited with {code}"));
        "failed"
    };
    (text.trim_end().to_string(), status)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}
