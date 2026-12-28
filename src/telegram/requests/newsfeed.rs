//! Builders for the TDLib 1.8.73 Newsfeed methods and
//! `toggleChatIsHiddenFromChatLists` (`schema/td_api.tl`, the block after
//! `getChatHistory`, the sponsored block and the block after `leaveChat`).
use super::MessageSource;
use crate::ids::RequestId;
use crate::telegram::envelope::{NewsfeedPosition, NewsfeedRecommendation, NewsfeedSources};
use serde_json::{Value, json};

/// The largest `getNewsfeed` page (`limit` "can't be greater than 100").
pub const NEWSFEED_PAGE_MAX: i32 = 100;
/// The largest recommended list (`limit` 1-200).
pub const RECOMMENDED_NEWSFEED_MAX: i32 = 200;
/// The largest `getNewsfeedHiddenChats` page (`limit` "up to 100").
pub const NEWSFEED_HIDDEN_CHATS_PAGE_MAX: i32 = 100;
/// The most messages one `translateNewsfeedMessages` takes; TDLib refuses
/// more with 400.
pub const NEWSFEED_TRANSLATE_MAX: usize = 20;

/// The file kinds `newsfeedActionOpenMedia` accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NewsfeedMediaType {
    Animation,
    Audio,
    Document,
    Photo,
    Video,
    VideoNote,
    VoiceNote,
}

impl NewsfeedMediaType {
    /// The `FileType` constructor.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Animation => "fileTypeAnimation",
            Self::Audio => "fileTypeAudio",
            Self::Document => "fileTypeDocument",
            Self::Photo => "fileTypePhoto",
            Self::Video => "fileTypeVideo",
            Self::VideoNote => "fileTypeVideoNote",
            Self::VoiceNote => "fileTypeVoiceNote",
        }
    }
}

/// `NewsfeedAction`: what the person did with a feed message or chat that
/// the server cannot see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NewsfeedAction {
    ShareMessage,
    CopyMessageLink,
    /// `is_in_app`: opened in the in-app browser, not an external one.
    OpenLink {
        is_in_app: bool,
    },
    OpenMedia {
        file_type: NewsfeedMediaType,
    },
    OpenChat,
    OpenMessage,
    OpenInstantView,
}

impl NewsfeedAction {
    fn value(self) -> Value {
        match self {
            Self::ShareMessage => json!({ "@type": "newsfeedActionShareMessage" }),
            Self::CopyMessageLink => json!({ "@type": "newsfeedActionCopyMessageLink" }),
            Self::OpenLink { is_in_app } => json!({
                "@type": "newsfeedActionOpenLink",
                "is_in_app": is_in_app,
            }),
            Self::OpenMedia { file_type } => json!({
                "@type": "newsfeedActionOpenMedia",
                "file_type": { "@type": file_type.type_name() },
            }),
            Self::OpenChat => json!({ "@type": "newsfeedActionOpenChat" }),
            Self::OpenMessage => json!({ "@type": "newsfeedActionOpenMessage" }),
            Self::OpenInstantView => json!({ "@type": "newsfeedActionOpenInstantView" }),
        }
    }
}

/// `newsfeedPosition` input; `None` is null.
fn position_value(position: Option<&NewsfeedPosition>) -> Value {
    position.map_or(Value::Null, |position| {
        json!({
            "@type": "newsfeedPosition",
            "date": position.date,
            "chat_id": position.chat_id,
            "message_id": position.message_id,
        })
    })
}

/// `newsfeedRecommendation` input; `None` is null. `recommendation_id` is
/// an int64, sent as a string.
pub(crate) fn recommendation_value(recommendation: Option<&NewsfeedRecommendation>) -> Value {
    recommendation.map_or(Value::Null, |recommendation| {
        json!({
            "@type": "newsfeedRecommendation",
            "recommendation_id": recommendation.recommendation_id.to_string(),
            "rank": recommendation.rank,
        })
    })
}

