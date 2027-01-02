//! The languages a dictation is in: the person's own ones, the one each
//! chat was last spoken to in, and the button that shows and changes it.
#![deny(clippy::indexing_slicing)]

use super::language_label;
use super::models::RowProgress;
use crate::ui::app::QuillApp;
use gpui_kit::component::button::*;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::dictation::catalog::{LanguageRow, RowState, installed_bases, rows};
use quill::dictation::language::base_of;
use quill::dictation::prefs::{Mine, Spoken, Why, mine, starting_choice};
use quill::dictation::worker::Choice;
use quill::ids::{AccountId, AccountKey, ChatId, ChatMessage};
use quill::lang::{keys, tr, tr_with};
use quill::settings::AccountPaths;
use quill::settings_catalog::Page;

/// The languages spoken from one account.
pub(super) struct SpokenBy {
    account: AccountKey,
    spoken: Spoken,
}

/// Whose language a menu changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LanguageOf {
    /// The words in the message field.
    Words,
    /// The voice message being recorded.
    Recording,
    /// A voice message that was transcribed here.
    Message(ChatMessage),
}

/// An entry of the menu: a language, or one variant of it.
struct MenuEntry {
    code: String,
    name: String,
    base: String,
}

/// A quiet button in a bubble, whose color the theme's own may not show on.
fn on_bubble(ink: Hsla, cx: &App) -> ButtonCustomVariant {
    ButtonCustomVariant::new(cx)
        .color(gpui_kit::transparent_black())
        .foreground(ink)
        .hover(ink.opacity(0.14))
        .active(ink.opacity(0.2))
}

fn spoken_paths(account: &AccountKey) -> Option<AccountPaths> {
    quill::settings::safe_app_root().map(|root| AccountPaths::for_root(&root, account))
}

impl QuillApp {
    /// Ask the system for its keyboards again: they may have changed since
    /// the last dictation.
    pub(super) fn read_keyboards(&mut self) {
        let dictation = &mut self.preferences.dictation;
        dictation.keyboards = (dictation.ask_keyboards)();
    }

    /// The languages of the keyboards, of Quill and of the system.
    fn own_languages(&self) -> Vec<Mine> {
        let keyboards = self.preferences.dictation.keyboards.iter().cloned();
        let keyboards = keyboards.map(|tag| (tag, Why::Keyboard));
        let quill = std::iter::once((self.translate_ui_language(), Why::Quill));
        let system = quill::emoji::system_locale().into_iter();
        let system = system.map(|tag| (tag, Why::System));
        keyboards
            .chain(quill)
            .chain(system)
            .map(|(tag, why)| Mine {
                base: base_of(tag.split(['.', '@']).next().unwrap_or_default()),
                why,
            })
            .filter(|one| !matches!(one.base.as_str(), "" | "c" | "posix"))
            .collect()
    }

    /// The person's languages that can be recognized, with why each is here.
    pub(super) fn dictation_languages(&self, account: AccountId) -> Vec<Mine> {
        let dictation = &self.preferences.dictation;
        let mut known = installed_bases(dictation.installed());
        let offered = self.speech_catalog(account).map(|catalog| catalog.bases());
        known.extend(offered.unwrap_or_default());
        mine(&self.own_languages(), &dictation.prefs, &known)
    }

    /// The rows of the person's languages, in their order.
    pub(super) fn dictation_language_rows_of(
        &self,
        account: AccountId,
    ) -> Vec<(Mine, LanguageRow)> {
        let all = rows(
            self.speech_catalog(account),
            self.preferences.dictation.installed(),
        );
        self.dictation_languages(account)
            .into_iter()
            .filter_map(|one| {
                let row = all.iter().find(|row| row.base == one.base)?.clone();
                Some((one, row))
            })
            .collect()
    }

