//! One assistant's Hutch browser: an agent-browser `mcp` child with the
//! assistant's own profile folder, leased to one run at a time. Hutch closes
//! it explicitly, because agent-browser's own background process would
//! otherwise outlive the child until its idle timeout.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::backend::{self, Backend};
use super::mcp_client::{self, McpClient};
use super::page::{Page, read_snapshot};
use super::reap;
use crate::json::Json;

pub const IDLE: Duration = Duration::from_secs(300);
const START_TIMEOUT: Duration = Duration::from_secs(20);
const CALL_TIMEOUT: Duration = Duration::from_secs(45);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
/// agent-browser's own limit for one step, inside `CALL_TIMEOUT`, so a stuck
/// step comes back as an error rather than a silent wait.
const STEP_LIMIT_MS: u64 = 40_000;
/// Fields the page itself marks as secret: password, card and one-time code
/// inputs. Hutch's own script, never one a model wrote.
const PROTECTED_FIELDS: &str = r#"(() => Array.from(document.querySelectorAll('input[type=password],input[autocomplete~="cc-number"],input[autocomplete~="cc-csc"],input[autocomplete~="cc-exp"],input[autocomplete="one-time-code"],input[autocomplete="current-password"],input[autocomplete="new-password"]')).map(e => ((e.labels && e.labels[0]) ? e.labels[0].innerText : '') || e.getAttribute('aria-label') || e.getAttribute('placeholder') || e.name || '').filter(Boolean))()"#;

pub struct Session {
    client: McpClient,
    pub lease: Option<String>,
    pub last_used: Instant,
    pub page: Page,
    /// A step stalled; this browser is stopped and started fresh.
    pub broken: bool,
    bot_id: String,
    sockets: PathBuf,
    agent_browser: PathBuf,
}

fn running_as_root() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self").is_ok_and(|meta| meta.uid() == 0)
    }
    #[cfg(not(target_os = "linux"))]
    false
}

impl Session {
    pub fn start(app_data: &Path, backend: &Backend, bot_id: &str) -> Result<Self, String> {
        let root = backend::computer_dir(app_data);
        let profile = backend::private_dir(&root.join("profiles").join(bot_id))?;
        let home = backend::private_dir(&root.join("homes").join(bot_id))?;
        let sockets = backend::private_dir(&root.join("run"))?;
        let logs = backend::private_dir(&root.join("logs"))?;
        // A browser left by a Hutch that stopped without closing it.
        reap::stop_leftover(&sockets, bot_id, &backend.agent_browser);
        let log = std::fs::File::create(logs.join(format!("{bot_id}.log")))
            .map_err(|error| format!("cannot open the browser log: {error}"))?;
        let mut command = Command::new(&backend.agent_browser);
        command
            .arg("mcp")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("AGENT_BROWSER_EXECUTABLE_PATH", &backend.chrome)
            .env("AGENT_BROWSER_PROFILE", &profile)
            .env("AGENT_BROWSER_SOCKET_DIR", &sockets)
            .env("AGENT_BROWSER_SESSION", bot_id)
            .env(
                "AGENT_BROWSER_IDLE_TIMEOUT_MS",
                IDLE.as_millis().to_string(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log));
        if running_as_root() {
            // Chrome refuses its sandbox under root; a normal desktop user keeps it.
            command.env("AGENT_BROWSER_ARGS", "--no-sandbox");
        }
        let child = command
            .spawn()
            .map_err(|error| format!("cannot start the browser backend: {error}"))?;
        let client = McpClient::start(child, START_TIMEOUT)?;
        Ok(Self {
            client,
            lease: None,
            last_used: Instant::now(),
            page: Page::default(),
            broken: false,
            bot_id: bot_id.to_string(),
            sockets,
            agent_browser: backend.agent_browser.clone(),
        })
    }

    pub fn alive(&mut self) -> bool {
        self.client.alive()
    }

    pub fn tool(&mut self, name: &str, arguments: Json) -> Result<Json, String> {
        self.last_used = Instant::now();
        let arguments = with_step_limit(arguments, STEP_LIMIT_MS);
        let result = self.client.call_tool(name, arguments, CALL_TIMEOUT);
        if let Err(message) = &result
            && stalled(message)
        {
            self.broken = true;
        }
        result
    }

    /// Reads the address the browser shows now. A changed address makes the
    /// old refs meaningless, so they are dropped.
    pub fn refresh_url(&mut self) -> Result<String, String> {
        let result = self.tool("agent_browser_get_url", Json::object(vec![]))?;
        let url = mcp_client::first_text(&result)
            .unwrap_or_default()
            .trim()
            .to_string();
        if self.page.url.as_deref() != Some(url.as_str()) {
            self.page.refs.clear();
        }
        self.page.url = Some(url.clone());
        Ok(url)
    }