/// `getNewsfeed from_position:newsfeedPosition from_read_position:Bool
/// offset:int32 limit:int32 = Messages;` The channels it covers are the
/// account's [`set_newsfeed_sources`].
pub fn get_newsfeed(
    extra: RequestId,
    from_position: Option<&NewsfeedPosition>,
    from_read_position: bool,
    offset: i32,
    limit: i32,
) -> String {
    json!({
        "@type": "getNewsfeed",
        "@extra": extra.as_extra(),
        "from_position": position_value(from_position),
        "from_read_position": from_read_position,
        "offset": offset,
        "limit": limit,
    })
    .to_string()
}

/// `readNewsfeed position:newsfeedPosition = Ok;`
pub fn read_newsfeed(extra: RequestId, position: &NewsfeedPosition) -> String {
    json!({
        "@type": "readNewsfeed",
        "@extra": extra.as_extra(),
        "position": position_value(Some(position)),
    })
    .to_string()
}

/// `getRecommendedNewsfeed limit:int32 refresh:Bool = NewsfeedRecommendations;`
pub fn get_recommended_newsfeed(extra: RequestId, limit: i32, refresh: bool) -> String {
    json!({
        "@type": "getRecommendedNewsfeed",
        "@extra": extra.as_extra(),
        "limit": limit,
        "refresh": refresh,
    })
    .to_string()
}

/// `searchRecommendedNewsfeed query:string limit:int32 = NewsfeedRecommendations;`
pub fn search_recommended_newsfeed(extra: RequestId, query: &str, limit: i32) -> String {
    json!({
        "@type": "searchRecommendedNewsfeed",
        "@extra": extra.as_extra(),
        "query": query,
        "limit": limit,
    })
    .to_string()
}

/// `getNewsfeedInterestCategories = NewsfeedInterestCategories;`
pub fn get_newsfeed_interest_categories(extra: RequestId) -> String {
    json!({
        "@type": "getNewsfeedInterestCategories",
        "@extra": extra.as_extra(),
    })
    .to_string()
}

/// `setNewsfeedInterestCategories category_ids:vector<int32> = Ok;`
pub fn set_newsfeed_interest_categories(extra: RequestId, category_ids: &[i32]) -> String {
    json!({
        "@type": "setNewsfeedInterestCategories",
        "@extra": extra.as_extra(),
        "category_ids": category_ids,
    })
    .to_string()
}

/// `setNewsfeedSources exclude_archived_chats:Bool
/// chat_folder_ids:vector<int32> = Ok;` No folder means every joined channel.
pub fn set_newsfeed_sources(extra: RequestId, sources: &NewsfeedSources) -> String {
    json!({
        "@type": "setNewsfeedSources",
        "@extra": extra.as_extra(),
        "exclude_archived_chats": sources.exclude_archived_chats,
        "chat_folder_ids": sources.chat_folder_ids,
    })
    .to_string()
}

/// `setNewsfeedRecommendedTabSelected is_selected:Bool = Ok;` Only for a tab
/// the user picked.
pub fn set_newsfeed_recommended_tab_selected(extra: RequestId, is_selected: bool) -> String {
    json!({
        "@type": "setNewsfeedRecommendedTabSelected",
        "@extra": extra.as_extra(),
        "is_selected": is_selected,
    })
    .to_string()
}

/// `setNewsfeedExpandedView use_expanded_view:Bool = Ok;`
pub fn set_newsfeed_expanded_view(extra: RequestId, use_expanded_view: bool) -> String {
    json!({
        "@type": "setNewsfeedExpandedView",
        "@extra": extra.as_extra(),
        "use_expanded_view": use_expanded_view,
    })
    .to_string()
}

/// `setNewsfeedChatIsHidden chat_id:int53 is_hidden:Bool = Ok;` Hides a
/// channel from the recommended feed and its search; `getNewsfeed` keeps it.
pub fn set_newsfeed_chat_is_hidden(extra: RequestId, chat_id: i64, is_hidden: bool) -> String {
    json!({
        "@type": "setNewsfeedChatIsHidden",
        "@extra": extra.as_extra(),
        "chat_id": chat_id,
        "is_hidden": is_hidden,
    })
    .to_string()
}

