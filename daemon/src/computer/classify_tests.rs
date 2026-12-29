use hutch_policy::{ActionClass, TargetKind};

use super::*;
use crate::computer::page::{Element, Page};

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
        ("e11", "textbox", "API key", None, false),
        ("e12", "textbox", "Recovery code", None, false),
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

#[test]
fn opening_takes_only_web_addresses_and_is_a_network_action_on_that_address() {
    let open = open("https://news.example.com/today").expect("open");
    assert_eq!(open.class, ActionClass::Network);
    assert_eq!(open.target_kind, TargetKind::Url);
    assert_eq!(open.target, "https://news.example.com/today");
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,hi",
        "https://user:pw@example.com/",
        "ftp://example.com",
        "https:///nohost",
    ] {
        assert!(super::open(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_control_is_classed_by_what_its_label_says_it_does() {
    let page = page();
    let class = |reference| click(&page, reference).expect("click").class;
    assert_eq!(class("e1"), ActionClass::Pay);
    assert_eq!(class("@e2"), ActionClass::Network);
    assert_eq!(class("e7"), ActionClass::Send);
    assert_eq!(class("e8"), ActionClass::Delete);
    assert_eq!(class("e9"), ActionClass::Sign);
    assert_eq!(class("e10"), ActionClass::Network, "whole words only");
}

#[test]
fn a_link_is_judged_against_where_it_goes() {
    let link = click(&page(), "e3").expect("click");
    assert_eq!(link.class, ActionClass::Network);
    assert_eq!(link.target, "https://help.example.org/start");
    assert_eq!(
        link.sentence, "Click \u{201c}Help\u{201d} on help.example.org",
        "the approval sentence names the destination host"
    );
    assert_eq!(
        link.target_url.as_deref(),
        Some("https://help.example.org/start"),
        "the approval target URL matches the run grant host"
    );
}

#[test]
fn secret_fields_are_never_typed_into() {
    let page = page();
    assert!(fill(&page, "e4", "me@example.com").is_ok());
    for reference in ["e5", "e6", "e11", "e12"] {
        let refused = fill(&page, reference, "1234").expect_err("refused");
        assert!(refused.contains("person types those"), "{refused}");
    }
}

#[test]
fn a_page_whose_fields_could_not_be_checked_takes_no_typing() {
    let mut page = page();
    page.fields_checked = false;
    let refused = fill(&page, "e4", "hello").expect_err("refused");
    assert!(refused.contains("could not check"), "{refused}");
}

#[test]
fn enter_is_a_send_and_nothing_acts_without_a_page_or_a_known_ref() {
    let page = page();
    for key in [
        "Enter",
        "Return",
        "NumpadEnter",
        "Control+ENTER",
        "Space",
        "Shift+Space",
    ] {
        assert_eq!(
            press(&page, key).expect("press").class,
            ActionClass::Send,
            "{key}"
        );
    }
    assert_eq!(
        press(&page, "Tab").expect("press").class,
        ActionClass::Network
    );
    assert!(
        click(&page, "e99")
            .expect_err("unknown")
            .contains("computer_snapshot")
    );
    let blank = Page::default();
    assert!(snapshot(&blank).is_err());
    assert!(click(&blank, "e1").is_err());
}

#[test]
fn a_snapshot_is_a_read_of_the_current_page() {
    let read = snapshot(&page()).expect("snapshot");
    assert_eq!(read.class, ActionClass::Read);
    assert!(read.reversible);
    assert_eq!(read.target, "https://shop.example.com/cart");
}

#[test]
fn snapshot_text_gives_link_destinations_and_marks_protected_fields() {
    let refs = crate::json::parse(
        r#"{"e1":{"name":"away","role":"link"},"e2":{"name":"Secret","role":"textbox"},"e3":{"name":"Name","role":"textbox"}}"#,
    )
    .expect("refs");
    let text = "- link \"away\" [ref=e1, url=https://example.org/]\n- textbox \"Secret\" [ref=e2]";
    let protected = ["secret".to_string()];
    let page = crate::computer::page::read_snapshot(&refs, text, Some(&protected));
    assert!(page.fields_checked);
    assert_eq!(page.refs["e1"].url.as_deref(), Some("https://example.org/"));
    assert!(page.refs["e2"].protected);
    assert!(!page.refs["e3"].protected);
}
