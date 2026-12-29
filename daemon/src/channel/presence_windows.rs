//! Is a process still there, on Windows. Linux and the BSDs answer from
//! `/proc` or `ps` in `watch.rs`; Windows asks `tasklist` for exactly one pid.

use super::watch::Presence;

/// Ask `tasklist`, which ships with every Windows, for exactly this pid.
#[cfg(target_os = "windows")]
pub(super) fn presence_of(pid: u32) -> Presence {
    match std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    {
        Ok(output) => classify_tasklist(
            pid,
            output.status.success(),
            &String::from_utf8_lossy(&output.stdout),
        ),
        Err(_) => Presence::Unknown,
    }
}

/// `tasklist /FI "PID eq <pid>" /FO CSV /NH` prints one quoted CSV row per
/// match (`"name.exe","<pid>",...`) and, when nothing matches, a localised
/// informational line and exit 0. So a row whose second field is the pid means
/// alive, a successful run with no such row means gone, and anything else
/// (a failed run, empty output) proves nothing.
fn classify_tasklist(pid: u32, success: bool, stdout: &str) -> Presence {
    if !success || stdout.trim().is_empty() {
        return Presence::Unknown;
    }
    let wanted = pid.to_string();
    let listed = stdout.lines().any(|line| {
        line.split("\",\"")
            .nth(1)
            .is_some_and(|field| field.trim_matches('"') == wanted)
    });
    if listed {
        Presence::Alive
    } else {
        Presence::Gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasklist_rows_decide_presence_on_windows() {
        let row = "\"hutch-desktop.exe\",\"4120\",\"Console\",\"1\",\"52,140 K\"\r\n";
        assert_eq!(classify_tasklist(4120, true, row), Presence::Alive);
        assert_eq!(
            classify_tasklist(412, true, row),
            Presence::Gone,
            "a pid that only appears inside another pid is not a match"
        );
        let none = "INFO: No tasks are running which match the specified criteria.\r\n";
        assert_eq!(classify_tasklist(4120, true, none), Presence::Gone);
        let german = "INFORMATION: Es werden keine Aufgaben mit den angegebenen Kriterien ausgef\u{fc}hrt.\r\n";
        assert_eq!(classify_tasklist(4120, true, german), Presence::Gone);
        assert_eq!(classify_tasklist(4120, false, row), Presence::Unknown);
        assert_eq!(classify_tasklist(4120, true, "  "), Presence::Unknown);
    }
}
