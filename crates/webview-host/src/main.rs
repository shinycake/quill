//! `quill-webview`: the window a Telegram mini app runs in.
//!
//! Quill (GPUI) has no web view and, on Linux, no GTK main loop, so the
//! system web view lives here, in a helper process Quill starts per mini
//! app. The two talk over this process's stdin (commands) and stdout
//! (events), one JSON line each (`quill-webview-protocol`).
//!
//! The window layers three isolated web views:
//! - `chrome` (base, full window): trusted HTML shell ([`shell::INDEX_URL`])
//!   drawing the header, loading/error stage, bottom buttons, and toast;
//! - `bot` (middle, inset between header and footer): loads the bot's URL as
//!   its own top-level document so `CSP: frame-ancestors` and
//!   `X-Frame-Options` never block rendering, with [`bot_bridge`] relaying
//!   only untrusted `TelegramWebviewProxy` events;
//! - `overlay` (top, full window, transparent): trusted shell overlay
//!   ([`shell::OVERLAY_URL`]) drawing menus and popups, hidden except while
//!   one is open.
//!
//! What this process refuses on its own:
//! - navigations in `bot` to anything outside `http(s)`, `about:blank`,
//!   `about:srcdoc`, `blob:http`, and `data:` (never `file:`, never the shell
//!   origin); refused URLs go to Quill as `open_external`;
//! - `window.open` (reported as `open_external`, never opened here);
//! - downloads (reported, never saved);
//! - every permission request (camera, microphone, location, ...).
//!
//! With `--carrier` the same binary hosts a web proxy's relay page in a
//! hidden window instead (`carrier` module).
//!
//! Exit: when Quill closes its end of the pipe, when Quill sends `close`,
//! or when a web view cannot be created (an `error` event explains).

// A GUI program on Windows: started from Quill (which has no console) a
// console program would get a console window of its own. Quill still
// pipes stdin and stdout to it.
#![cfg_attr(windows, windows_subsystem = "windows")]

use bot_bridge::{
    BotBridgeMessage, init_script, parse_bot_ipc, receive_event_script, safe_area_json,
    theme_params_json, viewport_json,
};
use layout::{LoadHookGuard, PlatformContainers, WindowLayout, install_bot_load_error_hook};
use quill_webview_protocol::{HelperEvent, HostCommand, ShellEvent, ThemeColors, decode, encode};
use stage::{
    BotStage, CAPTURE_ERROR_DELAY, CAPTURE_FINISHED_DELAY, CAPTURE_READY_DELAY, CaptureStage,
    ChromeInternalKind, ChromeIpc, OverlayInternalKind, OverlayIpc, OverlayStage, ReloadTarget,
    ShellQueue, bot_navigation_allowed, chrome_navigation_allowed, overlay_navigation_allowed,
    parse_chrome_ipc, parse_overlay_ipc, shell_command_script, shell_load_error_script,
    shell_loading_script, shell_open_menu_script,
};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::http::header::CONTENT_TYPE;
use wry::http::{Request, Response, StatusCode};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, WebContext, WebView, WebViewBuilder,
};

mod bot_bridge;
mod capture;
mod carrier;
mod layout;
mod shell;
mod stage;

/// Telegram Desktop's panel: `botWebViewPanelSize` 384x694 plus its 56 px
/// header.
const WINDOW_WIDTH: f64 = 384.0;
const WINDOW_HEIGHT: f64 = 694.0 + 56.0;
const MIN_WIDTH: f64 = 320.0;
const MIN_HEIGHT: f64 = 420.0;

/// Command-line options. All optional; Quill passes them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    /// Where the bot web view keeps cookies and storage for this bot.
    data_dir: Option<PathBuf>,
    /// Initial window title.
    title: String,
    /// Write a PNG of the window once the page has loaded (macOS; demos).
    capture: Option<PathBuf>,
    /// 32 hex characters naming the WebKit data store (macOS, where a
    /// directory cannot be given); storage stays per bot and account.
    data_id: Option<[u8; 16]>,
}

