use std::path::PathBuf;

use crate::json::Json;
use crate::sha256;
use crate::supervisor::coding::CodingError;
use crate::supervisor::coding::settings::RunDirs;

use super::verify::verify_effective;

pub const PROXY_KEY_ENV: &str = "HUTCH_CODING_PROXY_KEY";
const PROXY_KEY_SENTINEL: &str = "hutch-proxy-placeholder";
const CONTEXT_LIMIT: i64 = 1_048_576;
const OUTPUT_LIMIT: i64 = 4_096;

#[derive(Clone, Debug)]
pub struct RenderedConfig {
    pub path: PathBuf,
    pub hash: String,
}

pub fn render(
    dirs: &RunDirs,
    model_id: &str,
    proxy_base: &str,
    _workspace: &std::path::Path,
) -> Result<RenderedConfig, CodingError> {
    if model_id.trim().is_empty() {
        return Err(CodingError::invalid(
            "no coding model is configured for this bot",
        ));
    }
    dirs.create().map_err(|error| {
        CodingError::new(
            "config_unavailable",
            format!("cannot create coding run directories: {error}"),
        )
    })?;
    let config = config_json(model_id, proxy_base);
    let text = format!("{config}\n");
    crate::supervisor::paths::write_atomic(&dirs.config_path, &text).map_err(|error| {
        CodingError::new(
            "config_unavailable",
            format!(
                "cannot write effective OpenCode config {}: {error}",
                dirs.config_path.display()
            ),
        )
    })?;
    let hash = verify_effective(&dirs.config_path)?;
    Ok(RenderedConfig {
        path: dirs.config_path.clone(),
        hash,
    })
}

pub fn proxy_key_sentinel() -> &'static str {
    PROXY_KEY_SENTINEL
}

fn config_json(model_id: &str, proxy_base: &str) -> Json {
    Json::object(vec![
        ("$schema", Json::string("https://opencode.ai/config.json")),
        ("model", Json::string(format!("openrouter/{model_id}"))),
        ("permission", permission_json()),
        ("provider", provider_json(model_id, proxy_base)),
        ("share", Json::string("disabled")),
        ("autoupdate", Json::from(false)),
    ])
}

fn permission_json() -> Json {
    Json::object(vec![
        ("edit", Json::string("ask")),
        ("bash", Json::string("ask")),
        ("webfetch", Json::string("ask")),
        ("external_directory", Json::string("ask")),
        ("doom_loop", Json::string("ask")),
    ])
}

fn provider_json(model_id: &str, proxy_base: &str) -> Json {
    Json::object(vec![(
        "openrouter",
        Json::object(vec![
            (
                "options",
                Json::object(vec![
                    ("apiKey", Json::string(format!("{{env:{PROXY_KEY_ENV}}}"))),
                    ("baseURL", Json::string(proxy_base)),
                ]),
            ),
            (
                "models",
                Json::object(vec![(
                    model_id,
                    Json::object(vec![
                        ("name", Json::string(format!("{model_id} (Hutch coding)"))),
                        (
                            "limit",
                            Json::object(vec![
                                ("context", Json::from(CONTEXT_LIMIT)),
                                ("output", Json::from(OUTPUT_LIMIT)),
                            ]),
                        ),
                    ]),
                )]),
            ),
        ]),
    )])
}

pub fn file_hash(path: &std::path::Path) -> Result<String, CodingError> {
    sha256::sha256_file(path).map_err(|error| {
        CodingError::new(
            "config_unavailable",
            format!("cannot hash {}: {error}", path.display()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn rendered_config_asks_and_never_auto_approves() {
        let app_data =
            std::env::temp_dir().join(format!("hutch-coding-render-{}", std::process::id()));
        let dirs = RunDirs::new(&app_data, "run-render-test");
        let rendered = render(
            &dirs,
            "deepseek/deepseek-v4.1-flash",
            "http://127.0.0.1:9/v1",
            &app_data,
        )
        .expect("render");
        let value =
            json::parse(&std::fs::read_to_string(&rendered.path).expect("read")).expect("json");
        let permission = value.get("permission").expect("permission");
        for key in [
            "edit",
            "bash",
            "webfetch",
            "external_directory",
            "doom_loop",
        ] {
            assert_eq!(permission.get(key).and_then(Json::as_str), Some("ask"));
        }
        assert_eq!(
            verify_effective(&rendered.path).expect("verify"),
            rendered.hash
        );
        std::fs::remove_file(&rendered.path).expect("remove config");
        let error = verify_effective(&rendered.path).expect_err("missing config");
        assert_eq!(error.code, "config_missing");
        let _ = std::fs::remove_dir_all(&app_data);
    }
}
