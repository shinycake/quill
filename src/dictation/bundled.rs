//! The three helper models every language needs, shipped inside Quill
//! (`assets/speech`).
//!
//! They are unpacked into the folder of speech models like a downloaded one,
//! and from there on they are one: Telegram's list may bring a newer helper,
//! which replaces the shipped one once it is checked
//! ([`super::catalog::superseded`]).
#![deny(clippy::indexing_slicing)]

use super::catalog::{Installed, Kind, Offer};
use super::store::{self, StoreError};
use crate::ids::FileId;
use std::path::Path;

/// A shipped helper.
struct Helper {
    kind: Kind,
    id: &'static str,
    packed: &'static [u8],
    sha256: &'static str,
    /// The size of Telegram's own download of this very file.
    offered_size: u64,
}

static HELPERS: [Helper; 3] = [
    Helper {
        kind: Kind::Voice,
        id: "quill-voice",
        packed: include_bytes!("../../assets/speech/voice.gz"),
        sha256: "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31",
        offered_size: 1_936_861,
    },
    Helper {
        kind: Kind::Language,
        id: "quill-language",
        packed: include_bytes!("../../assets/speech/language.gz"),
        sha256: "fd4535843d26625a3267b5ca269e145007c62188da718672930bb409653e64bc",
        offered_size: 3_873_157,
    },
    Helper {
        kind: Kind::Paragraphs,
        id: "quill-paragraphs",
        packed: include_bytes!("../../assets/speech/paragraphs.gz"),
        sha256: "0a1d94dd4580a67ba3a38946ff66681e2640bf02e411604410a12b6103896ac9",
        offered_size: 714_848,
    },
];

/// Whether `offer` is a helper Quill ships, and so nothing to download.
pub fn ships(offer: &Offer) -> bool {
    HELPERS
        .iter()
        .any(|helper| helper.kind == offer.kind && helper.offered_size == offer.size)
}

/// Put the shipped helpers into `folder` where `installed` has none of their
/// kind, and add them to it. Waits on the disk.
/// Without a speech model nothing needs them, and nothing is written.
pub fn unpack_missing(folder: &Path, installed: &mut Vec<Installed>) {
    if !installed.iter().any(|file| file.kind == Kind::Speech) {
        return;
    }
    for helper in &HELPERS {
        if installed.iter().any(|file| file.kind == helper.kind) {
            continue;
        }
        match unpack(folder, helper) {
            Ok(file) => installed.push(file),
            Err(error) => log::warn!("dictation: a shipped helper was not unpacked: {error:?}"),
        }
    }
}

fn unpack(folder: &Path, helper: &Helper) -> Result<Installed, StoreError> {
    let offer = Offer {
        id: helper.id.to_owned(),
        file: FileId(0),
        kind: helper.kind,
        codes: Vec::new(),
        size: helper.packed.len() as u64,
        version: 0,
    };
    let mut file = store::install_from(folder, &offer, helper.packed)?;
    if file.sha256 != helper.sha256 {
        let _ = store::remove(folder, &file);
        return Err(StoreError::Damaged);
    }
    file.download_size = helper.offered_size;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_helpers_unpack_once_and_are_the_files_they_should_be() {
        let folder = crate::scratch::unique_dir("quill-speech-helpers");
        let mut installed = Vec::new();
        unpack_missing(&folder, &mut installed);
        assert!(installed.is_empty(), "nothing to help yet");
        let model = Installed {
            id: "en".into(),
            kind: Kind::Speech,
            codes: vec!["en".into()],
            version: 1,
            download_size: 1,
            name: "en.model".into(),
            size: 1,
            sha256: String::new(),
        };
        installed.push(model.clone());
        unpack_missing(&folder, &mut installed);
        installed.remove(0);
        let kinds: Vec<Kind> = installed.iter().map(|file| file.kind).collect();
        assert_eq!(kinds, [Kind::Voice, Kind::Language, Kind::Paragraphs]);
        // The next start finds them, and unpacks nothing again.
        let mut found = store::scan(&folder);
        assert_eq!(found.len(), 3);
        found.push(model.clone());
        unpack_missing(&folder, &mut found);
        assert_eq!(found.len(), 4);
        // One that was lost comes back.
        store::remove(&folder, &installed[0]).unwrap();
        let mut found = store::scan(&folder);
        found.push(model);
        unpack_missing(&folder, &mut found);
        assert_eq!(found.len(), 4);
    }
}
