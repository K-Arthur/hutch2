use serde_json::Value;

#[test]
fn desktop_bundle_declares_the_window_icon_and_gtk_app_id() {
    let config: Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri conf json");
    assert_eq!(config["app"]["enableGTKAppId"], Value::Bool(true));
    assert_eq!(config["bundle"]["active"], Value::Bool(true));
    let icons = config["bundle"]["icon"].as_array().expect("bundle icons");
    assert!(
        icons
            .iter()
            .any(|icon| icon.as_str() == Some("icons/icon.png")),
        "bundle must carry icons/icon.png"
    );
    let png = include_bytes!("../icons/icon.png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    // The window icon: square and not tiny. The full set (sizes, RGBA, .ico, .icns)
    // is checked by tools/check_icons.py, which `tests/bundle_icons.rs` runs.
    assert_eq!(width, height, "the window icon is square");
    assert!(width >= 128, "the window icon is {width} pixels wide");
}
