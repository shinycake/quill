//! Window layout geometry, 3-layer WebView construction across macOS/Windows/Linux,
//! and platform-specific top-level load failure hooks for the bot WebView.

use std::sync::Arc;
use tao::window::Window;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView, WebViewBuilder};

/// Default CSS height of `#header` before `chrome` sends its first `layout` event.
pub const DEFAULT_HEADER_HEIGHT: i32 = 56;

/// Tracks the window's logical dimensions and the chrome header/footer insets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowLayout {
    width: f64,
    height: f64,
    top: i32,
    bottom: i32,
}

impl WindowLayout {
    pub fn from_window(window: &Window, fallback_width: f64, fallback_height: f64) -> Self {
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let (width, height) = if size.width > 0.0 && size.height > 0.0 {
            (size.width, size.height)
        } else {
            (fallback_width, fallback_height)
        };
        Self {
            width,
            height,
            top: DEFAULT_HEADER_HEIGHT,
            bottom: 0,
        }
    }

    pub fn full_rect(&self) -> Rect {
        Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(self.width.max(1.0), self.height.max(1.0)).into(),
        }
    }

    pub fn bot_rect(&self) -> Rect {
        let top = f64::from(self.top.max(0));
        let bottom = f64::from(self.bottom.max(0));
        let bot_height = (self.height - top - bottom).max(1.0);
        Rect {
            position: LogicalPosition::new(0.0, top).into(),
            size: LogicalSize::new(self.width.max(1.0), bot_height).into(),
        }
    }

    pub fn bot_viewport(&self) -> (i32, i32) {
        let w = self.width.round().max(1.0) as i32;
        let h = (self.height - f64::from(self.top.max(0)) - f64::from(self.bottom.max(0)))
            .round()
            .max(0.0) as i32;
        (w, h)
    }

    /// Updates logical window dimensions. Ignores zero-sized (e.g. minimized) events.
    pub fn set_size(&mut self, width: f64, height: f64) -> bool {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return false;
        }
        if (self.width - width).abs() < 0.01 && (self.height - height).abs() < 0.01 {
            return false;
        }
        self.width = width;
        self.height = height;
        true
    }

    /// Updates header (`top`) and footer (`bottom`) insets from `chrome`.
    pub fn set_chrome_insets(&mut self, top: i32, bottom: i32) -> bool {
        let top = top.max(0);
        let bottom = bottom.max(0);
        if self.top == top && self.bottom == bottom {
            return false;
        }
        self.top = top;
        self.bottom = bottom;
        true
    }
}

/// Platform container widgets (Linux GTK) + Z-ordered WebView builder helpers.
pub struct PlatformContainers {
    #[cfg(target_os = "linux")]
    bot_fixed: gtk::Fixed,
    #[cfg(target_os = "linux")]
    overlay_fixed: gtk::Fixed,
}

impl PlatformContainers {
    pub fn new(window: &Window) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;

            let Some(vbox) = window.default_vbox() else {
                return Err("window has no default GTK box".into());
            };
            let gtk_overlay = gtk::Overlay::new();
            let bot_fixed = gtk::Fixed::new();
            let overlay_fixed = gtk::Fixed::new();

            gtk_overlay.add_overlay(&bot_fixed);
            gtk_overlay.add_overlay(&overlay_fixed);
            vbox.pack_start(&gtk_overlay, true, true, 0);

            // Show the layout containers before building hidden child WebViews;
            // never call `show_all()` on `gtk_overlay` afterward.
            bot_fixed.set_visible(false);
            overlay_fixed.set_visible(false);
            gtk_overlay.show();

            Ok(Self {
                bot_fixed,
                overlay_fixed,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = window;
            Ok(Self {})
        }
    }

