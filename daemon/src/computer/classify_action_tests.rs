//! Unit tests for the browser actions beyond open, snapshot, click, fill,
//! press and back, and for the post-approval revalidation helpers.

use hutch_policy::{ActionClass, TargetKind};

use crate::computer::catalog;
use crate::computer::classify::{CallContext, call, snapshot};
use crate::computer::classify_actions::{ensure_same, needs_fresh_snapshot};
use crate::computer::page::{Element, Page};
use crate::json::Json;

fn page() -> Page {
    let mut page = Page {
        url: Some("https://shop.example.com/cart".to_string()),
        fields_checked: true,
        ..Page::default()
    };
    for (key, role, name, url, protected) in [
        ("e1", "button", "Place order", None, false),
        ("e2", "button", "Save draft", None, false),
        (
            "e3",
            "link",
            "Help",
            Some("https://help.example.org/start"),
            false,
        ),
        ("e4", "textbox", "Email", None, false),
        ("e5", "textbox", "Secret", None, true),
        ("e6", "textbox", "Card number", None, false),
        ("e7", "button", "Send message", None, false),
        ("e8", "button", "Delete account", None, false),
        ("e9", "button", "Sign the lease", None, false),
        ("e10", "button", "Signal settings", None, false),
    ] {
        page.refs.insert(
            key.to_string(),
            Element {
                role: role.to_string(),
                name: name.to_string(),
                url: url.map(str::to_string),
                protected,
            },
        );
    }
    page
}

fn parsed(text: &str) -> Json {
    crate::json::parse(text).expect("json")
}