    /// What the row of a language says for its size: languages of one file
    /// are downloaded once, so the later ones say which `counted` row before
    /// them brings theirs.
    pub(super) fn language_size<'a>(
        row: &LanguageRow,
        rows: impl IntoIterator<Item = &'a LanguageRow>,
        counted: impl Fn(&LanguageRow) -> bool,
    ) -> String {
        let with = rows
            .into_iter()
            .take_while(|one| one.base != row.base)
            .find(|one| one.id == row.id && counted(one));
        match with {
            Some(with) => tr_with(
                keys::Q_DICTATION_INCLUDED,
                &[("language", &language_label(&with.base, false))],
            ),
            None => quill::spell_catalog::format_size(row.size),
        }
    }

    /// What a dictation in the chat in place starts with; `None` when none
    /// of the person's languages is there.
    pub(super) fn dictation_choice(&mut self, account: AccountId) -> Option<Choice> {
        let session = self.account(account)?;
        if !session.media.speech.allowed() {
            return None;
        }
        let chat = self.open_chat_id()?;
        let recent = self
            .spoken_by(account)
            .map(|spoken| spoken.recent(chat.0))
            .unwrap_or_default();
        self.choice_after(account, &recent)
    }

    fn choice_after(&self, account: AccountId, recent: &[String]) -> Option<Choice> {
        let mine: Vec<String> = self
            .dictation_languages(account)
            .into_iter()
            .map(|one| one.base)
            .collect();
        let installed = installed_bases(self.preferences.dictation.installed());
        starting_choice(&mine, &installed, recent)
    }

    /// A dictation started now would turn into text at once.
    pub(super) fn dictation_ready(&self) -> bool {
        let Some(account) = self.window_session().map(|session| session.id) else {
            return false;
        };
        self.choice_after(account, &[]).is_some()
    }

    /// What the account `account` spoke, read from its folder once.
    pub(super) fn spoken_by(&mut self, account: AccountId) -> Option<&mut Spoken> {
        let key = self.account(account)?.account.clone();
        let slot = &mut self.preferences.dictation.spoken;
        if slot.as_ref().is_none_or(|held| held.account != key) {
            let spoken = spoken_paths(&key)
                .map(|paths| Spoken::load(&paths))
                .unwrap_or_default();
            *slot = Some(SpokenBy {
                account: key,
                spoken,
            });
        }
        slot.as_mut().map(|held| &mut held.spoken)
    }

    /// `account` left: what was read of its languages goes too, or the next
    /// one under its key would begin with them.
    pub(in crate::ui) fn forget_dictated_languages(&mut self, account: &AccountKey) {
        self.preferences
            .dictation
            .spoken
            .take_if(|held| held.account == *account);
    }

    /// The language last dictated in `chat`, once [`Self::spoken_by`] read
    /// the account's.
    pub(super) fn spoken_in(&self, account: AccountId, chat: ChatId) -> Option<String> {
        let key = &self.account(account)?.account;
        let held = self.preferences.dictation.spoken.as_ref();
        let held = held.filter(|held| held.account == *key)?;
        held.spoken.in_chat(chat.0).map(str::to_owned)
    }

    /// The language that was surely heard or picked starts the next
    /// dictation in this chat.
    pub(super) fn remember_dictation_language(
        &mut self,
        account: AccountId,
        chat: ChatId,
        base: &str,
    ) {
        let Some(spoken) = self.spoken_by(account) else {
            return;
        };
        if !spoken.note(chat.0, base) {
            return;
        }
        if let Some(held) = &self.preferences.dictation.spoken
            && let Some(paths) = spoken_paths(&held.account)
        {
            held.spoken.save(&paths);
        }
    }

    /// The button with the language: one click opens the person's languages.
    pub(super) fn language_button(
        &self,
        of: LanguageOf,
        account: AccountId,
        base: &str,
        // The bubble's own color, where it stands in one.
        ink: Option<Hsla>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let variants = self.preferences.dictation.variants();
        let mut entries: Vec<MenuEntry> = Vec::new();
        let mine = self.dictation_language_rows_of(account);
        let mut offered: Vec<LanguageRow> = mine.into_iter().map(|(_, row)| row).collect();
        if let LanguageOf::Message(message) = of {
            // Someone else speaks: also what was downloaded for another.
            let installed = self.preferences.dictation.installed();
            let all = rows(self.speech_catalog(account), installed);
            let heard = self.heard_languages(account, message.chat);
            let more = all.into_iter().filter(|row| heard.contains(&row.base));
            let more: Vec<LanguageRow> = more
                .filter(|row| !offered.iter().any(|one| one.base == row.base))
                .collect();
            offered.extend(more);
        }
        for row in offered {
            let varied = row.codes.len() > 1;
            let codes = if varied {
                row.codes
            } else {
                vec![row.base.clone()]
            };
            entries.extend(codes.into_iter().map(|code| MenuEntry {
                name: language_label(&code, varied),
                base: row.base.clone(),
                code,
            }));
        }
        // Spoken before, or recognized though it left the list since.
        if !entries.iter().any(|entry| entry.base == base) {
            entries.push(MenuEntry {
                code: base.to_owned(),
                name: language_label(base, false),
                base: base.to_owned(),
            });
        }
        let current = variants
            .get(base)
            .filter(|picked| entries.iter().any(|entry| entry.code == **picked))
            .cloned()
            .or_else(|| {
                let first = entries.iter().find(|entry| entry.base == base)?;
                Some(first.code.clone())
            })
            .unwrap_or_else(|| base.to_owned());
        let name = entries
            .iter()
            .find(|entry| entry.code == current)
            .map_or_else(|| language_label(base, false), |entry| entry.name.clone());
        let label = tr_with(keys::Q_DICTATION_LANGUAGE, &[("language", &name)]);
        let app = self.scoped_app(cx);
        let id: SharedString = match of {
            LanguageOf::Words => "dictation-language".into(),
            LanguageOf::Recording => "live-text-language".into(),
            LanguageOf::Message(at) => format!("transcript-language-{}", at.message.0).into(),
        };
        Button::new(id.clone())
            .debug_selector(move || id.to_string())
            .label(name)
            .map(|button| match ink {
                Some(ink) => button.custom(on_bubble(ink, cx)),
                None => button.ghost(),
            })
            .xsmall()
            .dropdown_caret(true)
            .tooltip(tr(keys::Q_DICTATION_CHANGE_LANGUAGE))
            .accessibility_label(label)
            .dropdown_menu(move |menu, _, _| {
                let menu = menu.scrollable(true).max_h(px(360.));
                let menu = entries.iter().fold(menu, |menu, entry| {
                    let (app, code) = (app.clone(), entry.code.clone());
                    menu.item(
                        PopupMenuItem::new(entry.name.clone())
                            .checked(entry.code == current)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |this, cx| {
                                    this.pick_dictation_language(of, &code, cx);
                                });
                            }),
                    )
                });
                let app = app.clone();
                menu.separator().item(
                    PopupMenuItem::new(tr(keys::Q_DICTATION_ADD_LANGUAGE)).on_click(
                        move |_, _, cx| {
                            let _ = app.update(cx, |this, cx| {
                                this.open_settings(Some(Page::Dictation), cx);
                            });
                        },
                    ),
                )
            })
            .into_any_element()
    }

    /// The person says what language they spoke: this dictation is
    /// recognized again in it from its beginning, and no detection changes
    /// it any more.
    pub(super) fn pick_dictation_language(
        &mut self,
        of: LanguageOf,
        code: &str,
        cx: &mut Context<Self>,
    ) {
        let base = base_of(code);
        if code.contains('-') {
            let (base, code) = (base.clone(), code.to_owned());
            self.change_dictation_prefs(
                |prefs| {
                    prefs.variants.insert(base, code);
                },
                cx,
            );
        }
        let library = self.preferences.dictation.library();
        let account = match of {
            LanguageOf::Words => {
                self.reread_words(&base);
                let words = self.words();
                words.map(|words| (words.account, &words.recognizer))
            }
            LanguageOf::Recording => {
                let live = self.recording.live_text();
                live.map(|live| (live.account(), live.recognizer()))
            }
            LanguageOf::Message(message) => {
                self.pick_transcript_language(message, &base, cx);
                return;
            }
        };
        let Some((account, recognizer)) = account else {
            return;
        };
        recognizer.set_library(library);
        recognizer.choose(Choice::Picked(base.clone()));
        if let Some(chat) = self.open_chat_id() {
            self.remember_dictation_language(account, chat, &base);
        }
        // Picked by hand, so it is fetched if it is not there.
        self.get_dictation_language(account, &base, cx);
        cx.notify();
    }

    /// Download the model of `base` if it is missing.
    pub(super) fn get_dictation_language(
        &mut self,
        account: AccountId,
        base: &str,
        cx: &mut Context<Self>,
    ) {
        let installed = self.preferences.dictation.installed();
        let missing = rows(self.speech_catalog(account), installed)
            .into_iter()
            .find(|row| row.base == base && row.state == RowState::NotInstalled);
        if let Some(row) = missing {
            self.download_speech_model(account, &row.id, cx);
        }
    }

    /// A language that was heard and has no model: how to get it, or how far
    /// it is. The dictation goes on meanwhile with what there is.
    pub(super) fn missing_language_offer(
        &self,
        of: LanguageOf,
        account: AccountId,
        base: &str,
        ink: Option<Hsla>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let installed = self.preferences.dictation.installed();
        let row = rows(self.speech_catalog(account), installed)
            .into_iter()
            .find(|row| row.base == base && row.state == RowState::NotInstalled)?;
        let name = language_label(base, false);
        let fetching = match self.speech_fetching(&row.id) {
            RowProgress::Downloaded(ready) => {
                let percent = ((ready * 100.).floor() as i32).to_string();
                let text = tr_with(keys::Q_DICTATION_DOWNLOADING, &[("percent", &percent)]);
                return Some(
                    div()
                        .id("dictation-getting-language")
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{name}: {text}"))
                        .into_any_element(),
                );
            }
            RowProgress::Still | RowProgress::Broken(_) => tr_with(
                keys::Q_DICTATION_GET_LANGUAGE,
                &[
                    ("language", &name),
                    ("size", &quill::spell_catalog::format_size(row.size)),
                ],
            ),
        };
        let base = base.to_owned();
        let id = match of {
            LanguageOf::Words | LanguageOf::Recording => {
                SharedString::from("dictation-get-language")
            }
            LanguageOf::Message(at) => format!("transcript-get-language-{}", at.message.0).into(),
        };
        Some(
            Button::new(id)
                .label(fetching)
                .map(|button| match ink {
                    Some(ink) => button.custom(on_bubble(ink, cx)),
                    None => button.link(),
                })
                .xsmall()
                .on_click(cx.listener(move |this, _, _, cx| match of {
                    LanguageOf::Words | LanguageOf::Recording => {
                        this.get_dictation_language(account, &base, cx);
                    }
                    // Heard in it once it is there.
                    LanguageOf::Message(message) => {
                        this.pick_transcript_language(message, &base, cx);
                    }
                }))
                .into_any_element(),
        )
    }
}
