//! Dictation in the windows: the speech models and their downloads
//! (`models`), the text of the recording in progress (`live`, drawn by
//! `panel`), and the Dictation page of Settings (`page`). The recognition
//! itself is `quill::dictation`.
#![deny(clippy::indexing_slicing)]

mod demo;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod field_look_tests;
mod hearing;
mod hearing_demo;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod hearing_tests;
mod languages;
mod leaving;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod leaving_tests;
pub(super) mod live;
mod models;
mod page;
mod panel;
mod row;
pub(super) mod setup;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod speech_field_tests;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
pub(super) mod tests;
#[cfg(test)]
#[cfg(feature = "demo-capture")]
mod words_tests;

pub(super) mod words;

pub(super) use hearing::{DeviceRow, TranscriptView as DeviceTranscriptView};

use super::app::QuillApp;
use gpui_kit::{Context, Task};
use models::Jobs;
use quill::dictation::catalog::{Installed, library};
use quill::dictation::engine::TinyAsr;
use quill::dictation::prefs::DictationPrefs;
use quill::dictation::store;
use quill::dictation::worker::{Choice, Library, Recognizer};
use quill::lang::{keys, tr, tr_with};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

type StartRecognizer = dyn Fn(Choice, Arc<Library>) -> std::io::Result<Recognizer> + Send + Sync;

/// What dictation keeps for the whole app: the models belong to this
/// computer, whichever account downloaded them.
pub(crate) struct DictationUi {
    pub(super) prefs: DictationPrefs,
    shelf: Shelf,
    jobs: Jobs,
    /// "Delete all languages" asks before it deletes.
    delete: DeleteAsk,
    /// Starts the recognition of a recording.
    start: Arc<StartRecognizer>,
    /// The languages of the system's keyboards, as last asked for.
    keyboards: Vec<String>,
    ask_keyboards: fn() -> Vec<String>,
    /// What the account that dictated last spoke where.
    spoken: Option<languages::SpokenBy>,
    /// Received voice messages that are turned into text.
    hearing: hearing::Hearing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeleteAsk {
    Hidden,
    Shown,
}

/// The models in the folder.
enum Shelf {
    Unread,
    Reading { _task: Task<()> },
    Read(Vec<Installed>),
}

impl DictationUi {
    pub(super) fn load() -> Self {
        Self {
            prefs: DictationPrefs::load(&QuillApp::appearance_paths()),
            shelf: Shelf::Unread,
            keyboards: Vec::new(),
            ask_keyboards: quill::dictation::keyboards::languages,
            spoken: None,
            hearing: hearing::Hearing::default(),
            jobs: Jobs::default(),
            delete: DeleteAsk::Hidden,
            start: Arc::new(|choice, library| {
                Recognizer::start(
                    Arc::new(TinyAsr),
                    choice,
                    library,
                    super::free_heap::release,
                )
            }),
        }
    }

    fn installed(&self) -> &[Installed] {
        match &self.shelf {
            Shelf::Read(installed) => installed,
            Shelf::Unread | Shelf::Reading { .. } => &[],
        }
    }

    fn library(&self) -> Arc<Library> {
        Arc::new(library(
            &models_folder(),
            self.installed(),
            &self.variants(),
        ))
    }

    /// The variant each language is heard in: the picked one, else the one
    /// of the person's keyboards and system.
    fn variants(&self) -> BTreeMap<String, String> {
        let tags = self.keyboards.iter().cloned();
        let mut variants =
            quill::dictation::language::variants_of(tags.chain(quill::emoji::system_locale()));
        variants.extend(self.prefs.variants.clone());
        variants
    }
}

/// `<app data>/speech`, next to the folder of the app's own preferences.
fn models_folder() -> PathBuf {
    let prefs = QuillApp::appearance_paths().root;
    store::folder(prefs.parent().unwrap_or(&prefs))
}

/// A language as its speakers write it, with the variant that tells it from
/// another one of the same language.
fn language_label(code: &str, varied: bool) -> String {
    let base = quill::dictation::language::base_of(code);
    let language = quill::dictation::names::language(&base);
    // Telegram's own name for this one; a script's name would not say it.
    let variant = if code.eq_ignore_ascii_case("uz-Latin-Russian") {
        Some(tr(keys::DICTATION_VARIANT_LATIN_RUSSIAN).to_owned())
    } else {
        quill::dictation::names::variant(code)
    };
    let Some(variant) = variant.filter(|_| varied) else {
        return language;
    };
    tr_with(
        keys::DICTATION_LANGUAGE_VARIANT,
        &[("language", &language), ("variant", &variant)],
    )
}

impl QuillApp {
    pub(super) fn change_dictation_prefs(
        &mut self,
        change: impl FnOnce(&mut DictationPrefs),
        cx: &mut Context<Self>,
    ) {
        let dictation = &mut self.preferences.dictation;
        change(&mut dictation.prefs);
        dictation.prefs.save(&Self::appearance_paths());
        cx.notify();
    }
}