/// `getNewsfeedHiddenChats query:string offset:string limit:int32 =
/// NewsfeedHiddenChats;` An empty `query` lists every hidden channel.
pub fn get_newsfeed_hidden_chats(
    extra: RequestId,
    query: &str,
    offset: &str,
    limit: i32,
) -> String {
    json!({
        "@type": "getNewsfeedHiddenChats",
        "@extra": extra.as_extra(),
        "query": query,
        "offset": offset,
        "limit": limit.clamp(1, NEWSFEED_HIDDEN_CHATS_PAGE_MAX),
    })
    .to_string()
}

/// `setRecommendedNewsfeedTranslationSettings language_code:string
/// do_not_translate_language_codes:vector<string> = Ok;` An empty
/// `language_code` turns automatic translation off; the list replaces the
/// previous one.
pub fn set_recommended_newsfeed_translation_settings(
    extra: RequestId,
    language_code: &str,
    do_not_translate_language_codes: &[String],
) -> String {
    json!({
        "@type": "setRecommendedNewsfeedTranslationSettings",
        "@extra": extra.as_extra(),
        "language_code": language_code,
        "do_not_translate_language_codes": do_not_translate_language_codes,
    })
    .to_string()
}

/// `translateNewsfeedMessages message_full_ids:vector<messageFullId>
/// to_language_code:string = FormattedTexts;` `messages` are chat and message
/// ids. `None` for more than [`NEWSFEED_TRANSLATE_MAX`]: the answer pairs up
/// with the request by position, so the list is never cut short here.
pub fn translate_newsfeed_messages(
    extra: RequestId,
    messages: &[(i64, i64)],
    to_language_code: &str,
) -> Option<String> {
    if messages.len() > NEWSFEED_TRANSLATE_MAX {
        return None;
    }
    let message_full_ids: Vec<Value> = messages
        .iter()
        .map(|(chat_id, message_id)| {
            json!({
                "@type": "messageFullId",
                "chat_id": chat_id,
                "message_id": message_id,
            })
        })
        .collect();
    let request = json!({
        "@type": "translateNewsfeedMessages",
        "@extra": extra.as_extra(),
        "message_full_ids": message_full_ids,
        "to_language_code": to_language_code,
    });
    Some(request.to_string())
}

/// `setNewsfeedMessageInterest chat_id:int53 message_id:int53
/// is_interesting:Bool = Ok;`
pub fn set_newsfeed_message_interest(
    extra: RequestId,
    chat_id: i64,
    message_id: i64,
    is_interesting: bool,
) -> String {
    json!({
        "@type": "setNewsfeedMessageInterest",
        "@extra": extra.as_extra(),
        "chat_id": chat_id,
        "message_id": message_id,
        "is_interesting": is_interesting,
    })
    .to_string()
}

/// What one `sendNewsfeedEvent` reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewsfeedEvent {
    pub chat_id: i64,
    /// 0 for an `OpenChat` not tied to a message.
    pub message_id: i64,
    pub action: NewsfeedAction,
    /// 0 when unknown.
    pub duration_ms: i32,
    pub source: Option<MessageSource>,
    pub recommendation: Option<NewsfeedRecommendation>,
}

/// `sendNewsfeedEvent chat_id:int53 message_id:int53 action:NewsfeedAction
/// duration_ms:int32 source:MessageSource
/// recommendation:newsfeedRecommendation = Ok;`
pub fn send_newsfeed_event(extra: RequestId, event: &NewsfeedEvent) -> String {
    json!({
        "@type": "sendNewsfeedEvent",
        "@extra": extra.as_extra(),
        "chat_id": event.chat_id,
        "message_id": event.message_id,
        "action": event.action.value(),
        "duration_ms": event.duration_ms.max(0),
        "source": MessageSource::value(event.source),
        "recommendation": recommendation_value(event.recommendation.as_ref()),
    })
    .to_string()
}

/// `getNewsfeedSponsoredMessages for_recommendations:Bool = NewsfeedSponsoredMessages;`
pub fn get_newsfeed_sponsored_messages(extra: RequestId, for_recommendations: bool) -> String {
    json!({
        "@type": "getNewsfeedSponsoredMessages",
        "@extra": extra.as_extra(),
        "for_recommendations": for_recommendations,
    })
    .to_string()
}

