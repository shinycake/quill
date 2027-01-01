//! The Newsfeed settings box (tdesktop's News Settings): which channels the
//! Channels feed covers, how For You posts are translated, and the channels
//! hidden from For You.
//!
//! The first two are a draft: Save sends what was changed, each part in one
//! request, and the box closes once all of it is answered; Cancel, Esc and an
//! account switch drop the draft. Unhiding a channel acts at once.
#![deny(clippy::indexing_slicing)]

mod hidden_page;
mod language_page;
mod main_page;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod tests;

use super::super::app::QuillApp;
use super::super::shell::{DialogKind, QuillShell};
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use quill::ids::RequestId;
use quill::lang::{keys, tr};
use quill::state::{Answer, Session};
use quill::telegram::envelope::{NewsfeedSources, NewsfeedTranslationRules};
use quill::translate::normalize_code;
use std::time::Duration;

/// The pause after the last keystroke before hidden channels are searched
/// (tdesktop `kSearchRequestDelay`).
const SEARCH_DELAY: Duration = Duration::from_millis(400);

/// What the box shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum SettingsPage {
    Main,
    /// Pick the language posts are translated to.
    TranslateTo,
    /// Pick the languages left alone.
    LeftAlone,
    /// The channels hidden from For You.
    Hidden,
}

/// The part of the draft one request saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DraftPart {
    Sources,
    Translation,
}

/// Where Save stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SaveStage {
    Editing,
    /// `requests` are out; the box closes when all of them are done. When one
    /// is `refused`, the others are still waited for, to know what was saved.
    Saving {
        requests: Vec<(RequestId, DraftPart)>,
        refused: Option<String>,
    },
    /// Save was refused; the draft is kept to try again.
    Refused(String),
}

/// Where the search of the hidden channels stands.
enum SearchPause {
    Idle,
    /// Something was typed; the search goes out when the timer ends.
    Waiting {
        _timer: Task<()>,
    },
}

/// What the box edits, apart from what the account has.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Draft {
    sources: NewsfeedSources,
    /// Whether posts are translated; the language below is kept while not.
    translate: bool,
    translate_to: String,
    left_alone: Vec<String>,
}

impl Draft {
    fn new(sources: &NewsfeedSources, rules: &NewsfeedTranslationRules, to: &str) -> Self {
        Self {
            sources: sources.clone(),
            translate: rules.is_on(),
            translate_to: if rules.is_on() {
                rules.language_code.clone()
            } else {
                to.to_string()
            },
            left_alone: rules.do_not_translate.clone(),
        }
    }

    /// `part` of `draft` was saved: the account has it now.
    fn take_saved(&mut self, part: DraftPart, draft: &Self) {
        match part {
            DraftPart::Sources => self.sources = draft.sources.clone(),
            DraftPart::Translation => {
                self.translate = draft.translate;
                self.translate_to = draft.translate_to.clone();
                self.left_alone = draft.left_alone.clone();
            }
        }
    }

    fn rules(&self) -> NewsfeedTranslationRules {
        NewsfeedTranslationRules {
            language_code: if self.translate {
                self.translate_to.clone()
            } else {
                String::new()
            },
            do_not_translate: self.left_alone.clone(),
        }
    }

    fn toggle_folder(&mut self, folder_id: i32) {
        let folders = &mut self.sources.chat_folder_ids;
        if folders.contains(&folder_id) {
            folders.retain(|id| *id != folder_id);
        } else {
            folders.push(folder_id);
        }
    }

    fn leaves_alone(&self, code: &str) -> bool {
        self.left_alone
            .iter()
            .any(|held| normalize_code(held) == Some(code))
    }

    /// Another device may have named a language in its own way ("iw", "zh"):
    /// every spelling of `code` goes at once, and one Quill does not know
    /// stays.
    fn toggle_left_alone(&mut self, code: &str) {
        if self.leaves_alone(code) {
            self.left_alone
                .retain(|held| normalize_code(held) != Some(code));
        } else {
            self.left_alone.push(code.to_string());
        }
    }

    /// The sources to save, when they were edited: the picked folders in the
    /// account's order, without ones that no longer exist.
    fn edited_sources(&self, was: &Self, existing: &[i32]) -> Option<NewsfeedSources> {
        let pick = |sources: &NewsfeedSources| NewsfeedSources {
            exclude_archived_chats: sources.exclude_archived_chats,
            chat_folder_ids: existing
                .iter()
                .copied()
                .filter(|id| sources.chat_folder_ids.contains(id))
                .collect(),
        };
        let picked = pick(&self.sources);
        (picked != pick(&was.sources)).then_some(picked)
    }

    /// The translation rules to save, when they were edited.
    fn edited_rules(&self, was: &Self) -> Option<NewsfeedTranslationRules> {
        let rules = self.rules();
        (rules != was.rules()).then_some(rules)
    }
}

