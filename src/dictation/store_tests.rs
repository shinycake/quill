use super::*;
use crate::ids::FileId;
use crate::scratch::unique_dir;
use flate2::Compression;
use flate2::write::GzEncoder;

const PAYLOAD: &[u8] = b"weights weights weights weights";

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

/// A download of `bytes` in a folder of its own, and the offer for it.
fn download(bytes: &[u8]) -> (PathBuf, PathBuf, Offer) {
    let root = unique_dir("quill-speech-store");
    let from = root.join("download.gz");
    fs::write(&from, bytes).unwrap();
    let offer = Offer {
        id: "AgAD_x/..".into(), // named speech-8a11….model
        file: FileId(7),
        kind: Kind::Speech,
        codes: vec!["en".into(), "it".into()],
        size: bytes.len() as u64,
        version: 10,
    };
    (folder(&root), from, offer)
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn a_download_is_unpacked_and_found_again() {
    let (folder, from, offer) = download(&gzip(PAYLOAD));
    let installed = install(&folder, &offer, &from).unwrap();
    assert_eq!(fs::read(folder.join(&installed.name)).unwrap(), PAYLOAD);
    assert_eq!(installed.size, PAYLOAD.len() as u64);
    assert_eq!(scan(&folder), std::slice::from_ref(&installed));
    // What the engine checks before it loads the file.
    let checked = crate::dictation::engine::CheckedFile {
        path: folder.join(&installed.name),
        size: installed.size,
        sha256: installed.sha256.clone(),
    };
    assert_eq!(crate::dictation::engine::check(&checked), Ok(()));
    let mut bytes = PAYLOAD.to_vec();
    bytes[3] ^= 1;
    fs::write(&checked.path, bytes).unwrap();
    assert!(
        crate::dictation::engine::check(&checked).is_err(),
        "one bit"
    );
    remove(&folder, &installed).unwrap();
    assert!(names(&folder).is_empty());
    remove(&folder, &installed).unwrap();
}

#[test]
fn a_damaged_download_leaves_nothing_behind() {
    let whole = gzip(PAYLOAD);
    let (folder, from, mut offer) = download(&whole[..whole.len() - 6]);
    assert_eq!(
        install(&folder, &offer, &from),
        Err(StoreError::Damaged),
        "cut short"
    );
    offer.size += 1;
    assert_eq!(
        install(&folder, &offer, &from),
        Err(StoreError::Damaged),
        "not the size that was offered"
    );
    assert!(names(&folder).is_empty());
    let (folder, from, offer) = download(&gzip(b""));
    assert_eq!(install(&folder, &offer, &from), Err(StoreError::Damaged));
    assert!(names(&folder).is_empty());
}

#[test]
fn what_a_broken_off_install_left_is_cleared() {
    let (folder, from, offer) = download(&gzip(PAYLOAD));
    let installed = install(&folder, &offer, &from).unwrap();
    let note = installed.name.replace(".model", ".json");
    // Disks list files in different orders.
    for backwards in [false, true] {
        fs::write(folder.join("speech-1.part"), b"half").unwrap();
        fs::write(folder.join("speech-2.model"), b"no note").unwrap();
        fs::write(folder.join("speech-3.json"), b"no model").unwrap();
        fs::write(folder.join("speech-4.model"), b"bad note").unwrap();
        fs::write(folder.join("speech-4.json"), b"{").unwrap();
        let mut paths: Vec<PathBuf> = names(&folder)
            .iter()
            .map(|name| folder.join(name))
            .collect();
        paths.sort();
        if backwards {
            paths.reverse();
        }
        assert_eq!(clear(paths), std::slice::from_ref(&installed));
        assert_eq!(names(&folder), [note.clone(), installed.name.clone()]);
    }
    // A model that lost its end is no model.
    fs::write(folder.join(&installed.name), b"short").unwrap();
    assert!(scan(&folder).is_empty());
}

#[test]
fn a_full_disk_is_told_from_a_damaged_file() {
    struct Full;
    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::StorageFull.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(copy(&mut { PAYLOAD }, &mut Full), Err(StoreError::NoSpace));
    let (_, _, offer) = download(&gzip(PAYLOAD));
    assert!(has_room(None, &[&offer]), "unknown room is tried");
    assert!(!has_room(Some(SPARE), &[&offer]));
    assert!(has_room(Some(SPARE * 2), &[&offer]));
}

#[test]
fn a_missing_folder_holds_no_models() {
    assert!(scan(&unique_dir("quill-speech-none").join("speech")).is_empty());
}