/// 32 hex characters as 16 bytes.
fn parse_data_id(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(id)
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Options {
    let mut options = Options {
        title: "Mini App".to_string(),
        ..Options::default()
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => options.data_dir = args.next().map(PathBuf::from),
            "--capture" => options.capture = args.next().map(PathBuf::from),
            "--data-id" => options.data_id = args.next().as_deref().and_then(parse_data_id),
            "--title" => {
                if let Some(title) = args.next() {
                    options.title = title;
                }
            }
            _ => {}
        }
    }
    options
}

/// `QUILL_WEBVIEW_DEBUG=1` prints what the web view does to stderr.
fn debug(message: impl FnOnce() -> String) {
    if std::env::var_os("QUILL_WEBVIEW_DEBUG").is_some() {
        eprintln!("quill-webview: {}", message());
    }
}

/// Stdout, shared by the event loop and the web view callbacks.
#[derive(Clone)]
struct Output(Arc<Mutex<std::io::Stdout>>);

impl Output {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(std::io::stdout())))
    }

    fn send(&self, event: HelperEvent) {
        if let Ok(mut out) = self.0.lock() {
            let _ = out.write_all(encode(&event).as_bytes());
            let _ = out.flush();
        }
    }
}

/// What wakes the event loop.
#[derive(Debug)]
enum Message {
    Command(Box<HostCommand>),
    ChromeReady,
    ChromeNavigated,
    ChromeLayout { top: i32, bottom: i32 },
    ChromeInternal(ChromeInternalKind),
    OverlayReady,
    OverlayNavigated,
    OverlayVisibility(bool),
    BridgeEvent(String),
    BotBridge(BotBridgeMessage),
    BotLoadStarted(String),
    BotLoadFinished,
    BotLoadFailed(String),
}

fn serve_shell(request: Request<Vec<u8>>) -> Response<std::borrow::Cow<'static, [u8]>> {
    let path = request.uri().path().trim_start_matches('/');
    debug(|| format!("serve {}", request.uri()));
    match shell::asset(path) {
        Some((mime, body)) => Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, mime)
            .header("Cache-Control", "no-store")
            .body(std::borrow::Cow::Borrowed(body.as_bytes()))
            .unwrap_or_else(|_| Response::new(std::borrow::Cow::Borrowed(&[]))),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(std::borrow::Cow::Borrowed(&b""[..]))
            .unwrap_or_else(|_| Response::new(std::borrow::Cow::Borrowed(&[]))),
    }
}

/// Read commands from stdin until it closes, then ask the loop to exit.
fn read_commands(proxy: EventLoopProxy<Message>) {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(command) = decode::<HostCommand>(&line)
            && proxy
                .send_event(Message::Command(Box::new(command)))
                .is_err()
        {
            return;
        }
    }
    let _ = proxy.send_event(Message::Command(Box::new(HostCommand::Close)));
}

fn send_to_shell(view: &WebView, queue: &mut ShellQueue, script: String) {
    if let Some(script) = queue.push_or_run(script) {
        let _ = view.evaluate_script(&script);
    }
}

fn shell_base_builder<'a>(
    layout: &WindowLayout,
    url: &str,
    transparent: bool,
    visible: bool,
    #[cfg(windows)] chrome_context: &'a mut WebContext,
) -> WebViewBuilder<'a> {
    #[cfg(windows)]
    let builder = WebViewBuilder::new_with_web_context(chrome_context);
    #[cfg(not(windows))]
    let builder = WebViewBuilder::new();
    let builder = builder
        .with_incognito(true)
        .with_transparent(transparent)
        .with_visible(visible)
        .with_bounds(layout.full_rect())
        .with_custom_protocol(shell::SCHEME.to_string(), |_, request| serve_shell(request))
        .with_url(url)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_back_forward_navigation_gestures(false)
        .with_general_autofill_enabled(false);
    #[cfg(target_os = "windows")]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_https_scheme(true)
    };
    builder
}