/// `viewNewsfeedSponsoredMessage message_id:int53 = Ok;`
pub fn view_newsfeed_sponsored_message(extra: RequestId, message_id: i64) -> String {
    json!({
        "@type": "viewNewsfeedSponsoredMessage",
        "@extra": extra.as_extra(),
        "message_id": message_id,
    })
    .to_string()
}

/// `clickNewsfeedSponsoredMessage message_id:int53 is_media_click:Bool
/// from_fullscreen:Bool = Ok;`
pub fn click_newsfeed_sponsored_message(
    extra: RequestId,
    message_id: i64,
    is_media_click: bool,
    from_fullscreen: bool,
) -> String {
    json!({
        "@type": "clickNewsfeedSponsoredMessage",
        "@extra": extra.as_extra(),
        "message_id": message_id,
        "is_media_click": is_media_click,
        "from_fullscreen": from_fullscreen,
    })
    .to_string()
}

/// `reportNewsfeedSponsoredMessage message_id:int53 option_id:bytes =
/// ReportSponsoredResult;` `option_id` is the base64 `bytes` an earlier
/// `reportSponsoredResultOptionRequired` offered; empty for the first ask.
pub fn report_newsfeed_sponsored_message(
    extra: RequestId,
    message_id: i64,
    option_id: &str,
) -> String {
    json!({
        "@type": "reportNewsfeedSponsoredMessage",
        "@extra": extra.as_extra(),
        "message_id": message_id,
        "option_id": option_id,
    })
    .to_string()
}

