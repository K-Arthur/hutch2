use serde_json::Value;

#[test]
fn desktop_bundle_declares_the_window_icon_and_gtk_app_id() {
    let config: Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri conf json");
    assert_eq!(config["app"]["enableGTKAppId"], Value::Bool(true));
    assert_eq!(config["bundle"]["active"], Value::Bool(true));
    let icons = config["bundle"]["icon"].as_array().expect("bundle icons");
    // Tauri embeds the first .png in the list as the window icon on Linux.
    let first_png = icons
        .iter()
        .filter_map(Value::as_str)
        .find(|icon| icon.ends_with(".png"))
        .expect("a png in the bundle icons");
    assert_eq!(
        first_png, "icons/icon.png",
        "the window icon is the first png"
    );
    let png = include_bytes!("../icons/icon.png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    // Square and not tiny. The full set (sizes, RGBA, .ico, .icns) is checked by
    // tools/check_icons.py, which `tests/bundle_icons.rs` runs.
    assert_eq!(width, height, "the window icon is square");
    assert!(width >= 128, "the window icon is {width} pixels wide");
}
