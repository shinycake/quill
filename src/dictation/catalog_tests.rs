use super::*;
use crate::telegram::envelope::LocalFileState;

fn listed_file(number: i32, id: &str, size: i64) -> ParsedFile {
    ParsedFile {
        id: FileId(number),
        size,
        expected_size: size,
        remote_unique_id: id.into(),
        local: LocalFileState::default(),
    }
}

fn listed(models: &[(&str, &[&str], i32)]) -> ListedModels {
    ListedModels {
        models: models
            .iter()
            .enumerate()
            .map(|(at, (id, codes, version))| ListedModel {
                file: listed_file(at as i32 + 10, id, 30_000_000),
                language_codes: codes.iter().map(|code| (*code).to_owned()).collect(),
                version: *version,
            })
            .collect(),
        language_detection: Some(listed_file(1, "lid", 4_000_000)),
        voice_activity: Some(listed_file(2, "vad", 2_000_000)),
        paragraph_splitting: Some(listed_file(3, "par", 700_000)),
    }
}

fn installed(id: &str, kind: Kind, codes: &[&str], version: i32) -> Installed {
    Installed {
        id: id.into(),
        kind,
        codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        version,
        download_size: 30_000_000,
        name: format!("{id}.model"),
        size: 36_000_000,
        sha256: "00".into(),
    }
}

fn ids(offers: Vec<&Offer>) -> Vec<&str> {
    offers.into_iter().map(|offer| offer.id.as_str()).collect()
}

#[test]
fn each_language_gets_the_newest_file_this_library_reads() {
    let catalog = Catalog::of(&listed(&[
        ("old", &["en", "ru", "uk"], 9),
        ("new", &["uk"], 10),
        ("future", &["ru"], 11),
        ("twin", &["ru"], 9),
    ]));
    assert_eq!(catalog.offer_for("uk").unwrap().id, "new");
    assert_eq!(catalog.offer_for("ru").unwrap().id, "old");
    assert!(catalog.offer("future").is_none(), "not even listed");
    assert!(
        catalog.offer("twin").is_none(),
        "no language is left for it"
    );
    assert_eq!(catalog.bases(), ["en", "ru", "uk"]);
}

#[test]
fn a_model_brings_the_helpers_that_are_not_there_yet() {
    let catalog = Catalog::of(&listed(&[("en-it", &["en", "it"], 10)]));
    assert_eq!(
        ids(catalog.wanted("en-it", &[])),
        ["vad", "lid", "par", "en-it"]
    );
    let have = [installed("vad", Kind::Voice, &[], 0)];
    assert_eq!(ids(catalog.wanted("en-it", &have)), ["lid", "par", "en-it"]);
    assert!(catalog.wanted("gone", &[]).is_empty());
}

#[test]
fn without_a_voice_detector_nothing_is_offered() {
    let mut list = listed(&[("en", &["en"], 10)]);
    list.voice_activity = None;
    assert!(Catalog::of(&list).is_empty());
    assert!(!Catalog::of(&listed(&[("en", &["en"], 10)])).is_empty());
}

#[test]
fn files_that_cannot_be_models_are_left_out() {
    let mut list = listed(&[
        ("huge", &["en"], 10),
        ("", &["it"], 10),
        ("odd", &["../x"], 10),
    ]);
    list.models[0].file.size = i64::MAX;
    assert!(Catalog::of(&list).bases().is_empty());
}

#[test]
fn rows_show_what_is_installed_outdated_or_no_longer_offered() {
    let catalog = Catalog::of(&listed(&[
        ("en-2", &["en", "es"], 10),
        ("uz", &["uz-Latn", "uz-Cyrl"], 10),
    ]));
    let have = [
        installed("en-1", Kind::Speech, &["en"], 9),
        installed("fa", Kind::Speech, &["fa"], 8),
    ];
    let rows = rows(Some(&catalog), &have);
    let states: Vec<_> = rows
        .iter()
        .map(|row| (row.base.as_str(), row.state))
        .collect();
    assert_eq!(
        states,
        [
            ("en", RowState::Outdated),
            ("es", RowState::NotInstalled),
            ("uz", RowState::NotInstalled),
            ("fa", RowState::Installed),
        ]
    );
    assert_eq!(rows[2].codes, ["uz-Latn", "uz-Cyrl"]);
    assert_eq!(rows[0].id, "en-2", "Update downloads the new file");
}

#[test]
fn the_library_uses_the_picked_variant_and_needs_the_voice_detector() {
    let mut have = vec![installed("uz", Kind::Speech, &["uz-Latn", "uz-Cyrl"], 10)];
    let picked = BTreeMap::from([("uz".to_owned(), "uz-cyrl".to_owned())]);
    let folder = Path::new("/speech");
    assert!(library(folder, &have, &picked).models.is_empty());
    have.push(installed("vad", Kind::Voice, &[], 0));
    assert_eq!(library(folder, &have, &picked).models["uz"].code, "uz-Cyrl");
    let plain = library(folder, &have, &BTreeMap::new());
    assert_eq!(plain.models["uz"].code, "uz-Latn");
    assert!(plain.identifier.is_none());
}

#[test]
fn a_model_from_a_newer_library_is_not_loaded_after_a_downgrade() {
    let have = [
        installed("vad", Kind::Voice, &[], 0),
        installed("en", Kind::Speech, &["en"], LIBRARY_VERSION + 1),
    ];
    assert!(
        library(Path::new("/"), &have, &BTreeMap::new())
            .models
            .is_empty()
    );
}

