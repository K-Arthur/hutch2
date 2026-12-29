//! Provider-owned coding CLI definitions and bounded CLI specifications.
//!
//! A CLI runtime owns its own authentication session. Hutch never reads,
//! stores, refreshes or forwards Claude CLI, Codex CLI or OpenCode CLI private
//! tokens; only an explicit environment allowlist and stdin prompt are passed.
//! Execution is not dispatched by the router in this build; definitions are
//! available for policy review and future runtime wiring.

use super::runtime_cli::CliExecutionSpec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CliRuntimeSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    pub env_allowlist: &'static [&'static str],
    pub owns_auth_session: bool,
    pub available: bool,
    pub note: &'static str,
}

pub const RUNTIMES: &[CliRuntimeSpec] = &[
    CliRuntimeSpec {
        id: "opencode-cli",
        display_name: "OpenCode CLI",
        program: "opencode",
        args: &["run", "--format", "json"],
        env_allowlist: &["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "PATH"],
        owns_auth_session: true,
        available: false,
        note: "OpenCode CLI owns its login; the existing ACP lane is available separately and receives no provider secrets.",
    },
    CliRuntimeSpec {
        id: "claude-cli",
        display_name: "Claude CLI",
        program: "claude",
        args: &["-p", "--output-format", "json"],
        env_allowlist: &["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "PATH"],
        owns_auth_session: true,
        available: false,
        note: "Claude Code owns the login session in ~/.claude; Hutch never extracts, duplicates or forwards its tokens. Prompts go on stdin.",
    },
    CliRuntimeSpec {
        id: "codex-cli",
        display_name: "Codex CLI",
        program: "codex",
        args: &["exec", "--json", "-"],
        env_allowlist: &["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "PATH"],
        owns_auth_session: true,
        available: false,
        note: "Native Codex owns ~/.codex authentication; Hutch does not read its token file. Codex subscription billing stays separate from OpenAI API keys.",
    },
    CliRuntimeSpec {
        id: "gemini-cli",
        display_name: "Gemini CLI",
        program: "gemini",
        args: &[],
        env_allowlist: &[],
        owns_auth_session: true,
        available: false,
        note: "Retired upstream and blocked: Google consumer CLI OAuth is not implemented without verified current terms; use Gemini API key or Vertex ADC.",
    },
];

pub fn find(id: &str) -> Option<&'static CliRuntimeSpec> {
    RUNTIMES.iter().find(|runtime| runtime.id == id)
}

pub fn all() -> &'static [CliRuntimeSpec] {
    RUNTIMES
}

/// Build a bounded one-shot CLI spec. The prompt always travels on stdin;
/// arguments contain no credentials or user prompt text.
pub fn build_spec(id: &str, prompt: &str) -> Result<CliExecutionSpec, String> {
    let runtime = find(id).ok_or_else(|| format!("unknown CLI runtime {id}"))?;
    if !runtime.available && runtime.id == "gemini-cli" {
        return Err(runtime.note.to_string());
    }
    if prompt.len() > 1024 * 1024 {
        return Err("CLI prompt exceeds the 1 MiB stdin bound".to_string());
    }
    let mut env = Vec::new();
    for name in runtime.env_allowlist {
        if let Ok(value) = std::env::var(name)
            && !value.is_empty()
        {
            env.push(((*name).to_string(), value));
        }
    }
    Ok(CliExecutionSpec {
        program: runtime.program.to_string(),
        args: runtime.args.iter().map(|arg| (*arg).to_string()).collect(),
        env_allowlist: runtime
            .env_allowlist
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        env,
        stdin: Some(prompt.to_string()),
        timeout_ms: 120_000,
        max_output_bytes: 1024 * 1024,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::runtime_cli::validate_spec;

    #[test]
    fn cli_runtimes_own_sessions_and_never_put_prompts_in_args() {
        assert!(all().iter().all(|runtime| runtime.owns_auth_session));
        for runtime in all() {
            assert!(
                !runtime
                    .args
                    .iter()
                    .any(|arg| arg.contains("token") || arg.contains("key")),
                "{}",
                runtime.id
            );
        }
        let spec = build_spec("claude-cli", "hello").expect("spec");
        assert!(spec.stdin.as_deref() == Some("hello"));
        assert!(!spec.args.iter().any(|arg| arg == "hello"));
        validate_spec(&spec, &[]).expect("valid");
        let codex = build_spec("codex-cli", "hello").expect("codex");
        validate_spec(&codex, &[]).expect("valid");
        assert!(build_spec("gemini-cli", "hello").is_err());
        assert!(build_spec("mystery", "hello").is_err());
        assert!(build_spec("claude-cli", &"x".repeat(1024 * 1024 + 1)).is_err());
    }
}