fn build_chrome_webview(
    window: &Window,
    containers: &PlatformContainers,
    layout: &WindowLayout,
    proxy: EventLoopProxy<Message>,
    out: Output,
    #[cfg(windows)] chrome_context: &mut WebContext,
) -> wry::Result<WebView> {
    let ipc_proxy = proxy.clone();
    let ipc_out = out;
    let nav_proxy = proxy;
    let builder = shell_base_builder(
        layout,
        shell::INDEX_URL,
        false,
        true,
        #[cfg(windows)]
        chrome_context,
    )
    .with_ipc_handler(move |request| {
        debug(|| format!("chrome ipc {}", request.body()));
        let Some(msg) = parse_chrome_ipc(request.body()) else {
            return;
        };
        match msg {
            ChromeIpc::ShellReady => {
                let _ = ipc_proxy.send_event(Message::ChromeReady);
            }
            ChromeIpc::Layout { top, bottom } => {
                let _ = ipc_proxy.send_event(Message::ChromeLayout { top, bottom });
            }
            ChromeIpc::ShellInternal { kind } => {
                let _ = ipc_proxy.send_event(Message::ChromeInternal(kind));
            }
            ChromeIpc::BridgeEvent { event } => {
                let _ = ipc_proxy.send_event(Message::BridgeEvent(event));
            }
            ChromeIpc::Shell { event } => {
                ipc_out.send(HelperEvent::Shell { event });
            }
        }
    })
    .with_navigation_handler(move |url| {
        let allowed = chrome_navigation_allowed(&url);
        if allowed {
            let _ = nav_proxy.send_event(Message::ChromeNavigated);
        }
        allowed
    });
    containers.build_chrome(window, builder)
}

fn build_overlay_webview(
    window: &Window,
    containers: &PlatformContainers,
    layout: &WindowLayout,
    proxy: EventLoopProxy<Message>,
    out: Output,
    #[cfg(windows)] chrome_context: &mut WebContext,
) -> wry::Result<WebView> {
    let ipc_proxy = proxy.clone();
    let ipc_out = out;
    let nav_proxy = proxy;
    let builder = shell_base_builder(
        layout,
        shell::OVERLAY_URL,
        true,
        false,
        #[cfg(windows)]
        chrome_context,
    )
    .with_ipc_handler(move |request| {
        debug(|| format!("overlay ipc {}", request.body()));
        let Some(msg) = parse_overlay_ipc(request.body()) else {
            return;
        };
        match msg {
            OverlayIpc::ShellReady => {
                let _ = ipc_proxy.send_event(Message::OverlayReady);
            }
            OverlayIpc::Overlay { open } => {
                let _ = ipc_proxy.send_event(Message::OverlayVisibility(open));
            }
            OverlayIpc::ShellInternal {
                kind: OverlayInternalKind::Reload,
            } => {
                let _ = ipc_proxy.send_event(Message::ChromeInternal(ChromeInternalKind::Reload));
            }
            OverlayIpc::BridgeEvent { event } => {
                let _ = ipc_proxy.send_event(Message::BridgeEvent(event));
            }
            OverlayIpc::Shell { event } => {
                ipc_out.send(HelperEvent::Shell { event });
            }
        }
    })
    .with_navigation_handler(move |url| {
        let allowed = overlay_navigation_allowed(&url);
        if allowed {
            let _ = nav_proxy.send_event(Message::OverlayNavigated);
        }
        allowed
    });
    containers.build_overlay(window, builder)
}

