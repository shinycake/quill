//! What a settings page opens inside itself, and the one way back out of
//! it. The back arrow and Escape both go through `settings_back`, so they
//! take the same step. Ordinary dialogs are not here: they close themselves
//! (`register_dialogs!`), as the privacy rule editor does (`ESC_LAYERS`).
//!
//! Going back is the view's own Cancel: nothing is saved. tdesktop's
//! `AutoDownloadBox` does the same: Escape is `closeBox()`
//! (`BoxLayerWidget::keyPressEvent`, lib_ui `box_layer_widget.cpp`), which
//! is its Cancel button; only Save writes (`auto_download_box.cpp`).

use super::{NARROW, QuillApp};
use crate::ui::dialogs::auto_download::AutoDownloadEditor;
use crate::ui::dialogs::data_extra::NetworkReset;
use gpui_kit::*;
use quill::settings_catalog::Page;

/// The name of the views' row in `ESC_LAYERS`.
pub(in crate::ui) const VIEW_LAYER: &str = "settings-view";

/// The innermost thing open inside the page on screen. Read from the state
/// that draws it, never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum SettingsView {
    /// The chat picker over an automatic media download box.
    DownloadPicker,
    /// The automatic media download box, in the page's place.
    DownloadBox,
    /// "Clear cache?" under the storage usage.
    StorageClear,
    /// "Reset statistics?" under the network usage.
    NetworkReset,
    /// The contacts to block from, under the blocked users.
    BlockPicker,
    /// "Unblock?" on a blocked user's row.
    Unblock,
    /// "Reset all notifications?".
    NotificationsReset,
    /// A notification default's sound list.
    SoundPicker,
    /// A chat type's notification exceptions.
    Exceptions,
    /// The camera scan, or the question whether to link the device.
    DeviceLink,
    /// "Delete this wallpaper?".
    WallpaperRemove,
}

impl SettingsView {
    /// Whether the view takes the page's place, so the title row is what
    /// leads back. The others sit inside the page, each with its own way
    /// back where it is.
    fn replaces_page(self) -> bool {
        match self {
            Self::DownloadPicker | Self::DownloadBox => true,
            Self::StorageClear
            | Self::NetworkReset
            | Self::BlockPicker
            | Self::Unblock
            | Self::NotificationsReset
            | Self::SoundPicker
            | Self::Exceptions
            | Self::DeviceLink
            | Self::WallpaperRemove => false,
        }
    }
}

impl QuillApp {
    /// What is open inside the page on screen, innermost first.
    pub(in crate::ui) fn settings_view(&self) -> Option<SettingsView> {
        if self.settings.sub().is_some() {
            return None;
        }
        let session = self.session();
        match self.settings.page()? {
            Page::DataStorage => match &self.settings.auto_download_editor {
                AutoDownloadEditor::Picking { .. } => Some(SettingsView::DownloadPicker),
                AutoDownloadEditor::Open(_) => Some(SettingsView::DownloadBox),
                AutoDownloadEditor::Closed => {
                    if self.settings.storage_confirm.is_some()
                        && session.is_some_and(|s| s.settings.storage_stats.data().is_some())
                    {
                        Some(SettingsView::StorageClear)
                    } else {
                        (self.privacy.extra.network_reset == NetworkReset::Confirming
                            && session
                                .is_some_and(|s| s.settings.privacy_data.network.data().is_some()))
                        .then_some(SettingsView::NetworkReset)
                    }
                }
            },
            Page::Privacy => {
                if self.privacy.layer.block_picker_open() {
                    Some(SettingsView::BlockPicker)
                } else {
                    // A user unblocked elsewhere has no row to ask on.
                    let asked = self.privacy.layer.unblock_confirm()?;
                    session
                        .is_some_and(|s| s.settings.blocked_ids().contains(&asked))
                        .then_some(SettingsView::Unblock)
                }
            }
            Page::Notifications => {
                if self.notify.notifications_confirm.is_some() {
                    Some(SettingsView::NotificationsReset)
                } else if self.notify.defaults_sound_picker.is_some() {
                    Some(SettingsView::SoundPicker)
                } else {
                    self.notify
                        .defaults_exceptions_scope
                        .map(|_| SettingsView::Exceptions)
                }
            }
            Page::Devices => (self.privacy.device_link.is_scanning()
                || self.privacy.device_link.is_confirming())
            .then_some(SettingsView::DeviceLink),
            Page::Appearance => {
                let dark = self
                    .preferences
                    .appearance_applied
                    .as_ref()
                    .is_some_and(|applied| applied.0.is_dark());
                self.dialogs
                    .wallpaper_remove
                    .filter(|&id| self.wallpaper_removable(id, dark))
                    .map(|_| SettingsView::WallpaperRemove)
            }
            _ => None,
        }
    }

    /// Close the innermost view as its own Cancel does.
    pub(in crate::ui) fn close_settings_view(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.settings_view() else {
            return;
        };
        match view {
            SettingsView::DownloadPicker => self.settings.auto_download_editor.close_picker(),
            SettingsView::DownloadBox => self.close_auto_download(),
            SettingsView::StorageClear => self.settings.storage_confirm = None,
            SettingsView::NetworkReset => {
                self.privacy.extra.network_reset = NetworkReset::Idle;
            }
            SettingsView::BlockPicker => self.privacy.layer.close_block_picker(),
            SettingsView::Unblock => self.privacy.layer.clear_unblock(),
            SettingsView::NotificationsReset => self.notify.notifications_confirm = None,
            SettingsView::SoundPicker => self.notify.defaults_sound_picker = None,
            SettingsView::Exceptions => self.notify.defaults_exceptions_scope = None,
            SettingsView::DeviceLink => self.clear_device_qr(),
            SettingsView::WallpaperRemove => self.dialogs.wallpaper_remove = None,
        }
        cx.notify();
    }

    /// Whether the title row shows the back arrow.
    pub(super) fn settings_back_shown(&self, narrow: bool) -> bool {
        narrow
            || self.settings.sub().is_some()
            || self
                .settings_view()
                .is_some_and(SettingsView::replaces_page)
    }

    /// One step back: the view inside the page, a subpage to its page, a
    /// page to the list on a narrow window, else out of Settings.
    pub(super) fn settings_back(&mut self, narrow: bool, cx: &mut Context<Self>) {
        if self.settings_view().is_some() {
            self.close_settings_view(cx);
        } else if self.settings.sub().is_some() {
            self.settings.nav = self.settings.nav.without_sub();
        } else if narrow && let Some(page) = self.settings.page() {
            self.leave_settings_page(page);
            self.settings.nav = self.settings.nav.to_list();
        } else {
            self.close_settings();
        }
        cx.notify();
    }

    /// Escape in Settings, wherever the focus is (the focused search field
    /// clears itself first). Whatever paints over Settings goes first; then
    /// the search results, which cover the page and what is open in it; then
    /// one step back.
    pub(in crate::ui) fn settings_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let searching = self.settings_searching(window, cx);
        let covered = searching
            && self
                .topmost_esc_layer()
                .is_some_and(|layer| layer.name == VIEW_LAYER);
        if !covered && self.dismiss_topmost_layer(window, cx) {
            return;
        }
        // A rebinding capture takes the key itself.
        if self.preferences.keybinding.waiting().is_some() {
            return;
        }
        if searching {
            self.clear_settings_search(window, cx);
        } else {
            let narrow = f32::from(window.viewport_size().width) < NARROW;
            self.settings_back(narrow, cx);
        }
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod tests;
