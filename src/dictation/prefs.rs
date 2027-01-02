//! What the person chose for dictation, for the whole app
//! (`dictation_prefs.json`), the languages they spoke in each chat, kept with
//! their account (`dictation_languages.json`), and the language choice a
//! dictation starts with.
//!
//! Detection is only ever among the person's own languages ([`mine`]): among
//! all of Telegram's it takes the wrong one about every fourth time after two
//! seconds of speech, among two it is nearly always right.
#![deny(clippy::indexing_slicing)]

use super::worker::Choice;
use crate::settings::AccountPaths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FILE: &str = "dictation_prefs.json";
const SPOKEN_FILE: &str = "dictation_languages.json";
/// Chats whose language is remembered; the one spoken in longest ago goes.
const SPOKEN_CHATS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DictationPrefs {
    /// "Transcribe while recording".
    pub live_text: bool,
    /// Received voice messages are transcribed by Telegram where the account
    /// has Premium (tdesktop `speech.voice_cloud`).
    pub voice_cloud: bool,
    /// The chosen variant of a language that has several (`uz`: `uz-Cyrl`).
    pub variants: BTreeMap<String, String>,
    /// Languages the person added in Settings.
    pub added: Vec<String>,
    /// Languages of their keyboards or system they took out.
    pub removed: Vec<String>,
}

impl Default for DictationPrefs {
    fn default() -> Self {
        Self {
            live_text: true,
            voice_cloud: true,
            variants: BTreeMap::new(),
            added: Vec::new(),
            removed: Vec::new(),
        }
    }
}

impl DictationPrefs {
    pub fn load(paths: &AccountPaths) -> Self {
        crate::settings::load_json_prefs(paths, FILE)
    }

    pub fn save(&self, paths: &AccountPaths) {
        crate::settings::save_json_prefs(paths, FILE, self);
    }

    pub fn add_language(&mut self, base: &str) {
        self.removed.retain(|one| one != base);
        if !self.added.iter().any(|one| one == base) {
            self.added.push(base.to_owned());
        }
    }

    pub fn remove_language(&mut self, base: &str) {
        self.added.retain(|one| one != base);
        if !self.removed.iter().any(|one| one == base) {
            self.removed.push(base.to_owned());
        }
    }
}

/// The languages an account dictated in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spoken {
    /// Anywhere.
    last: String,
    /// In each chat, the latest last.
    chats: Vec<(i64, String)>,
}

impl Spoken {
    pub fn load(paths: &AccountPaths) -> Self {
        crate::settings::load_json_prefs(paths, SPOKEN_FILE)
    }

    pub fn save(&self, paths: &AccountPaths) {
        crate::settings::save_json_prefs(paths, SPOKEN_FILE, self);
    }

    /// The account left: what it spoke goes. An empty list behind any write
    /// still waiting, so nothing older lands after it.
    pub fn forget(paths: &AccountPaths) {
        if Self::is_kept(paths) {
            Self::default().save(paths);
        }
    }

    /// Whether anything is kept in `paths`.
    pub fn is_kept(paths: &AccountPaths) -> bool {
        Self::load(paths) != Self::default()
    }

    /// `base` was surely spoken, or picked, in `chat`. `false` when that is
    /// nothing new.
    pub fn note(&mut self, chat: i64, base: &str) -> bool {
        let known = self.last == base && self.chats.last().is_some_and(|(id, _)| *id == chat);
        if known && self.in_chat(chat) == Some(base) {
            return false;
        }
        self.last = base.to_owned();
        self.chats.retain(|(id, _)| *id != chat);
        self.chats.push((chat, base.to_owned()));
        let over = self.chats.len().saturating_sub(SPOKEN_CHATS);
        self.chats.drain(..over);
        true
    }

    pub fn in_chat(&self, chat: i64) -> Option<&str> {
        self.chats
            .iter()
            .find(|(id, _)| *id == chat)
            .map(|(_, base)| base.as_str())
    }

    /// The languages to start with in `chat`, the likeliest first.
    pub fn recent(&self, chat: i64) -> Vec<String> {
        self.in_chat(chat)
            .into_iter()
            .chain((!self.last.is_empty()).then_some(self.last.as_str()))
            .map(str::to_owned)
            .collect()
    }
}

/// Why a language is one of the person's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Keyboard,
    Quill,
    System,
    Added,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mine {
    pub base: String,
    pub why: Why,
}

