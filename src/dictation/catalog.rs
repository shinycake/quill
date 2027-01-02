//! Which speech models Telegram offers, which are installed, and which file
//! serves which language.
//!
//! A file is known by TDLib's `remote.unique_id`: every account gets the
//! same one for the same file, so an installed file is found again whoever
//! downloaded it, and another id for the same languages is an update.
#![deny(clippy::indexing_slicing)]

use super::LIBRARY_VERSION;
use super::engine::{CheckedFile, IdentifierFiles, ModelFiles};
use super::language::base_of;
use super::worker::Library;
use crate::ids::FileId;
use crate::telegram::envelope::ParsedFile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Larger files than this, packed or not, are no speech models: the largest
/// published one (zh) has 50 MB unpacked. What a smaller one makes the library
/// allocate is limited apart (`model_file`). tdesktop's `kMaxDocumentSize` is
/// four times as much.
const MAX_SPEECH_FILE: u64 = 128 * 1024 * 1024;
/// The helpers have 4.4 MB at most; their weights grow up to eightfold in
/// memory.
const MAX_HELPER_FILE: u64 = 16 * 1024 * 1024;
const MAX_CODES: usize = 256;
const MAX_CODE_LEN: usize = 64;

/// `speechRecognitionModel` (`schema/td_api.tl`).
#[derive(Debug, Clone, PartialEq)]
pub struct ListedModel {
    pub file: ParsedFile,
    pub language_codes: Vec<String>,
    pub version: i32,
}

/// `speechRecognitionModels`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListedModels {
    pub models: Vec<ListedModel>,
    pub language_detection: Option<ParsedFile>,
    pub voice_activity: Option<ParsedFile>,
    pub paragraph_splitting: Option<ParsedFile>,
}

/// What a file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Speech,
    /// Finds the speech in the audio; every recognition needs it.
    Voice,
    /// Tells the languages apart.
    Language,
    Paragraphs,
}

impl Kind {
    /// The largest file of this kind that is taken, packed or unpacked.
    pub fn max_size(self) -> u64 {
        match self {
            Self::Speech => MAX_SPEECH_FILE,
            Self::Voice | Self::Language | Self::Paragraphs => MAX_HELPER_FILE,
        }
    }
}

/// A file Telegram offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    /// The file in the account whose list this is.
    pub file: FileId,
    pub kind: Kind,
    /// The languages a speech model recognizes, the usual variant first.
    pub codes: Vec<String>,
    pub size: u64,
    pub version: i32,
}

/// A file that was downloaded, as its note beside it says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    pub id: String,
    pub kind: Kind,
    pub codes: Vec<String>,
    pub version: i32,
    /// The size of the download, as the settings page shows it.
    pub download_size: u64,
    /// The unpacked file: its name in the folder, length and SHA-256.
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

impl Installed {
    /// This is the file `offer` offers. A helper shipped with Quill goes by
    /// another id than Telegram's copy of it: the size tells them, and a
    /// newer helper differs in it.
    fn is(&self, offer: &Offer) -> bool {
        self.id == offer.id
            || (self.kind == offer.kind
                && self.kind != Kind::Speech
                && self.download_size == offer.size)
    }
}

/// The files that serve, out of the list Telegram sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    speech: Vec<Offer>,
    helpers: BTreeMap<Kind, Offer>,
}

/// One language of the settings page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageRow {
    pub base: String,
    /// Its codes: more than one when it has variants to choose from.
    pub codes: Vec<String>,
    /// The file of the language; languages of one file stay together.
    pub id: String,
    pub size: u64,
    pub state: RowState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    NotInstalled,
    Installed,
    /// Installed, and Telegram offers a newer file.
    Outdated,
}

/// Words of letters and digits of any script (`no-Bokmål`), and the accents
/// that follow a letter when they are written apart.
fn safe_code(code: &str) -> bool {
    let fits = |letter: char| letter.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&letter);
    code.len() <= MAX_CODE_LEN
        && code
            .split('-')
            .all(|part| part.starts_with(char::is_alphanumeric) && part.chars().all(fits))
}

