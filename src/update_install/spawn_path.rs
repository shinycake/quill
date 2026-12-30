//! The spelling of an executable's path handed to a new process.
//!
//! `fs::canonicalize` answers in Windows' verbatim namespace
//! (`\\?\C:\…\quill.exe`). Started under that name, the child gets it as
//! `argv[0]`, and Bitdefender flagged the updater's relaunch as malware
//! (#1812). Only the spawn uses the plain spelling: paths that are compared
//! or trusted stay canonical.
#![deny(clippy::indexing_slicing)]

use std::path::Path;

/// Windows' limit for a plain path, in UTF-16 units, its NUL included.
const MAX_PATH: usize = 260;

/// On Windows, `path` without its `\\?\` prefix when the plain spelling names
/// the same file; else, and everywhere else, `path` as it is.
pub(super) fn plain(path: &Path) -> &Path {
    if !cfg!(windows) {
        return path;
    }
    plain_windows(path)
}

/// Windows' rules, compiled everywhere so every platform's tests run them.
fn plain_windows(path: &Path) -> &Path {
    path.to_str()
        .and_then(strip_verbatim_drive)
        .map_or(path, Path::new)
}

/// `X:\…` from `\\?\X:\…`. `None` for every other shape (UNC, volume GUID,
/// not verbatim) and wherever Windows would read the plain path differently.
fn strip_verbatim_drive(path: &str) -> Option<&str> {
    let plain = path.strip_prefix(r"\\?\")?;
    let mut chars = plain.chars();
    if !chars.next()?.is_ascii_alphabetic() || chars.next() != Some(':') {
        return None;
    }
    let below_root = chars.as_str().strip_prefix('\\')?;
    if plain.encode_utf16().count() >= MAX_PATH || plain.contains('/') {
        return None;
    }
    below_root.split('\\').all(reads_the_same).then_some(plain)
}

/// Whether a plain path keeps this component. Windows collapses an empty one,
/// drops trailing dots and spaces (and resolves `.` and `..`, which end in a
/// dot), turns a DOS device name, with or without an extension, into the
/// device, and reads `:` as the end of a device name or the start of a stream.
fn reads_the_same(name: &str) -> bool {
    if name.is_empty() || name.ends_with([' ', '.']) || name.contains(':') {
        return false;
    }
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !matches!(
        port,
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawned(path: &str) -> &str {
        plain_windows(Path::new(path)).to_str().unwrap()
    }

    fn assert_stripped(plain_path: &str) {
        assert_eq!(spawned(&format!(r"\\?\{plain_path}")), plain_path);
    }

    fn assert_kept(path: &str) {
        assert_eq!(spawned(path), path);
    }

    #[test]
    fn a_verbatim_drive_path_is_spawned_plain() {
        assert_stripped(r"C:\Users\alice\AppData\Local\Programs\Quill\quill.exe");
        assert_stripped(r"d:\Quill\quill.exe");
        assert_stripped(r"C:\Program Files\Qüill 漢字 🪶\quill.exe");
    }

    #[test]
    fn the_length_limit_counts_utf16_units() {
        // `filler` repeated, then padded to `units` UTF-16 units in all.
        let of_length = |filler: &str, units: usize| {
            let (head, tail) = (r"C:\", r"\quill.exe");
            let room = units - head.len() - tail.len();
            let width = filler.encode_utf16().count();
            let path = format!(
                "{head}{}{}{tail}",
                filler.repeat(room / width),
                "a".repeat(room % width)
            );
            assert_eq!(path.encode_utf16().count(), units);
            path
        };
        // One byte, two bytes and four bytes (two units) per character.
        for filler in ["a", "é", "🪶"] {
            assert_stripped(&of_length(filler, 259));
            assert_kept(&format!(r"\\?\{}", of_length(filler, 260)));
        }
    }

    #[test]
    fn a_path_windows_would_read_differently_stays_verbatim() {
        for path in [
            r"\\?\UNC\server\share\quill.exe",
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\quill.exe",
            r"\\?\C:quill.exe",
            r"\\?\C:",
            r"\\?\1:\quill.exe",
            r"\\?\é:\quill.exe",
            r"\\?\C:\a/b\quill.exe",
            r"\\?\C:\a\.\quill.exe",
            r"\\?\C:\a\..\quill.exe",
            r"\\?\C:\dir \quill.exe",
            r"\\?\C:\dir.\quill.exe",
            r"\\?\C:\dir\quill.exe ",
            r"\\?\C:\dir\quill.exe.",
            r"\\?\C:\dir\CON:",
            r"\\?\C:\dir\NUL:",
            r"\\?\C:\dir\COM1:",
            r"\\?\C:\dir\NUL :foo",
            r"\\?\C:\dir\quill.exe:stream",
            r"\\?\C:\",
            r"\\?\C:\a\\quill.exe",
            r"\\?\C:\dir\",
        ] {
            assert_kept(path);
        }
    }

    #[test]
    fn a_dos_device_name_stays_verbatim() {
        for name in [
            "CON",
            "PRN",
            "AUX",
            "NUL",
            "nul",
            "con.txt",
            "aux.exe",
            "NUL .txt",
            "COM1",
            "com9",
            "LPT1",
            "LPT9",
            "COM¹",
            "lpt³.log",
            "CONIN$",
            "conout$",
        ] {
            assert_kept(&format!(r"\\?\C:\{name}\quill.exe"));
            assert_kept(&format!(r"\\?\C:\Quill\{name}"));
        }
    }

    #[test]
    fn a_name_that_only_looks_like_a_device_is_stripped() {
        for name in ["CONSOLE", "COM0", "COM10", "LPT0", "LPT10", "NULLIFY"] {
            assert_stripped(&format!(r"C:\{name}\quill.exe"));
        }
    }

    #[test]
    fn a_path_without_the_prefix_is_untouched() {
        assert_kept(r"C:\Quill\quill.exe");
        assert_kept("/usr/local/bin/quill");
        assert_kept("quill.exe");
    }

    #[cfg(not(windows))]
    #[test]
    fn other_platforms_spawn_the_path_as_it_is() {
        let path = Path::new(r"\\?\C:\Quill\quill.exe");
        assert_eq!(plain(path), path);
    }

    #[cfg(windows)]
    #[test]
    fn windows_spawns_the_plain_path() {
        let path = Path::new(r"\\?\C:\Quill\quill.exe");
        assert_eq!(plain(path), Path::new(r"C:\Quill\quill.exe"));
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_unicode_is_untouched() {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(std::ffi::OsStr::from_bytes(b"\\\\?\\C:\\\xff\\quill.exe"));
        assert_eq!(plain_windows(path), path);
    }

    #[cfg(windows)]
    #[test]
    fn a_path_that_is_not_unicode_is_untouched() {
        use std::os::windows::ffi::OsStringExt;
        let mut wide: Vec<u16> = r"\\?\C:\".encode_utf16().collect();
        wide.push(0xD800);
        let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&wide));
        assert_eq!(plain_windows(&path), path);
    }
}