    pub fn snapshot(&mut self) -> Result<String, String> {
        let result = self.tool(
            "agent_browser_snapshot",
            Json::object(vec![("includeUrls", Json::from(true))]),
        )?;
        let data = mcp_client::data(&result).cloned().unwrap_or(Json::Null);
        let text = data
            .get("snapshot")
            .and_then(Json::as_str)
            .map(str::to_string)
            .or_else(|| mcp_client::first_text(&result))
            .unwrap_or_default();
        let protected = self.protected_fields().ok();
        let url = self.refresh_url()?;
        let refs = data.get("refs").unwrap_or(&Json::Null);
        let mut page = read_snapshot(refs, &text, protected.as_deref());
        page.url = Some(url);
        self.page = page;
        Ok(text)
    }

    /// Takes the redacted approval picture for the target element into `path`.
    /// The overlay is removed again whether the screenshot succeeds or not;
    /// any failure removes nothing here, the caller owns the file.
    pub fn capture_preview(
        &mut self,
        path: &Path,
        role: &str,
        name: &str,
    ) -> Result<Option<(f64, f64, f64, f64)>, String> {
        let script = super::preview::overlay_script(role, name);
        let evaluated = self.tool(
            "agent_browser_eval",
            Json::object(vec![("script", Json::string(script))]),
        );
        let rect = match evaluated {
            Ok(result) => {
                let data = mcp_client::data(&result).cloned().unwrap_or(Json::Null);
                rect_of(data.get("result").and_then(|value| value.get("box")))
            }
            Err(error) => {
                let _ = self.cleanup_overlay();
                return Err(error);
            }
        };
        let shot = self.tool(
            "agent_browser_screenshot",
            Json::object(vec![
                ("path", Json::string(path.to_string_lossy().to_string())),
                ("format", Json::string("png")),
            ]),
        );
        let cleaned = self.cleanup_overlay();
        shot?;
        cleaned?;
        Ok(rect)
    }

    fn cleanup_overlay(&mut self) -> Result<(), String> {
        self.tool(
            "agent_browser_eval",
            Json::object(vec![(
                "script",
                Json::string(super::preview::CLEANUP_SCRIPT),
            )]),
        )
        .map(|_| ())
    }

    /// The labels of the page's secret fields. An error here leaves the page
    /// unchecked, and classify.rs then refuses every fill on it.
    fn protected_fields(&mut self) -> Result<Vec<String>, String> {
        let arguments = Json::object(vec![("script", Json::string(PROTECTED_FIELDS))]);
        let result = self.tool("agent_browser_eval", arguments)?;
        let value = mcp_client::data(&result)
            .and_then(|data| data.get("result"))
            .ok_or("the page did not answer which fields are secret")?;
        let items = value
            .as_array()
            .ok_or("the secret-field check returned no list")?;
        Ok(items
            .iter()
            .filter_map(Json::as_str)
            .map(str::to_string)
            .collect())
    }

    /// Closes the browser; a stalled one, or one that does not close, is
    /// stopped with its whole process session.
    pub fn close(&mut self) {
        if !self.broken {
            let arguments = with_step_limit(Json::object(vec![]), CLOSE_TIMEOUT.as_millis() as u64);
            let _ = self
                .client
                .call_tool("agent_browser_close", arguments, CLOSE_TIMEOUT);
        }
        reap::stop_leftover(&self.sockets, &self.bot_id, &self.agent_browser);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

fn rect_of(value: Option<&Json>) -> Option<(f64, f64, f64, f64)> {
    let value = value?;
    let field = |key: &str| value.get(key).and_then(Json::as_f64);
    let rect = (field("x")?, field("y")?, field("width")?, field("height")?);
    (rect.2 > 0.0 && rect.3 > 0.0 && rect.0.is_finite() && rect.1.is_finite()).then_some(rect)
}

fn with_step_limit(arguments: Json, millis: u64) -> Json {
    match arguments {
        Json::Object(mut fields) => {
            fields.retain(|(key, _)| key != "timeoutMs");
            fields.push(("timeoutMs".to_string(), Json::from(millis)));
            Json::Object(fields)
        }
        other => other,
    }
}

/// A step that never answered, from Hutch's own wait or agent-browser's.
fn stalled(message: &str) -> bool {
    message.contains("did not answer") || message.contains("command timed out")
}
