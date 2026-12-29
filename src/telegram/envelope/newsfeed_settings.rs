//! The TDLib 1.8.73 Newsfeed objects around the feeds themselves: the
//! account's settings, the channels hidden from the recommended feed, and
//! translated posts.
use super::*;
use crate::text::TextEntity;
use serde_json::Value;

/// Which joined channels `getNewsfeed` covers, as `newsfeedSettings` says and
/// `setNewsfeedSources` changes. Channels hidden from chat lists always count.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsfeedSources {
    pub exclude_archived_chats: bool,
    /// Empty: every joined channel.
    pub chat_folder_ids: Vec<i32>,
}

/// How recommended posts are translated by themselves, as `newsfeedSettings`
/// says and `setRecommendedNewsfeedTranslationSettings` changes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsfeedTranslationRules {
    /// The language to translate to; empty: posts are not translated.
    pub language_code: String,
    /// The languages left alone.
    pub do_not_translate: Vec<String>,
}

impl NewsfeedTranslationRules {
    pub fn is_on(&self) -> bool {
        !self.language_code.is_empty()
    }
}

/// `newsfeedSettings`: the account's, on every device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsfeedSettings {
    pub sources: NewsfeedSources,
    /// The recommended feed was the tab picked last.
    pub is_recommended_newsfeed_selected: bool,
    pub use_expanded_view: bool,
    pub translation: NewsfeedTranslationRules,
}

impl Default for NewsfeedSettings {
    /// What TDLib starts from (`NewsFeedSettings.h`).
    fn default() -> Self {
        Self {
            sources: NewsfeedSources::default(),
            is_recommended_newsfeed_selected: true,
            use_expanded_view: false,
            translation: NewsfeedTranslationRules::default(),
        }
    }
}

/// `newsfeedHiddenChat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewsfeedHiddenChat {
    pub chat_id: i64,
    /// Unix time.
    pub hide_date: i32,
}

/// `newsfeedHiddenChats`: a page of the channels hidden from the
/// recommended feed, the last hidden first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsfeedHiddenChats {
    /// Approximate.
    pub total_count: i32,
    pub chats: Vec<NewsfeedHiddenChat>,
    /// Empty: no more pages.
    pub next_offset: String,
}

/// One `formattedText` of a `translateNewsfeedMessages` answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsfeedTranslatedText {
    pub text: String,
    pub entities: Vec<TextEntity>,
}

fn field_list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn field_true(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// `newsfeedSettings`.
pub(crate) fn parse_newsfeed_settings(
    value: Option<&Value>,
) -> Result<NewsfeedSettings, ParseError> {
    let value = value
        .filter(|v| v.get("@type").and_then(Value::as_str) == Some("newsfeedSettings"))
        .ok_or(ParseError::MissingField)?;
    Ok(NewsfeedSettings {
        sources: NewsfeedSources {
            exclude_archived_chats: field_true(value, "exclude_archived_chats"),
            chat_folder_ids: field_list(value, "chat_folder_ids")
                .map(|id| json_i32(Some(id), 0))
                .collect(),
        },
        is_recommended_newsfeed_selected: field_true(value, "is_recommended_newsfeed_selected"),
        use_expanded_view: field_true(value, "use_expanded_view"),
        translation: NewsfeedTranslationRules {
            language_code: json_field_str(value, "recommended_newsfeed_translation_language_code"),
            do_not_translate: field_list(
                value,
                "recommended_newsfeed_do_not_translate_language_codes",
            )
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        },
    })
}

/// `newsfeedHiddenChats`.
pub(crate) fn parse_newsfeed_hidden_chats(value: &Value) -> NewsfeedHiddenChats {
    NewsfeedHiddenChats {
        total_count: json_i32(value.get("total_count"), 0),
        chats: field_list(value, "chats")
            .filter_map(|chat| {
                Some(NewsfeedHiddenChat {
                    chat_id: int53(chat.get("chat_id")).ok()?,
                    hide_date: json_i32(chat.get("hide_date"), 0),
                })
            })
            .collect(),
        next_offset: json_field_str(value, "next_offset"),
    }
}

/// `formattedTexts`. Every entry keeps its place, an empty one too: the texts
/// pair up with the messages asked by position.
pub(crate) fn parse_newsfeed_translated_texts(value: &Value) -> Vec<NewsfeedTranslatedText> {
    field_list(value, "texts")
        .map(|formatted| {
            let text = parse_formatted_text(Some(formatted));
            let entities = parse_text_entities(&text, Some(formatted));
            NewsfeedTranslatedText { text, entities }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_update_newsfeed_settings() {
        let json = r#"{"@type":"updateNewsfeedSettings","settings":{"@type":"newsfeedSettings","exclude_archived_chats":true,"chat_folder_ids":[3,5],"is_recommended_newsfeed_selected":false,"use_expanded_view":true,"recommended_newsfeed_translation_language_code":"en","recommended_newsfeed_do_not_translate_language_codes":["he","ru"]}}"#;
        assert_eq!(
            parse_envelope(json).unwrap().payload,
            EnvelopePayload::Newsfeed(NewsfeedPayload::UpdateSettings(NewsfeedSettings {
                sources: NewsfeedSources {
                    exclude_archived_chats: true,
                    chat_folder_ids: vec![3, 5],
                },
                is_recommended_newsfeed_selected: false,
                use_expanded_view: true,
                translation: NewsfeedTranslationRules {
                    language_code: "en".into(),
                    do_not_translate: vec!["he".into(), "ru".into()],
                },
            }))
        );
        let bad = r#"{"@type":"updateNewsfeedSettings","settings":null}"#;
        assert!(parse_envelope(bad).is_err());
    }

    #[test]
    fn parse_newsfeed_hidden_chats_and_translated_texts() {
        let json = r#"{"@type":"newsfeedHiddenChats","@extra":"4","total_count":9,"chats":[{"@type":"newsfeedHiddenChat","chat_id":-1002,"hide_date":1700000100},{"@type":"newsfeedHiddenChat","chat_id":-1001,"hide_date":1700000000}],"next_offset":"more"}"#;
        assert_eq!(
            parse_envelope(json).unwrap().payload,
            EnvelopePayload::Newsfeed(NewsfeedPayload::HiddenChats(NewsfeedHiddenChats {
                total_count: 9,
                chats: vec![
                    NewsfeedHiddenChat {
                        chat_id: -1002,
                        hide_date: 1700000100,
                    },
                    NewsfeedHiddenChat {
                        chat_id: -1001,
                        hide_date: 1700000000,
                    },
                ],
                next_offset: "more".into(),
            }))
        );

        // An empty text keeps its place: the texts pair up by position.
        let json = r#"{"@type":"formattedTexts","@extra":"5","texts":[{"@type":"formattedText","text":"","entities":[]},{"@type":"formattedText","text":"hello","entities":[{"@type":"textEntity","offset":0,"length":5,"type":{"@type":"textEntityTypeBold"}}]}]}"#;
        let EnvelopePayload::Newsfeed(NewsfeedPayload::TranslatedTexts(texts)) =
            parse_envelope(json).unwrap().payload
        else {
            panic!("expected TranslatedTexts");
        };
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0].text, "");
        assert_eq!(texts[1].text, "hello");
        assert_eq!(texts[1].entities.len(), 1);
    }
}
