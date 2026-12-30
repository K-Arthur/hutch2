//! Output validation, MIME normalization, artifact storage and provenance for
//! generated media. Nothing is reported completed until these checks pass.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::json::Json;
use crate::media::MediaService;
use crate::media::generation::error::GenError;
use crate::media::generation::types::OutputKind;

pub const MAX_VIDEO_SECONDS: f64 = 120.0;
pub const MAX_AUDIO_SECONDS: f64 = 600.0;
pub const MAX_IMAGE_SIDE: u32 = 8192;
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
static ARTIFACT_TMP: AtomicU64 = AtomicU64::new(1);

pub struct ArtifactMeta {
    pub mime: String,
    pub extension: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_s: Option<f64>,
}

pub fn artifacts_root(app_data: &Path) -> PathBuf {
    app_data.join("media").join("artifacts")
}

pub fn temp_root(app_data: &Path) -> PathBuf {
    app_data.join("media").join("generation").join("tmp")
}

/// Create a private (0600) temporary file under the generation temp root.
pub fn create_temp_file(
    app_data: &Path,
    job_id: &str,
    extension: &str,
) -> Result<PathBuf, GenError> {
    let dir = temp_root(app_data);
    std::fs::create_dir_all(&dir).map_err(|error| {
        GenError::new(
            500,
            "generation_temp_failed",
            format!("cannot create temp dir: {error}"),
        )
    })?;
    let name = format!("{job_id}-{}.{extension}", crate::time::unix_millis());
    let path = dir.join(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&path).map_err(|error| {
        GenError::new(
            500,
            "generation_temp_failed",
            format!("cannot create temp file: {error}"),
        )
    })?;
    Ok(path)
}

pub fn cleanup_temp(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// Remove abandoned temp files older than 24 hours.
pub fn sweep_temp(app_data: &Path) -> usize {
    let dir = temp_root(app_data);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let cutoff =
        std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(24 * 60 * 60));
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let old = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .zip(cutoff)
            .is_some_and(|(modified, cutoff)| modified < cutoff);
        if old && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub fn sniff_video(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if brand == b"qt  " {
            Some("video/quicktime")
        } else {
            Some("video/mp4")
        }
    } else if bytes.starts_with(b"\x1A\x45\xDF\xA3") {
        Some("video/webm")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        Some("video/x-msvideo")
    } else {
        None
    }
}

pub fn sniff_audio(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        Some("audio/wav")
    } else if bytes.starts_with(b"ID3") || bytes.starts_with(&[0xFF, 0xFB]) {
        Some("audio/mpeg")
    } else if bytes.starts_with(b"OggS") {
        Some("audio/ogg")
    } else if bytes.starts_with(b"fLaC") {
        Some("audio/flac")
    } else if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        Some("audio/mp4")
    } else if bytes.starts_with(b"\x1A\x45\xDF\xA3") {
        Some("audio/webm")
    } else {
        None
    }
}

pub fn extension_for(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/x-msvideo" => "avi",
        "audio/mpeg" => "mp3",
        "audio/wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        "audio/mp4" => "m4a",
        "audio/webm" => "webm",
        _ => "bin",
    }
}

pub fn validate_output(
    service: &Arc<MediaService>,
    kind: OutputKind,
    raw_bytes: &[u8],
) -> Result<(Vec<u8>, ArtifactMeta), GenError> {
    let _ = service;
    match kind {
        OutputKind::Image => validate_image(raw_bytes),
        OutputKind::Video => {
            validate_media(kind, raw_bytes, sniff_video, MAX_VIDEO_SECONDS, service)
        }
        OutputKind::Audio => {
            validate_media(kind, raw_bytes, sniff_audio, MAX_AUDIO_SECONDS, service)
        }
        OutputKind::Text => Err(GenError::invalid(
            "invalid_output_kind",
            "text outputs are validated as text, not media bytes",
        )),
    }
}

fn validate_image(bytes: &[u8]) -> Result<(Vec<u8>, ArtifactMeta), GenError> {
    let mime = sniff_image(bytes).ok_or_else(|| {
        GenError::new(
            422,
            "output_unsupported_media",
            "generated image is not a PNG, JPEG or WebP payload (HTML/JSON/error bodies are rejected)",
        )
    })?;
    let (clean_mime, clean, width, height) =
        crate::provider::image::inspect_image_bytes(mime, bytes)
            .map_err(|error| GenError::new(422, "output_invalid_image", error))?;
    if clean.len() > MAX_IMAGE_BYTES || width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
        return Err(GenError::new(
            413,
            "output_too_large",
            "generated image exceeds Hutch image limits",
        ));
    }
    Ok((
        clean,
        ArtifactMeta {
            extension: extension_for(&clean_mime).to_string(),
            mime: clean_mime,
            width: Some(width),
            height: Some(height),
            duration_s: None,
        },
    ))
}