/// `toggleChatIsHiddenFromChatLists chat_id:int53
/// is_hidden_from_chat_lists:Bool = ChatJoinResult;`
pub fn toggle_chat_is_hidden_from_chat_lists(
    extra: RequestId,
    chat_id: i64,
    is_hidden_from_chat_lists: bool,
) -> String {
    json!({
        "@type": "toggleChatIsHiddenFromChatLists",
        "@extra": extra.as_extra(),
        "chat_id": chat_id,
        "is_hidden_from_chat_lists": is_hidden_from_chat_lists,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: String) -> Value {
        serde_json::from_str(&s).unwrap()
    }

    #[test]
    fn get_and_read_newsfeed_requests() {
        let req = parse(get_newsfeed(RequestId(1), None, true, -10, 50));
        assert_eq!(req["@type"], "getNewsfeed");
        assert_eq!(req["@extra"], "1");
        assert!(req.get("chat_folder_id").is_none());
        assert!(req["from_position"].is_null());
        assert_eq!(req["from_read_position"], true);
        assert_eq!(req["offset"], -10);
        assert_eq!(req["limit"], 50);

        let pos = NewsfeedPosition {
            date: 1700000000,
            chat_id: -1001,
            message_id: 42,
        };
        let req2 = parse(get_newsfeed(RequestId(2), Some(&pos), false, 0, 20));
        assert_eq!(req2["from_position"]["@type"], "newsfeedPosition");
        assert_eq!(req2["from_position"]["date"], 1700000000);
        assert_eq!(req2["from_position"]["chat_id"], -1001);
        assert_eq!(req2["from_position"]["message_id"], 42);

        let read = parse(read_newsfeed(RequestId(3), &pos));
        assert_eq!(read["@type"], "readNewsfeed");
        assert!(read.get("chat_folder_id").is_none());
        assert_eq!(read["position"]["message_id"], 42);
    }

    #[test]
    fn settings_and_hidden_chat_requests() {
        assert_eq!(
            parse(set_newsfeed_sources(
                RequestId(1),
                &NewsfeedSources {
                    exclude_archived_chats: true,
                    chat_folder_ids: vec![3, 5],
                },
            )),
            json!({"@type": "setNewsfeedSources", "@extra": "1",
                "exclude_archived_chats": true, "chat_folder_ids": [3, 5]})
        );
        assert_eq!(
            parse(set_newsfeed_recommended_tab_selected(RequestId(2), false)),
            json!({"@type": "setNewsfeedRecommendedTabSelected", "@extra": "2",
                "is_selected": false})
        );
        assert_eq!(
            parse(set_newsfeed_expanded_view(RequestId(3), true)),
            json!({"@type": "setNewsfeedExpandedView", "@extra": "3",
                "use_expanded_view": true})
        );
        assert_eq!(
            parse(set_newsfeed_chat_is_hidden(RequestId(4), -1009, true)),
            json!({"@type": "setNewsfeedChatIsHidden", "@extra": "4",
                "chat_id": -1009, "is_hidden": true})
        );
        assert_eq!(
            parse(get_newsfeed_hidden_chats(RequestId(5), "ru", "next", 500)),
            json!({"@type": "getNewsfeedHiddenChats", "@extra": "5",
                "query": "ru", "offset": "next", "limit": 100})
        );
    }

    #[test]
    fn translation_requests_keep_the_order_and_refuse_too_many_messages() {
        assert_eq!(
            parse(set_recommended_newsfeed_translation_settings(
                RequestId(1),
                "en",
                &["he".into(), "ru".into()],
            )),
            json!({"@type": "setRecommendedNewsfeedTranslationSettings", "@extra": "1",
                "language_code": "en", "do_not_translate_language_codes": ["he", "ru"]})
        );
        let request = translate_newsfeed_messages(RequestId(2), &[(-1009, 8), (-1001, 7)], "en");
        assert_eq!(
            request.map(parse),
            Some(json!({"@type": "translateNewsfeedMessages", "@extra": "2",
                "message_full_ids": [
                    {"@type": "messageFullId", "chat_id": -1009, "message_id": 8},
                    {"@type": "messageFullId", "chat_id": -1001, "message_id": 7},
                ],
                "to_language_code": "en"}))
        );
        let most = vec![(-1001, 1); NEWSFEED_TRANSLATE_MAX];
        assert!(translate_newsfeed_messages(RequestId(3), &most, "en").is_some());
        let over = vec![(-1001, 1); NEWSFEED_TRANSLATE_MAX + 1];
        assert!(translate_newsfeed_messages(RequestId(4), &over, "en").is_none());
    }

    #[test]
    fn recommended_search_and_interest_requests() {
        let rec = parse(get_recommended_newsfeed(RequestId(4), 100, true));
        assert_eq!(rec["@type"], "getRecommendedNewsfeed");
        assert_eq!(rec["limit"], 100);
        assert_eq!(rec["refresh"], true);

        let search = parse(search_recommended_newsfeed(RequestId(5), "rust", 50));
        assert_eq!(search["@type"], "searchRecommendedNewsfeed");
        assert_eq!(search["query"], "rust");
        assert_eq!(search["limit"], 50);

        let get_cats = parse(get_newsfeed_interest_categories(RequestId(6)));
        assert_eq!(get_cats["@type"], "getNewsfeedInterestCategories");

        let set_cats = parse(set_newsfeed_interest_categories(RequestId(7), &[1, 3, 9]));
        assert_eq!(set_cats["@type"], "setNewsfeedInterestCategories");
        assert_eq!(set_cats["category_ids"], json!([1, 3, 9]));

        let msg_int = parse(set_newsfeed_message_interest(
            RequestId(8),
            -1009,
            55,
            false,
        ));
        assert_eq!(msg_int["@type"], "setNewsfeedMessageInterest");
        assert_eq!(msg_int["chat_id"], -1009);
        assert_eq!(msg_int["message_id"], 55);
        assert_eq!(msg_int["is_interesting"], false);
    }

    #[test]
    fn send_newsfeed_event_all_actions_and_media_types() {
        let actions = [
            (NewsfeedAction::ShareMessage, "newsfeedActionShareMessage"),
            (
                NewsfeedAction::CopyMessageLink,
                "newsfeedActionCopyMessageLink",
            ),
            (
                NewsfeedAction::OpenLink { is_in_app: true },
                "newsfeedActionOpenLink",
            ),
            (
                NewsfeedAction::OpenMedia {
                    file_type: NewsfeedMediaType::Photo,
                },
                "newsfeedActionOpenMedia",
            ),
            (NewsfeedAction::OpenChat, "newsfeedActionOpenChat"),
            (NewsfeedAction::OpenMessage, "newsfeedActionOpenMessage"),
            (
                NewsfeedAction::OpenInstantView,
                "newsfeedActionOpenInstantView",
            ),
        ];
        for (idx, (action, expected_type)) in actions.iter().enumerate() {
            let v = parse(send_newsfeed_event(
                RequestId(10 + idx as u64),
                &NewsfeedEvent {
                    chat_id: -1001,
                    message_id: 7,
                    action: *action,
                    duration_ms: -5,
                    source: Some(MessageSource::Newsfeed),
                    recommendation: Some(NewsfeedRecommendation {
                        recommendation_id: 9007199254740993,
                        rank: 4,
                    }),
                },
            ));
            assert_eq!(v["@type"], "sendNewsfeedEvent");
            assert_eq!(v["action"]["@type"], *expected_type);
            assert_eq!(v["duration_ms"], 0);
            assert_eq!(v["source"]["@type"], "messageSourceNewsfeed");
            assert_eq!(v["recommendation"]["@type"], "newsfeedRecommendation");
            assert_eq!(v["recommendation"]["recommendation_id"], "9007199254740993");
            assert_eq!(v["recommendation"]["rank"], 4);
        }

        let media_types = [
            (NewsfeedMediaType::Animation, "fileTypeAnimation"),
            (NewsfeedMediaType::Audio, "fileTypeAudio"),
            (NewsfeedMediaType::Document, "fileTypeDocument"),
            (NewsfeedMediaType::Photo, "fileTypePhoto"),
            (NewsfeedMediaType::Video, "fileTypeVideo"),
            (NewsfeedMediaType::VideoNote, "fileTypeVideoNote"),
            (NewsfeedMediaType::VoiceNote, "fileTypeVoiceNote"),
        ];
        for (ft, expected) in media_types {
            let v = parse(send_newsfeed_event(
                RequestId(30),
                &NewsfeedEvent {
                    chat_id: -1001,
                    message_id: 8,
                    action: NewsfeedAction::OpenMedia { file_type: ft },
                    duration_ms: 1200,
                    source: None,
                    recommendation: None,
                },
            ));
            assert_eq!(v["action"]["file_type"]["@type"], expected);
            assert_eq!(v["duration_ms"], 1200);
            assert!(v["source"].is_null());
            assert!(v["recommendation"].is_null());
        }
    }

    #[test]
    fn sponsored_and_hide_from_chat_lists_requests() {
        let get_ads = parse(get_newsfeed_sponsored_messages(RequestId(40), true));
        assert_eq!(get_ads["@type"], "getNewsfeedSponsoredMessages");
        assert_eq!(get_ads["for_recommendations"], true);

        let view_ad = parse(view_newsfeed_sponsored_message(RequestId(41), 88));
        assert_eq!(view_ad["@type"], "viewNewsfeedSponsoredMessage");
        assert_eq!(view_ad["message_id"], 88);

        let click_ad = parse(click_newsfeed_sponsored_message(
            RequestId(42),
            88,
            true,
            false,
        ));
        assert_eq!(click_ad["@type"], "clickNewsfeedSponsoredMessage");
        assert_eq!(click_ad["is_media_click"], true);
        assert_eq!(click_ad["from_fullscreen"], false);

        let report_ad = parse(report_newsfeed_sponsored_message(
            RequestId(43),
            88,
            "b3B0MQ==",
        ));
        assert_eq!(report_ad["@type"], "reportNewsfeedSponsoredMessage");
        assert_eq!(report_ad["option_id"], "b3B0MQ==");

        let hide = parse(toggle_chat_is_hidden_from_chat_lists(
            RequestId(44),
            -1007,
            true,
        ));
        assert_eq!(hide["@type"], "toggleChatIsHiddenFromChatLists");
        assert_eq!(hide["chat_id"], -1007);
        assert_eq!(hide["is_hidden_from_chat_lists"], true);
    }
}
