//! One assistant's Hutch browser: an agent-browser `mcp` child with the
//! assistant's own profile folder, leased to one run at a time. Hutch closes
//! it explicitly, because agent-browser's own background process would
//! otherwise outlive the child until its idle timeout.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::backend::{self, Backend};
use super::control::Control;
use super::mcp_client::{self, McpClient};
use super::page::{Page, read_snapshot};
use super::proxy::BrowserProxy;
use super::reap;
use super::scripts::{CLEANUP_OVERLAY, PROTECTED_FIELDS, VERIFY_OVERLAY};
use crate::json::Json;

pub const IDLE: Duration = Duration::from_secs(300);
const START_TIMEOUT: Duration = Duration::from_secs(20);
const CALL_TIMEOUT: Duration = Duration::from_secs(45);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
/// agent-browser's own limit for one step, inside `CALL_TIMEOUT`, so a stuck
/// step comes back as an error rather than a silent wait.
const STEP_LIMIT_MS: u64 = 40_000;
pub struct Session {
    client: McpClient,
    pub lease: Option<String>,
    pub last_used: Instant,
    pub page: Page,
    /// Who has control. Shared with the routes and live view so they never
    /// wait on a browser step to read or change it.
    pub control: Arc<Control>,
    /// A step stalled; this browser is stopped and started fresh.
    pub broken: bool,
    bot_id: String,
    sockets: PathBuf,
    agent_browser: PathBuf,
    /// Kept for the browser's lifetime: every browser request goes through
    /// this proxy, which enforces the policy's domain allowlist.
    proxy: BrowserProxy,
    _retire: Retire,
}

/// Removes the assistant from the closing set only once its browser process
/// has actually gone, even when a stopped step held the session lock.
struct Retire {
    bot_id: String,
    closing: Arc<Mutex<HashSet<String>>>,
}

impl Drop for Retire {
    fn drop(&mut self) {
        let mut set = self
            .closing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        set.remove(&self.bot_id);
    }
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

fn browser_command(
    backend: &Backend,
    home: &Path,
    profile: &Path,
    sockets: &Path,
    bot_id: &str,
    proxy: &BrowserProxy,
    log: std::fs::File,
) -> Command {
    let mut command = Command::new(&backend.agent_browser);
    command
        .arg("mcp")
        .args(["--tools", "core,debug"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home)
        .env("AGENT_BROWSER_EXECUTABLE_PATH", &backend.chrome)
        .env("AGENT_BROWSER_PROFILE", profile)
        .env("AGENT_BROWSER_SOCKET_DIR", sockets)
        .env("AGENT_BROWSER_SESSION", bot_id)
        .env("AGENT_BROWSER_PROXY", proxy.url())
        // Keep loopback and every other host on the proxy too.
        .env("AGENT_BROWSER_PROXY_BYPASS", "<-loopback>")
        // The browser helper must not call the outside world on its own.
        .env("AGENT_BROWSER_NO_VERSION_CHECK", "1")
        .env("AGENT_BROWSER_MAX_OUTPUT", "200000")
        // Hutch's own reaper closes idle agent-controlled browsers; the
        // helper must not close a browser the person is using.
        .env("AGENT_BROWSER_IDLE_TIMEOUT_MS", "0")
        // Small loopback frames for the live panel; only while a panel is open.
        .env("AGENT_BROWSER_STREAM_QUALITY", "50")
        .env("AGENT_BROWSER_STREAM_MAX_WIDTH", "640")
        .env("AGENT_BROWSER_STREAM_MAX_HEIGHT", "400")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(log));
    let mut args = vec![
        "--webrtc-ip-handling-policy=disable_non_proxied_udp",
        "--remote-debugging-address=127.0.0.1",
    ];
    if running_as_root() {
        // Chrome refuses its sandbox under root; a normal desktop user keeps it.
        args.push("--no-sandbox");
    }
    command.env("AGENT_BROWSER_ARGS", args.join("\n"));
    command
}

impl Session {
    pub fn start(
        app_data: &Path,
        backend: &Backend,
        bot_id: &str,
        closing: Arc<Mutex<HashSet<String>>>,
        control: Arc<Control>,
    ) -> Result<Self, String> {
        crate::bots::config::validate_bot_id(bot_id)
            .map_err(|error| format!("invalid assistant id: {error}"))?;
        let root = backend::computer_dir(app_data);
        let profile = backend::private_dir(&root.join("profiles").join(bot_id))?;
        let home = backend::private_dir(&root.join("homes").join(bot_id))?;
        let sockets = backend::socket_dir(app_data, bot_id)?;
        let logs = backend::private_dir(&root.join("logs"))?;
        // A browser left by a Hutch that stopped without closing it.
        reap::stop_leftover(&sockets, bot_id, &backend.agent_browser);
        let log = std::fs::File::create(logs.join(format!("{bot_id}.log")))
            .map_err(|error| format!("cannot open the browser log: {error}"))?;
        let proxy = BrowserProxy::start(app_data.to_path_buf(), bot_id.to_string())?;
        let mut command = browser_command(backend, &home, &profile, &sockets, bot_id, &proxy, log);
        let child = command
            .spawn()
            .map_err(|error| format!("cannot start the browser backend: {error}"))?;
        let client = McpClient::start(child, START_TIMEOUT)?;
        Ok(Self {
            client,
            lease: None,
            last_used: Instant::now(),
            page: Page::default(),
            control,
            broken: false,
            bot_id: bot_id.to_string(),
            sockets,
            agent_browser: backend.agent_browser.clone(),
            proxy,
            _retire: Retire {
                bot_id: bot_id.to_string(),
                closing,
            },
        })
    }