    #[cfg(target_os = "linux")]
    pub fn build_chrome(
        &self,
        window: &Window,
        builder: WebViewBuilder<'_>,
    ) -> wry::Result<WebView> {
        use gtk::prelude::*;
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;

        let Some(vbox) = window.default_vbox() else {
            return builder.build(window);
        };
        let Some(gtk_overlay) = vbox
            .children()
            .into_iter()
            .find_map(|w| w.downcast::<gtk::Overlay>().ok())
        else {
            return builder.build_gtk(vbox);
        };
        builder.build_gtk(&gtk_overlay)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn build_chrome(
        &self,
        window: &Window,
        builder: WebViewBuilder<'_>,
    ) -> wry::Result<WebView> {
        builder.build_as_child(window)
    }

    #[cfg(target_os = "linux")]
    pub fn build_bot(&self, _window: &Window, builder: WebViewBuilder<'_>) -> wry::Result<WebView> {
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(&self.bot_fixed)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn build_bot(&self, window: &Window, builder: WebViewBuilder<'_>) -> wry::Result<WebView> {
        builder.build_as_child(window)
    }

    #[cfg(target_os = "linux")]
    pub fn build_overlay(
        &self,
        _window: &Window,
        builder: WebViewBuilder<'_>,
    ) -> wry::Result<WebView> {
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(&self.overlay_fixed)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn build_overlay(
        &self,
        window: &Window,
        builder: WebViewBuilder<'_>,
    ) -> wry::Result<WebView> {
        builder.build_as_child(window)
    }

    pub fn set_bot_visible(&self, bot: &WebView, visible: bool, rect: Rect) {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            self.bot_fixed.set_visible(visible);
        }
        let _ = bot.set_bounds(rect);
        let _ = bot.set_visible(visible);
        #[cfg(target_os = "linux")]
        if visible {
            let _ = bot.set_bounds(rect);
        }
    }

    pub fn set_overlay_visible(&self, overlay: &WebView, visible: bool, rect: Rect) {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            self.overlay_fixed.set_visible(visible);
        }
        let _ = overlay.set_bounds(rect);
        let _ = overlay.set_visible(visible);
    }
}

/// Keeps platform load-failure hook objects alive for the lifetime of `bot`.
pub struct LoadHookGuard {
    #[cfg(target_os = "macos")]
    _delegate: objc2::rc::Retained<macos_hook::BotNavigationDelegate>,
}

/// Hooks native top-level load failure events that `wry`'s `on_page_load_handler`
/// omits or flattens, invoking `on_fail(message)` when a real load failure occurs.
pub fn install_bot_load_error_hook(
    bot: &WebView,
    on_fail: Arc<dyn Fn(String) + Send + Sync>,
) -> LoadHookGuard {
    #[cfg(target_os = "macos")]
    {
        LoadHookGuard {
            _delegate: macos_hook::install(bot, on_fail),
        }
    }
    #[cfg(target_os = "linux")]
    {
        linux_hook::install(bot, on_fail);
        LoadHookGuard {}
    }
    #[cfg(windows)]
    {
        windows_hook::install(bot, on_fail);
        LoadHookGuard {}
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (bot, on_fail);
        LoadHookGuard {}
    }
}

#[cfg(target_os = "macos")]
mod macos_hook {
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{DeclaredClass, MainThreadOnly, define_class, msg_send};
    use objc2_foundation::{MainThreadMarker, NSError, NSObject, NSObjectProtocol};
    use objc2_web_kit::{
        WKDownload, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
        WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy, WKWebView,
    };
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;
    use wry::WebViewExtMacOS;

    pub(super) struct BotNavigationDelegateIvars {
        inner: Option<Retained<ProtocolObject<dyn WKNavigationDelegate>>>,
        on_fail: Arc<dyn Fn(String) + Send + Sync>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = BotNavigationDelegateIvars]
        pub(super) struct BotNavigationDelegate;

        unsafe impl NSObjectProtocol for BotNavigationDelegate {}

