//! Names of the languages and variants the models have.
#![deny(clippy::indexing_slicing)]

use crate::translate::{language_native_name, normalize_code};

/// Languages with a model that the translation list does not have.
const MORE: &[(&str, &str)] = &[
    ("as", "অসমীয়া"),
    ("ba", "Башҡортса"),
    ("hr", "Hrvatski"),
    ("bs", "Bosanski"),
    ("ku", "Kurdî"),
    ("nn", "Nynorsk"),
    ("or", "ଓଡ଼ିଆ"),
    ("tt", "Татарча"),
    ("tk", "Türkmençe"),
    ("yue", "粵語"),
];

/// The language's own name for itself.
pub fn language(base: &str) -> String {
    if let Some((_, name)) = MORE.iter().find(|(code, _)| *code == base) {
        return (*name).to_owned();
    }
    match normalize_code(base) {
        Some(code) => language_native_name(code),
        None => base.to_owned(),
    }
}

/// What tells `code` from the other variants of its language: the name of a
/// script, else the subtags as they are (`Sorani`, `Bokmål`, `EG`).
pub fn variant(code: &str) -> Option<String> {
    let (_, rest) = code.split_once('-')?;
    let names: Vec<&str> = rest
        .split('-')
        .map(|part| match part {
            "Latn" => "Latin",
            "Cyrl" => "Cyrillic",
            "Arab" => "Arabic",
            "Deva" => "Devanagari",
            "Hans" => "简体",
            "Hant" => "繁體",
            "Hira" => "ひらがな",
            "Kana" => "カタカナ",
            other => other,
        })
        .collect();
    Some(names.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_with_a_model_has_a_name() {
        // The languages of tinyasr's models.json on 1 January 2027.
        let all = "am ar be bg sr hr bs sl mk bn el en es it pt fa km ru uk fr de gu pa si or as \
                   he hi mr ur hu fi et id ms ja ka hy kk ky ko ku lt lv mn my nl sv no da is af \
                   pl cs sk ro sq ta te kn ml tg th lo tk tr az tt ba uz vi yue zh";
        for base in all.split_whitespace() {
            assert_ne!(language(base), base, "{base} shows its code");
        }
        assert_eq!(language("it"), "Italiano");
        assert_eq!(language("xx"), "xx");
    }

    #[test]
    fn variants_name_their_script() {
        assert_eq!(variant("uz-Cyrl").as_deref(), Some("Cyrillic"));
        assert_eq!(variant("ku-Sorani").as_deref(), Some("Sorani"));
        assert_eq!(variant("en"), None);
    }
}