    pub fn alive(&mut self) -> bool {
        self.client.alive()
    }

    /// Lets a host whose allowlist entry asks first load during this session.
    pub fn allow_host(&self, host: &str) {
        self.proxy.allow_host(host);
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
        self.control.set_url(Some(url.clone()));
        Ok(url)
    }

    pub fn snapshot(&mut self) -> Result<String, String> {
        let before = self.page.url.clone();
        let url = self.refresh_url()?;
        if before.as_deref().is_some_and(|old| old != url) {
            return Err("the page address changed; take computer_snapshot again".to_string());
        }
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
        let after = self.refresh_url()?;
        if after != url {
            self.page.refs.clear();
            return Err("the page address changed; take computer_snapshot again".to_string());
        }
        let refs = data.get("refs").unwrap_or(&Json::Null);
        let mut page = read_snapshot(refs, &text, protected.as_deref());
        page.url = Some(url);
        self.page = page;
        Ok(text)
    }

    /// Takes the redacted approval picture for the target element into `path`.
    /// The overlay is checked before and after the screenshot (a page that
    /// removes or restyles it yields no picture), and removed again whether
    /// the screenshot succeeds or not; the caller owns the file.
    pub fn capture_preview(
        &mut self,
        path: &Path,
        role: &str,
        name: &str,
    ) -> Result<Option<(f64, f64, f64, f64)>, String> {
        let script = super::scripts::overlay_script(role, name);
        let evaluated = self.tool(
            "agent_browser_eval",
            Json::object(vec![("script", Json::string(script))]),
        );
        let state = match evaluated.and_then(|result| overlay_state(&result)) {
            Ok(state) => state,
            Err(error) => {
                let _ = self.cleanup_overlay();
                return Err(error);
            }
        };
        if let Err(error) = self.verify_overlay(&state) {
            let _ = self.cleanup_overlay();
            return Err(error);
        }
        let shot = self.tool(
            "agent_browser_screenshot",
            Json::object(vec![
                ("path", Json::string(path.to_string_lossy().to_string())),
                ("format", Json::string("png")),
            ]),
        );
        let verified = self.verify_overlay(&state);
        let cleaned = self.cleanup_overlay();
        cleaned?;
        verified?;
        shot?;
        Ok(state.rect)
    }

    fn verify_overlay(&mut self, expected: &OverlayState) -> Result<(), String> {
        let result = self.tool(
            "agent_browser_eval",
            Json::object(vec![("script", Json::string(VERIFY_OVERLAY))]),
        )?;
        let (redacted, outlined) = overlay_counts(&result)?;
        if redacted != expected.redacted || outlined != expected.outlined {
            return Err(format!(
                "the page changed the approval overlay ({} of {} secret boxes, {} of {} outlines)",
                redacted, expected.redacted, outlined, expected.outlined
            ));
        }
        Ok(())
    }

    fn cleanup_overlay(&mut self) -> Result<(), String> {
        self.tool(
            "agent_browser_eval",
            Json::object(vec![("script", Json::string(CLEANUP_OVERLAY))]),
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

struct OverlayState {
    rect: Option<(f64, f64, f64, f64)>,
    redacted: u64,
    outlined: u64,
}

fn overlay_result(result: &Json) -> Result<&Json, String> {
    mcp_client::data(result)
        .and_then(|data| data.get("result"))
        .ok_or_else(|| "the page did not answer about the approval overlay".to_string())
}

fn overlay_state(result: &Json) -> Result<OverlayState, String> {
    let value = overlay_result(result)?;
    let count = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_u64)
            .ok_or_else(|| format!("the approval overlay did not report {key}"))
    };
    Ok(OverlayState {
        rect: rect_of(value.get("box")),
        redacted: count("redacted")?,
        outlined: count("outlined")?,
    })
}

fn overlay_counts(result: &Json) -> Result<(u64, u64), String> {
    let value = overlay_result(result)?;
    let count = |key: &str| {
        value
            .get(key)
            .and_then(Json::as_u64)
            .ok_or_else(|| format!("the overlay check did not report {key}"))
    };
    Ok((count("redacted")?, count("outlined")?))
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
