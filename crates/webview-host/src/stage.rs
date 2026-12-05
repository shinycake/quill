//! Pure state machines, IPC validation, navigation allowlists, and shell
//! script builders for the 3-WebView `quill-webview` window.

use crate::shell;
use quill_webview_protocol::{HostCommand, MAX_IPC_MESSAGE_BYTES, ShellEvent};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Delay after `PageLoadEvent::Finished` before revealing a bot page that
/// never calls `web_app_ready`.
pub const BOT_REVEAL_DELAY: Duration = Duration::from_millis(1500);
/// Maximum wait before an unresponsive top-level navigation falls back to `#error`.
pub const BOT_LOAD_TIMEOUT: Duration = Duration::from_secs(45);
/// `--capture` wait after `web_app_ready` so host theme/button replies paint.
pub const CAPTURE_READY_DELAY: Duration = Duration::from_millis(1500);
/// `--capture` wait after `PageLoadEvent::Finished` when no `web_app_ready` arrived.
pub const CAPTURE_FINISHED_DELAY: Duration = Duration::from_millis(1800);
/// `--capture` wait after top-level load failure so `#error` paints cleanly.
pub const CAPTURE_ERROR_DELAY: Duration = Duration::from_millis(500);

/// Commands kept for a shell web view or bot page while still booting/loading.
pub const MAX_QUEUED_COMMANDS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChromeInternalKind {
    OpenMenu,
    OpenExternal,
    Reload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayInternalKind {
    Reload,
}

/// What the trusted `chrome` shell posts via `window.ipc.postMessage`.
#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ChromeIpc {
    ShellReady,
    Layout { top: i32, bottom: i32 },
    ShellInternal { kind: ChromeInternalKind },
    BridgeEvent { event: String },
    Shell { event: ShellEvent },
}

/// What the trusted `overlay` shell posts via `window.ipc.postMessage`.
#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum OverlayIpc {
    ShellReady,
    Overlay { open: bool },
    ShellInternal { kind: OverlayInternalKind },
    BridgeEvent { event: String },
    Shell { event: ShellEvent },
}

fn is_allowed_chrome_bridge_event(event: &str) -> bool {
    matches!(
        event,
        "back_button_pressed"
            | "main_button_pressed"
            | "secondary_button_pressed"
            | "settings_button_pressed"
    )
}

pub fn parse_chrome_ipc(body: &str) -> Option<ChromeIpc> {
    if body.len() > MAX_IPC_MESSAGE_BYTES {
        return None;
    }
    let msg: ChromeIpc = serde_json::from_str(body).ok()?;
    if let ChromeIpc::BridgeEvent { ref event } = msg
        && !is_allowed_chrome_bridge_event(event)
    {
        return None;
    }
    Some(msg)
}

pub fn parse_overlay_ipc(body: &str) -> Option<OverlayIpc> {
    if body.len() > MAX_IPC_MESSAGE_BYTES {
        return None;
    }
    let msg: OverlayIpc = serde_json::from_str(body).ok()?;
    if let OverlayIpc::BridgeEvent { ref event } = msg
        && event != "settings_button_pressed"
    {
        return None;
    }
    Some(msg)
}

/// Queue of JS commands waiting for one shell web view (`chrome` or `overlay`)
/// to report `shell_ready`.
pub enum ShellQueue {
    Booting(Vec<String>),
    Ready,
}

impl ShellQueue {
    pub fn on_navigated(&mut self) {
        if !matches!(self, Self::Booting(_)) {
            *self = Self::Booting(Vec::new());
        }
    }

    pub fn on_ready(&mut self) -> Vec<String> {
        let Self::Booting(queued) = self else {
            return Vec::new();
        };
        let queued = std::mem::take(queued);
        *self = Self::Ready;
        queued
    }

    pub fn push_or_run(&mut self, script: String) -> Option<String> {
        match self {
            Self::Booting(queued) if queued.len() < MAX_QUEUED_COMMANDS => {
                queued.push(script);
                None
            }
            Self::Booting(_) => None,
            Self::Ready => Some(script),
        }
    }
}

