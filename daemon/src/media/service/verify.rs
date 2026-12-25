//! Verify route/tool handling: expectations and host verification call.

use crate::json::Json;
use crate::media::util::{
    bad_request, optional_f64, reject_unknown, resolve_workspace_file, set, string_field,
};
use crate::media::validate::MAX_TIMELINE_US;
use crate::media::{MediaService, RouteError, util};

const VERIFY_FIELDS: &[&str] = &[
    "path",
    "width",
    "height",
    "require_video",
    "require_audio",
    "duration_us",
    "duration_tolerance_us",
    "loudness_lufs",
    "loudness_tolerance_lu",
    "grabs_us",
    "min_size_bytes",
];

impl MediaService {
    pub fn verify_path(&self, body: &Json) -> Result<Json, RouteError> {
        reject_unknown(body, VERIFY_FIELDS, "verify request")?;
        let raw = string_field(body, "path", "verify request")?;
        let workspace = self.workspace_root()?;
        let resolved = resolve_workspace_file(&workspace, &raw, "verify input")?;
        let expect = parse_expect(body)?;
        let scratch = self.config()?.scratch_root(&self.app_data);
        let _ = std::fs::create_dir_all(&scratch);
        let fields = vec![
            (
                "path".to_string(),
                Json::string(resolved.to_string_lossy().to_string()),
            ),
            ("expect".to_string(), Json::Object(expect)),
            (
                "temp_dir".to_string(),
                Json::string(scratch.to_string_lossy().to_string()),
            ),
        ];
        let mut result = self.host_call("verify", fields, 60_000)?;
        if let Some(probe) = result.get_mut("probe")
            && probe.as_object().is_some()
        {
            let relative = util::relative_to_workspace(&workspace, &resolved)?;
            set(probe, "path", Json::string(relative));
        }
        Ok(result)
    }
}

fn parse_expect(body: &Json) -> Result<Vec<(String, Json)>, RouteError> {
    let mut expect = Vec::new();
    copy_u64_bound(body, "width", 1, 8192, &mut expect)?;
    copy_u64_bound(body, "height", 1, 8192, &mut expect)?;
    copy_bool(body, "require_video", &mut expect)?;
    copy_bool(body, "require_audio", &mut expect)?;
    copy_u64_bound(body, "duration_us", 0, MAX_TIMELINE_US, &mut expect)?;
    copy_u64_bound(body, "duration_tolerance_us", 0, 5_000_000, &mut expect)?;
    copy_f64_bound(body, "loudness_lufs", -70.0, -1.0, &mut expect)?;
    copy_f64_bound(body, "loudness_tolerance_lu", 0.0, 20.0, &mut expect)?;
    copy_u64_bound(body, "min_size_bytes", 0, 1_000_000_000, &mut expect)?;
    if let Some(grabs) = body.get("grabs_us")
        && !matches!(grabs, Json::Null)
    {
        expect.push(("grabs_us".to_string(), Json::Array(parse_grabs(grabs)?)));
    }
    Ok(expect)
}

fn parse_grabs(grabs: &Json) -> Result<Vec<Json>, RouteError> {
    let items = grabs
        .as_array()
        .ok_or_else(|| bad_request("invalid_verify_request", "grabs_us must be an array"))?;
    if items.len() > 8 {
        return Err(bad_request(
            "invalid_verify_request",
            "at most 8 grabs allowed",
        ));
    }
    items
        .iter()
        .map(|item| {
            item.as_u64()
                .filter(|at| *at <= MAX_TIMELINE_US)
                .map(Json::from)
                .ok_or_else(|| {
                    bad_request(
                        "invalid_verify_request",
                        "grabs_us entries must be timestamps",
                    )
                })
        })
        .collect()
}

fn copy_u64_bound(
    body: &Json,
    key: &str,
    min: u64,
    max: u64,
    out: &mut Vec<(String, Json)>,
) -> Result<(), RouteError> {
    let Some(value) = body.get(key) else {
        return Ok(());
    };
    if matches!(value, Json::Null) {
        return Ok(());
    }
    let number = value
        .as_u64()
        .filter(|number| *number >= min && *number <= max)
        .ok_or_else(|| bad_request("invalid_verify_request", format!("{key} out of range")))?;
    out.push((key.to_string(), Json::from(number)));
    Ok(())
}

fn copy_f64_bound(
    body: &Json,
    key: &str,
    min: f64,
    max: f64,
    out: &mut Vec<(String, Json)>,
) -> Result<(), RouteError> {
    let Some(value) = optional_f64(body, key, "verify request")? else {
        return Ok(());
    };
    if !(min..=max).contains(&value) {
        return Err(bad_request(
            "invalid_verify_request",
            format!("{key} out of range"),
        ));
    }
    out.push((key.to_string(), Json::from(value)));
    Ok(())
}

fn copy_bool(body: &Json, key: &str, out: &mut Vec<(String, Json)>) -> Result<(), RouteError> {
    if let Some(value) = body.get(key) {
        match value {
            Json::Null => {}
            Json::Bool(flag) => out.push((key.to_string(), Json::from(*flag))),
            _ => {
                return Err(bad_request(
                    "invalid_verify_request",
                    format!("{key} must be boolean"),
                ));
            }
        }
    }
    Ok(())
}