/// The person's languages that can be recognized: of their keyboards (the
/// current one first), of Quill and of the system (`own`, in that order), and
/// the added ones. `known` are those there is a model for.
pub fn mine(own: &[Mine], prefs: &DictationPrefs, known: &[String]) -> Vec<Mine> {
    let added = prefs.added.iter().map(|base| Mine {
        base: base.clone(),
        why: Why::Added,
    });
    let mut mine: Vec<Mine> = Vec::new();
    for one in own.iter().cloned().chain(added) {
        let taken = mine.iter().any(|other| other.base == one.base);
        if !taken && known.contains(&one.base) && !prefs.removed.contains(&one.base) {
            mine.push(one);
        }
    }
    mine
}

/// The language choice a dictation starts with. `None` when none of the
/// person's languages has its model.
///
/// It starts with the first of `recent` that is theirs and has its model. A
/// language without one is listened for all the same, so that it can be
/// offered when it is heard.
pub fn starting_choice(mine: &[String], installed: &[String], recent: &[String]) -> Option<Choice> {
    let ready = |base: &&String| installed.contains(base);
    let start = recent
        .iter()
        .filter(|base| mine.contains(base))
        .chain(mine)
        .find(ready)?;
    Some(Choice::Auto {
        candidates: mine.to_vec(),
        start: start.clone(),
    })
}

/// The app's own folder of `root`, where the prefs live.
pub fn paths(root: &std::path::Path) -> AccountPaths {
    crate::settings::app_prefs_paths(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bases(list: &[&str]) -> Vec<String> {
        list.iter().map(|base| (*base).to_owned()).collect()
    }

    fn own(list: &[(&str, Why)]) -> Vec<Mine> {
        list.iter()
            .map(|(base, why)| Mine {
                base: (*base).into(),
                why: *why,
            })
            .collect()
    }

    fn auto(candidates: &[&str], start: &str) -> Option<Choice> {
        Some(Choice::Auto {
            candidates: bases(candidates),
            start: start.into(),
        })
    }

    #[test]
    fn the_persons_languages_are_those_they_type_read_or_added() {
        let own = own(&[
            ("he", Why::Keyboard),
            ("en", Why::Keyboard),
            ("en", Why::Quill),
            ("xx", Why::System),
            ("it", Why::System),
        ]);
        let mut prefs = DictationPrefs::default();
        let known = bases(&["en", "he", "it", "ru", "uk"]);
        let list = |prefs: &DictationPrefs| -> Vec<String> {
            mine(&own, prefs, &known)
                .into_iter()
                .map(|one| one.base)
                .collect()
        };
        assert_eq!(list(&prefs), ["he", "en", "it"], "xx has no model anywhere");
        prefs.add_language("ru");
        prefs.remove_language("it");
        assert_eq!(list(&prefs), ["he", "en", "ru"]);
        // A removed one that is added again is back, for its own reason.
        prefs.add_language("it");
        assert_eq!(list(&prefs), ["he", "en", "it", "ru"]);
    }

    #[test]
    fn it_starts_with_the_language_of_this_chat_then_the_last_one() {
        let mut spoken = Spoken::default();
        assert!(spoken.note(7, "he"));
        assert!(spoken.note(8, "en"));
        assert!(!spoken.note(8, "en"), "nothing new");
        let mine = bases(&["en", "he"]);
        let start = |chat| starting_choice(&mine, &mine, &spoken.recent(chat));
        assert_eq!(start(7), auto(&["en", "he"], "he"));
        assert_eq!(start(8), auto(&["en", "he"], "en"));
        assert_eq!(start(9), auto(&["en", "he"], "en"), "the last one anywhere");
    }

    #[test]
    fn detection_listens_for_a_language_without_a_model_and_starts_with_one_that_has_it() {
        let mine = bases(&["he", "en"]);
        assert_eq!(
            starting_choice(&mine, &bases(&["en"]), &bases(&["he"])),
            auto(&["he", "en"], "en")
        );
        // Another person's language has a model: that is no start.
        assert_eq!(starting_choice(&mine, &bases(&["ru"]), &[]), None);
        // Spoken before, since removed from the list.
        assert_eq!(
            starting_choice(&bases(&["en"]), &bases(&["en", "ru"]), &bases(&["ru"])),
            auto(&["en"], "en")
        );
    }

    #[test]
    fn only_so_many_chats_are_remembered() {
        let mut spoken = Spoken::default();
        for chat in 0..(SPOKEN_CHATS as i64 + 5) {
            spoken.note(chat, "en");
        }
        assert_eq!(spoken.chats.len(), SPOKEN_CHATS);
        assert_eq!(spoken.in_chat(0), None);
        assert_eq!(spoken.in_chat(10), Some("en"));
    }

    #[test]
    fn old_and_broken_files_read_as_the_defaults() {
        let prefs: DictationPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs, DictationPrefs::default());
        assert!(prefs.live_text, "on by default");
    }
}