/// Lifecycle of the untrusted `bot` top-level web view.
pub enum BotStage {
    Unloaded,
    Loading {
        url: String,
        queued_emits: Vec<String>,
        deadline: Instant,
    },
    RevealScheduled {
        url: String,
        deadline: Instant,
    },
    Visible {
        url: String,
    },
    Failed {
        url: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReloadTarget {
    /// Reload the committed document (falling back to `load_url` if empty/blank).
    ReloadOrLoad(String),
    /// Prior top-level load failed, so navigate directly via `load_url`.
    LoadUrl(String),
}

impl BotStage {
    pub fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Loading { deadline, .. } | Self::RevealScheduled { deadline, .. } => {
                Some(*deadline)
            }
            Self::Unloaded | Self::Visible { .. } | Self::Failed { .. } => None,
        }
    }

    pub fn start_load(&mut self, url: String, now: Instant) {
        *self = Self::Loading {
            url,
            queued_emits: Vec::new(),
            deadline: now + BOT_LOAD_TIMEOUT,
        };
    }

    pub fn start_reload(&mut self, now: Instant) -> Option<ReloadTarget> {
        let url = self.current_url()?.to_string();
        let target = if matches!(self, Self::Failed { .. }) {
            ReloadTarget::LoadUrl(url.clone())
        } else {
            ReloadTarget::ReloadOrLoad(url.clone())
        };
        self.start_load(url, now);
        Some(target)
    }

    pub fn on_load_started(&mut self, new_url: String) {
        if new_url.is_empty() || new_url == "about:blank" || new_url.starts_with("chrome-error://")
        {
            return;
        }
        match self {
            Self::Loading { url, .. }
            | Self::RevealScheduled { url, .. }
            | Self::Visible { url } => {
                *url = new_url;
            }
            Self::Unloaded | Self::Failed { .. } => {}
        }
    }

    pub fn on_load_finished(&mut self, now: Instant) -> Option<Vec<String>> {
        let Self::Loading {
            url, queued_emits, ..
        } = self
        else {
            return None;
        };
        let queued = std::mem::take(queued_emits);
        let url = std::mem::take(url);
        *self = Self::RevealScheduled {
            url,
            deadline: now + BOT_REVEAL_DELAY,
        };
        Some(queued)
    }

    /// Returns `Some(queued_emits)` if this call transitioned `bot` into `Visible`.
    pub fn on_web_app_ready(&mut self) -> Option<Vec<String>> {
        match self {
            Self::Loading {
                url, queued_emits, ..
            } => {
                let queued = std::mem::take(queued_emits);
                let url = std::mem::take(url);
                *self = Self::Visible { url };
                Some(queued)
            }
            Self::RevealScheduled { url, .. } => {
                let url = std::mem::take(url);
                *self = Self::Visible { url };
                Some(Vec::new())
            }
            Self::Unloaded | Self::Visible { .. } | Self::Failed { .. } => None,
        }
    }

    pub fn on_reveal_deadline(&mut self, now: Instant) -> bool {
        let Self::RevealScheduled { url, deadline } = self else {
            return false;
        };
        if now < *deadline {
            return false;
        }
        let url = std::mem::take(url);
        *self = Self::Visible { url };
        true
    }

    pub fn on_load_timeout(&mut self, now: Instant) -> bool {
        let Self::Loading { url, deadline, .. } = self else {
            return false;
        };
        if now < *deadline {
            return false;
        }
        let url = std::mem::take(url);
        *self = Self::Failed { url };
        true
    }

    pub fn on_load_failed(&mut self) -> bool {
        match self {
            Self::Loading { url, .. }
            | Self::RevealScheduled { url, .. }
            | Self::Visible { url } => {
                let url = std::mem::take(url);
                *self = Self::Failed { url };
                true
            }
            Self::Unloaded | Self::Failed { .. } => false,
        }
    }

