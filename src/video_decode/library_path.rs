//! Where the `quillvideo` library is looked for (the video player's shim and
//! the sticker decoder are the same file).
#![deny(clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

/// The places it may be, most specific first.
pub(crate) fn library_candidates() -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    candidates_from(
        exe.as_deref().and_then(Path::parent),
        std::env::var_os("QUILL_VIDEO_LIB").map(PathBuf::from),
        cfg!(target_os = "macos"),
    )
}

/// Inside a Mac app bundle only its own signed copy counts: no environment
/// variable or nearby build stands in for `Contents/Frameworks`.
fn candidates_from(dir: Option<&Path>, chosen: Option<PathBuf>, mac: bool) -> Vec<PathBuf> {
    let name = super::library_name();
    if mac
        && let Some(dir) = dir
        && dir.ends_with("Contents/MacOS")
    {
        return vec![dir.with_file_name("Frameworks").join(name)];
    }
    let mut out: Vec<PathBuf> = chosen.into_iter().collect();
    if let Some(dir) = dir {
        out.push(dir.join(name));
        out.push(dir.join("lib").join(name));
        out.push(dir.join("../Frameworks").join(name));
        for ancestor in dir.ancestors() {
            let prefix = ancestor.join("vendor/ffmpeg/prefix");
            out.push(prefix.join("lib").join(name));
            out.push(prefix.join("bin").join(name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::candidates_from;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_mac_app_loads_only_the_library_inside_it() {
        let dir = Path::new("/work/dist/Quill.app/Contents/MacOS");
        let found = candidates_from(Some(dir), Some("/elsewhere/lib.dylib".into()), true);
        let name = crate::video_decode::library_name();
        assert_eq!(
            found,
            [PathBuf::from("/work/dist/Quill.app/Contents/Frameworks").join(name)]
        );
    }

    #[test]
    fn outside_a_bundle_the_chosen_library_comes_first_then_nearby_builds() {
        let dir = Path::new("/work/target/debug");
        let found = candidates_from(Some(dir), Some("/chosen".into()), true);
        let name = crate::video_decode::library_name();
        assert_eq!(found.first(), Some(&PathBuf::from("/chosen")));
        assert!(found.contains(&Path::new("/work/vendor/ffmpeg/prefix/lib").join(name)));
    }
}