fn validate_media(
    kind: OutputKind,
    bytes: &[u8],
    sniff: fn(&[u8]) -> Option<&'static str>,
    max_seconds: f64,
    service: &Arc<MediaService>,
) -> Result<(Vec<u8>, ArtifactMeta), GenError> {
    if bytes.len() > kind.max_download_bytes() as usize {
        return Err(GenError::new(
            413,
            "output_too_large",
            format!("generated {:?} exceeds size limit", kind.as_str()),
        ));
    }
    let mime = sniff(bytes).ok_or_else(|| {
        GenError::new(
            422,
            "output_unsupported_media",
            "generated media payload does not match a supported container (HTML/JSON error bodies are rejected)",
        )
    })?;
    let extension = extension_for(mime);
    let probe = run_probe(service, bytes, extension)?;
    let duration_s = check_probe_duration(&probe, max_seconds)?;
    let video = probe.get("video");
    let width = video.and_then(|v| v.get("width")).and_then(Json::as_u32);
    let height = video.and_then(|v| v.get("height")).and_then(Json::as_u32);
    Ok((
        bytes.to_vec(),
        ArtifactMeta {
            mime: mime.to_string(),
            extension: extension.to_string(),
            width,
            height,
            duration_s: Some(duration_s),
        },
    ))
}

fn run_probe(service: &Arc<MediaService>, bytes: &[u8], extension: &str) -> Result<Json, GenError> {
    let temp = create_temp_file(&service.app_data, "validate", extension)?;
    if let Err(error) = std::fs::write(&temp, bytes) {
        cleanup_temp(&temp);
        return Err(GenError::new(
            500,
            "output_write_failed",
            format!("cannot stage output for validation: {error}"),
        ));
    }
    let probe_result = service.host_call(
        "probe",
        vec![(
            "path".to_string(),
            Json::string(temp.to_string_lossy().to_string()),
        )],
        30_000,
    );
    cleanup_temp(&temp);
    probe_result.map_err(|(status, code, message)| {
        let (out_status, out_code) = if status == 503 {
            (503, code.as_str())
        } else {
            (422, "output_probe_failed")
        };
        GenError::new(out_status, out_code, message)
    })
}

fn check_probe_duration(probe: &Json, max_seconds: f64) -> Result<f64, GenError> {
    let duration_us = probe.get("duration_us").and_then(Json::as_u64).unwrap_or(0);
    if duration_us == 0 {
        return Err(GenError::new(
            422,
            "output_duration_missing",
            "hutch-media probe reported no duration for the generated media",
        ));
    }
    let duration_s = duration_us as f64 / 1_000_000.0;
    if duration_s > max_seconds {
        return Err(GenError::new(
            422,
            "output_too_long",
            format!("generated media duration {duration_s:.1}s exceeds {max_seconds:.0}s"),
        ));
    }
    Ok(duration_s)
}

/// Content-address and save one validated output into Hutch's artifact store
/// and mirror it into the workspace `.hutch/artifacts/media/` folder.
pub fn store_artifact(
    app_data: &Path,
    workspace: &Path,
    clean: &[u8],
    meta: &ArtifactMeta,
    descriptor: &Json,
) -> Result<Json, GenError> {
    let sha = crate::sha256::sha256_hex(clean);
    let filename = format!("{sha}.{}", meta.extension);
    let app_dir = artifacts_root(app_data);
    std::fs::create_dir_all(&app_dir).map_err(|error| {
        GenError::new(
            500,
            "artifact_store_failed",
            format!("cannot create artifact store: {error}"),
        )
    })?;
    let app_path = app_dir.join(&filename);
    write_artifact_file(&app_path, clean)?;

    let workspace_rel = format!(".hutch/artifacts/media/{filename}");
    let workspace_path = workspace.join(&workspace_rel);
    let mut workspace_written = false;
    if let Some(parent) = workspace_path.parent()
        && std::fs::create_dir_all(parent).is_ok()
        && write_artifact_file(&workspace_path, clean).is_ok()
    {
        workspace_written = true;
    }
    let sidecar = Json::object(vec![
        ("sha256", Json::string(&sha)),
        ("mime", Json::string(&meta.mime)),
        ("bytes", Json::from(clean.len())),
        ("width", Json::from(meta.width)),
        ("height", Json::from(meta.height)),
        ("duration_s", Json::from(meta.duration_s)),
        ("artifact", descriptor.clone()),
    ]);
    let sidecar_path = app_dir.join(format!("{sha}.meta.json"));
    let _ = write_artifact_file(&sidecar_path, format!("{sidecar}\n").as_bytes());

    let mut entries = vec![
        ("id", Json::string(format!("sha256:{sha}"))),
        ("sha256", Json::string(&sha)),
        ("mime", Json::string(&meta.mime)),
        ("extension", Json::string(&meta.extension)),
        ("bytes", Json::from(clean.len())),
        ("width", Json::from(meta.width)),
        ("height", Json::from(meta.height)),
        ("duration_s", Json::from(meta.duration_s)),
        ("path", Json::string(app_path.to_string_lossy().to_string())),
    ];
    if workspace_written {
        entries.push(("workspace_path", Json::string(workspace_rel)));
    }
    Ok(Json::object(entries))
}

fn write_artifact_file(path: &Path, bytes: &[u8]) -> Result<(), GenError> {
    let seq = ARTIFACT_TMP.fetch_add(1, Ordering::SeqCst);
    let tmp = path.with_extension(format!("part-{}-{seq}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp).map_err(|error| {
        GenError::new(
            500,
            "artifact_store_failed",
            format!("cannot write artifact temp: {error}"),
        )
    })?;
    use std::io::Write as _;
    file.write_all(bytes).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        GenError::new(
            500,
            "artifact_store_failed",
            format!("cannot write artifact: {error}"),
        )
    })?;
    drop(file);
    std::fs::rename(&tmp, path).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        GenError::new(
            500,
            "artifact_store_failed",
            format!("cannot place artifact: {error}"),
        )
    })
}