        unsafe impl WKNavigationDelegate for BotNavigationDelegate {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            unsafe fn decide_action(
                &self,
                web_view: &WKWebView,
                navigation_action: &WKNavigationAction,
                decision_handler: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
            ) {
                let res = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(inner) = &self.ivars().inner {
                        // SAFETY: forwarding the exact WKNavigationDelegate call to wry's delegate.
                        unsafe {
                            inner.webView_decidePolicyForNavigationAction_decisionHandler(
                                web_view,
                                navigation_action,
                                decision_handler,
                            );
                        }
                    } else {
                        decision_handler.call((WKNavigationActionPolicy::Allow,));
                    }
                }));
                if res.is_err() {
                    decision_handler.call((WKNavigationActionPolicy::Cancel,));
                }
            }

            #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
            unsafe fn decide_response(
                &self,
                web_view: &WKWebView,
                navigation_response: &WKNavigationResponse,
                decision_handler: &block2::DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
            ) {
                let res = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(inner) = &self.ivars().inner {
                        // SAFETY: forwarding the exact WKNavigationDelegate call to wry's delegate.
                        unsafe {
                            inner.webView_decidePolicyForNavigationResponse_decisionHandler(
                                web_view,
                                navigation_response,
                                decision_handler,
                            );
                        }
                    } else {
                        decision_handler.call((WKNavigationResponsePolicy::Allow,));
                    }
                }));
                if res.is_err() {
                    decision_handler.call((WKNavigationResponsePolicy::Cancel,));
                }
            }

            #[unsafe(method(webView:didCommitNavigation:))]
            unsafe fn did_commit(&self, web_view: &WKWebView, navigation: Option<&WKNavigation>) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(inner) = &self.ivars().inner {
                        // SAFETY: forwarding the exact WKNavigationDelegate call to wry's delegate.
                        unsafe { inner.webView_didCommitNavigation(web_view, navigation) };
                    }
                }));
            }

            #[unsafe(method(webView:didFinishNavigation:))]
            unsafe fn did_finish(&self, web_view: &WKWebView, navigation: Option<&WKNavigation>) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(inner) = &self.ivars().inner {
                        // SAFETY: forwarding the exact WKNavigationDelegate call to wry's delegate.
                        unsafe { inner.webView_didFinishNavigation(web_view, navigation) };
                    }
                }));
            }

            #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
            unsafe fn action_download(
                &self,
                web_view: &WKWebView,
                navigation_action: &WKNavigationAction,
                download: &WKDownload,
            ) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(inner) = &self.ivars().inner {
                        // SAFETY: forwarding the exact WKNavigationDelegate call to wry's delegate.
                        unsafe {
                            inner.webView_navigationAction_didBecomeDownload(
                                web_view,
                                navigation_action,
                                download,
                            );
                        }
                    }
                }));
            }

            #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
            unsafe fn response_download(
                &self,
                web_view: &WKWebView,
                navigation_response: &WKNavigationResponse,
                download: &WKDownload,
            ) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(inner) = &self.ivars().inner {
                        // SAFETY: forwarding the exact WKNavigationDelegate call to wry's delegate.
                        unsafe {
                            inner.webView_navigationResponse_didBecomeDownload(
                                web_view,
                                navigation_response,
                                download,
                            );
                        }
                    }
                }));
            }

            #[unsafe(method(webViewWebContentProcessDidTerminate:))]
            unsafe fn process_terminated(&self, web_view: &WKWebView) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(inner) = &self.ivars().inner {
                        // SAFETY: forwarding the exact WKNavigationDelegate call to wry's delegate.
                        unsafe { inner.webViewWebContentProcessDidTerminate(web_view) };
                    }
                    (self.ivars().on_fail)("Page renderer terminated".to_string());
                }));
            }

            #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
            unsafe fn did_fail_provisional(
                &self,
                _web_view: &WKWebView,
                _navigation: Option<&WKNavigation>,
                error: &NSError,
            ) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if !is_ignored_error(error) {
                        (self.ivars().on_fail)(error.localizedDescription().to_string());
                    }
                }));
            }

            #[unsafe(method(webView:didFailNavigation:withError:))]
            unsafe fn did_fail_nav(
                &self,
                _web_view: &WKWebView,
                _navigation: Option<&WKNavigation>,
                error: &NSError,
            ) {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    if !is_ignored_error(error) {
                        (self.ivars().on_fail)(error.localizedDescription().to_string());
                    }
                }));
            }
        }
    );

    fn is_ignored_error(error: &NSError) -> bool {
        let domain = error.domain().to_string();
        let code = error.code();
        // NSURLErrorCancelled (-999) or WebKitErrorFrameLoadInterruptedByPolicyChange (102).
        (domain == "NSURLErrorDomain" && code == -999)
            || (domain == "WebKitErrorDomain" && code == 102)
    }

    pub(super) fn install(
        bot: &wry::WebView,
        on_fail: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Retained<BotNavigationDelegate> {
        let mtm = MainThreadMarker::new().unwrap_or_else(|| {
            // SAFETY: wry WebView creation and main loop always run on the main thread.
            unsafe { MainThreadMarker::new_unchecked() }
        });
        let wk = bot.webview();
        // SAFETY: reading and wrapping the existing WKNavigationDelegate on main thread.
        let inner = unsafe { wk.navigationDelegate() };
        let delegate = mtm
            .alloc::<BotNavigationDelegate>()
            .set_ivars(BotNavigationDelegateIvars { inner, on_fail });
        // SAFETY: initializing NSObject subclass allocated with `mtm`.
        let delegate: Retained<BotNavigationDelegate> = unsafe { msg_send![super(delegate), init] };
        let proto = ProtocolObject::from_ref(&*delegate);
        // SAFETY: `delegate` is returned to the caller and kept alive as `LoadHookGuard`.
        unsafe { wk.setNavigationDelegate(Some(proto)) };
        delegate
    }
}

