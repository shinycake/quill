//! The Notifications page (tdesktop "Notifications"): alerts and sounds,
//! the defaults for each kind of chat, events, the badge, how a
//! notification looks and where it shows, and Reset all at the end.
#![deny(clippy::indexing_slicing)]

use super::QuillApp;
use super::rows::{danger_row, group};
use crate::ui::dialogs::NotificationsConfirm;
use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::telegram::envelope::{NotificationSettingsScope, NotificationSound};

impl QuillApp {
    /// Opens Settings on this page and asks for what it shows.
    pub(crate) fn open_notification_settings(&mut self, cx: &mut Context<Self>) {
        self.open_settings(Some(quill::settings_catalog::Page::Notifications), cx);
        self.fetch_notification_settings();
        cx.notify();
    }

    pub(in crate::ui) fn fetch_notification_settings(&mut self) {
        if let Some(live) = self.clients.live.as_mut() {
            let _ = live.driver.retry_scope_notification_settings();
            let _ = live.driver.maybe_fetch_notification_sounds();
            for scope in NotificationSettingsScope::ALL {
                let _ = live.driver.maybe_fetch_notification_exceptions(scope);
            }
        }
    }

    /// Leaving the page drops its open pickers and the pending reset.
    pub(in crate::ui) fn leave_notification_settings(&mut self) {
        self.notify.defaults_sound_picker = None;
        self.notify.defaults_exceptions_scope = None;
        self.notify.notifications_confirm = None;
        self.end_corner_preview();
    }

    pub(super) fn notifications_page(&mut self, cx: &mut Context<Self>) -> Div {
        // An exceptions list dropped as stale (`updateChatNotificationSettings`)
        // is asked again while the page shows it; one on its way, one in
        // hand or a failed one asks nothing.
        if let Some(live) = self.clients.live.as_mut() {
            for scope in NotificationSettingsScope::ALL {
                let _ = live.driver.maybe_fetch_notification_exceptions(scope);
            }
        }
        self.ensure_scope_volume_sliders(cx);
        self.ensure_notification_volume_slider(cx);
        let saved_sounds: Vec<NotificationSound> = self
            .session()
            .map(|s| s.settings.saved_notification_sounds().to_vec())
            .unwrap_or_default();
        let view = self.notify_view_section(cx);
        let options = self.notify_options_section(cx);
        let all_accounts = self.notify_from_all_section(cx);
        let desktop = self.desktop_notifications_section(cx);
        let desktop = self.setting_spot(&["notifications.desktop"], desktop, cx);
        let desktop = self.setting_stand_in(
            view.is_none(),
            &[
                "notifications.sender_name",
                "notifications.message_text",
                "notifications.photo_previews",
            ],
            desktop,
            cx,
        );
        let desktop = self.setting_stand_in(
            options.is_none(),
            &[
                "notifications.native",
                "notifications.native_windows",
                "notifications.focus_mode",
                "notifications.display",
                "notifications.position",
                "notifications.count",
            ],
            desktop,
            cx,
        );
        let sounds = self.inapp_sounds_section(cx);
        let volume = self.notification_volume_section(cx);
        let attention = self.attention_section(cx);
        let attention = self.setting_spot(
            &[
                "notifications.attention_dock",
                "notifications.attention_taskbar",
                "notifications.attention_window",
            ],
            attention,
            cx,
        );
        let attention = self.setting_stand_in(
            all_accounts.is_none(),
            &["notifications.all_accounts"],
            attention,
            cx,
        );
        let mut alerts = vec![
            desktop,
            self.setting_spot(&["notifications.in_app_sounds"], sounds, cx),
            self.setting_spot(&["notifications.sound_volume"], volume, cx),
            attention,
        ];
        alerts.extend(
            all_accounts.map(|card| self.setting_spot(&["notifications.all_accounts"], card, cx)),
        );
        let mut chats = vec![
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(tr(keys::Q_PREFS_USED_WHEN_A_CHAT_KEEPS))
                .into_any_element(),
        ];
        for scope in NotificationSettingsScope::ALL {
            chats.push(self.scope_settings_section(cx, scope, &saved_sounds));
        }
        chats.push(self.reaction_settings_section(cx, &saved_sounds));
        let mut look: Vec<AnyElement> = view.into_iter().collect();
        look.extend(options);
        let confirm = self.notify.notifications_confirm.map(|confirm| {
            self.notifications_confirm_banner(confirm, cx)
                .into_any_element()
        });
        div()
            .flex()
            .flex_col()
            .gap_6()
            .w_full()
            .child(stack(alerts))
            .child(stack(chats))
            .child(self.events_section(cx))
            .child(self.badge_counter_section(cx))
            .child(stack(look))
            .child(group(
                None,
                [self.setting_spot(
                    &["notifications.reset_all"],
                    danger_row(
                        "settings-row-reset-notifications",
                        IconName::RotateCcw,
                        tr(keys::Q_PREFS_RESET_ALL),
                        cx.listener(|this, _, _, cx| {
                            this.notify.notifications_confirm =
                                Some(NotificationsConfirm::ResetAll);
                            cx.notify();
                        }),
                        cx,
                    ),
                    cx,
                )],
            ))
            .children(confirm)
    }
}

/// These sections draw their own outlines: they stack, unwrapped.
fn stack(sections: Vec<AnyElement>) -> Div {
    div().flex().flex_col().gap_3().children(sections)
}
