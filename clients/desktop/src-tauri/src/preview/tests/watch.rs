use std::fs;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use super::{Fixture, channel_sink, open_port, port_of, request};

use crate::preview::PreviewManager;

fn wait_event(
    receiver: &std::sync::mpsc::Receiver<(String, Vec<String>, Vec<String>)>,
) -> (String, Vec<String>, Vec<String>) {
    receiver
        .recv_timeout(Duration::from_secs(3))
        .expect("preview change event")
}

#[test]
fn watcher_debounces_served_asset_edits_and_stops_on_close() {
    let fixture = Fixture::new("watch");
    let html = fixture.write("index.html", "<h1>one</h1>");
    let css = fixture.write("style.css", "body { color: black; }");
    fixture.attach("index", "index.html", &html);
    let manager = PreviewManager::new();
    let (sink, receiver) = channel_sink();
    let opened = manager
        .open(&fixture.app_data, "index", sink)
        .expect("open");
    let port = port_of(&opened);
    let prefix = format!("/p/{}/", opened.preview_id);
    assert_eq!(
        request(port, "GET", &open_port(port, &opened).1).status,
        200
    );
    assert_eq!(
        request(port, "GET", &format!("{prefix}style.css")).status,
        200
    );
    assert!(receiver.recv_timeout(Duration::from_millis(350)).is_err());

    fs::write(&css, "body { color: red; }").expect("first write");
    std::thread::sleep(Duration::from_millis(25));
    fs::write(&css, "body { color: blue; }").expect("second write");
    let (id, changed, missing) = wait_event(&receiver);
    assert_eq!(id, opened.preview_id);
    assert_eq!(changed, vec!["style.css".to_string()]);
    assert!(missing.is_empty());
    assert!(matches!(
        receiver.recv_timeout(Duration::from_millis(300)),
        Err(RecvTimeoutError::Timeout)
    ));

    fs::write(&html, "<h1>two</h1>").expect("edit entry");
    let (_, changed, _) = wait_event(&receiver);
    assert_eq!(changed, vec!["index.html".to_string()]);

    fs::remove_file(&css).expect("remove css");
    let (_, changed, missing) = wait_event(&receiver);
    assert_eq!(changed, vec!["style.css".to_string()]);
    assert_eq!(missing, vec!["style.css".to_string()]);

    assert!(manager.close(&opened.preview_id));
    fs::write(&html, "<h1>after close</h1>").expect("write after close");
    std::thread::sleep(Duration::from_millis(400));
    let leftover = receiver.recv_timeout(Duration::from_millis(120));
    assert!(
        matches!(
            leftover,
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected)
        ),
        "watcher emitted after close: {leftover:?}"
    );
}

#[test]
fn newly_served_assets_baseline_without_a_spurious_reload() {
    let fixture = Fixture::new("watch-new");
    let html = fixture.write("index.html", "<link rel=\"stylesheet\" href=\"late.css\">");
    fixture.write("late.css", "body { color: black; }");
    fixture.attach("index", "index.html", &html);
    let manager = PreviewManager::new();
    let (sink, receiver) = channel_sink();
    let opened = manager
        .open(&fixture.app_data, "index", sink)
        .expect("open");
    let port = port_of(&opened);
    let prefix = format!("/p/{}/", opened.preview_id);
    assert_eq!(
        request(port, "GET", &format!("{prefix}late.css")).status,
        200
    );
    assert!(receiver.recv_timeout(Duration::from_millis(450)).is_err());
    fs::write(fixture.workspace.join("late.css"), "body { color: green; }").expect("edit");
    let (_, changed, _) = wait_event(&receiver);
    assert_eq!(changed, vec!["late.css".to_string()]);
    manager.shutdown();
}
