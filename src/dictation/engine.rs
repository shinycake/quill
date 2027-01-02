//! The speech models behind traits, so the worker's rules are tested
//! without them, and their real implementation over tinyasr.
//!
//! Every file is checked against the length and SHA-256 recorded when it
//! was installed before tinyasr reads it: a damaged size field could ask
//! for more memory than there is, and that ends the process, not a thread.
#![deny(clippy::indexing_slicing)]

use super::words::{Heard, Word};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;

/// A file as it was when it was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedFile {
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
}

/// What recognizes one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFiles {
    /// The language code to ask the model for (`uz-Cyrl`).
    pub code: String,
    pub speech: CheckedFile,
    pub voice: CheckedFile,
    /// Splits long text into paragraphs; the text is one paragraph without.
    pub paragraphs: Option<CheckedFile>,
}

impl ModelFiles {
    /// The same loaded model serves both, whatever the language.
    pub fn same_files(&self, other: &Self) -> bool {
        self.speech == other.speech
            && self.voice == other.voice
            && self.paragraphs == other.paragraphs
    }
}

/// What tells the languages apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentifierFiles {
    pub language: CheckedFile,
    pub voice: CheckedFile,
}

/// Why a model did not load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The file is not what was installed, or the library refuses it: it
    /// has to be downloaded again.
    Damaged(PathBuf),
    /// The file could not be read.
    Unreadable(PathBuf),
}

pub trait Engine: Send + Sync + 'static {
    fn load(&self, files: &ModelFiles) -> Result<Box<dyn Model>, LoadError>;
    fn load_identifier(&self, files: &IdentifierFiles) -> Result<Box<dyn Identifier>, LoadError>;
}

pub trait Model {
    /// Start listening in `code`; `None` when the model lacks it.
    fn listen<'m>(&'m self, code: &str) -> Option<Box<dyn Session + 'm>>;
}

pub trait Session {
    /// 16 kHz mono samples.
    fn push(&mut self, pcm: &[f32]) -> Vec<Heard>;
    fn finish(&mut self) -> Vec<Heard>;
}

pub trait Identifier {
    /// The samples of `pcm` that are speech.
    fn speech(&self, pcm: &[f32]) -> Vec<f32>;
    /// Which of `candidates` is spoken, and how sure that is.
    fn pick(&self, speech: &[f32], candidates: &[String]) -> Option<(String, f32)>;
}

/// `file`, checked: its bytes are the installed ones.
pub fn check(file: &CheckedFile) -> Result<(), LoadError> {
    let unreadable = |_| LoadError::Unreadable(file.path.clone());
    let mut input = std::fs::File::open(&file.path).map_err(unreadable)?;
    if input.metadata().map_err(unreadable)?.len() != file.size {
        return Err(LoadError::Damaged(file.path.clone()));
    }
    let hash = sha256_of(&mut input).map_err(unreadable)?;
    if hash != file.sha256 {
        return Err(LoadError::Damaged(file.path.clone()));
    }
    Ok(())
}

pub fn sha256_of(input: &mut impl Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let read = input.read(&mut buffer)?;
        let Some(bytes) = buffer.get(..read).filter(|bytes| !bytes.is_empty()) else {
            break;
        };
        hasher.update(bytes);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(not(target_arch = "wasm32"))]
pub use real::TinyAsr;

/// The browser demo has no speech models.
#[cfg(target_arch = "wasm32")]
pub struct TinyAsr;

#[cfg(target_arch = "wasm32")]
impl Engine for TinyAsr {
    fn load(&self, files: &ModelFiles) -> Result<Box<dyn Model>, LoadError> {
        Err(LoadError::Unreadable(files.speech.path.clone()))
    }

