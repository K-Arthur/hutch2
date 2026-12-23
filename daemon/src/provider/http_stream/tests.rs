use super::*;

#[test]
fn rejects_truncated_chunked_bodies_after_streaming_partial_data() {
    let mut complete = std::io::Cursor::new(b"5\r\nhello\r\n0\r\n\r\n".to_vec());
    let mut chunks = Vec::new();
    let mut on_event = |status: Option<u16>, bytes: &[u8]| {
        if status.is_none() {
            chunks.push(String::from_utf8_lossy(bytes).into_owned());
        }
    };
    let body = stream_body(&mut complete, Vec::new(), true, &mut on_event).expect("complete");
    assert_eq!(body, "hello");
    assert_eq!(chunks.concat(), "hello");

    let mut truncated = std::io::Cursor::new(b"5\r\nhello\r\n".to_vec());
    let mut partial = Vec::new();
    let mut on_partial = |_: Option<u16>, bytes: &[u8]| {
        partial.push(String::from_utf8_lossy(bytes).into_owned());
    };
    let error = stream_body(&mut truncated, Vec::new(), true, &mut on_partial)
        .expect_err("missing terminal chunk must fail");
    assert!(error.contains("terminal chunk"), "{error}");
    assert_eq!(partial.concat(), "hello");
}
