//! The folder of speech models: `<app data>/speech`, shared by all accounts
//! and outside every folder the media cleanup or a log-out empties.
//!
//! Each model is two files: the unpacked model and its note
//! ([`Installed`] as JSON). The note is written last, so a model without
//! one is half-installed and goes at the next [`scan`]. Everything here
//! waits on the disk: call it off the UI thread.
#![deny(clippy::indexing_slicing)]

use super::catalog::{Installed, Kind, Offer};
use super::engine::sha256_of;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MODEL: &str = "model";
const NOTE: &str = "json";
const PART: &str = "part";
/// Room left on the disk after a download, for everything else.
const SPARE: u64 = 200 * 1024 * 1024;
/// Windows lets a virus scanner hold a new file for a moment.
const RENAME_BUDGET: Duration = Duration::from_millis(500);

/// Why a model was not installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    NoSpace,
    /// The download is not the file that was offered, or does not unpack.
    Damaged,
    Disk,
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::NoSpace,
            _ => Self::Disk,
        }
    }
}

pub fn folder(app_root: &Path) -> PathBuf {
    app_root.join("speech")
}

/// Whether `free` bytes hold `offers`: each once as downloaded and once
/// unpacked, a little larger. An unknown amount of room is tried.
pub fn has_room(free: Option<u64>, offers: &[&Offer]) -> bool {
    let needed = offers
        .iter()
        .map(|offer| offer.size.saturating_mul(5) / 2)
        .fold(SPARE, u64::saturating_add);
    free.is_none_or(|free| free >= needed)
}

/// The installed models. What a broken-off install left is removed.
pub fn scan(folder: &Path) -> Vec<Installed> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    clear(entries.flatten().map(|entry| entry.path()).collect())
}

/// [`scan`] of the files `paths`, in whatever order the disk lists them: a
/// model that goes takes its note along.
fn clear(paths: Vec<PathBuf>) -> Vec<Installed> {
    let mut installed = Vec::new();
    for path in &paths {
        match path.extension().and_then(|extension| extension.to_str()) {
            Some(MODEL) => match read_note(path) {
                Some(note) => installed.push(note),
                None => {
                    let _ = fs::remove_file(path.with_extension(NOTE));
                    let _ = fs::remove_file(path);
                }
            },
            Some(NOTE) if !path.with_extension(MODEL).exists() => {
                let _ = fs::remove_file(path);
            }
            Some(PART) => {
                let _ = fs::remove_file(path);
            }
            _ => {}
        }
    }
    installed.sort_by(|a, b| (a.version, &a.id).cmp(&(b.version, &b.id)));
    installed
}

/// The note of the model at `path`, if it is that model's.
fn read_note(path: &Path) -> Option<Installed> {
    let note: Installed =
        serde_json::from_slice(&fs::read(path.with_extension(NOTE)).ok()?).ok()?;
    let length = fs::metadata(path).ok()?.len();
    (path.file_name()?.to_str()? == note.name && length == note.size).then_some(note)
}

/// Unpack the download at `from` and keep it as the model `offer`.
pub fn install(folder: &Path, offer: &Offer, from: &Path) -> Result<Installed, StoreError> {
    let input = fs::File::open(from)?;
    if input.metadata()?.len() != offer.size {
        return Err(StoreError::Damaged);
    }
    install_from(folder, offer, input)
}

/// [`install`] from the packed bytes `packed` reads.
pub fn install_from(
    folder: &Path,
    offer: &Offer,
    packed: impl Read,
) -> Result<Installed, StoreError> {
    fs::create_dir_all(folder)?;
    let mut input = BufReader::new(packed);
    let name = file_name(offer);
    let path = folder.join(&name);
    let part = path.with_extension(PART);
    let unpacked = unpack(&mut input, &part, offer.kind.max_size()).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })?;
    let sha256 = sha256_of(&mut fs::File::open(&part)?)?;
    let note = Installed {
        id: offer.id.clone(),
        kind: offer.kind,
        codes: offer.codes.clone(),
        version: offer.version,
        download_size: offer.size,
        name,
        size: unpacked,
        sha256,
    };
    crate::fs_retry::rename_retrying(&part, &path, RENAME_BUDGET)?;
    if let Err(error) = crate::settings::write_json_atomic(&path.with_extension(NOTE), &note) {
        let _ = fs::remove_file(&path);
        return Err(error.into());
    }
    Ok(note)
}

/// Named by the id's hash: an id is no file name on every system.
fn file_name(offer: &Offer) -> String {
    let kind = match offer.kind {
        Kind::Speech => "speech",
        Kind::Voice => "voice",
        Kind::Language => "language",
        Kind::Paragraphs => "paragraphs",
    };
    let hash: String = Sha256::digest(offer.id.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{kind}-{hash}.{MODEL}")
}

/// Write what `input` holds (gzipped, as Telegram serves it, or plain) to
/// `to`, no more than `most`, and flush it to the disk; its length.
fn unpack(input: &mut BufReader<impl Read>, to: &Path, most: u64) -> Result<u64, StoreError> {
    let gzipped = io::BufRead::fill_buf(input)?.starts_with(&[0x1f, 0x8b]);
    let mut output = BufWriter::new(fs::File::create(to)?);
    // One byte past the limit tells a file at the limit from a bomb.
    let written = if gzipped {
        let mut unpacked = flate2::bufread::MultiGzDecoder::new(input).take(most + 1);
        copy(&mut unpacked, &mut output)?
    } else {
        copy(&mut input.take(most + 1), &mut output)?
    };
    if written == 0 || written > most {
        return Err(StoreError::Damaged);
    }
    let file = output.into_inner().map_err(|error| error.into_error())?;
    file.sync_all()?;
    Ok(written)
}

/// `io::copy` that tells a stream that does not unpack from a full disk.
fn copy(input: &mut impl Read, output: &mut impl Write) -> Result<u64, StoreError> {
    let mut buffer = vec![0; 128 * 1024];
    let mut written = 0;
    loop {
        let read = match input.read(&mut buffer) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(StoreError::Damaged),
        };
        let Some(bytes) = buffer.get(..read).filter(|bytes| !bytes.is_empty()) else {
            return Ok(written);
        };
        output.write_all(bytes)?;
        written += bytes.len() as u64;
    }
}

/// Delete one model. Its note goes first, so a half-deleted model is never
/// taken for a good one.
pub fn remove(folder: &Path, file: &Installed) -> io::Result<()> {
    let path = folder.join(&file.name);
    for path in [path.with_extension(NOTE), path] {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
