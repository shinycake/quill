//! What the person chose for dictation, for the whole app
//! (`dictation_prefs.json`; tdesktop keeps the same four in its app-wide
//! settings, `speech_settings.cpp`), and the language choice a recording
//! starts with.
#![deny(clippy::indexing_slicing)]

use super::worker::Choice;
use crate::settings::AccountPaths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FILE: &str = "dictation_prefs.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DictationPrefs {
    /// "Transcribe while recording".
    pub live_text: bool,
    /// The chosen languages; empty is "Auto-Detect".
    pub languages: Vec<String>,
    /// The chosen variant of a language that has several (`uz`: `uz-Cyrl`).
    pub variants: BTreeMap<String, String>,
    /// Languages whose model the person downloaded: they speak them, so
    /// detection looks for them too.
    pub added: Vec<String>,
    /// The language the last dictation was surely in.
    pub last_language: String,
}

impl Default for DictationPrefs {
    fn default() -> Self {
        Self {
            live_text: true,
            languages: Vec::new(),
            variants: BTreeMap::new(),
            added: Vec::new(),
            last_language: String::new(),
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

    pub fn toggle_language(&mut self, base: &str) {
        let before = self.languages.len();
        self.languages.retain(|one| one != base);
        if self.languages.len() == before {
            self.languages.push(base.to_owned());
        }
    }
}

/// What the language of a recording is chosen from.
pub struct Options<'a> {
    pub prefs: &'a DictationPrefs,
    /// Languages with an installed model.
    pub installed: &'a [String],
    /// Languages Telegram offers a model for.
    pub offered: &'a [String],
    /// The person's own languages: the app's, then the system's.
    pub own: &'a [String],
    /// Models may download by themselves.
    pub may_download: bool,
}

/// The language choice a recording starts with; `None` when nothing can be
/// recognized (no model, and none may download).
pub fn starting_choice(options: &Options) -> Option<Choice> {
    let Options {
        prefs, installed, ..
    } = options;
    let chosen: Vec<String> = prefs
        .languages
        .iter()
        .filter(|base| installed.contains(base))
        .cloned()
        .collect();
    match chosen.as_slice() {
        [] => {}
        [only] => return Some(Choice::Picked(only.clone())),
        several => {
            let start = own_first(several, options);
            return start.map(|start| Choice::Auto {
                candidates: several.to_vec(),
                start,
            });
        }
    }
    detect(options)
}

/// The choice of "Auto-Detect": the person's own languages and those whose
/// model is there. A language that merely shares a file with one of them is
/// no candidate: the fewer there are, the fewer the mistakes.
pub fn detect(options: &Options) -> Option<Choice> {
    let usable = |base: &String| {
        options.installed.contains(base) || (options.may_download && options.offered.contains(base))
    };
    let mut candidates: Vec<String> = Vec::new();
    let own = std::iter::once(&options.prefs.last_language)
        .chain(options.own)
        .chain(&options.prefs.added);
    for base in own.filter(|base| usable(base)) {
        if !candidates.contains(base) {
            candidates.push(base.clone());
        }
    }
    if candidates.is_empty() {
        let fallback = options
            .installed
            .first()
            .or_else(|| {
                options
                    .offered
                    .iter()
                    .find(|base| *base == "en")
                    .or(options.offered.first())
            })
            .filter(|base| usable(base))?;
        candidates.push(fallback.clone());
    }
    let start = own_first(&candidates, options)?;
    Some(Choice::Auto { candidates, start })
}

/// Where detection starts: the last language, else the person's first one,
/// but rather one whose model is there than one still to download.
fn own_first(candidates: &[String], options: &Options) -> Option<String> {
    let preferred = || {
        std::iter::once(&options.prefs.last_language)
            .chain(options.own)
            .chain(candidates)
            .filter(|base| candidates.contains(base))
    };
    preferred()
        .find(|base| options.installed.contains(base))
        .or_else(|| preferred().next())
        .cloned()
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

    fn choose(
        prefs: &DictationPrefs,
        installed: &[&str],
        own: &[&str],
        may_download: bool,
    ) -> Option<Choice> {
        starting_choice(&Options {
            prefs,
            installed: &bases(installed),
            offered: &bases(&["ar", "en", "es", "it", "ru", "uk"]),
            own: &bases(own),
            may_download,
        })
    }

    fn auto(candidates: &[&str], start: &str) -> Option<Choice> {
        Some(Choice::Auto {
            candidates: bases(candidates),
            start: start.into(),
        })
    }

    #[test]
    fn detection_looks_among_the_persons_own_languages() {
        let prefs = DictationPrefs::default();
        // Ukrainian shares the Russian file and is no candidate for it.
        assert_eq!(
            choose(&prefs, &["en", "ru", "uk"], &["it", "en"], true),
            auto(&["it", "en"], "en"),
            "it starts with the one that needs no download"
        );
        assert_eq!(
            choose(&prefs, &["en"], &["it", "en"], false),
            auto(&["en"], "en"),
            "without downloads only what is there"
        );
    }

    #[test]
    fn the_last_language_starts_the_next_dictation() {
        let prefs = DictationPrefs {
            last_language: "ru".into(),
            ..Default::default()
        };
        assert_eq!(
            choose(&prefs, &["en", "ru"], &["en"], false),
            auto(&["ru", "en"], "ru")
        );
    }

    #[test]
    fn chosen_languages_are_the_only_ones() {
        let mut prefs = DictationPrefs::default();
        prefs.toggle_language("it");
        assert_eq!(
            choose(&prefs, &["en", "it"], &["en"], true),
            Some(Choice::Picked("it".into()))
        );
        prefs.toggle_language("es");
        assert_eq!(
            choose(&prefs, &["en", "es", "it"], &["en"], true),
            auto(&["it", "es"], "it")
        );
        // A chosen one that was deleted does not count (tdesktop
        // `EnabledLanguages`).
        assert_eq!(choose(&prefs, &["en"], &["en"], false), auto(&["en"], "en"));
        prefs.toggle_language("it");
        assert_eq!(prefs.languages, ["es"]);
    }

    #[test]
    fn nothing_is_chosen_when_nothing_can_be_recognized() {
        let prefs = DictationPrefs::default();
        assert_eq!(choose(&prefs, &[], &["it"], false), None);
        assert_eq!(
            choose(&prefs, &[], &["xx"], true),
            auto(&["en"], "en"),
            "a language Telegram has no model for"
        );
    }

    #[test]
    fn old_and_broken_files_read_as_the_defaults() {
        let prefs: DictationPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs, DictationPrefs::default());
        assert!(prefs.live_text, "on by default");
    }
}
