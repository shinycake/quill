//! TEMPORARY (issue #1734): open the notification windows through the real
//! path on a Windows machine and print where Windows says each one is.
//! Lives only on the probe branch.

use super::{MIN_HEIGHT, ViewEvent};
use crate::ui::app::QuillApp;
use gpui_kit::*;
use quill::ids::ChatId;
use quill::notify::OsNotification;
use quill::notify::custom::ScreenCorner;
use std::time::Duration;
#[cfg(windows)]
mod os {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetClientRect, GetWindowLongW, GetWindowRect,
        GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOPMOST,
    };
    use windows::core::BOOL;

    use std::time::Duration;

    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec `dump` passes.
        unsafe {
            let list = &mut *(data.0 as *mut Vec<HWND>);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id()
                && IsWindowVisible(hwnd).as_bool()
                && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
            {
                list.push(hwnd);
            }
        }
        true.into()
    }

    fn inside(a: RECT, w: RECT) -> &'static str {
        if a.left >= w.left && a.top >= w.top && a.right <= w.right && a.bottom <= w.bottom {
            "inside"
        } else {
            "OUTSIDE"
        }
    }

    pub(super) fn dump(label: &str) {
        let mut list: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
        }
        println!("--- {label}: {} windows", list.len());
        if let Some(script) = std::env::var_os("QUILL_NOTIFY_PROBE_SHOT") {
            let name: String = label
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let _ = std::process::Command::new("pwsh")
                .arg("-File")
                .arg(script)
                .arg(name)
                .status();
        }
        let text = |r: RECT| format!("[{},{} .. {},{}]", r.left, r.top, r.right, r.bottom);
        for hwnd in list {
            unsafe {
                let mut window = RECT::default();
                let mut client = RECT::default();
                let mut corner = POINT::default();
                let _ = GetWindowRect(hwnd, &mut window);
                let _ = GetClientRect(hwnd, &mut client);
                let _ = ClientToScreen(hwnd, &mut corner);
                let visible = RECT {
                    left: corner.x,
                    top: corner.y,
                    right: corner.x + client.right,
                    bottom: corner.y + client.bottom,
                };
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let _ = GetMonitorInfoW(monitor, &mut info);
                println!(
                    "GetWindowRect {} {} | visible {} {} {}x{} | rcWork {} rcMonitor {}",
                    text(window),
                    inside(window, info.rcWork),
                    text(visible),
                    inside(visible, info.rcWork),
                    client.right,
                    client.bottom,
                    text(info.rcWork),
                    text(info.rcMonitor),
                );
            }
        }
    }
}

/// X11: the server's own list of mapped windows and their rectangles.
#[cfg(not(windows))]
mod os {
    pub(super) fn dump(label: &str) {
        if let Some(script) = std::env::var_os("QUILL_NOTIFY_PROBE_DUMP") {
            let _ = std::process::Command::new("bash")
                .arg(script)
                .arg(label)
                .status();
        }
    }
}

use os::dump;

async fn wait(cx: &mut AsyncWindowContext, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn set_corner(corner: ScreenCorner) {
    quill::notify_prefs::update(|prefs| {
        prefs.corner = corner;
        prefs.count = 5;
    });
}

fn message(chat: i64) -> OsNotification {
    OsNotification {
        chat_id: ChatId(chat),
        message_id: None,
        reacted_message: None,
        topic_id: None,
        title: format!("Chat {chat}"),
        body: "Hello".into(),
    }
}

pub(in crate::ui) fn start(window: &mut Window, cx: &mut Context<QuillApp>) {
    cx.spawn_in(window, async move |this, cx| {
        wait(cx, 4000).await;
        for corner in ScreenCorner::ALL {
            set_corner(corner);
            let _ = this.update(cx, |app, cx| app.notify_corner_preview(Some(corner), cx));
            wait(cx, 2500).await;
            dump(&format!("samples {corner:?}"));
            let _ = this.update(cx, |app, cx| app.notify_corner_preview(None, cx));
            wait(cx, 1500).await;
        }
        set_corner(ScreenCorner::BottomRight);
        let _ = this.update(cx, |app, cx| {
            let me = app.notification_account(None);
            for chat in 1..=7 {
                app.show_custom_notification(&me, message(chat), None, None, false, false, cx);
            }
        });
        for corner in ScreenCorner::ALL {
            set_corner(corner);
            let _ = this.update(cx, |app, cx| app.custom_notify_settings_changed(cx));
            wait(cx, 2500).await;
            dump(&format!("real + Hide all, {corner:?}"));
        }
        set_corner(ScreenCorner::BottomRight);
        let _ = this.update(cx, |app, cx| {
            app.custom_notify_settings_changed(cx);
            if let Some(id) = app.delivery.windows.shown.last().map(|s| s.id) {
                app.notify_window_event(id, ViewEvent::ReplyOpened, cx);
                app.notify_window_event(id, ViewEvent::ReplyHeight(MIN_HEIGHT), cx);
            }
        });
        wait(cx, 2500).await;
        dump("BottomRight, newest grown for a reply");
        let _ = this.update(cx, |app, cx| {
            let me = app.notification_account(None);
            app.clear_custom_notifications(&me, ChatId(3), cx);
        });
        wait(cx, 2500).await;
        dump("BottomRight, one closed and restacked");
        // Change the display while the windows are up.
        if let Some(script) = std::env::var_os("QUILL_NOTIFY_PROBE_CHANGE") {
            let status = std::process::Command::new("pwsh")
                .arg("-File")
                .arg(script)
                .status();
            println!("display change: {status:?}");
            wait(cx, 5000).await;
            dump("BottomRight, after the display changed");
            for corner in ScreenCorner::ALL {
                set_corner(corner);
                let _ = this.update(cx, |app, cx| app.custom_notify_settings_changed(cx));
                wait(cx, 2500).await;
                dump(&format!("after change, {corner:?}"));
            }
        }
        // The interface scale changes while the windows are up, and nothing
        // else wakes their clock: corner samples only.
        set_corner(ScreenCorner::BottomRight);
        let _ = this.update(cx, |app, cx| {
            app.close_all_notify_windows(cx);
            app.notify_corner_preview(Some(ScreenCorner::BottomRight), cx);
        });
        wait(cx, 2500).await;
        dump("samples before a scale change");
        for pct in [150, 90] {
            let _ = this.update(cx, |app, cx| {
                app.appearance.interface_scale_pct = pct;
                app.apply_appearance(cx);
            });
            wait(cx, 2500).await;
            dump(&format!("samples, interface scale changed to {pct}%"));
        }
        let _ = cx.update(|_, cx| cx.quit());
    })
    .detach();
}
