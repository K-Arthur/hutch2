use serde_json::{Value, json};

pub struct Facts<'a> {
    pub class: &'a str,
    pub tool: &'a str,
    pub target_kind: &'a str,
    pub target_value: &'a str,
    pub command: Option<&'a str>,
    pub summary: &'a str,
    pub options: &'a [String],
    pub options_present: bool,
}

pub fn build(facts: &Facts<'_>) -> Value {
    let subject = if !facts.target_value.is_empty() {
        facts.target_value
    } else if let Some(command) = facts.command {
        command
    } else {
        facts.summary
    };
    let once_missing = facts.class.is_empty() && subject.is_empty();
    let once = if once_missing {
        "Approve once: consequence not recorded in the store.".to_string()
    } else {
        format!("If approved once: {}.", once_sentence(facts, subject))
    };
    let (class_action, supports_class, refusal) = class_consequence(facts);
    let missing = once_missing || !facts.options_present;
    let text = format!("{once} {class_action}");
    json!({
        "text": text,
        "once": once,
        "class": class_action,
        "supports_class": supports_class,
        "barred": refusal.is_some(),
        "refusal_code": refusal,
        "missing": missing,
        "target_kind": facts.target_kind,
        "target_value": facts.target_value,
        "source": "approval.requested.action/target/options + C2 standing-rule rules",
    })
}

fn once_sentence(facts: &Facts<'_>, subject: &str) -> String {
    let command = facts.command.unwrap_or(subject);
    match facts.class {
        "delete" => format!("delete `{command}` exactly once; it cannot be undone"),
        "execute" => format!("run `{command}` on this computer exactly once"),
        "write" => format!("write `{subject}` exactly once"),
        "read" => format!("read `{subject}` exactly once"),
        "send" => format!("send to `{subject}` exactly once"),
        "network" => format!("make a network request to `{subject}` exactly once"),
        "pay" => format!("pay `{subject}` exactly once"),
        "sign" => format!("sign `{subject}` exactly once"),
        "install" => format!("install `{subject}` exactly once"),
        "configure" => format!("change configuration at `{subject}` exactly once"),
        other if !facts.tool.is_empty() => {
            format!("run `{}` with `{other}` exactly once", facts.tool)
        }
        other => format!("run `{other}` on `{subject}` exactly once"),
    }
}

fn class_consequence(facts: &Facts<'_>) -> (String, bool, Option<&'static str>) {
    if !facts.options_present {
        return (
            "Approve class: the policy record lists no approval options.".to_string(),
            false,
            None,
        );
    }
    if matches!(facts.class, "pay" | "sign" | "delete") {
        let code = "denied_barred_class";
        return (
            format!(
                "Approve class is refused: {} is a barred class, so S1.6 returns {code} and the approval stays pending.",
                facts.class
            ),
            false,
            Some(code),
        );
    }
    if facts.class == "send" {
        let code = "denied_send_not_reply";
        return (
            format!(
                "Approve class is refused: no standing rule may authorise a new send or a changed recipient set; S1.6 returns {code} and the approval stays pending (a reply in an existing thread with the same recipients and no attachment is the narrow exception)."
            ),
            false,
            Some(code),
        );
    }
    if facts.options.iter().any(|option| option == "approve_class") {
        return (
            format!(
                "Approve class creates a standing rule for {} actions through S1.6 (action-class scope, default 7-day expiry, up to 100 uses; editable and revocable).",
                facts.class
            ),
            true,
            None,
        );
    }
    (
        format!(
            "Approve class is not offered by the policy record for this {} action; approve once and deny are available.",
            facts.class
        ),
        false,
        None,
    )
}