fn offer(file: &ParsedFile, kind: Kind, codes: Vec<String>, version: i32) -> Option<Offer> {
    let size = u64::try_from(file.size.max(file.expected_size)).ok()?;
    let usable = !file.remote_unique_id.is_empty() && (1..=kind.max_size()).contains(&size);
    usable.then(|| Offer {
        id: file.remote_unique_id.clone(),
        file: file.id,
        kind,
        codes,
        size,
        version,
    })
}

impl Catalog {
    /// For each code the file with the highest version this library reads;
    /// the first one of two alike. A file no code is left for is dropped.
    pub fn of(listed: &ListedModels) -> Self {
        let mut offers: Vec<Offer> = listed
            .models
            .iter()
            .filter(|model| model.version <= LIBRARY_VERSION)
            .filter_map(|model| {
                let codes: Vec<String> = model
                    .language_codes
                    .iter()
                    .filter(|code| safe_code(code))
                    .take(MAX_CODES)
                    .cloned()
                    .collect();
                offer(&model.file, Kind::Speech, codes, model.version)
            })
            .collect();
        let taken: Vec<(String, i32)> = offers
            .iter()
            .flat_map(|offer| {
                offer
                    .codes
                    .iter()
                    .map(|code| (code.to_ascii_lowercase(), offer.version))
            })
            .collect();
        let mut seen = Vec::new();
        for offer in &mut offers {
            let version = offer.version;
            offer.codes.retain(|code| {
                let code = code.to_ascii_lowercase();
                let newest = taken
                    .iter()
                    .filter(|(other, _)| *other == code)
                    .map(|(_, version)| *version)
                    .max();
                let keep = newest == Some(version) && !seen.contains(&code);
                if keep {
                    seen.push(code);
                }
                keep
            });
        }
        offers.retain(|offer| !offer.codes.is_empty());
        let helpers = [
            (Kind::Voice, &listed.voice_activity),
            (Kind::Language, &listed.language_detection),
            (Kind::Paragraphs, &listed.paragraph_splitting),
        ]
        .into_iter()
        .filter_map(|(kind, file)| Some((kind, offer(file.as_ref()?, kind, Vec::new(), 0)?)))
        .collect();
        Self {
            speech: offers,
            helpers,
        }
    }

    /// Nothing recognizes speech without a model and the voice detector.
    pub fn is_empty(&self) -> bool {
        self.speech.is_empty() || !self.helpers.contains_key(&Kind::Voice)
    }

    pub fn offer_for(&self, base: &str) -> Option<&Offer> {
        self.speech
            .iter()
            .find(|offer| offer.codes.iter().any(|code| base_of(code) == base))
    }

    pub fn offer(&self, id: &str) -> Option<&Offer> {
        self.speech
            .iter()
            .chain(self.helpers.values())
            .find(|offer| offer.id == id)
    }

    /// The files to download so that the speech model `id` works at its
    /// newest: itself and the helpers, without what is there already. The
    /// voice detector comes before what cannot load without it.
    pub fn wanted(&self, id: &str, installed: &[Installed]) -> Vec<&Offer> {
        let Some(model) = self.speech.iter().find(|offer| offer.id == id) else {
            return Vec::new();
        };
        self.helpers
            .values()
            .chain([model])
            .filter(|offer| !installed.iter().any(|file| file.is(offer)))
            .filter(|offer| !super::bundled::ships(offer))
            .collect()
    }

    /// The bases Telegram offers a model for.
    pub fn bases(&self) -> Vec<String> {
        bases(self.speech.iter().flat_map(|offer| &offer.codes))
    }
}

fn bases<'a>(codes: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut bases = Vec::new();
    for code in codes {
        let base = base_of(code);
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    bases
}

fn codes_of(codes: &[String], base: &str) -> Vec<String> {
    codes
        .iter()
        .filter(|code| base_of(code) == base)
        .cloned()
        .collect()
}

/// The installed speech model for `base`: the newest one.
pub fn installed_for<'a>(installed: &'a [Installed], base: &str) -> Option<&'a Installed> {
    installed
        .iter()
        .filter(|file| file.kind == Kind::Speech)
        .filter(|file| file.version <= LIBRARY_VERSION)
        .filter(|file| file.codes.iter().any(|code| base_of(code) == base))
        .reduce(|best, file| {
            if file.version > best.version {
                file
            } else {
                best
            }
        })
}