fn build_bot_webview(
    window: &Window,
    containers: &PlatformContainers,
    layout: &WindowLayout,
    options: &Options,
    bot_context: &mut WebContext,
    proxy: EventLoopProxy<Message>,
    out: Output,
) -> wry::Result<WebView> {
    let ipc_proxy = proxy.clone();
    let load_proxy = proxy;
    let nav_out = out.clone();
    let win_out = out.clone();
    let dl_out = out;
    let builder = WebViewBuilder::new_with_web_context(bot_context)
        .with_visible(false)
        .with_bounds(layout.bot_rect())
        .with_initialization_script(init_script())
        .with_ipc_handler(move |request| {
            debug(|| format!("bot ipc {}", request.body()));
            if let Some(msg) = parse_bot_ipc(request.body()) {
                let _ = ipc_proxy.send_event(Message::BotBridge(msg));
            }
        })
        .with_on_page_load_handler(move |event, url| {
            let msg = match event {
                PageLoadEvent::Started => Message::BotLoadStarted(url),
                PageLoadEvent::Finished => Message::BotLoadFinished,
            };
            let _ = load_proxy.send_event(msg);
        })
        .with_navigation_handler(move |url| {
            debug(|| format!("bot navigate {url}"));
            if bot_navigation_allowed(&url) {
                true
            } else {
                nav_out.send(HelperEvent::OpenExternal { url });
                false
            }
        })
        .with_new_window_req_handler(move |url, _| {
            win_out.send(HelperEvent::OpenExternal { url });
            NewWindowResponse::Deny
        })
        .with_download_started_handler(move |url, _| {
            dl_out.send(HelperEvent::OpenExternal { url });
            false
        })
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_back_forward_navigation_gestures(false)
        .with_general_autofill_enabled(false);
    #[cfg(target_os = "macos")]
    let builder = match options.data_id {
        // WKWebView keeps cookies and storage per data-store identifier
        // (macOS 14+); the directory alone would land in the default store.
        Some(id) => {
            use wry::WebViewBuilderExtDarwin;
            builder.with_data_store_identifier(id)
        }
        None => builder,
    };
    #[cfg(not(target_os = "macos"))]
    let _ = options;
    containers.build_bot(window, builder)
}

fn reload_bot(bot: &WebView, target: &ReloadTarget) {
    match target {
        ReloadTarget::LoadUrl(url) => {
            let _ = bot.load_url(url);
        }
        ReloadTarget::ReloadOrLoad(url) => {
            let current = bot.url().unwrap_or_default();
            let needs_load_url = current.is_empty()
                || current == "about:blank"
                || current.starts_with("chrome-error://");
            if needs_load_url || bot.reload().is_err() {
                let _ = bot.load_url(url);
            }
        }
    }
}

struct AppState {
    window: Window,
    containers: PlatformContainers,
    layout: WindowLayout,
    chrome: WebView,
    bot: WebView,
    overlay: WebView,
    chrome_queue: ShellQueue,
    overlay_queue: ShellQueue,
    bot_stage: BotStage,
    overlay_stage: OverlayStage,
    capture_stage: CaptureStage,
    capture_path: Option<PathBuf>,
    current_theme: Option<ThemeColors>,
    out: Output,
}

impl AppState {
    fn sync_bounds(&self) {
        let full = self.layout.full_rect();
        let _ = self.chrome.set_bounds(full);
        let _ = self.overlay.set_bounds(full);
        let _ = self.bot.set_bounds(self.layout.bot_rect());
    }

    fn send_viewport_if_live(&self) {
        if self.bot_stage.accepts_live_events() {
            let (w, h) = self.layout.bot_viewport();
            let _ = self.bot.evaluate_script(&receive_event_script(
                "viewport_changed",
                &viewport_json(w, h),
            ));
        }
    }

    fn reveal_bot(&mut self) {
        self.containers
            .set_bot_visible(&self.bot, true, self.layout.bot_rect());
        send_to_shell(
            &self.chrome,
            &mut self.chrome_queue,
            shell_loading_script(false),
        );
        if self.overlay_stage == OverlayStage::Hidden {
            let _ = self.bot.focus();
        }
    }

    fn fail_bot(&mut self, message: &str, now: Instant) {
        if self.bot_stage.on_load_failed() {
            self.containers
                .set_bot_visible(&self.bot, false, self.layout.bot_rect());
            send_to_shell(
                &self.chrome,
                &mut self.chrome_queue,
                shell_load_error_script(message),
            );
            self.capture_stage.schedule_after(now, CAPTURE_ERROR_DELAY);
        }
    }