#[cfg(target_os = "linux")]
mod linux_hook {
    use std::sync::Arc;
    use webkit2gtk::{NetworkError, PolicyError, WebViewExt};
    use wry::WebViewExtUnix;

    pub(super) fn install(bot: &wry::WebView, on_fail: Arc<dyn Fn(String) + Send + Sync>) {
        let view = bot.webview();
        view.connect_load_failed(move |_, _, _, error| {
            if error.matches(NetworkError::Cancelled)
                || error.matches(PolicyError::FrameLoadInterruptedByPolicyChange)
            {
                return false;
            }
            on_fail(error.message().to_string());
            true
        });
    }
}

#[cfg(windows)]
mod windows_hook {
    use std::sync::Arc;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_ERROR_STATUS, COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET, COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED,
        COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE, COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT,
    };
    use webview2_com::NavigationCompletedEventHandler;
    use windows::core::BOOL;
    use wry::WebViewExtWindows;

    fn status_message(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> &'static str {
        match status {
            COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
            | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE
            | COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED
            | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
            | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED => "Could not connect to the server",
            COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => "Host not found",
            COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "Connection timed out",
            COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
            | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS => {
                "Certificate validation failed"
            }
            _ => "Page failed to load",
        }
    }

    pub(super) fn install(bot: &wry::WebView, on_fail: Arc<dyn Fn(String) + Send + Sync>) {
        let core = bot.webview();
        let mut token = 0i64;
        // SAFETY: plain COM registration on WebView2's UI thread.
        unsafe {
            let _ = core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    let mut ok = BOOL::default();
                    args.IsSuccess(&mut ok)?;
                    if !ok.as_bool() {
                        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                        args.WebErrorStatus(&mut status)?;
                        if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                            on_fail(status_message(status).to_string());
                        }
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_layout() -> WindowLayout {
        WindowLayout {
            width: 384.0,
            height: 750.0,
            top: DEFAULT_HEADER_HEIGHT,
            bottom: 0,
        }
    }

    #[test]
    fn bot_rect_subtracts_header_and_footer() {
        let mut layout = test_layout();
        layout.set_chrome_insets(56, 68);
        assert_eq!(layout.bot_viewport(), (384, 626));
        let rect = layout.bot_rect();
        assert_eq!(rect.position.to_logical::<i32>(1.0), (0, 56).into());
        assert_eq!(rect.size.to_logical::<i32>(1.0), (384, 626).into());
    }

    #[test]
    fn resize_ignores_zero_sizes_and_clamps_insets() {
        let mut layout = test_layout();
        assert!(!layout.set_size(0.0, 400.0));
        assert!(!layout.set_size(400.0, 0.0));
        assert!(!layout.set_size(f64::NAN, 400.0));
        assert!(layout.set_size(500.0, 800.0));
        assert!(layout.set_chrome_insets(-10, 80));
        assert_eq!(layout.bot_viewport(), (500, 720));
    }
}
