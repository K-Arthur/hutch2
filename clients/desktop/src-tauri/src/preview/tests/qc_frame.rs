use std::fs;

use super::{Fixture, parse_response, port_of};
use crate::preview::PreviewManager;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

fn qc_sheet(fixture: &Fixture, name: &str, bytes: &[u8]) -> String {
    let dir = fixture.app_data.join("media/qc/qc_1");
    fs::create_dir_all(&dir).expect("qc dir");
    let path = dir.join(name);
    fs::write(&path, bytes).expect("sheet");
    path.to_string_lossy().to_string()
}

fn get(port: u16, target: &str) -> super::HttpResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout");
    let raw = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).expect("write");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("read");
    parse_response(&bytes)
}

#[test]
fn a_qc_contact_sheet_is_served_as_a_png_from_the_qc_folder_alone() {
    let fixture = Fixture::new("qc-frame");
    let sheet = qc_sheet(&fixture, "contact-0.png", &PNG);
    let manager = PreviewManager::new();
    let opened = manager
        .open_qc_frame(&fixture.app_data, &sheet)
        .expect("qc frame opens");
    let port = port_of(&opened);
    let target = opened
        .url
        .strip_prefix(&format!("http://127.0.0.1:{port}"))
        .expect("url");
    let reply = get(port, target);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), "image/png");
    assert_eq!(reply.body, PNG);
    assert!(manager.close(&opened.preview_id));
    assert_eq!(
        get(port, target).status,
        404,
        "a closed token serves nothing"
    );
}

#[test]
fn only_png_files_inside_the_qc_folder_open() {
    let fixture = Fixture::new("qc-frame-refusals");
    let outside = fixture.write("notes/contact-0.png", PNG);
    let text = qc_sheet(&fixture, "report.json", b"{}");
    let manager = PreviewManager::new();
    let refused = |target: &str| {
        manager
            .open_qc_frame(&fixture.app_data, target)
            .expect_err("must be refused")
            .code
    };
    assert_eq!(refused(&outside.to_string_lossy()), "outside_qc");
    assert_eq!(refused(&text), "not_media");
    assert_eq!(refused("/etc/passwd"), "outside_qc");
    assert_eq!(refused("../../../etc/passwd"), "missing");
    let missing = fixture.app_data.join("media/qc/qc_1/nope.png");
    assert_eq!(refused(&missing.to_string_lossy()), "missing");
}

#[test]
fn a_symlink_out_of_the_qc_folder_is_refused() {
    let fixture = Fixture::new("qc-frame-symlink");
    let target = fixture.write("secret.png", PNG);
    let dir = fixture.app_data.join("media/qc/qc_1");
    fs::create_dir_all(&dir).expect("dir");
    let link = dir.join("contact-9.png");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).expect("symlink");
    #[cfg(not(unix))]
    fs::copy(&target, &link).expect("copy");
    let manager = PreviewManager::new();
    let result = manager.open_qc_frame(&fixture.app_data, &link.to_string_lossy());
    #[cfg(unix)]
    assert_eq!(result.expect_err("refused").code, "outside_qc");
    #[cfg(not(unix))]
    assert!(result.is_ok());
}