    fn trigger_reload(&mut self, now: Instant) {
        let Some(target) = self.bot_stage.start_reload(now) else {
            return;
        };
        let reload_js = shell_command_script(&HostCommand::Reload);
        send_to_shell(&self.chrome, &mut self.chrome_queue, reload_js.clone());
        send_to_shell(&self.overlay, &mut self.overlay_queue, reload_js);
        self.containers
            .set_bot_visible(&self.bot, false, self.layout.bot_rect());
        reload_bot(&self.bot, &target);
    }

    fn handle_command(&mut self, command: HostCommand, now: Instant) {
        match &command {
            HostCommand::Load {
                url, title, theme, ..
            } => {
                self.window.set_title(title);
                self.current_theme = Some(theme.clone());
                let js = shell_command_script(&command);
                send_to_shell(&self.chrome, &mut self.chrome_queue, js.clone());
                send_to_shell(&self.overlay, &mut self.overlay_queue, js);
                self.containers
                    .set_bot_visible(&self.bot, false, self.layout.bot_rect());
                let url = url.clone();
                self.bot_stage.start_load(url.clone(), now);
                if let Err(err) = self.bot.load_url(&url) {
                    self.fail_bot(&err.to_string(), now);
                }
            }
            HostCommand::SetTitle { title } => {
                self.window.set_title(title);
                send_to_shell(
                    &self.chrome,
                    &mut self.chrome_queue,
                    shell_command_script(&command),
                );
            }
            HostCommand::SetTheme { theme } => {
                self.current_theme = Some(theme.clone());
                let js = shell_command_script(&command);
                send_to_shell(&self.chrome, &mut self.chrome_queue, js.clone());
                send_to_shell(&self.overlay, &mut self.overlay_queue, js);
                let theme_js = receive_event_script("theme_changed", &theme_params_json(theme));
                if let Some(script) = self.bot_stage.queue_or_run_emit(theme_js) {
                    let _ = self.bot.evaluate_script(&script);
                }
            }
            HostCommand::SetMenu { .. } | HostCommand::ShowPopup { .. } => {
                send_to_shell(
                    &self.overlay,
                    &mut self.overlay_queue,
                    shell_command_script(&command),
                );
            }
            HostCommand::MainButton { .. }
            | HostCommand::SecondaryButton { .. }
            | HostCommand::BackButton { .. }
            | HostCommand::Toast { .. } => {
                send_to_shell(
                    &self.chrome,
                    &mut self.chrome_queue,
                    shell_command_script(&command),
                );
            }
            HostCommand::HeaderColor { .. }
            | HostCommand::BackgroundColor { .. }
            | HostCommand::BottomBarColor { .. } => {
                let js = shell_command_script(&command);
                send_to_shell(&self.chrome, &mut self.chrome_queue, js.clone());
                send_to_shell(&self.overlay, &mut self.overlay_queue, js);
            }
            HostCommand::Emit { event, data } => {
                let script = receive_event_script(event, &data.to_string());
                if let Some(script) = self.bot_stage.queue_or_run_emit(script) {
                    let _ = self.bot.evaluate_script(&script);
                }
            }
            HostCommand::Reload => self.trigger_reload(now),
            HostCommand::ClosingConfirmation { .. } | HostCommand::Close => {}
        }
    }

