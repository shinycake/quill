//! Writing the updater's own small files: plans, claims, receipts.
#![deny(clippy::indexing_slicing)]

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// A new file only this user can read, with `bytes` written and synced.
pub(super) fn create_private(path: &Path, bytes: &[u8]) -> io::Result<File> {
    create_private_with(path, |file| file.write_all(bytes))
}

pub(super) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    create_private(path, bytes).map(drop)
}

/// A file that could not be filled (a full disk) is deleted again. Half a
/// claim would read as an update being handed over, so the next start would
/// exit, and once stale it would take the ready plan with it.
fn create_private_with(
    path: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    match fill(&mut file).and_then(|()| file.sync_all()) {
        Ok(()) => Ok(file),
        Err(error) => {
            // Closed first: Windows keeps an open file's name taken.
            drop(file);
            let _ = super::swap::remove_any(path);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_file_the_disk_had_no_room_for_does_not_stay_half_written() {
        let path = crate::scratch::unique_dir("quill-private-file").join("plan.claim");
        let full = create_private_with(&path, |file| {
            file.write_all(b"{\"target\":")?;
            Err(io::ErrorKind::StorageFull.into())
        });
        assert_eq!(full.unwrap_err().kind(), io::ErrorKind::StorageFull);
        assert!(!path.exists());
        write_private(&path, b"{}").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{}");
        // A file that was there already is someone else's: left alone.
        assert!(write_private(&path, b"other").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{}");
    }
}
