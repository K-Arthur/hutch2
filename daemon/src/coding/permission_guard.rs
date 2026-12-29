//! Hard blocks for destructive, network and credential commands or paths.

use std::path::Path;

use super::permission::{Normalized, PermissionInput};

const SUMMARY_LIMIT: usize = 160;

const PRIVILEGED_BINARIES: &[&str] = &[
    "sudo", "su", "doas", "mount", "umount", "dd", "mkfs", "shutdown", "reboot", "poweroff",
    "kill", "pkill", "killall", "chmod", "chown", "chattr",
];
const NETWORK_BINARIES: &[&str] = &[
    "curl", "wget", "nc", "ncat", "socat", "ssh", "scp", "sftp", "rsync", "telnet", "ftp", "env",
    "printenv",
];
const SENSITIVE_PATHS: &[&str] = &[
    "~/.ssh",
    "~/.aws",
    "~/.gnupg",
    "~/.commandcode",
    "~/.local/share/opencode",
    "/etc/shadow",
    "/etc/passwd",
    "auth.json",
    "id_rsa",
    "id_ed25519",
    ".netrc",
];

pub(super) fn blocked_command(command: &str, workspace: &Path) -> Option<String> {
    let lower = command.to_ascii_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();
    let first = tokens.first().copied().unwrap_or("");
    let binary = first.rsplit('/').next().unwrap_or(first);
    if PRIVILEGED_BINARIES.contains(&binary) || NETWORK_BINARIES.contains(&binary) {
        return Some(format!("{binary} is denied by coding policy"));
    }
    if binary == "git"
        && let Some(reason) = blocked_git(&tokens[1..])
    {
        return Some(reason);
    }
    if SENSITIVE_PATHS.iter().any(|needle| lower.contains(needle)) {
        return Some("credential path access is denied by coding policy".to_string());
    }
    if lower.contains(['`', '$']) || lower.contains('\n') || lower.contains('\r') {
        return Some("shell indirection is denied by coding policy".to_string());
    }
    let _ = workspace;
    None
}

pub(super) fn blocked_git(tokens: &[&str]) -> Option<String> {
    let sub = git_subcommand(tokens);
    if sub == "push" {
        return Some("git push is denied by coding policy".to_string());
    }
    if sub == "reset" && tokens.contains(&"--hard") {
        return Some("git reset --hard is denied by coding policy".to_string());
    }
    if sub == "clean"
        && tokens
            .iter()
            .any(|token| token.starts_with('-') && token.contains('f'))
    {
        return Some("git clean is denied by coding policy".to_string());
    }
    if matches!(sub, "rebase" | "filter-branch" | "update-ref")
        || (sub == "checkout" && tokens.contains(&"--"))
        || (sub == "branch" && tokens.iter().any(|token| *token == "-d" || *token == "-D"))
        || (sub == "config" && tokens.contains(&"--global"))
    {
        return Some(format!("git {sub} is denied by coding policy"));
    }
    None
}

fn git_subcommand<'a>(tokens: &[&'a str]) -> &'a str {
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        if matches!(
            token,
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace"
        ) {
            index += 2;
            continue;
        }
        if token.starts_with('-') {
            index += 1;
            continue;
        }
        return token;
    }
    ""
}

pub(super) fn blocked_path(path: &Path) -> Option<String> {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let components: Vec<&str> = lower.split('/').collect();
    if components
        .iter()
        .any(|part| matches!(*part, ".ssh" | ".aws" | ".gnupg" | ".commandcode"))
    {
        return Some("credential directory access is denied by coding policy".to_string());
    }
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let exempt =
        name.ends_with(".example") || name.ends_with(".sample") || name.ends_with(".template");
    if (name == ".env"
        || name.starts_with(".env.")
        || name == ".npmrc"
        || name == ".netrc"
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519"))
        && !exempt
    {
        return Some("credential or secret file access is denied by coding policy".to_string());
    }
    None
}

pub(super) fn is_delete_command(command: &str) -> bool {
    let first = command.split_whitespace().next().unwrap_or("");
    let binary = first.rsplit('/').next().unwrap_or(first);
    matches!(binary, "rm" | "rmdir" | "unlink")
}

pub(super) fn deny_unknown(label: &str, reason: &str) -> Normalized {
    Normalized::Deny {
        input: PermissionInput {
            tool: "unknown".to_string(),
            summary: clip(label),
            tool_call_id: "unknown".to_string(),
        },
        reason: reason.to_string(),
        command: None,
    }
}

pub(super) fn clip(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    if cleaned.chars().count() > SUMMARY_LIMIT {
        cleaned.chars().take(SUMMARY_LIMIT - 1).collect::<String>() + "…"
    } else {
        cleaned
    }
}
