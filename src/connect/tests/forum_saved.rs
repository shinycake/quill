//! Connect-driver tests: forum view mode / topic extras, Saved Messages
//! sublists and tags (batch B16). All traffic is recorded JSON; no account.
use super::super::*;
use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::ChatId;
use crate::platform::MemorySecretStore;
use crate::telegram::client::copy_and_parse;
use crate::telegram::envelope::ReactionType;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const ME: i64 = 13;

struct Fixture {
    driver: ConnectDriver<Arc<RecordingSender>>,
    recorder: Arc<RecordingSender>,
    dyn_sink: Arc<dyn DiagnosticSink>,
    seq: AtomicU64,
    dir: std::path::PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let store = MemorySecretStore::new();
        let (dir, prepared) = prepared_tmp(&store);
        let sink = Arc::new(MemorySink::new());
        let dyn_sink: Arc<dyn DiagnosticSink> = sink.clone();
        let recorder = Arc::new(RecordingSender::new());
        let seq = AtomicU64::new(0);
        let driver = ready_driver(&recorder, prepared, &dyn_sink, &seq);
        Self {
            driver,
            recorder,
            dyn_sink,
            seq,
            dir,
        }
    }

    fn ingest(&mut self, json: &str) {
        self.driver
            .ingest(copy_and_parse(json, &self.seq, &self.dyn_sink).unwrap())
            .unwrap();
    }

    fn sent(&self, ty: &str) -> Vec<Value> {
        self.recorder
            .snapshot()
            .into_iter()
            .map(|j| serde_json::from_str::<Value>(&j).unwrap())
            .filter(|v| v["@type"] == ty)
            .collect()
    }

    /// Answer the latest request of type `ty` with `body` (an object
    /// fragment without the opening brace's `@extra`).
    fn answer(&mut self, ty: &str, body: &str) {
        let extra = self
            .sent(ty)
            .last()
            .unwrap_or_else(|| panic!("{ty} was not sent"))["@extra"]
            .as_str()
            .unwrap()
            .to_owned();
        self.ingest(&body.replace("EXTRA", &extra));
    }

    fn saved_chat(&mut self) {
        self.ingest(&format!(
            r#"{{"@type":"updateOption","name":"my_id","value":{{"@type":"optionValueInteger","value":"{ME}"}}}}"#
        ));
        self.ingest(&format!(
            r#"{{"@type":"updateNewChat","chat":{{"id":{ME},"title":"Saved","type":{{"@type":"chatTypePrivate","user_id":{ME}}},"unread_count":0}}}}"#
        ));
    }

    fn forum(&mut self, manage: bool) {
        self.ingest(
            r#"{"@type":"updateNewChat","chat":{"id":16,"title":"Forum","type":{"@type":"chatTypeSupergroup","supergroup_id":16,"is_channel":false},"unread_count":0}}"#,
        );
        self.ingest(
            r#"{"@type":"updateSupergroup","supergroup":{"@type":"supergroup","id":16,"is_forum":true}}"#,
        );
        if manage {
            self.driver
                .session
                .groups
                .edit_supergroup(16, |facts| facts.can_manage_topics = true);
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn view_as_topics_toggle_sends_and_applies_the_update() {
    let mut f = Fixture::new();
    f.forum(false);
    assert!(f.driver.session.chat_views_as_topics(ChatId(16)));
    f.driver.toggle_view_as_topics(ChatId(16), false).unwrap();
    let sent = f.sent("toggleChatViewAsTopics");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["chat_id"], 16);
    assert_eq!(sent[0]["view_as_topics"], false);
    // A second tap while one is in flight is deduped.
    assert!(
        f.driver
            .toggle_view_as_topics(ChatId(16), false)
            .unwrap()
            .is_none()
    );
    // Nothing changes until TDLib confirms with the update.
    assert!(f.driver.session.chat_views_as_topics(ChatId(16)));
    f.ingest(r#"{"@type":"updateChatViewAsTopics","chat_id":16,"view_as_topics":false}"#);
    assert!(!f.driver.session.chat_views_as_topics(ChatId(16)));
}

#[test]
fn topic_link_answer_reaches_the_clipboard_slot() {
    let mut f = Fixture::new();
    f.forum(false);
    f.driver.copy_forum_topic_link(ChatId(16), 7).unwrap();
    let sent = f.sent("getForumTopicLink");
    assert_eq!(sent[0]["forum_topic_id"], 7);
    f.answer(
        "getForumTopicLink",
        r#"{"@type":"messageLink","@extra":"EXTRA","link":"https://t.me/forum/7","is_public":true}"#,
    );
    assert_eq!(
        f.driver.session.messages.message_link,
        Some(crate::state::MessageLinkAnswer {
            link: "https://t.me/forum/7".into(),
            is_public: true,
        })
    );
}

#[test]
fn moving_a_pinned_topic_sends_the_new_order_and_reorders_locally() {
    let mut f = Fixture::new();
    f.forum(true);
    let extra = f.driver.session.ask_forum_topics(ChatId(16));
    let topic = |id: i32, order: i64| {
        format!(
            r#"{{"info":{{"@type":"forumTopicInfo","chat_id":16,"forum_topic_id":{id},"name":"T{id}","icon":{{"@type":"forumTopicIcon","color":0,"custom_emoji_id":"0"}},"is_general":false,"is_closed":false,"is_hidden":false}},"last_message":null,"order":"{order}","is_pinned":true,"unread_count":0,"last_read_inbox_message_id":0,"notification_settings":{{"@type":"chatNotificationSettings"}}}}"#
        )
    };
    f.ingest(&format!(
        r#"{{"@type":"forumTopics","@extra":"{}","total_count":2,"topics":[{},{}],"next_offset_date":0,"next_offset_message_id":0,"next_offset_forum_topic_id":0}}"#,
        extra.0,
        topic(1, 900),
        topic(2, 800)
    ));
    f.driver
        .move_pinned_forum_topic(ChatId(16), 2, true)
        .unwrap();
    let sent = f.sent("setPinnedForumTopics");
    assert_eq!(sent[0]["forum_topic_ids"], serde_json::json!([2, 1]));
    assert_eq!(
        f.driver.session.pinned_forum_topic_ids(ChatId(16)),
        vec![2, 1]
    );
    // The top topic cannot move up: nothing is sent.
    assert!(
        f.driver
            .move_pinned_forum_topic(ChatId(16), 2, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(f.sent("setPinnedForumTopics").len(), 1);
}

#[test]
fn reading_marks_and_unpinning_in_a_topic_send_their_requests() {
    let mut f = Fixture::new();
    f.forum(false);
    f.ingest(
        r#"{"@type":"updateNewChat","chat":{"id":16,"title":"Forum","type":{"@type":"chatTypeSupergroup","supergroup_id":16,"is_channel":false},"unread_count":0}}"#,
    );
    f.driver
        .read_all_forum_topic_mentions(ChatId(16), 3)
        .unwrap();
    f.driver
        .read_all_forum_topic_reactions(ChatId(16), 3)
        .unwrap();
    f.driver
        .unpin_all_forum_topic_messages(ChatId(16), 3)
        .unwrap();
    for ty in [
        "readAllForumTopicMentions",
        "readAllForumTopicReactions",
        "unpinAllForumTopicMessages",
    ] {
        let sent = f.sent(ty);
        assert_eq!(sent.len(), 1, "{ty}");
        assert_eq!(sent[0]["chat_id"], 16);
        assert_eq!(sent[0]["forum_topic_id"], 3);
    }
}

#[test]
fn topic_icons_load_once_and_create_edit_carry_the_icon() {
    let mut f = Fixture::new();
    f.forum(true);
    let first = f.driver.load_forum_topic_icons().unwrap();
    assert!(first.is_some());
    assert_eq!(f.sent("getForumTopicDefaultIcons").len(), 1);
    // Deduped while in flight: the second asker sends nothing and waits on
    // the fetch's stage, which holds the first's request.
    assert_eq!(f.driver.load_forum_topic_icons().unwrap(), None);
    assert_eq!(f.driver.session.threads.forum_topic_icons.request(), first);
    assert_eq!(f.sent("getForumTopicDefaultIcons").len(), 1);

    f.driver
        .create_forum_topic_with_icon(ChatId(16), "  Ideas ", 0xFFD67E, 5005)
        .unwrap();
    let created = f.sent("createForumTopic");
    assert_eq!(created[0]["name"], "Ideas");
    assert_eq!(created[0]["icon"]["color"], 0xFFD67E);
    assert_eq!(created[0]["icon"]["custom_emoji_id"], 5005);
    // A color outside the six tdesktop colors is refused up front.
    assert!(
        f.driver
            .create_forum_topic_with_icon(ChatId(16), "x", 0x123456, 0)
            .is_err()
    );
    assert!(
        f.driver
            .create_forum_topic_with_icon(ChatId(16), "  ", 0xFFD67E, 0)
            .is_err()
    );
    f.driver
        .edit_forum_topic_with_icon(ChatId(16), 3, "Plans", 0)
        .unwrap();
    let edited = f.sent("editForumTopic");
    assert_eq!(edited[0]["edit_icon_custom_emoji"], true);
    assert_eq!(edited[0]["icon_custom_emoji_id"], 0);
    assert_eq!(edited[0]["name"], "Plans");
}

#[test]
fn saved_sublists_load_open_page_pin_and_delete() {
    let mut f = Fixture::new();
    f.saved_chat();
    f.driver.load_saved_topics().unwrap();
    assert_eq!(f.sent("loadSavedMessagesTopics").len(), 1);
    assert!(f.driver.load_saved_topics().unwrap().is_none(), "deduped");
    f.answer(
        "loadSavedMessagesTopics",
        r#"{"@type":"ok","@extra":"EXTRA"}"#,
    );
    f.ingest(
        r#"{"@type":"updateSavedMessagesTopic","topic":{"@type":"savedMessagesTopic","id":"77","type":{"@type":"savedMessagesTopicTypeSavedFromChat","chat_id":77},"is_pinned":false,"order":"5"}}"#,
    );
    // The next ask after a 404 is silent.
    f.driver.load_saved_topics().unwrap();
    f.answer(
        "loadSavedMessagesTopics",
        r#"{"@type":"error","@extra":"EXTRA","code":404,"message":"Not Found"}"#,
    );
    assert!(f.driver.session.threads.saved.topics_exhausted());
    assert!(f.driver.load_saved_topics().unwrap().is_none());

    f.driver.open_saved_sublist(77).unwrap();
    let history = f.sent("getSavedMessagesTopicHistory");
    assert_eq!(history[0]["saved_messages_topic_id"], 77);
    assert_eq!(history[0]["from_message_id"], 0);
    assert_eq!(f.sent("getSavedMessagesTags").len(), 1);
    f.answer(
        "getSavedMessagesTopicHistory",
        &format!(
            r#"{{"@type":"messages","@extra":"EXTRA","total_count":1,"messages":[{{"id":50,"chat_id":{ME},"date":1,"is_outgoing":true,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"hi","entities":[]}}}}}}]}}"#
        ),
    );
    // The next page continues from the oldest id.
    f.driver.fetch_saved_sublist_history().unwrap();
    assert_eq!(
        f.sent("getSavedMessagesTopicHistory")[1]["from_message_id"],
        50
    );

    f.driver.toggle_saved_topic_pinned(77, true).unwrap();
    assert_eq!(
        f.sent("toggleSavedMessagesTopicIsPinned")[0]["is_pinned"],
        true
    );
    f.driver.delete_saved_topic_history(77).unwrap();
    f.answer(
        "deleteSavedMessagesTopicHistory",
        r#"{"@type":"ok","@extra":"EXTRA"}"#,
    );
    assert!(f.driver.session.threads.saved.topics.is_empty());
    assert!(f.driver.session.threads.saved.sublist.is_none());
}

#[test]
fn tag_label_needs_premium_and_filter_searches_saved_messages() {
    let mut f = Fixture::new();
    f.saved_chat();
    let tag = ReactionType::emoji("\u{2764}");
    // Not Premium: the rename is refused before anything is sent.
    f.ingest(&format!(
        r#"{{"@type":"updateUser","user":{{"id":{ME},"first_name":"Me","is_premium":false,"type":{{"@type":"userTypeRegular"}}}}}}"#
    ));
    assert!(f.driver.set_saved_tag_label(&tag, "Love").is_err());
    assert!(f.sent("setSavedMessagesTagLabel").is_empty());

    f.ingest(&format!(
        r#"{{"@type":"updateUser","user":{{"id":{ME},"first_name":"Me","is_premium":true,"type":{{"@type":"userTypeRegular"}}}}}}"#
    ));
    f.ingest(
        r#"{"@type":"updateSavedMessagesTags","saved_messages_topic_id":"0","tags":{"@type":"savedMessagesTags","tags":[{"tag":{"@type":"reactionTypeEmoji","emoji":"❤"},"label":"","count":2}]}}"#,
    );
    f.driver
        .set_saved_tag_label(&tag, "  A very long tag label  ")
        .unwrap();
    let sent = f.sent("setSavedMessagesTagLabel");
    assert_eq!(sent[0]["label"], "A very long");
    assert_eq!(sent[0]["tag"]["@type"], "reactionTypeEmoji");
    // 12 characters at most, and the bar shows the name at once.
    assert!(sent[0]["label"].as_str().unwrap().chars().count() <= 12);
    assert_eq!(
        f.driver.session.threads.saved.tag_list()[0].label,
        "A very long"
    );

    // Filter by tag: searchSavedMessages over all of Saved Messages.
    f.driver.filter_saved_by_tag(tag.clone()).unwrap();
    let search = f.sent("searchSavedMessages");
    assert_eq!(search[0]["saved_messages_topic_id"], 0);
    assert_eq!(search[0]["tag"]["emoji"], "\u{2764}");
    f.answer(
        "searchSavedMessages",
        &format!(
            r#"{{"@type":"foundChatMessages","@extra":"EXTRA","total_count":1,"messages":[{{"id":9,"chat_id":{ME},"date":1,"is_outgoing":true,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"tagged","entities":[]}}}}}}],"next_from_message_id":0}}"#
        ),
    );
    let found = f.driver.session.threads.saved.tag_view.search().unwrap();
    assert_eq!(found.history.messages.len(), 1);
    assert!(found.history.loaded_complete());
    // Inside a sublist the same filter is scoped to that sublist.
    f.driver.clear_saved_tag_filter();
    f.driver.open_saved_sublist(77).unwrap();
    f.driver.filter_saved_by_tag(tag).unwrap();
    assert_eq!(
        f.sent("searchSavedMessages")[1]["saved_messages_topic_id"],
        77
    );
}

#[test]
fn a_second_tag_asks_at_once_and_the_first_tags_page_is_dropped() {
    let mut f = Fixture::new();
    f.saved_chat();
    let love = ReactionType::emoji("\u{2764}");
    let like = ReactionType::emoji("\u{1f44d}");
    let first = f.driver.filter_saved_by_tag(love).unwrap().unwrap();
    let second = f
        .driver
        .filter_saved_by_tag(like.clone())
        .unwrap()
        .expect("the second tag is asked for while the first is out");
    let page = |extra: crate::ids::RequestId, id: i64| {
        format!(
            r#"{{"@type":"foundChatMessages","@extra":"{}","total_count":1,"messages":[{{"id":{id},"chat_id":{ME},"date":1,"is_outgoing":true,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"tagged","entities":[]}}}}}}],"next_from_message_id":{id}}}"#,
            extra.0
        )
    };
    f.ingest(&page(first, 9));
    let search = f.driver.session.threads.saved.tag_view.search().unwrap();
    assert_eq!(search.tag, like);
    assert!(
        search.history.messages.is_empty(),
        "the first tag's page does not fill the chip"
    );
    f.ingest(&page(second, 5));
    let search = f.driver.session.threads.saved.tag_view.search().unwrap();
    assert!(search.history.messages.contains_key(&5));
    assert!(!search.history.messages.contains_key(&9));
}

fn error_for(extra: crate::ids::RequestId) -> String {
    format!(
        r#"{{"@type":"error","@extra":"{}","code":500,"message":"Timeout"}}"#,
        extra.0
    )
}

/// Sweep 05-261: a failed tag page is not the end of the list: paging
/// stops with a failure the strip offers Retry for, and Retry asks again.
#[test]
fn a_failed_tag_page_stops_paging_and_retry_asks_again() {
    use crate::state::OlderEnd;
    let mut f = Fixture::new();
    f.saved_chat();
    let tag = ReactionType::emoji("\u{2764}");
    let first = f.driver.filter_saved_by_tag(tag).unwrap().unwrap();
    f.ingest(&error_for(first));
    let search = f.driver.session.threads.saved.tag_view.search().unwrap();
    assert!(!search.history.loaded_complete(), "not complete: it failed");
    assert_eq!(search.history.older, OlderEnd::Failed);
    assert_eq!(f.driver.fetch_saved_tag_page().unwrap(), None, "no re-ask");
    assert_eq!(f.sent("searchSavedMessages").len(), 1);
    assert!(f.driver.retry_saved_older().unwrap().is_some());
    assert_eq!(f.sent("searchSavedMessages").len(), 2, "Retry asks again");
}

/// Sweep 05-263: a failed sublist page is not re-sent on every scroll.
#[test]
fn a_failed_sublist_page_is_not_asked_again_until_retry() {
    use crate::state::OlderEnd;
    let mut f = Fixture::new();
    f.saved_chat();
    let first = f.driver.open_saved_sublist(77).unwrap().unwrap();
    f.ingest(&error_for(first));
    let view = f.driver.session.threads.saved.sublist.as_ref().unwrap();
    assert_eq!(view.history.older, OlderEnd::Failed);
    for _ in 0..3 {
        assert_eq!(f.driver.fetch_saved_sublist_history().unwrap(), None);
    }
    assert_eq!(f.sent("getSavedMessagesTopicHistory").len(), 1);
    assert!(f.driver.retry_saved_older().unwrap().is_some());
    assert_eq!(f.sent("getSavedMessagesTopicHistory").len(), 2);
}

/// Sweep 05-262: opening the same sublist again quickly, the first view's
/// page is dropped and does not mark the new view complete.
#[test]
fn a_reentered_sublist_takes_only_its_own_page() {
    let mut f = Fixture::new();
    f.saved_chat();
    let old = f.driver.open_saved_sublist(77).unwrap().unwrap();
    f.driver.close_saved_sublist();
    let new = f.driver.open_saved_sublist(77).unwrap().unwrap();
    let page = |extra: crate::ids::RequestId, id: i64| {
        format!(
            r#"{{"@type":"messages","@extra":"{}","total_count":1,"messages":[{{"id":{id},"chat_id":{ME},"date":1,"is_outgoing":true,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"m","entities":[]}}}}}}]}}"#,
            extra.0
        )
    };
    f.ingest(&page(old, 30));
    let view = f.driver.session.threads.saved.sublist.as_ref().unwrap();
    assert!(view.history.messages.is_empty(), "the old page is dropped");
    f.ingest(&page(new, 30));
    let view = f.driver.session.threads.saved.sublist.as_ref().unwrap();
    assert_eq!(view.history.messages.len(), 1);
    assert!(!view.history.loaded_complete());
}

/// A filter whose loaded rows all lost the tag asks for the older ones,
/// and closes when there are none.
#[test]
fn an_emptied_tag_filter_loads_on_until_it_is_known_to_be_empty() {
    let mut f = Fixture::new();
    f.saved_chat();
    let tag = ReactionType::emoji("\u{2764}");
    let page = |messages: &str, next: i64| {
        format!(
            r#"{{"@type":"foundChatMessages","@extra":"EXTRA","total_count":2,"messages":[{messages}],"next_from_message_id":{next}}}"#
        )
    };
    f.driver.filter_saved_by_tag(tag.clone()).unwrap();
    let message = format!(
        r#"{{"id":9,"chat_id":{ME},"date":1,"is_outgoing":true,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"tagged","entities":[]}}}},"interaction_info":{{"@type":"messageInteractionInfo","reactions":{{"@type":"messageReactions","are_tags":true,"reactions":[{{"@type":"messageReaction","type":{{"@type":"reactionTypeEmoji","emoji":"❤"}},"total_count":1,"is_chosen":true,"recent_sender_ids":[]}}]}}}}}}"#
    );
    f.answer("searchSavedMessages", &page(&message, 9));
    assert_eq!(f.driver.refill_saved_tag_filter().unwrap(), None);
    f.driver
        .session
        .set_own_reaction(ChatId(ME), crate::ids::MessageId(9), &tag, false);
    assert!(f.driver.refill_saved_tag_filter().unwrap().is_some());
    assert_eq!(f.sent("searchSavedMessages")[1]["from_message_id"], 9);
    f.answer("searchSavedMessages", &page("", 0));
    assert!(f.driver.session.threads.saved.tag_view.search().is_none());
}