    pub fn queue_or_run_emit(&mut self, script: String) -> Option<String> {
        match self {
            Self::Loading { queued_emits, .. } => {
                if queued_emits.len() < MAX_QUEUED_COMMANDS {
                    queued_emits.push(script);
                }
                None
            }
            Self::RevealScheduled { .. } | Self::Visible { .. } => Some(script),
            Self::Unloaded | Self::Failed { .. } => None,
        }
    }

    pub fn accepts_live_events(&self) -> bool {
        matches!(self, Self::RevealScheduled { .. } | Self::Visible { .. })
    }

    pub fn is_visible(&self) -> bool {
        matches!(self, Self::Visible { .. })
    }

    pub fn current_url(&self) -> Option<&str> {
        match self {
            Self::Loading { url, .. }
            | Self::RevealScheduled { url, .. }
            | Self::Visible { url }
            | Self::Failed { url } => Some(url.as_str()),
            Self::Unloaded => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayStage {
    Hidden,
    Visible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureStage {
    Disabled,
    Armed,
    Scheduled { at: Instant },
    Completed,
}

impl CaptureStage {
    pub fn from_option(path: Option<&PathBuf>) -> Self {
        if path.is_some() {
            Self::Armed
        } else {
            Self::Disabled
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Scheduled { at } => Some(*at),
            Self::Disabled | Self::Armed | Self::Completed => None,
        }
    }

    pub fn schedule_after(&mut self, now: Instant, delay: Duration) {
        if matches!(self, Self::Armed) {
            *self = Self::Scheduled { at: now + delay };
        }
    }

    pub fn take_due(&mut self, now: Instant) -> bool {
        let Self::Scheduled { at } = self else {
            return false;
        };
        if now < *at {
            return false;
        }
        *self = Self::Completed;
        true
    }
}

fn is_shell_origin_url(lower: &str) -> bool {
    lower.starts_with(shell::ORIGIN)
        || lower.starts_with("quill://")
        || ["https://quill.localhost", "http://quill.localhost"]
            .iter()
            .any(|origin| {
                lower
                    .strip_prefix(origin)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', ':', '?', '#']))
            })
}

/// Whether the untrusted `bot` web view may navigate to `url`.
/// Only web documents (`http(s)`, `about:blank`, `about:srcdoc`, `blob:http`,
/// `data:`) are allowed — never `file:`, never the shell origin, never `tg:`.
pub fn bot_navigation_allowed(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if is_shell_origin_url(&lower) {
        return false;
    }
    lower == "about:blank"
        || lower == "about:srcdoc"
        || lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("blob:http")
        || lower.starts_with("data:")
}

pub fn chrome_navigation_allowed(url: &str) -> bool {
    url.trim() == shell::INDEX_URL
}

pub fn overlay_navigation_allowed(url: &str) -> bool {
    url.trim() == shell::OVERLAY_URL
}

fn shell_script_from_json(json: &str) -> String {
    // JSON allows the two Unicode line separators raw; keep the script one
    // line whatever the JavaScript engine's vintage.
    let json = json
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!("window.__quillShell && window.__quillShell.command({json});")
}

/// The shell command as a line of JavaScript for `chrome` / `overlay`.
pub fn shell_command_script(command: &HostCommand) -> String {
    let json = serde_json::to_string(command).unwrap_or_else(|_| "{}".into());
    shell_script_from_json(&json)
}

pub fn shell_loading_script(visible: bool) -> String {
    shell_script_from_json(
        &serde_json::json!({ "kind": "loading", "visible": visible }).to_string(),
    )
}

pub fn shell_load_error_script(message: &str) -> String {
    shell_script_from_json(
        &serde_json::json!({ "kind": "load_error", "message": message }).to_string(),
    )
}

pub fn shell_open_menu_script() -> String {
    shell_script_from_json(r#"{"kind":"open_menu"}"#)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_policy_separates_bot_and_shell() {
        assert!(bot_navigation_allowed("https://example.com/app"));
        assert!(bot_navigation_allowed("HTTP://example.com/"));
        assert!(bot_navigation_allowed("about:blank"));
        assert!(bot_navigation_allowed("about:srcdoc"));
        assert!(bot_navigation_allowed("blob:https://example.com/uuid"));
        assert!(bot_navigation_allowed("data:text/plain,hello"));
        assert!(!bot_navigation_allowed(&format!(
            "{}index.html",
            shell::ORIGIN
        )));
        assert!(!bot_navigation_allowed("quill://localhost/index.html"));
        assert!(!bot_navigation_allowed(
            "https://quill.localhost/index.html"
        ));
        assert!(!bot_navigation_allowed("https://quill.localhost"));
        assert!(!bot_navigation_allowed("file:///etc/passwd"));
        assert!(!bot_navigation_allowed("tg://resolve?domain=x"));
        assert!(!bot_navigation_allowed("javascript:alert(1)"));
        assert!(!bot_navigation_allowed("mailto:a@b.c"));
        assert!(!bot_navigation_allowed("ftp://host/"));

        assert!(chrome_navigation_allowed(shell::INDEX_URL));
        assert!(!chrome_navigation_allowed(shell::OVERLAY_URL));
        assert!(!chrome_navigation_allowed("https://example.com/"));
        assert!(overlay_navigation_allowed(shell::OVERLAY_URL));
        assert!(!overlay_navigation_allowed(shell::INDEX_URL));
    }

    #[test]
    fn chrome_and_overlay_ipc_reject_bot_and_disallowed_messages() {
        assert_eq!(
            parse_chrome_ipc(r#"{"t":"shell_ready"}"#),
            Some(ChromeIpc::ShellReady)
        );
        assert_eq!(
            parse_chrome_ipc(r#"{"t":"layout","top":56,"bottom":68}"#),
            Some(ChromeIpc::Layout {
                top: 56,
                bottom: 68
            })
        );
        assert_eq!(
            parse_chrome_ipc(r#"{"t":"bridge_event","event":"main_button_pressed"}"#),
            Some(ChromeIpc::BridgeEvent {
                event: "main_button_pressed".into(),
            })
        );
        assert_eq!(
            parse_chrome_ipc(r#"{"t":"bridge_event","event":"evil_event"}"#),
            None
        );
        assert_eq!(
            parse_chrome_ipc(r#"{"t":"webapp","event":"web_app_close","data":"{}"}"#),
            None
        );
        assert_eq!(parse_chrome_ipc(r#"{"t":"overlay","open":true}"#), None);

        assert_eq!(
            parse_overlay_ipc(r#"{"t":"overlay","open":true}"#),
            Some(OverlayIpc::Overlay { open: true })
        );
        assert_eq!(
            parse_overlay_ipc(r#"{"t":"shell","event":{"kind":"menu","id":"reload"}}"#),
            Some(OverlayIpc::Shell {
                event: ShellEvent::Menu {
                    id: "reload".into()
                },
            })
        );
        assert_eq!(
            parse_overlay_ipc(r#"{"t":"layout","top":0,"bottom":0}"#),
            None
        );
        assert_eq!(
            parse_overlay_ipc(r#"{"t":"webapp","event":"web_app_ready","data":"{}"}"#),
            None
        );
        assert_eq!(
            parse_overlay_ipc(r#"{"t":"bridge_event","event":"main_button_pressed"}"#),
            None
        );
    }

    #[test]
    fn shell_commands_are_passed_as_json_literals() {
        let script = shell_command_script(&HostCommand::SetTitle {
            title: "a\u{2028}b</script>".into(),
        });
        assert!(script.starts_with("window.__quillShell && window.__quillShell.command({"));
        assert!(script.contains(r#""kind":"set_title""#));
        assert!(!script.contains('\u{2028}'));
    }

    #[test]
    fn queued_commands_survive_initial_shell_navigation() {
        let mut queue = ShellQueue::Booting(Vec::new());
        let cmd = shell_command_script(&HostCommand::SetTitle {
            title: "Bot".into(),
        });
        assert!(queue.push_or_run(cmd.clone()).is_none());
        queue.on_navigated();
        assert_eq!(queue.on_ready(), vec![cmd]);
        assert!(matches!(queue, ShellQueue::Ready));
    }

    #[test]
    fn shell_navigation_after_ready_reboots_the_queue() {
        let mut queue = ShellQueue::Ready;
        let live = shell_command_script(&HostCommand::SetTitle {
            title: "Live".into(),
        });
        assert_eq!(queue.push_or_run(live.clone()), Some(live));

        queue.on_navigated();
        let after_reload = shell_command_script(&HostCommand::SetTitle {
            title: "Reloaded".into(),
        });
        assert!(queue.push_or_run(after_reload.clone()).is_none());
        assert_eq!(queue.on_ready(), vec![after_reload]);
    }

    #[test]
    fn bot_stage_reveals_on_ready_or_deadline_and_recovers_from_failure() {
        let t0 = Instant::now();
        let mut stage = BotStage::Unloaded;
        stage.start_load("https://bot.example/".into(), t0);
        assert!(stage.queue_or_run_emit("emit1".into()).is_none());

        let flushed = stage.on_web_app_ready().unwrap();
        assert_eq!(flushed, vec!["emit1"]);
        assert!(stage.is_visible());
        assert!(
            stage
                .on_load_finished(t0 + Duration::from_millis(100))
                .is_none()
        );
        assert!(stage.is_visible());

        let target = stage.start_reload(t0 + Duration::from_secs(1)).unwrap();
        assert_eq!(
            target,
            ReloadTarget::ReloadOrLoad("https://bot.example/".into())
        );
        assert!(!stage.is_visible());
        assert!(stage.queue_or_run_emit("emit2".into()).is_none());
        let flushed = stage.on_load_finished(t0 + Duration::from_secs(2)).unwrap();
        assert_eq!(flushed, vec!["emit2"]);
        assert!(!stage.on_reveal_deadline(t0 + Duration::from_millis(3000)));
        assert!(stage.on_reveal_deadline(t0 + Duration::from_millis(3500)));
        assert!(stage.is_visible());

        stage.start_load("https://127.0.0.1:1/".into(), t0 + Duration::from_secs(4));
        assert!(
            stage
                .on_load_finished(t0 + Duration::from_secs(4))
                .is_some()
        );
        assert!(stage.on_load_failed());
        assert!(!stage.is_visible());
        assert!(!stage.on_reveal_deadline(t0 + Duration::from_secs(10)));

        stage.start_load("https://127.0.0.1:1/".into(), t0 + Duration::from_secs(5));
        assert!(stage.on_load_failed());
        assert!(
            stage
                .on_load_finished(t0 + Duration::from_secs(5))
                .is_none()
        );
        assert!(!stage.is_visible());

        let retry = stage.start_reload(t0 + Duration::from_secs(6)).unwrap();
        assert_eq!(retry, ReloadTarget::LoadUrl("https://127.0.0.1:1/".into()));
    }

    #[test]
    fn bot_stage_load_timeout_transitions_to_failed() {
        let t0 = Instant::now();
        let mut stage = BotStage::Unloaded;
        stage.start_load("https://slow.example/".into(), t0);
        assert!(!stage.on_load_timeout(t0 + Duration::from_secs(10)));
        assert!(stage.on_load_timeout(t0 + BOT_LOAD_TIMEOUT));
        assert!(matches!(stage, BotStage::Failed { .. }));
    }

    #[test]
    fn capture_stage_schedules_once_and_fires_on_deadline() {
        let t0 = Instant::now();
        let mut cap = CaptureStage::from_option(Some(&PathBuf::from("/tmp/out.png")));
        cap.schedule_after(t0, CAPTURE_READY_DELAY);
        assert!(!cap.take_due(t0 + Duration::from_secs(1)));
        assert!(cap.take_due(t0 + CAPTURE_READY_DELAY));
        assert!(!cap.take_due(t0 + Duration::from_secs(5)));
    }
}