/// The languages whose model is installed.
pub fn installed_bases(installed: &[Installed]) -> Vec<String> {
    bases(
        installed
            .iter()
            .filter(|file| file.kind == Kind::Speech && file.version <= LIBRARY_VERSION)
            .flat_map(|file| &file.codes),
    )
}

/// The settings page's languages: what Telegram offers, in its order, then
/// what is installed and no longer offered (or offered only online).
pub fn rows(catalog: Option<&Catalog>, installed: &[Installed]) -> Vec<LanguageRow> {
    let mut rows: Vec<LanguageRow> = Vec::new();
    for offer in catalog.into_iter().flat_map(|catalog| &catalog.speech) {
        for base in bases(offer.codes.iter()) {
            if rows.iter().any(|row| row.base == base) {
                continue;
            }
            let state = match installed_for(installed, &base) {
                Some(file) if file.id == offer.id => RowState::Installed,
                Some(_) => RowState::Outdated,
                None => RowState::NotInstalled,
            };
            rows.push(LanguageRow {
                codes: codes_of(&offer.codes, &base),
                base,
                id: offer.id.clone(),
                size: offer.size,
                state,
            });
        }
    }
    for base in installed_bases(installed) {
        if rows.iter().any(|row| row.base == base) {
            continue;
        }
        if let Some(file) = installed_for(installed, &base) {
            rows.push(LanguageRow {
                codes: codes_of(&file.codes, &base),
                base,
                id: file.id.clone(),
                size: file.download_size,
                state: RowState::Installed,
            });
        }
    }
    rows
}

/// The code to recognize `base` in: the picked variant if the model has it,
/// else its first.
pub fn variant<'a>(codes: &'a [String], base: &str, picked: Option<&str>) -> Option<&'a str> {
    let mut variants = codes.iter().filter(|code| base_of(code) == base);
    picked
        .and_then(|picked| {
            variants
                .clone()
                .find(|code| code.eq_ignore_ascii_case(picked))
        })
        .or_else(|| variants.next())
        .map(String::as_str)
}

/// What the installed files in `folder` can recognize.
pub fn library(
    folder: &Path,
    installed: &[Installed],
    variants: &BTreeMap<String, String>,
) -> Library {
    let checked = |file: &Installed| CheckedFile {
        path: folder.join(&file.name),
        size: file.size,
        sha256: file.sha256.clone(),
    };
    let helper = |kind: Kind| {
        installed
            .iter()
            .rev()
            .find(|file| file.kind == kind)
            .map(checked)
    };
    let Some(voice) = helper(Kind::Voice) else {
        return Library::default();
    };
    let paragraphs = helper(Kind::Paragraphs);
    let models = installed_bases(installed)
        .into_iter()
        .filter_map(|base| {
            let file = installed_for(installed, &base)?;
            let picked = variants.get(&base).map(String::as_str);
            let code = variant(&file.codes, &base, picked)?.to_owned();
            let files = ModelFiles {
                code,
                speech: checked(file),
                voice: voice.clone(),
                paragraphs: paragraphs.clone(),
            };
            Some((base, files))
        })
        .collect();
    Library {
        models,
        identifier: helper(Kind::Language).map(|language| IdentifierFiles {
            language,
            voice: voice.clone(),
        }),
    }
}

/// The installed files nothing uses any more now that `new` is there: an
/// older helper of its kind, or a speech model whose every language another
/// one serves.
pub fn superseded(installed: &[Installed], new: &Installed) -> Vec<Installed> {
    installed
        .iter()
        .filter(|file| file.id != new.id && file.kind == new.kind)
        .filter(|file| {
            file.kind != Kind::Speech
                || file.codes.iter().all(|code| {
                    installed.iter().any(|other| {
                        other.id != file.id
                            && (other.id == new.id || other.version > file.version)
                            && other.codes.iter().any(|one| one.eq_ignore_ascii_case(code))
                    })
                })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