    fn handle_bot_bridge(&mut self, msg: BotBridgeMessage, now: Instant) {
        match msg {
            BotBridgeMessage::IframeReady => {}
            BotBridgeMessage::RequestViewport | BotBridgeMessage::Expand => {
                let (w, h) = self.layout.bot_viewport();
                let _ = self.bot.evaluate_script(&receive_event_script(
                    "viewport_changed",
                    &viewport_json(w, h),
                ));
            }
            BotBridgeMessage::RequestSafeArea => {
                let _ = self
                    .bot
                    .evaluate_script(&receive_event_script("safe_area_changed", safe_area_json()));
            }
            BotBridgeMessage::RequestContentSafeArea => {
                let _ = self.bot.evaluate_script(&receive_event_script(
                    "content_safe_area_changed",
                    safe_area_json(),
                ));
            }
            BotBridgeMessage::RequestTheme => {
                if let Some(theme) = &self.current_theme {
                    let _ = self.bot.evaluate_script(&receive_event_script(
                        "theme_changed",
                        &theme_params_json(theme),
                    ));
                }
            }
            BotBridgeMessage::WebAppReady(event) => {
                if let Some(queued) = self.bot_stage.on_web_app_ready() {
                    for script in queued {
                        let _ = self.bot.evaluate_script(&script);
                    }
                    self.reveal_bot();
                    self.capture_stage.schedule_after(now, CAPTURE_READY_DELAY);
                }
                self.out.send(event);
            }
            BotBridgeMessage::Forward(event) => {
                self.out.send(event);
            }
        }
    }

