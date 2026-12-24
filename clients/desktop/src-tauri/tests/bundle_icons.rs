//! The bundle's icon list is one the bundlers accept. The check itself is
//! `clients/desktop/tools/check_icons.py`, which `clients/desktop/check.sh` also
//! runs; this puts it in `cargo test --workspace`, which is the gate.

use std::path::Path;
use std::process::Command;

#[test]
fn the_bundle_names_the_icons_the_bundlers_need_and_they_are_what_they_say() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/check_icons.py");
    let output = Command::new("python3")
        .arg(&script)
        .output()
        .expect("python3 runs the icon check");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("ICON CHECKS PASSED"), "{stdout}");
}