#[test]
fn an_old_file_goes_once_others_serve_all_its_languages() {
    let new = installed("uk-2", Kind::Speech, &["uk"], 10);
    let old = installed("en-uk", Kind::Speech, &["en", "uk"], 9);
    let both = [old.clone(), new.clone()];
    assert!(superseded(&both, &new).is_empty(), "English needs it");
    let english = installed("en-2", Kind::Speech, &["en"], 10);
    let all = [old.clone(), new, english.clone()];
    assert_eq!(superseded(&all, &english), [old]);
    let vad = installed("vad-2", Kind::Voice, &[], 0);
    let helpers = [installed("vad", Kind::Voice, &[], 0), vad.clone()];
    assert_eq!(superseded(&helpers, &vad)[0].id, "vad");
}

#[test]
fn a_shipped_helper_is_downloaded_only_when_telegram_has_a_newer_one() {
    let mut listed = super::ListedModels::default();
    let file = |id: i32, unique: &str, size| crate::telegram::envelope::ParsedFile {
        id: crate::ids::FileId(id),
        size,
        expected_size: size,
        remote_unique_id: unique.into(),
        local: crate::telegram::envelope::LocalFileState::Absent { can_download: true },
    };
    listed.models.push(super::ListedModel {
        file: file(1, "en", 30),
        language_codes: vec!["en".into()],
        version: 1,
    });
    listed.voice_activity = Some(file(2, "telegrams-voice", 1_936_861));
    let shipped = Installed {
        id: "quill-voice".into(),
        kind: Kind::Voice,
        codes: Vec::new(),
        version: 0,
        download_size: 1_936_861,
        name: "voice.model".into(),
        size: 1,
        sha256: String::new(),
    };
    let wanted = |listed: &super::ListedModels| -> Vec<String> {
        Catalog::of(listed)
            .wanted("en", std::slice::from_ref(&shipped))
            .into_iter()
            .map(|offer| offer.id.clone())
            .collect()
    };
    assert_eq!(wanted(&listed), ["en"], "the same file");
    listed.voice_activity = Some(file(2, "telegrams-voice-2", 2_000_000));
    assert_eq!(wanted(&listed), ["telegrams-voice-2", "en"]);
}

/// The codes of every model in tinyasr's models.json on 1 January 2027, a
/// model to a line.
const PUBLISHED: &str = include_str!("../../tests/fixtures/speech/published-codes.txt");

#[test]
fn every_published_code_is_accepted_named_and_found() {
    let lines: Vec<Vec<&str>> = PUBLISHED
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    let names: Vec<String> = (0..lines.len()).map(|at| format!("model-{at}")).collect();
    let models: Vec<(&str, &[&str], i32)> = names
        .iter()
        .zip(&lines)
        .map(|(name, codes)| (name.as_str(), codes.as_slice(), 9))
        .collect();
    let catalog = Catalog::of(&listed(&models));
    let rows = rows(Some(&catalog), &[]);
    for code in lines.iter().flatten() {
        let base = base_of(code);
        let row = rows
            .iter()
            .find(|row| row.base == base)
            .unwrap_or_else(|| panic!("{code} is not offered"));
        assert!(
            row.codes.iter().any(|one| one == code),
            "{code} was dropped"
        );
        assert_eq!(variant(&row.codes, &base, Some(code)), Some(*code));
        assert_ne!(crate::dictation::names::language(&base), base, "{code}");
        assert_eq!(
            crate::dictation::names::variant(code).is_some(),
            code.contains('-'),
            "{code}"
        );
    }
    // What keyboards and systems call them.
    for (tag, code) in [
        ("nb-NO", "no-Bokm\u{e5}l"),
        ("nb", "no-Bokm\u{e5}l"),
        ("no", "no-Bokm\u{e5}l"),
        ("nn_NO.UTF-8", "no-Nynorsk"),
        ("nn", "no-Nynorsk"),
        ("zh-Hant-TW", "zh-Hant"),
        ("zh_HK", "zh-Hant"),
        ("zh-Hans-CN", "zh-Hans"),
        ("zh-CN", "zh-Hans"),
        ("yue-Hant", "yue"),
        ("sr-Latn-RS", "sr-Latn"),
        ("sr-Cyrl-RS", "sr"),
        ("uz-Cyrl-UZ", "uz-Cyrl"),
        ("uz-Latn-UZ", "uz-Latn"),
        ("ckb-IQ", "ku-Sorani"),
        ("ku-Arab-IQ", "ku-Sorani"),
        ("ku-TR", "ku-Kurmanji"),
        ("iw-IL", "he"),
        ("in-ID", "id"),
        ("ar-EG", "ar"),
        ("fa-AF", "fa"),
        ("ja-JP", "ja"),
        ("hi-IN", "hi"),
        ("en-GB", "en"),
        ("pt-BR", "pt"),
    ] {
        let base = base_of(tag);
        let row = rows
            .iter()
            .find(|row| row.base == base)
            .unwrap_or_else(|| panic!("{tag} finds no language"));
        let picked = crate::dictation::language::variants_of([tag.to_owned()]);
        let picked = picked.get(&base).map(String::as_str);
        assert_eq!(variant(&row.codes, &base, picked), Some(code), "{tag}");
    }
}

#[test]
fn a_code_is_words_and_nothing_else() {
    for code in [
        "", "-", "no-", "../en", "en/it", "en it", "\u{301}a", "a\0b",
    ] {
        assert!(!safe_code(code), "{code:?}");
    }
    assert!(!safe_code(&"a".repeat(65)));
    assert!(safe_code("no-Bokma\u{30a}l"), "the ring written apart");
}
