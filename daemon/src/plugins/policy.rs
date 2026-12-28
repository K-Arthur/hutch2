//! What a plugin would need from the person before it runs, and the plugin
//! settings Hutch writes into ZeroClaw's config.
//!
//! Deny by default: a capability Hutch does not know is not supported, and
//! every plugin needs an `install` approval first. The registry only lists a
//! package's capabilities; its manifest permissions and egress are inside the
//! package and are read by ZeroClaw's host, which Hutch does not have yet.

use std::path::Path;

use hutch_policy::ActionClass;

/// The policy classes a capability needs, or `None` when Hutch does not
/// support it.
pub fn classes_for(capability: &str) -> Option<Vec<ActionClass>> {
    use ActionClass::*;
    let extra: &[ActionClass] = match capability {
        "channel" => &[Network, Send],
        "tool" => &[Execute, Network],
        "memory" => &[Write],
        "observer" => &[Read],
        "skill" => &[],
        _ => return None,
    };
    let mut classes = vec![Install];
    classes.extend_from_slice(extra);
    Some(classes)
}

/// Every class the capabilities need, in a fixed order, and the capabilities
/// Hutch does not support.
pub fn needs(capabilities: &[String]) -> (Vec<ActionClass>, Vec<String>) {
    let mut unsupported = Vec::new();
    let mut wanted = Vec::new();
    for capability in capabilities {
        match classes_for(capability) {
            Some(classes) => wanted.extend(classes),
            None => unsupported.push(capability.clone()),
        }
    }
    let classes = ActionClass::ALL
        .into_iter()
        .filter(|class| wanted.contains(class))
        .collect();
    (classes, unsupported)
}

/// ZeroClaw's `[plugins]` settings as Hutch writes them: the plugin system
/// off for the agent, nothing discovered, and signatures required from a
/// publisher the person trusts (`trust.rs`). With no trusted key, ZeroClaw
/// refuses every plugin. Without this, ZeroClaw's default signature mode is
/// `disabled`. Keys are already checked as hex, so they need no escaping.
pub fn zeroclaw_section(trusted_keys: &[String]) -> String {
    let keys: Vec<String> = trusted_keys
        .iter()
        .map(|key| format!("\"{key}\""))
        .collect();
    format!(
        "\n[plugins]\nenabled = false\nauto_discover = false\n\n[plugins.security]\nsignature_mode = \"strict\"\ntrusted_publisher_keys = [{}]\n",
        keys.join(", ")
    )
}

/// Whether ZeroClaw's config in `config_dir` holds exactly this section, so
/// a plugin command run against it checks signatures with these keys.
pub fn config_is_closed(config_dir: &Path, trusted_keys: &[String]) -> bool {
    std::fs::read_to_string(config_dir.join("config.toml"))
        .is_ok_and(|text| text.contains(&zeroclaw_section(trusted_keys)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plugin_needs_install_and_unknown_capabilities_are_refused() {
        let (classes, unsupported) = needs(&["channel".to_string(), "teleport".to_string()]);
        let names: Vec<&str> = classes.iter().map(|class| class.as_str()).collect();
        assert_eq!(names, ["send", "network", "install"]);
        assert_eq!(unsupported, ["teleport"]);
        assert_eq!(classes_for("skill"), Some(vec![ActionClass::Install]));
    }

    #[test]
    fn the_zeroclaw_section_keeps_plugins_off_and_strict() {
        let section = zeroclaw_section(&[]);
        assert!(section.contains("[plugins]\nenabled = false\n"));
        assert!(section.contains("auto_discover = false"));
        assert!(section.contains("signature_mode = \"strict\""));
        assert!(section.contains("trusted_publisher_keys = []"));
        let one = zeroclaw_section(&["ab".repeat(32)]);
        assert!(one.contains(&format!(
            "trusted_publisher_keys = [\"{}\"]",
            "ab".repeat(32)
        )));
    }
}