/// The open box. A field of `NewsfeedUi`, so it goes with the Newsfeed and
/// with the account on screen.
pub(in crate::ui) struct SettingsBox {
    page: SettingsPage,
    /// What the account had when the box opened, and what the box saved
    /// since: only what differs from it is saved, so an edit made on another device meanwhile stays.
    was: Draft,
    draft: Draft,
    save: SaveStage,
    /// The languages' and the hidden channels' search field.
    search: Entity<InputState>,
    _search_subscription: Subscription,
    pause: SearchPause,
}

impl QuillApp {
    pub(in crate::ui) fn open_newsfeed_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = self
            .preferences
            .translate
            .prefs
            .to_language(&self.translate_ui_language());
        let Some(session) = self.main_session().filter(|s| s.newsfeed_available()) else {
            return;
        };
        let newsfeed = &session.newsfeed;
        let draft = Draft::new(newsfeed.sources(), newsfeed.translation_rules(), to);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr(keys::DLG_FILTER)));
        let subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.newsfeed_settings_searched(cx);
            }
        });
        self.close_newsfeed_settings(cx);
        self.newsfeed.settings = Some(SettingsBox {
            page: SettingsPage::Main,
            was: draft.clone(),
            draft,
            save: SaveStage::Editing,
            search,
            _search_subscription: subscription,
            pause: SearchPause::Idle,
        });
        // The first page also says how many channels are hidden.
        self.load_hidden_channels("");
        self.open_box(DialogKind::NewsfeedSettings);
        cx.notify();
    }

    /// Cancel, Esc, the end of Save and every farewell: the draft goes, and
    /// what was sent is no longer waited for here (a refusal is then told by
    /// `drain_newsfeed`).
    pub(in crate::ui) fn close_newsfeed_settings(&mut self, cx: &mut Context<Self>) {
        self.drop_newsfeed_settings();
        cx.notify();
    }

    pub(in crate::ui) fn drop_newsfeed_settings(&mut self) {
        // box-host: this closes the box, nothing opens
        let closed = self.newsfeed.settings.take();
        if let Some(SaveStage::Saving { requests, .. }) = closed.map(|open| open.save)
            && let Some(session) = self.main_session_mut()
        {
            for (request, _) in requests {
                session.acks.forget(request);
            }
        }
    }

    pub(super) fn show_newsfeed_settings_page(
        &mut self,
        page: SettingsPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.newsfeed.settings.as_mut() else {
            return;
        };
        open.page = page;
        open.pause = SearchPause::Idle;
        let search = open.search.clone();
        search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            if page != SettingsPage::Main {
                search.focus(window, cx);
            }
        });
        if page == SettingsPage::Hidden {
            if let Some(session) = self.main_session_mut() {
                session.newsfeed.hidden_channels.note.clear();
            }
            self.load_hidden_channels("");
        }
        cx.notify();
    }

    /// The search field changed: languages are filtered as they are drawn,
    /// hidden channels are asked after a pause.
    fn newsfeed_settings_searched(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(open) = self.newsfeed.settings.as_mut() else {
            return;
        };
        open.pause = SearchPause::Idle;
        if open.page != SettingsPage::Hidden {
            return;
        }
        let timer = self.spawn_screen(cx, async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let _ = this.update(cx, |this, cx| this.search_hidden_channels(cx));
        });
        if let Some(open) = self.newsfeed.settings.as_mut() {
            open.pause = SearchPause::Waiting { _timer: timer };
        }
    }

    fn edit_newsfeed_draft(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Draft)) {
        if let Some(open) = self.newsfeed.settings.as_mut()
            && !matches!(open.save, SaveStage::Saving { .. })
        {
            edit(&mut open.draft);
            open.save = SaveStage::Editing;
        }
        cx.notify();
    }

    /// Save: what was edited goes out. Nothing edited closes the box.
    fn save_newsfeed_settings(&mut self, cx: &mut Context<Self>) {
        let existing = self.newsfeed_folder_ids();
        let Some(open) = self.newsfeed.settings.as_ref() else {
            return;
        };
        if matches!(open.save, SaveStage::Saving { .. }) {
            return;
        }
        let sources = open.draft.edited_sources(&open.was, &existing);
        let rules = open.draft.edited_rules(&open.was);
        let mut requests = Vec::new();
        let mut refused = None;
        if let Some(live) = self.main_client_mut() {
            let sent = [
                sources.map(|sources| {
                    let sent = live.driver.set_newsfeed_sources(sources);
                    (DraftPart::Sources, sent)
                }),
                rules.map(|rules| {
                    let sent = live.driver.set_newsfeed_translation(rules);
                    (DraftPart::Translation, sent)
                }),
            ];
            for (part, sent) in sent.into_iter().flatten() {
                match sent {
                    Ok(Some(request)) => {
                        live.driver.session.acks.expect(request);
                        requests.push((request, part));
                    }
                    Ok(None) => {}
                    Err(_) => refused = Some(tr(keys::Q_OPS_ERR_INVALID_REQUEST).to_string()),
                }
            }
        } else if let Some(session) = self.main_demo_mut() {
            let settings = &mut session.newsfeed.settings;
            if let Some(sources) = sources {
                settings.sources = sources;
            }
            if let Some(rules) = rules {
                settings.translation = rules;
            }
        }
        self.newsfeed_save_waits(requests, refused, cx);
        self.notify_sidebar(cx);
        cx.notify();
    }

    /// Save waits for `requests`; with none left it ends, refused or done.
    fn newsfeed_save_waits(
        &mut self,
        requests: Vec<(RequestId, DraftPart)>,
        refused: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let save = match refused {
            None if requests.is_empty() => return self.close_newsfeed_settings(cx),
            Some(why) if requests.is_empty() => SaveStage::Refused(why),
            refused => SaveStage::Saving { requests, refused },
        };
        if let Some(open) = self.newsfeed.settings.as_mut() {
            open.save = save;
        }
    }

    /// Poll drain: the answers Save waits for, and the refetch a hidden
    /// channels page owes. `true` when something changed.
    pub(super) fn drain_newsfeed_settings(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(open) = self.newsfeed.settings.as_ref() else {
            return false;
        };
        if open.page == SettingsPage::Hidden
            && let Some(session) = self.main_session()
            && session.newsfeed.hidden_channels.list.is_outdated()
        {
            let query = session.newsfeed.hidden_channels.query.clone();
            self.load_hidden_channels(&query);
        }
        let Some(SaveStage::Saving { requests, refused }) =
            self.newsfeed.settings.as_ref().map(|open| &open.save)
        else {
            return false;
        };
        let mut waiting = requests.clone();
        let asked = waiting.len();
        let mut refused = refused.clone();
        let mut saved = Vec::new();
        if let Some(session) = self.main_session_mut() {
            waiting.retain(|(request, part)| match session.acks.take(*request) {
                None => true,
                Some(Answer::Done) => {
                    saved.push(*part);
                    false
                }
                Some(Answer::Failed(reason)) => {
                    refused = Some(reason);
                    false
                }
            });
        }
        if waiting.len() == asked {
            return false;
        }
        if let Some(open) = self.newsfeed.settings.as_mut() {
            for part in saved {
                open.was.take_saved(part, &open.draft);
            }
        }
        self.newsfeed_save_waits(waiting, refused, cx);
        cx.notify();
        true
    }

    /// The account's folders, in its order.
    fn newsfeed_folder_ids(&self) -> Vec<i32> {
        let folders = |s: &Session| s.chat_list.chat_folders.iter().map(|f| f.id).collect();
        self.main_session().map(folders).unwrap_or_default()
    }

    fn build_newsfeed_settings_dialog(
        app: &Entity<QuillApp>,
        shell: &Entity<QuillShell>,
        dialog: Dialog,
        cx: &mut App,
    ) -> Dialog {
        let kind = DialogKind::NewsfeedSettings;
        let on_close = QuillShell::on_close_kind(app, shell, kind, |this, _, cx| {
            this.close_newsfeed_settings(cx);
        });
        app.update(cx, |this, cx| {
            let page = this.newsfeed.settings.as_ref().map(|open| open.page);
            let (title, body, footer) = match page {
                None => return dialog.overlay(true).on_close(on_close),
                Some(SettingsPage::Main) => (
                    tr(keys::Q_NEWSFEED_SETTINGS_TITLE),
                    this.newsfeed_settings_main(cx),
                    this.newsfeed_settings_footer(cx),
                ),
                Some(SettingsPage::TranslateTo) => (
                    tr(keys::Q_MISC_LANGUAGE),
                    this.newsfeed_settings_languages(false, cx),
                    this.newsfeed_settings_back(cx),
                ),
                Some(SettingsPage::LeftAlone) => (
                    tr(keys::NEWS_SETTINGS_TRANSLATE_SKIP),
                    this.newsfeed_settings_languages(true, cx),
                    this.newsfeed_settings_back(cx),
                ),
                Some(SettingsPage::Hidden) => (
                    tr(keys::NEWS_HIDDEN_CHANNELS),
                    this.newsfeed_settings_hidden(cx),
                    this.newsfeed_settings_back(cx),
                ),
            };
            dialog
                .overlay(true)
                .width(px(460.))
                .title(crate::ui::shell::dialog_title(title))
                .content(crate::ui::shell::one_shot_dialog_content(body))
                .footer(footer)
                .on_close(on_close)
        })
    }
}

crate::ui::shell::register_dialogs! {
    /// The Newsfeed's settings, from its header and its sidebar.
    NewsfeedSettings => DialogSpec::new(
        6510,
        |app| app.newsfeed.settings.is_some(),
        QuillApp::build_newsfeed_settings_dialog,
    )
    .close(|app, _, cx| app.close_newsfeed_settings(cx)),
}
