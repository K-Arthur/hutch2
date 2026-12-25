use super::codec::{encode_base64, strip_jpeg_exif};
use super::*;

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    bytes
}

#[test]
fn validates_png_and_builds_data_uri_and_parts() {
    let raw = png_bytes(320, 180);
    let encoded = encode_base64(&raw);
    let block = ImageBlock::from_base64("image/png", &encoded, Some("frame")).expect("valid png");
    assert_eq!((block.width, block.height), (320, 180));
    assert!(block.artifact_id.starts_with("sha256:"));
    assert!(block.data_uri().starts_with("data:image/png;base64,"));
    assert_eq!(
        block.openai_part().get("type").and_then(Json::as_str),
        Some("image_url")
    );
    assert_eq!(
        block.anthropic_part().get("type").and_then(Json::as_str),
        Some("image")
    );
    assert_eq!(
        block.responses_part().get("type").and_then(Json::as_str),
        Some("input_image")
    );
    let again =
        ImageBlock::from_base64("image/png", &block.data_uri(), None).expect("data uri accepted");
    assert_eq!(again.artifact_id, block.artifact_id);
}

#[test]
fn rejects_unsupported_oversized_and_bad_headers() {
    let raw = encode_base64(&png_bytes(9000, 100));
    assert!(
        ImageBlock::from_base64("image/png", &raw, None)
            .expect_err("over side limit")
            .starts_with("image_too_large")
    );
    assert!(
        ImageBlock::from_base64("image/svg+xml", "PHN2Zz4=", None)
            .expect_err("svg rejected")
            .starts_with("image_unsupported")
    );
    assert!(
        ImageBlock::from_base64("image/png", "not-base64!", None)
            .expect_err("bad base64")
            .starts_with("image_invalid")
    );
    assert!(
        ImageBlock::from_base64("image/png", &encode_base64(b"not a png"), None)
            .expect_err("bad header")
            .starts_with("image_invalid")
    );
}

#[test]
fn image_batch_dedupes_and_enforces_count_cap() {
    let a =
        ImageBlock::from_base64("image/png", &encode_base64(&png_bytes(10, 10)), None).expect("a");
    let b =
        ImageBlock::from_base64("image/png", &encode_base64(&png_bytes(11, 10)), None).expect("b");
    assert_eq!(
        validate_image_batch(&[a.clone(), a]).expect("dedupe").len(),
        1
    );
    let many = vec![b; MAX_IMAGES_PER_TURN];
    assert_eq!(validate_image_batch(&many).expect("count").len(), 1);
    let mut distinct = Vec::new();
    for width in 1..=(MAX_IMAGES_PER_TURN as u32 + 1) {
        distinct.push(
            ImageBlock::from_base64("image/png", &encode_base64(&png_bytes(width, 20)), None)
                .expect("png"),
        );
    }
    assert!(
        validate_image_batch(&distinct)
            .expect_err("too many images")
            .starts_with("image_too_large")
    );
}

#[test]
fn strips_jpeg_exif_segment() {
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1, 0x00, 0x0a];
    jpeg.extend_from_slice(b"Exif\0\0AB");
    jpeg.extend_from_slice(&[0xff, 0xda, 0x00, 0x02, 0xff, 0xd9]);
    let stripped = strip_jpeg_exif(jpeg.clone());
    assert!(stripped.len() < jpeg.len());
    assert!(!stripped.windows(4).any(|window| window == b"Exif"));
    assert_eq!(&stripped[..4], &[0xff, 0xd8, 0xff, 0xda]);
}
