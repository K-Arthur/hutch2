use super::*;
use hutch_policy::ActionClass;

fn workspace(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "hutch-code-perm-{name}-{}-{}",
        std::process::id(),
        crate::time::unix_millis()
    ));
    std::fs::create_dir_all(&path).expect("workspace");
    std::fs::canonicalize(&path).expect("canonical workspace")
}

fn permission(tool: &str, raw: Json, title: &str) -> Json {
    Json::object(vec![
        ("sessionId", Json::string("s1")),
        (
            "toolCall",
            Json::object(vec![
                ("toolCallId", Json::string("call-1")),
                ("name", Json::string(tool)),
                ("title", Json::string(title)),
                ("kind", Json::string("edit")),
                ("status", Json::string("pending")),
                ("rawInput", raw),
            ]),
        ),
        (
            "options",
            Json::Array(vec![
                Json::object(vec![
                    ("optionId", Json::string("once")),
                    ("kind", Json::string("allow_once")),
                ]),
                Json::object(vec![
                    ("optionId", Json::string("no")),
                    ("kind", Json::string("reject_once")),
                ]),
            ]),
        ),
    ])
}

#[test]
fn write_inside_workspace_becomes_policy_action_and_outside_fails_closed() {
    let root = workspace("write");
    let inside = normalize(
        &permission(
            "edit",
            Json::object(vec![("path", Json::string("src/a.rs"))]),
            "Edit a.rs",
        ),
        &root,
    );
    match inside {
        Normalized::Action { action, .. } => {
            assert_eq!(action.class, ActionClass::Write);
            assert!(
                action
                    .target
                    .value
                    .starts_with(&root.to_string_lossy().to_string())
            );
        }
        other => panic!("expected action, got {other:?}"),
    }
    for raw in [
        Json::object(vec![("path", Json::string("../outside.txt"))]),
        Json::object(vec![("path", Json::string("/etc/passwd"))]),
        Json::object(vec![("path", Json::string("file:///etc/passwd"))]),
    ] {
        let denied = normalize(&permission("edit", raw, "Edit outside"), &root);
        assert!(matches!(denied, Normalized::Deny { .. }), "{denied:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[cfg(unix)]
fn symlink_escape_fails_closed() {
    use std::os::unix::fs::symlink;
    let root = workspace("symlink");
    let outside = workspace("symlink-out");
    std::fs::write(outside.join("secret.txt"), "x").expect("outside file");
    symlink(outside.join("secret.txt"), root.join("link.txt")).expect("symlink");
    let denied = normalize(
        &permission(
            "read",
            Json::object(vec![("path", Json::string("link.txt"))]),
            "Read link",
        ),
        &root,
    );
    assert!(matches!(denied, Normalized::Deny { .. }), "{denied:?}");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn dangerous_commands_and_secret_paths_are_denied() {
    let root = workspace("guard");
    for command in [
        "git push origin main",
        "git -C . push origin main",
        "git reset --hard HEAD",
        "curl https://example.com",
        "sudo rm -rf /",
        "rm -rf /tmp/x",
        "echo hi; cat /etc/passwd",
        "echo $(whoami)",
        "cat ~/.ssh/id_rsa",
    ] {
        let raw = Json::object(vec![("command", Json::string(command))]);
        let normalized = normalize(&permission("shell", raw, command), &root);
        assert!(
            matches!(normalized, Normalized::Deny { .. }),
            "{command}: {normalized:?}"
        );
    }
    let rm = normalize(
        &permission(
            "shell",
            Json::object(vec![("command", Json::string("rm ./build/out"))]),
            "rm",
        ),
        &root,
    );
    match rm {
        Normalized::Action { action, .. } => assert_eq!(action.class, ActionClass::Delete),
        other => panic!("rm should map to delete for policy approval: {other:?}"),
    }
    for name in [".env", ".env.local", "server.pem", "id_rsa"] {
        let raw = Json::object(vec![("path", Json::string(name))]);
        let denied = normalize(&permission("read", raw, "read secret"), &root);
        assert!(
            matches!(denied, Normalized::Deny { .. }),
            "{name}: {denied:?}"
        );
    }
    let sample = normalize(
        &permission(
            "read",
            Json::object(vec![("path", Json::string(".env.example"))]),
            "example",
        ),
        &root,
    );
    assert!(matches!(sample, Normalized::Action { .. }), "{sample:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn unknown_or_incomplete_permission_shapes_fail_closed() {
    let root = workspace("unknown");
    let missing = normalize(&Json::object(vec![]), &root);
    assert!(matches!(missing, Normalized::Deny { .. }));
    let unknown = normalize(
        &permission(
            "mystery_tool",
            Json::object(vec![("path", Json::string("a"))]),
            "Mystery",
        ),
        &root,
    );
    assert!(matches!(unknown, Normalized::Deny { .. }));
    let shell_missing = normalize(
        &permission(
            "shell",
            Json::object(vec![("description", Json::string("hi"))]),
            "Shell",
        ),
        &root,
    );
    assert!(matches!(shell_missing, Normalized::Deny { .. }));
    let network_missing = normalize(
        &permission("webfetch", Json::object(vec![]), "Fetch"),
        &root,
    );
    assert!(matches!(network_missing, Normalized::Deny { .. }));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn permission_response_never_selects_rememberable_options() {
    let params = Json::object(vec![(
        "options",
        Json::Array(vec![
            Json::object(vec![
                ("optionId", Json::string("always")),
                ("kind", Json::string("allow_always")),
            ]),
            Json::object(vec![
                ("optionId", Json::string("once")),
                ("kind", Json::string("allow_once")),
            ]),
            Json::object(vec![
                ("optionId", Json::string("reject")),
                ("kind", Json::string("reject_once")),
            ]),
        ]),
    )]);
    let allow = crate::coding::protocol::permission_response(&Json::from(7), &params, true);
    assert_eq!(
        allow
            .get("result")
            .and_then(|r| r.get("outcome"))
            .and_then(|o| o.get("optionId"))
            .and_then(Json::as_str),
        Some("once")
    );
    let deny = crate::coding::protocol::permission_response(&Json::from(7), &params, false);
    assert_eq!(
        deny.get("result")
            .and_then(|r| r.get("outcome"))
            .and_then(|o| o.get("optionId"))
            .and_then(Json::as_str),
        Some("reject")
    );
}