    fn load_identifier(&self, files: &IdentifierFiles) -> Result<Box<dyn Identifier>, LoadError> {
        Err(LoadError::Unreadable(files.language.path.clone()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod real {
    use super::*;

    /// The library the models are made for. It runs on the worker's own
    /// thread: its extra threads would save a third of the wait for half as
    /// much processor time again.
    pub struct TinyAsr;

    /// Whether the language model's header (after the magic and the version:
    /// mel bands, width, heads, layers, languages) has no zero in it. The
    /// library takes one and then divides by it or picks from no languages.
    pub(super) fn has_dimensions(file: &[u8]) -> bool {
        file.get(8..28).is_some_and(|header| {
            header
                .as_chunks::<4>()
                .0
                .iter()
                .all(|number| number.iter().any(|byte| *byte != 0))
        })
    }

    /// Before the library allocates what the file asks for.
    fn within_limits(file: &CheckedFile) -> Result<(), LoadError> {
        let opened = std::fs::File::open(&file.path)
            .map_err(|_| LoadError::Unreadable(file.path.clone()))?;
        let reader = std::io::BufReader::with_capacity(64 * 1024, opened);
        super::super::model_file::check(reader, file.size).map_err(|reason| {
            log::warn!("dictation: a speech model was refused: {reason}");
            LoadError::Damaged(file.path.clone())
        })
    }

    fn read(file: &CheckedFile) -> Result<Vec<u8>, LoadError> {
        check(file)?;
        std::fs::read(&file.path).map_err(|_| LoadError::Unreadable(file.path.clone()))
    }

    impl Engine for TinyAsr {
        fn load(&self, files: &ModelFiles) -> Result<Box<dyn Model>, LoadError> {
            check(&files.voice)?;
            check(&files.speech)?;
            within_limits(&files.speech)?;
            let mut models = tinyasr::Models::load_file(&files.speech.path, &files.voice.path)
                .map_err(|reason| {
                    log::warn!("dictation: a speech model was refused: {reason}");
                    LoadError::Damaged(files.speech.path.clone())
                })?;
            // Text without paragraphs is still the text.
            if let Some(paragraphs) = &files.paragraphs
                && let Ok(bytes) = read(paragraphs)
                && let Err(reason) = models.set_para(Some(&bytes))
            {
                log::warn!("dictation: the paragraph model was refused: {reason}");
            }
            Ok(Box::new(models))
        }

        fn load_identifier(
            &self,
            files: &IdentifierFiles,
        ) -> Result<Box<dyn Identifier>, LoadError> {
            let refused = |file: &CheckedFile, reason: &str| {
                log::warn!("dictation: a language model was refused: {reason}");
                LoadError::Damaged(file.path.clone())
            };
            let language = read(&files.language)?;
            if !has_dimensions(&language) {
                return Err(refused(&files.language, "a dimension is zero"));
            }
            let mut model = tinyasr::lid::Model::from_bytes(&language)
                .map_err(|reason| refused(&files.language, reason))?;
            model
                .set_vad(&read(&files.voice)?)
                .map_err(|reason| refused(&files.voice, reason))?;
            Ok(Box::new(model))
        }
    }

    impl Model for tinyasr::Models {
        fn listen<'m>(&'m self, code: &str) -> Option<Box<dyn Session + 'm>> {
            tinyasr::Session::new(self, code, Default::default())
                .ok()
                .map(|session| Box::new(session) as Box<dyn Session + 'm>)
        }
    }

    impl Session for tinyasr::Session<'_> {
        fn push(&mut self, pcm: &[f32]) -> Vec<Heard> {
            heard(tinyasr::Session::push(self, pcm))
        }

        fn finish(&mut self) -> Vec<Heard> {
            heard(tinyasr::Session::finish(self))
        }
    }

    impl Identifier for tinyasr::lid::Model {
        fn speech(&self, pcm: &[f32]) -> Vec<f32> {
            tinyasr::lid::Model::speech(self, pcm).unwrap_or_default()
        }

        fn pick(&self, speech: &[f32], candidates: &[String]) -> Option<(String, f32)> {
            let candidates: Vec<&str> = candidates.iter().map(String::as_str).collect();
            self.detect(speech, &candidates)
        }
    }

    fn heard(events: Vec<tinyasr::Event>) -> Vec<Heard> {
        let words = |words: Vec<tinyasr::Word>| -> Vec<Word> {
            words
                .into_iter()
                .filter(|word| !word.text.is_empty())
                .map(|word| Word::new(word.text, word.join))
                .collect()
        };
        events
            .into_iter()
            .filter_map(|event| match event {
                tinyasr::Event::Commit(last) => Some(Heard::Commit(words(last))),
                tinyasr::Event::Replace(all) => Some(Heard::Replace(words(all))),
                tinyasr::Event::Partial { open, tail } => {
                    let mut open = words(open);
                    open.extend(words(tail));
                    Some(Heard::Partial(open))
                }
                tinyasr::Event::Eou { .. } => None,
            })
            .collect()
    }
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod tests {
    use super::*;

    #[test]
    fn a_language_model_without_dimensions_is_refused() {
        let header = |numbers: [u32; 5]| {
            let mut file = b"TLID".to_vec();
            file.extend(1_u32.to_le_bytes());
            file.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
            file
        };
        assert!(real::has_dimensions(&header([80, 192, 4, 3, 37])));
        for zero in 0..5 {
            let mut numbers = [80, 192, 4, 3, 37];
            numbers[zero] = 0;
            assert!(!real::has_dimensions(&header(numbers)), "number {zero}");
        }
        assert!(!real::has_dimensions(b"TLID"));
    }
}