    fn check_deadlines(&mut self, now: Instant) {
        if self.bot_stage.on_reveal_deadline(now) {
            self.reveal_bot();
        }
        if self.bot_stage.on_load_timeout(now) {
            self.containers
                .set_bot_visible(&self.bot, false, self.layout.bot_rect());
            send_to_shell(
                &self.chrome,
                &mut self.chrome_queue,
                shell_load_error_script("Timed out waiting for page to load"),
            );
            self.capture_stage.schedule_after(now, CAPTURE_ERROR_DELAY);
        }
        if self.capture_stage.take_due(now)
            && let Some(path) = self.capture_path.clone()
        {
            let capture_out = self.out.clone();
            capture::capture(
                &[&self.chrome, &self.bot, &self.overlay],
                path.clone(),
                move |ok| {
                    debug(|| format!("capture {} -> {ok}", path.display()));
                    if !ok {
                        capture_out.send(HelperEvent::Error {
                            message: "capture failed".into(),
                        });
                    }
                },
            );
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        match (self.bot_stage.deadline(), self.capture_stage.deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

struct RuntimeHandles {
    state: AppState,
    bot_context: WebContext,
    #[cfg(windows)]
    chrome_context: WebContext,
    hook_guard: LoadHookGuard,
}

fn build_runtime(
    event_loop: &EventLoop<Message>,
    options: Options,
    out: Output,
) -> Result<RuntimeHandles, String> {
    let window = WindowBuilder::new()
        .with_title(&options.title)
        .with_inner_size(LogicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT))
        .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT))
        .build(event_loop)
        .map_err(|error| format!("window: {error}"))?;

    let containers = PlatformContainers::new(&window).map_err(|e| format!("web view: {e}"))?;
    let layout = WindowLayout::from_window(&window, WINDOW_WIDTH, WINDOW_HEIGHT);

    #[cfg(windows)]
    let mut chrome_context = WebContext::new(
        options
            .data_dir
            .as_ref()
            .and_then(|d| d.parent())
            .map(|p| p.join("chrome")),
    );
    let mut bot_context = WebContext::new(options.data_dir.clone());

    let chrome = build_chrome_webview(
        &window,
        &containers,
        &layout,
        event_loop.create_proxy(),
        out.clone(),
        #[cfg(windows)]
        &mut chrome_context,
    )
    .map_err(|e| format!("web view: {e}"))?;

    let bot = build_bot_webview(
        &window,
        &containers,
        &layout,
        &options,
        &mut bot_context,
        event_loop.create_proxy(),
        out.clone(),
    )
    .map_err(|e| format!("web view: {e}"))?;

    let overlay = build_overlay_webview(
        &window,
        &containers,
        &layout,
        event_loop.create_proxy(),
        out.clone(),
        #[cfg(windows)]
        &mut chrome_context,
    )
    .map_err(|e| format!("web view: {e}"))?;

    let fail_proxy = event_loop.create_proxy();
    let hook_guard = install_bot_load_error_hook(
        &bot,
        Arc::new(move |message| {
            let _ = fail_proxy.send_event(Message::BotLoadFailed(message));
        }),
    );

    let state = AppState {
        window,
        containers,
        layout,
        chrome,
        bot,
        overlay,
        chrome_queue: ShellQueue::Booting(Vec::new()),
        overlay_queue: ShellQueue::Booting(Vec::new()),
        bot_stage: BotStage::Unloaded,
        overlay_stage: OverlayStage::Hidden,
        capture_stage: CaptureStage::from_option(options.capture.as_ref()),
        capture_path: options.capture,
        current_theme: None,
        out,
    };

    Ok(RuntimeHandles {
        state,
        bot_context,
        #[cfg(windows)]
        chrome_context,
        hook_guard,
    })
}

fn dispatch_event(state: &mut AppState, event: Event<'_, Message>, control_flow: &mut ControlFlow) {
    let now = Instant::now();
    match event {
        Event::NewEvents(StartCause::ResumeTimeReached { .. }) | Event::MainEventsCleared => {
            state.check_deadlines(now);
        }
        Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } => state.out.send(HelperEvent::Shell {
            event: ShellEvent::Close { force: false },
        }),
        Event::WindowEvent {
            event: WindowEvent::Resized(size),
            ..
        } => {
            let logical = size.to_logical::<f64>(state.window.scale_factor());
            if state.layout.set_size(logical.width, logical.height) {
                state.sync_bounds();
                state.send_viewport_if_live();
            }
        }
        Event::WindowEvent {
            event: WindowEvent::ScaleFactorChanged { .. },
            ..
        } => {
            let logical = state
                .window
                .inner_size()
                .to_logical::<f64>(state.window.scale_factor());
            state.layout.set_size(logical.width, logical.height);
            state.sync_bounds();
            state.send_viewport_if_live();
        }
        Event::UserEvent(Message::Command(command)) if matches!(*command, HostCommand::Close) => {
            *control_flow = ControlFlow::Exit;
            return;
        }
        Event::UserEvent(Message::Command(command)) => {
            state.handle_command(*command, now);
        }
        Event::UserEvent(Message::ChromeNavigated) => {
            state.chrome_queue.on_navigated();
        }
        Event::UserEvent(Message::ChromeReady) => {
            for script in state.chrome_queue.on_ready() {
                let _ = state.chrome.evaluate_script(&script);
            }
        }
        Event::UserEvent(Message::ChromeLayout { top, bottom }) => {
            if state.layout.set_chrome_insets(top, bottom) {
                let _ = state.bot.set_bounds(state.layout.bot_rect());
                state.send_viewport_if_live();
            }
        }
        Event::UserEvent(Message::ChromeInternal(kind)) => match kind {
            ChromeInternalKind::OpenMenu => {
                send_to_shell(
                    &state.overlay,
                    &mut state.overlay_queue,
                    shell_open_menu_script(),
                );
            }
            ChromeInternalKind::OpenExternal => {
                if let Some(url) = state.bot_stage.current_url()
                    && bot_navigation_allowed(url)
                {
                    state.out.send(HelperEvent::OpenExternal {
                        url: url.to_string(),
                    });
                }
            }
            ChromeInternalKind::Reload => {
                state.trigger_reload(now);
            }
        },
        Event::UserEvent(Message::OverlayNavigated) => {
            state.overlay_queue.on_navigated();
        }
        Event::UserEvent(Message::OverlayReady) => {
            for script in state.overlay_queue.on_ready() {
                let _ = state.overlay.evaluate_script(&script);
            }
        }
        Event::UserEvent(Message::OverlayVisibility(open)) => {
            state.overlay_stage = if open {
                OverlayStage::Visible
            } else {
                OverlayStage::Hidden
            };
            state
                .containers
                .set_overlay_visible(&state.overlay, open, state.layout.full_rect());
            if open {
                let _ = state.overlay.focus();
            } else if state.bot_stage.is_visible() {
                let _ = state.bot.focus();
            } else {
                let _ = state.chrome.focus();
            }
        }
        Event::UserEvent(Message::BridgeEvent(event_name)) => {
            let script = receive_event_script(&event_name, "{}");
            if let Some(script) = state.bot_stage.queue_or_run_emit(script) {
                let _ = state.bot.evaluate_script(&script);
            }
        }
        Event::UserEvent(Message::BotBridge(msg)) => {
            state.handle_bot_bridge(msg, now);
        }
        Event::UserEvent(Message::BotLoadStarted(url)) => {
            state.bot_stage.on_load_started(url);
        }
        Event::UserEvent(Message::BotLoadFinished) => {
            if let Some(queued) = state.bot_stage.on_load_finished(now) {
                for script in queued {
                    let _ = state.bot.evaluate_script(&script);
                }
                state
                    .capture_stage
                    .schedule_after(now, CAPTURE_FINISHED_DELAY);
            }
        }
        Event::UserEvent(Message::BotLoadFailed(message)) => {
            state.fail_bot(&message, now);
        }
        Event::LoopDestroyed => state.out.send(HelperEvent::Closed),
        _ => {}
    }
    *control_flow = match state.next_deadline() {
        Some(at) => ControlFlow::WaitUntil(at),
        None => ControlFlow::Wait,
    };
}

