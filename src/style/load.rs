//! Reading a style file from disk: which one, how much of it, and what is
//! told about it.

use super::file::{FILE_LIMIT, Refused};
use super::notes::{Note, listed};
use super::{Loaded, Style};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The variable that names a style file to draw with. There is no setting
/// yet, so the format is experimental.
pub const FILE_VARIABLE: &str = "QUILL_STYLE_FILE";

/// The file named by [`FILE_VARIABLE`]. Read once: it never changes after
/// launch.
pub fn named_file() -> Option<PathBuf> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        std::env::var_os(FILE_VARIABLE)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    })
    .clone()
}

/// The bytes of the file at `path`, or why it is not read. Blocks: call it
/// off the interface thread. Never more than the limit is read, whatever
/// the file says its size is, and a pipe or a device is not opened.
pub fn read(path: &Path) -> Result<Vec<u8>, Refused> {
    let unreadable = |error: std::io::Error| Refused::Unreadable(error.to_string());
    if !std::fs::metadata(path).map_err(unreadable)?.is_file() {
        return Err(Refused::NotAFile);
    }
    let file = std::fs::File::open(path).map_err(unreadable)?;
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() > FILE_LIMIT {
        return Err(Refused::TooLarge);
    }
    Ok(bytes)
}

/// Read and resolve the style file at `path`.
pub fn load(path: &Path) -> Result<Loaded, Refused> {
    Style::parse(&read(path)?)
}

/// What the log says about a file that was read: nothing for one without
/// notes that is used.
pub fn report(path: &Path, notes: Result<&[Note], &Refused>) -> Option<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match notes {
        Ok([]) => None,
        Ok(notes) => Some(format!("Style file {name}:{}", listed(notes))),
        Err(refused) => Some(format!("Style file {name} is not used: {refused}")),
    }
}
