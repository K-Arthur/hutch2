use crate::json::Json;
use crate::media::generation::adapters::validate_workflow;
use crate::media::generation::artifacts::{extension_for, sniff_audio, sniff_image, sniff_video};
use crate::media::generation::types::{Operation, parse_request};

fn temp_app(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("hutch-generation-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let app = root.join("app");
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&app).expect("app dir");
    std::fs::create_dir_all(&workspace).expect("workspace dir");
    (app, workspace)
}

#[test]
fn request_validation_rejects_unknown_fields_and_unsupported_capabilities() {
    let (app, workspace) = temp_app("parse");
    let body = Json::object(vec![
        ("provider", Json::string("deepgram")),
        ("operation", Json::string("image_generate")),
        ("model", Json::string("nova-3")),
        ("prompt", Json::string("a cat")),
    ]);
    let err = parse_request(&app, &workspace, &body).expect_err("deepgram has no image");
    assert_eq!(err.1, "capability_not_supported");

    let body = Json::object(vec![
        ("provider", Json::string("openai-media")),
        ("operation", Json::string("image_generate")),
        ("model", Json::string("gpt-image-1")),
        ("prompt", Json::string("a cat")),
        ("mystery", Json::from(1)),
    ]);
    let err = parse_request(&app, &workspace, &body).expect_err("unknown field");
    assert_eq!(err.1, "invalid_field");

    let body = Json::object(vec![
        ("provider", Json::string("openai-media")),
        ("operation", Json::string("image_generate")),
        ("model", Json::string("gpt-image-1")),
        ("prompt", Json::string("a cat")),
        ("style", Json::string("noir")),
    ]);
    let err = parse_request(&app, &workspace, &body).expect_err("style is music-only");
    assert_eq!(err.1, "control_not_supported");

    let body = Json::object(vec![
        ("provider", Json::string("openai-media")),
        ("operation", Json::string("image_generate")),
        ("model", Json::string("gpt-image-1")),
        ("prompt", Json::string("a cat")),
        ("confirm_billable", Json::from(true)),
    ]);
    let request = parse_request(&app, &workspace, &body).expect("valid request");
    assert_eq!(request.operation, Operation::ImageGenerate);
    assert_eq!(request.provider, "openai-media");
    let _ = std::fs::remove_dir_all(app.parent().expect("root"));
}

#[test]
fn request_validation_enforces_input_requirements_and_size_limits() {
    let (app, workspace) = temp_app("inputs");
    let body = Json::object(vec![
        ("provider", Json::string("openai-media")),
        ("operation", Json::string("image_edit")),
        ("model", Json::string("gpt-image-1")),
        ("prompt", Json::string("make it blue")),
    ]);
    let err = parse_request(&app, &workspace, &body).expect_err("edit needs input_image");
    assert_eq!(err.1, "input_image_required");

    let bad = workspace.join("not-an-image.txt");
    std::fs::write(&bad, b"hello").expect("write");
    let body = Json::object(vec![
        ("provider", Json::string("openai-media")),
        ("operation", Json::string("image_edit")),
        ("model", Json::string("gpt-image-1")),
        ("prompt", Json::string("make it blue")),
        ("input_image", Json::string("not-an-image.txt")),
    ]);
    let err = parse_request(&app, &workspace, &body).expect_err("text is not an image");
    assert_eq!(err.1, "unsupported_input");

    let png = workspace.join("tiny.png");
    let bytes = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0u8; 64]].concat();
    std::fs::write(&png, bytes).expect("write png");
    let body = Json::object(vec![
        ("provider", Json::string("openai-media")),
        ("operation", Json::string("image_edit")),
        ("model", Json::string("gpt-image-1")),
        ("prompt", Json::string("make it blue")),
        ("input_image", Json::string("tiny.png")),
    ]);
    let request = parse_request(&app, &workspace, &body).expect("valid image edit");
    assert!(request.input_image.is_some());
    let _ = std::fs::remove_dir_all(app.parent().expect("root"));
}

#[test]
fn comfy_workflow_validation_rejects_traversal_and_missing_outputs() {
    for (workflow, expected) in [
        (
            Json::object(vec![(
                "1",
                Json::object(vec![
                    ("class_type", Json::string("KSampler")),
                    ("inputs", Json::object(vec![])),
                ]),
            )]),
            "no output node",
        ),
        (
            Json::object(vec![(
                "1",
                Json::object(vec![
                    ("class_type", Json::string("LoadImage")),
                    (
                        "inputs",
                        Json::object(vec![("image", Json::string("../../etc/passwd"))]),
                    ),
                ]),
            )]),
            "disallowed path",
        ),
        (
            Json::object(vec![(
                "1",
                Json::object(vec![
                    ("class_type", Json::string("SaveImage")),
                    ("inputs", Json::object(vec![])),
                ]),
            )]),
            "ok",
        ),
    ] {
        let result = validate_workflow(&workflow);
        match expected {
            "ok" => assert!(result.is_ok(), "{result:?}"),
            other => {
                let error = result.expect_err("invalid workflow").message;
                assert!(error.contains(other), "{error}");
            }
        }
    }
}

#[test]
fn media_sniffing_and_extensions_are_consistent() {
    let png = b"\x89PNG\r\n\x1a\nrest";
    assert_eq!(sniff_image(png), Some("image/png"));
    assert_eq!(extension_for("image/png"), "png");
    assert_eq!(sniff_image(b"<html>error</html>"), None);
    let wav = b"RIFF\x24\x00\x00\x00WAVEfmt ";
    assert_eq!(sniff_audio(wav), Some("audio/wav"));
    assert_eq!(sniff_audio(b"{\"error\":1}"), None);
    let mp4 = b"\x00\x00\x00\x18ftypisomrest";
    assert_eq!(sniff_video(mp4), Some("video/mp4"));
    assert_eq!(extension_for("video/mp4"), "mp4");
    assert_eq!(sniff_video(b"<html>"), None);
}