fn context<'a>(app_data: &'a std::path::Path, workspace: &'a std::path::Path) -> CallContext<'a> {
    CallContext {
        workspace,
        app_data,
        bot_id: "alpha",
    }
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hutch-classify-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn forward_and_reload_are_network_actions_on_the_current_page() {
    let page = page();
    let dir = std::env::temp_dir();
    let ctx = context(&dir, &dir);
    for tool in [catalog::FORWARD, catalog::RELOAD] {
        let judged = call(&page, tool, &Json::object(vec![]), &ctx).expect(tool);
        assert_eq!(judged.class, ActionClass::Network);
        assert_eq!(judged.target, "https://shop.example.com/cart");
    }
    assert!(call(&Page::default(), catalog::FORWARD, &Json::Null, &ctx).is_err());
}

#[test]
fn scroll_takes_only_bounded_directions_and_known_element_refs() {
    let dir = std::env::temp_dir();
    let ctx = context(&dir, &dir);
    let judged = call(
        &page(),
        catalog::SCROLL,
        &parsed(r#"{"direction":"up","amount":900,"ref":"e4"}"#),
        &ctx,
    )
    .expect("scroll");
    assert_eq!(judged.class, ActionClass::Network);
    assert!(judged.summary.contains("up 900 px"), "{}", judged.summary);
    let defaults = call(&page(), catalog::SCROLL, &parsed("{}"), &ctx).expect("defaults");
    assert!(defaults.summary.contains("scroll down 600 px"));
    for bad in [
        r#"{"direction":"sideways"}"#,
        r#"{"amount":0}"#,
        r#"{"amount":5001}"#,
        r#"{"amount":"300"}"#,
        r#"{"ref":"e99"}"#,
    ] {
        assert!(
            call(&page(), catalog::SCROLL, &parsed(bad), &ctx).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn select_refuses_secret_or_unchecked_fields_and_empty_values() {
    let dir = std::env::temp_dir();
    let ctx = context(&dir, &dir);
    let ok = call(
        &page(),
        catalog::SELECT,
        &parsed(r#"{"ref":"e4","values":["United Kingdom"],"by":"label"}"#),
        &ctx,
    )
    .expect("select");
    assert_eq!(ok.class, ActionClass::Network);
    assert!(ok.summary.contains("United Kingdom"), "{}", ok.summary);
    for bad in [
        r#"{"ref":"e5","values":["x"]}"#,
        r#"{"ref":"e6","values":["x"]}"#,
        r#"{"ref":"e4","values":[]}"#,
        r#"{"ref":"e4","values":["a"],"by":"index"}"#,
        r#"{"ref":"e99","values":["a"]}"#,
    ] {
        assert!(
            call(&page(), catalog::SELECT, &parsed(bad), &ctx).is_err(),
            "{bad}"
        );
    }
    let mut unchecked = page();
    unchecked.fields_checked = false;
    assert!(
        call(
            &unchecked,
            catalog::SELECT,
            &parsed(r#"{"ref":"e4","values":["a"]}"#),
            &ctx
        )
        .is_err()
    );
}

#[test]
fn wait_is_a_read_with_bounded_arguments_and_known_refs() {
    let dir = std::env::temp_dir();
    let ctx = context(&dir, &dir);
    for (arguments, word) in [
        (r#"{"for":"text","text":"Saved"}"#, "Saved"),
        (
            r#"{"for":"selector","ref":"e2","state":"visible"}"#,
            "button",
        ),
        (r#"{"for":"load","state":"networkidle"}"#, "networkidle"),
        (r#"{"for":"ms","ms":250}"#, "250 ms"),
    ] {
        let judged = call(&page(), catalog::WAIT, &parsed(arguments), &ctx).expect(arguments);
        assert_eq!(judged.class, ActionClass::Read);
        assert!(judged.summary.contains(word), "{}", judged.summary);
    }
    for bad in [
        r#"{"for":"text"}"#,
        r#"{"for":"selector","ref":"e99"}"#,
        r#"{"for":"selector","ref":"e2","state":"sleeping"}"#,
        r#"{"for":"load","state":"slow"}"#,
        r#"{"for":"ms","ms":10001}"#,
        r#"{"for":"script","text":"1+1"}"#,
    ] {
        assert!(
            call(&page(), catalog::WAIT, &parsed(bad), &ctx).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn tabs_keep_each_action_on_its_own_target_class() {
    let dir = std::env::temp_dir();
    let ctx = context(&dir, &dir);
    let listed = call(
        &page(),
        catalog::TABS,
        &parsed(r#"{"action":"list"}"#),
        &ctx,
    )
    .expect("list");
    assert_eq!(listed.class, ActionClass::Read);
    let opened = call(
        &page(),
        catalog::TABS,
        &parsed(r#"{"action":"new","url":"https://docs.example.org/a"}"#),
        &ctx,
    )
    .expect("new");
    assert_eq!(opened.class, ActionClass::Network);
    assert_eq!(opened.target, "https://docs.example.org/a");
    for action in [
        r#"{"action":"switch","tab":"t2"}"#,
        r#"{"action":"close","tab":"pane-1"}"#,
        r#"{"action":"close"}"#,
    ] {
        let judged = call(&page(), catalog::TABS, &parsed(action), &ctx).expect(action);
        assert_eq!(judged.class, ActionClass::Network);
        assert_eq!(judged.target, "https://shop.example.com/cart");
    }
    for bad in [
        r#"{"action":"new","url":"javascript:alert(1)"}"#,
        r#"{"action":"new"}"#,
        r#"{"action":"switch","tab":"bad tab"}"#,
        r#"{"action":"switch"}"#,
        r#"{"action":"explode"}"#,
    ] {
        assert!(
            call(&page(), catalog::TABS, &parsed(bad), &ctx).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn upload_sends_only_regular_files_inside_the_workspace() {
    let dir = temp_dir("upload");
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let inside = workspace.join("report.pdf");
    std::fs::write(&inside, b"pdf").expect("inside");
    let outside = dir.join("secret.txt");
    std::fs::write(&outside, b"secret").expect("outside");
    let app_data = dir.join("app");
    let ctx = context(&app_data, &workspace);
    let inside_text = inside.to_string_lossy().to_string();
    let arguments = parsed(&format!(
        r#"{{"ref":"e4","files":["{}"]}}"#,
        inside_text.replace('\\', "\\\\")
    ));
    let judged = call(&page(), catalog::UPLOAD, &arguments, &ctx).expect("upload");
    assert_eq!(judged.class, ActionClass::Send);
    assert_eq!(judged.target, "https://shop.example.com/cart");
    assert!(judged.summary.contains("report.pdf"), "{}", judged.summary);
    for path in [
        outside.to_string_lossy().to_string(),
        workspace.join("missing.pdf").to_string_lossy().to_string(),
        workspace.to_string_lossy().to_string(),
    ] {
        let text = path.replace('\\', "\\\\");
        let bad = parsed(&format!(r#"{{"ref":"e4","files":["{text}"]}}"#));
        assert!(
            call(&page(), catalog::UPLOAD, &bad, &ctx).is_err(),
            "{path}"
        );
    }
    let bad_ref = parsed(&format!(
        r#"{{"ref":"e99","files":["{}"]}}"#,
        inside_text.replace('\\', "\\\\")
    ));
    assert!(call(&page(), catalog::UPLOAD, &bad_ref, &ctx).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn upload_accepts_a_path_relative_to_the_workspace() {
    let dir = temp_dir("upload-relative");
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::write(workspace.join("notes.txt"), b"hi").expect("file");
    let app_data = dir.join("app");
    let ctx = context(&app_data, &workspace);
    let judged = call(
        &page(),
        catalog::UPLOAD,
        &parsed(r#"{"ref":"e4","files":["notes.txt"]}"#),
        &ctx,
    )
    .expect("relative upload");
    assert!(judged.summary.contains("notes.txt"), "{}", judged.summary);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn download_targets_a_new_file_in_the_assistants_private_folder() {
    let dir = temp_dir("download");
    let app_data = dir.join("app");
    let workspace = dir.join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let ctx = context(&app_data, &workspace);
    let judged = call(
        &page(),
        catalog::DOWNLOAD,
        &parsed(r#"{"ref":"e3","name":"help.pdf"}"#),
        &ctx,
    )
    .expect("download");
    assert_eq!(judged.class, ActionClass::Write);
    assert_eq!(judged.target_kind, TargetKind::Path);
    assert!(
        judged.target.ends_with("computer/downloads/alpha/help.pdf"),
        "{}",
        judged.target
    );
    assert!(
        judged.summary.contains("shop.example.com"),
        "{}",
        judged.summary
    );
    for bad in [
        r#"{"ref":"e3","name":"../escape.pdf"}"#,
        r#"{"ref":"e3","name":".hidden"}"#,
        r#"{"ref":"e3","name":"a/b"}"#,
        r#"{"ref":"e3","name":""}"#,
        r#"{"ref":"e99"}"#,
    ] {
        assert!(
            call(&page(), catalog::DOWNLOAD, &parsed(bad), &ctx).is_err(),
            "{bad}"
        );
    }
    let dest = app_data.join("computer/downloads/alpha/help.pdf");
    std::fs::create_dir_all(dest.parent().expect("parent")).expect("downloads");
    std::fs::write(&dest, b"old").expect("exists");
    assert!(
        call(
            &page(),
            catalog::DOWNLOAD,
            &parsed(r#"{"ref":"e3","name":"help.pdf"}"#),
            &ctx
        )
        .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn revalidation_refuses_a_changed_action_and_only_rereads_for_element_actions() {
    let first = snapshot(&page()).expect("first");
    let mut changed = first.clone();
    changed.target = "https://evil.example/".to_string();
    assert!(ensure_same(&first, &first).is_ok());
    let error = ensure_same(&first, &changed).expect_err("changed");
    assert!(error.contains("changed after approval"), "{error}");
    assert!(needs_fresh_snapshot(catalog::CLICK, &Json::Null));
    assert!(needs_fresh_snapshot(
        catalog::WAIT,
        &parsed(r#"{"for":"selector","ref":"e1"}"#)
    ));
    assert!(!needs_fresh_snapshot(catalog::OPEN, &Json::Null));
    assert!(!needs_fresh_snapshot(
        catalog::WAIT,
        &parsed(r#"{"for":"text","text":"x"}"#)
    ));
}