fn main() -> std::process::ExitCode {
    // `--carrier`: a hidden web view for a web proxy's relay page instead
    // of a mini-app window (`carrier` module).
    if std::env::args().skip(1).any(|arg| arg == "--carrier") {
        carrier::run();
        return std::process::ExitCode::SUCCESS;
    }
    let options = parse_args(std::env::args().skip(1));
    let out = Output::new();

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<Message>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        // No second Dock icon: the window belongs to Quill in spirit.
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
        event_loop.set_activate_ignoring_other_apps(true);
    }

    let mut handles = match build_runtime(&event_loop, options, out.clone()) {
        Ok(handles) => handles,
        Err(message) => {
            out.send(HelperEvent::Error { message });
            return std::process::ExitCode::FAILURE;
        }
    };

    let _ = handles.state.chrome.focus();
    let proxy = event_loop.create_proxy();
    std::thread::spawn(move || read_commands(proxy));
    out.send(HelperEvent::Ready);

    event_loop.run(move |event, _, control_flow| {
        let _keep = (&handles.bot_context, &handles.hook_guard);
        #[cfg(windows)]
        let _keep_chrome = &handles.chrome_context;
        dispatch_event(&mut handles.state, event, control_flow);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_pick_data_dir_and_title() {
        let options = parse_args(
            ["--title", "Weather", "--data-dir", "/tmp/x", "--bogus"]
                .into_iter()
                .map(String::from),
        );
        assert_eq!(options.title, "Weather");
        assert_eq!(options.data_dir, Some(PathBuf::from("/tmp/x")));
        assert_eq!(parse_args(Vec::<String>::new()).title, "Mini App");
    }

    #[test]
    fn data_ids_are_32_hex_characters() {
        assert_eq!(
            parse_data_id("00112233445566778899aabbccddeeff"),
            Some([
                0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
                0xee, 0xff
            ])
        );
        assert_eq!(parse_data_id("abc"), None);
        assert_eq!(parse_data_id("zz112233445566778899aabbccddeeff"), None);
    }

    #[test]
    fn shell_assets_are_served_by_path() {
        let request = Request::builder()
            .uri(format!("{}index.html", shell::ORIGIN))
            .body(Vec::new())
            .unwrap();
        let response = serve_shell(request);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[CONTENT_TYPE], "text/html; charset=utf-8");
        let request = Request::builder()
            .uri(format!("{}nope.txt", shell::ORIGIN))
            .body(Vec::new())
            .unwrap();
        assert_eq!(serve_shell(request).status(), StatusCode::NOT_FOUND);
    }
}
