//! The signed-in accounts at the top of the main menu (tdesktop
//! `window_main_menu.cpp`, whose rows are `settings_information.cpp`
//! `MakeAccountButton`): picture, name, the unread counter of each other
//! account and a ring round the one on screen. Only with two or more; the
//! rows are read from the registry and the sessions on every draw.
#![deny(clippy::indexing_slicing)]

use super::accent_strong;
use super::actions::ShowAccount;
use super::app::QuillApp;
use super::background_accounts::chrome::menu_account_pill;
use super::background_accounts::{ClientStage, Down};
use super::pressable::{PressableDiv, focus_ring, hover_fill};
use crate::ui::glass::GlassRole;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::ids::AccountKey;
use quill::lang::{keys, tr, tr_with, trn};
use quill::notify_accounts::AccountUnread;
use quill::settings::{AccountRecord, list_accounts};
use quill::state::Session;
use std::path::PathBuf;

/// One row, as this draw reads it.
pub(super) struct MenuAccount {
    pub(super) key: AccountKey,
    name: String,
    photo: Option<PathBuf>,
    /// Zero for the account on screen, as in the Accounts box.
    unread: AccountUnread,
    pub(super) active: bool,
    /// Its place in the registry, which the switch shortcuts count by.
    index: usize,
}

/// The signed-in user's name and downloaded picture.
fn me(session: &Session, roots: &[PathBuf]) -> Option<(String, Option<PathBuf>)> {
    let id = session.my_user_id?;
    let name = session.user(id)?.display_name();
    let photo = session
        .user_photo_path(id)
        .and_then(|path| quill::local_path::sandboxed_display_path(path, roots));
    Some((name, photo))
}

impl QuillApp {
    /// The menu's account rows: none with fewer than two signed in.
    pub(super) fn menu_accounts(&self) -> Vec<MenuAccount> {
        let Some(root) = self.accounts_root() else {
            return Vec::new();
        };
        let on_screen = self.current_account();
        let rows: Vec<MenuAccount> = list_accounts(&root)
            .into_iter()
            .enumerate()
            .filter_map(|(index, record)| self.menu_account(index, record, on_screen.as_ref()))
            .collect();
        if rows.len() < 2 { Vec::new() } else { rows }
    }

    fn menu_account(
        &self,
        index: usize,
        record: AccountRecord,
        on_screen: Option<&AccountKey>,
    ) -> Option<MenuAccount> {
        let active = on_screen == Some(&record.key);
        let mut unread = AccountUnread::default();
        let user = if active {
            self.session()
                .and_then(|session| me(session, &self.media_display_roots()))
        } else {
            let client = self.background.client(&record.key);
            unread = client.map(|client| client.unread).unwrap_or_default();
            match client.map(|client| &client.stage) {
                Some(ClientStage::Down(Down::NeedsSignIn | Down::SignedOut)) => return None,
                Some(ClientStage::Ready(live) | ClientStage::Connecting(live)) => {
                    me(&live.driver.session, &live.driver.tdlib_media_roots())
                }
                Some(ClientStage::Down(Down::Failed(_))) | None => None,
            }
        };
        // Until the account's own user is loaded, Quill's label for it.
        let (name, photo) = user.unwrap_or_else(|| {
            let label = record.display_name.trim();
            let label = if label.is_empty() {
                record.key.to_string()
            } else {
                label.to_string()
            };
            (label, None)
        });
        Some(MenuAccount {
            key: record.key,
            name,
            photo,
            unread,
            active,
            index,
        })
    }

    /// A row's click or Enter: close the menu, and switch unless it is the
    /// account on screen. The switch is the Accounts box's, with everything
    /// it asks first.
    pub(super) fn activate_menu_account(
        &mut self,
        key: &AccountKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = self.menu_accounts().into_iter().find(|row| &row.key == key);
        self.set_main_menu_open(false, window, cx);
        if let Some(row) = row
            && !row.active
        {
            self.switch_account(&row.key, &row.name, window, cx);
        }
    }

    pub(super) fn menu_account_row(
        &self,
        account: &MenuAccount,
        highlighted: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut heard = tr_with(keys::Q_CHATLIST_A11Y_ACCOUNT, &[("name", &account.name)]);
        if account.unread.count > 0 {
            heard = format!(
                "{heard}, {}",
                trn(keys::Q_CHATLIST_A11Y_ACCOUNT_UNREAD, account.unread.count)
            );
        }
        if account.active {
            heard = format!("{heard}, {}", tr(keys::USERNAMES_ACTIVE));
        }
        let shortcut = window
            .highest_precedence_binding_for_action(&ShowAccount {
                index: account.index,
            })
            .and_then(|binding| {
                let key = binding.keystrokes().first()?;
                Some(SharedString::from(Kbd::format(key.inner())))
            });
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let ring = focus_ring(theme);
        let over = hover_fill(theme);
        let glass = super::glass::lens(GlassRole::Highlight, cx);
        let key = account.key.clone();
        let selector = format!("main-menu-account-{}", account.key);
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .px_2()
            .py_1()
            .rounded(theme.radius_lg)
            .cursor_pointer()
            .role(gpui_kit::Role::Button)
            .aria_label(heard)
            .tab_index(0)
            .pressable_lit(theme, glass)
            .when(highlighted, |row| {
                match glass {
                    Some(lens) => row.backdrop_glass(Some(lens)),
                    None => row.bg(over),
                }
                .shadow(vec![ring])
            })
            .child(
                div()
                    .flex_none()
                    .p(px(1.))
                    .rounded_full()
                    .border_2()
                    .border_color(if account.active {
                        Hsla::from(accent_strong())
                    } else {
                        transparent_black()
                    })
                    .child(super::message_text::kit_avatar_element(
                        &account.name,
                        account.photo.as_deref(),
                        px(28.),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .truncate()
                    .child(super::bidi_line::name_line(account.name.clone())),
            )
            .when(account.unread.count > 0, |row| {
                row.child(menu_account_pill(&account.key, account.unread, cx))
            })
            // As the context menus show one.
            .when_some(shortcut, |row, shortcut| {
                row.aria_keyshortcuts(shortcut.clone()).child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(muted)
                        .child(shortcut),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_menu_account(&key, window, cx);
            }))
    }
}

/// The rows, their keyboard and their switch, in the real window.
#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "main_menu_accounts_tests.rs"]
mod tests;
