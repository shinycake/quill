//! A jump that is slow, fails, is lost or is overtaken: the view keeps its
//! rows or can load them, has no hidden gap, and never stays loading.
use super::topic_jump_views::{CHAT, Server, forum_row};
use crate::ids::{ChatId, MessageId};
use crate::state::ChatSearchJump;
use serde_json::{Value, json};

fn shown(s: &Server) -> Vec<i64> {
    s.driver
        .session
        .shown_history(ChatId(s.chat))
        .map(|rows| rows.keys().copied().collect())
        .unwrap_or_default()
}

fn jump(s: &mut Server, id: i64) {
    s.driver
        .jump_to_message_from_outside(MessageId(id))
        .unwrap();
}

/// The last request of `kind`, unanswered.
fn asked(s: &Server, kind: &str) -> Value {
    s.recorder
        .snapshot()
        .iter()
        .rev()
        .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
        .find(|ask| ask["@type"] == kind)
        .unwrap_or_else(|| panic!("{kind} was not asked"))
}

fn refuse(s: &mut Server, kind: &str) {
    let ask = asked(s, kind);
    // Answered here, not by the server.
    s.served = s.recorder.snapshot().len();
    s.ingest(&json!({"@type": "error", "@extra": ask["@extra"], "code": 500, "message": "no"}));
}

/// Lets every request still out go unanswered for good.
fn lose(s: &mut Server) {
    s.served = s.recorder.snapshot().len();
    s.ingest(&json!({"@type": "updateConnectionState",
        "state": {"@type": "connectionStateReady"}}));
    let later = crate::clock::Instant::now() + std::time::Duration::from_secs(600);
    s.driver
        .session
        .sweep_stale_requests(later, std::time::Duration::from_secs(1), |_| false);
}

fn loading(s: &Server) -> bool {
    matches!(
        s.driver.session.search.chat_search.jump,
        ChatSearchJump::Loading { .. } | ChatSearchJump::Locating { .. }
    )
}

fn contiguous(ids: &[i64]) -> bool {
    ids.windows(2).all(|pair| pair[1] == pair[0] + 1)
}

/// Point 1: with no live message, more than two newer pages away.
#[test]
fn newer_pages_after_a_jump_reach_the_newest_with_no_live_message() {
    let rows = (1_000..1_300).map(|id| forum_row(id, 3)).collect();
    let mut s = Server::supergroup(true, true, false, rows);
    s.open(Some(3));
    s.outside(1_001);
    for _ in 0..20 {
        s.driver.fetch_topic_history_newer().unwrap();
        s.serve();
    }
    assert_eq!(shown(&s), (1_000..1_300).collect::<Vec<_>>());
}

/// Point 2: a message arriving while the page is out.
#[test]
fn a_live_message_during_a_jump_leaves_no_gap() {
    let mut s = Server::forum();
    s.open(Some(3));
    jump(&mut s, 1_001);
    // The message's topic is known once `getMessage` answers; then the page
    // is asked.
    let ask = asked(&s, "getMessage");
    let mut answer = s.answer(&ask).unwrap();
    answer["@extra"] = ask["@extra"].clone();
    s.served = s.recorder.snapshot().len();
    s.ingest(&answer);
    s.driver.advance_jump().unwrap();
    assert!(loading(&s));
    s.rows.push(forum_row(1_100, 3));
    let live = s.message(1_100).unwrap();
    s.ingest(&json!({"@type": "updateNewMessage", "message": live}));
    s.serve();
    assert!(contiguous(&shown(&s)), "{:?}", shown(&s));
    for _ in 0..20 {
        s.driver.fetch_topic_history_newer().unwrap();
        s.serve();
    }
    assert_eq!(shown(&s), (1_000..=1_100).collect::<Vec<_>>());
}

fn drive_to_page(s: &mut Server, id: i64) {
    jump(s, id);
    let ask = asked(s, "getMessage");
    let mut answer = s.answer(&ask).unwrap();
    answer["@extra"] = ask["@extra"].clone();
    s.served = s.recorder.snapshot().len();
    s.ingest(&answer);
    s.driver.advance_jump().unwrap();
}

/// Point 3: a refused or lost page, and a second jump that fails, leave the
/// rows that were there.
#[test]
fn a_failed_jump_keeps_the_rows_the_view_had() {
    for lost in [false, true] {
        let mut s = Server::forum();
        s.open(Some(3));
        let before = shown(&s);
        drive_to_page(&mut s, 1_001);
        assert_eq!(shown(&s), before, "kept while the page is out");
        if lost {
            lose(&mut s);
        } else {
            refuse(&mut s, "getForumTopicHistory");
        }
        assert_eq!(shown(&s), before, "lost: {lost}");
        assert!(s.driver.settle_missed_jump(), "said, lost: {lost}");
    }
    let mut s = Server::forum();
    s.open(Some(3));
    let before = shown(&s);
    drive_to_page(&mut s, 1_001);
    jump(&mut s, 1_002);
    refuse(&mut s, "getMessage");
    s.serve();
    assert!(!shown(&s).is_empty());
    assert!(before.iter().all(|id| shown(&s).contains(id)));
}

/// A topic the jump opened has no rows to keep: its latest page is asked.
#[test]
fn a_failed_jump_into_an_unloaded_topic_loads_its_latest_messages() {
    let mut s = Server::forum();
    s.open(Some(7));
    drive_to_page(&mut s, 1_001);
    refuse(&mut s, "getForumTopicHistory");
    assert!(s.driver.settle_missed_jump());
    s.serve();
    assert_eq!(shown(&s).last(), Some(&1_099));
}

/// The same for the chat's own history.
#[test]
fn a_failed_jump_in_the_chat_history_keeps_its_rows() {
    let rows = (1_000..2_100).map(|id| (id, Value::Null)).collect();
    let mut s = Server::supergroup(false, false, false, rows);
    s.open(None);
    let before = shown(&s);
    jump(&mut s, 1_001);
    refuse(&mut s, "getChatHistory");
    assert_eq!(shown(&s), before);
    assert!(s.driver.settle_missed_jump());
}

/// Point 5: two windows on one topic.
#[test]
fn a_jump_or_down_button_in_one_window_does_not_strand_the_other() {
    for down in [false, true] {
        let rows = (1_000..1_400).map(|id| forum_row(id, 3)).collect();
        let mut s = Server::supergroup(true, true, false, rows);
        s.open(Some(3));
        s.driver.open_chat_window(CHAT).unwrap();
        s.serve();
        s.driver.with_window_chat(CHAT, |driver| {
            driver.select_topic(3).unwrap();
        });
        s.serve();
        // The main window's page is out.
        drive_to_page(&mut s, 1_001);
        s.served = s.recorder.snapshot().len();
        let page = asked(&s, "getForumTopicHistory");
        s.driver.with_window_chat(CHAT, |driver| {
            if down {
                driver.topic_jump_to_latest().unwrap();
            } else {
                driver
                    .jump_to_message_from_outside(MessageId(1_040))
                    .unwrap();
            }
        });
        if !down {
            // The second window's `getMessage` answers: it asks its page.
            let ask = asked(&s, "getMessage");
            let mut answer = s.answer(&ask).unwrap();
            answer["@extra"] = ask["@extra"].clone();
            s.ingest(&answer);
            s.driver.with_window_chat(CHAT, |driver| {
                driver.advance_jump().unwrap();
            });
        }
        let mut answer = s.answer(&page).unwrap();
        answer["@extra"] = page["@extra"].clone();
        s.ingest(&answer);
        s.serve();
        assert!(!loading(&s), "down: {down}");
    }
}

/// A reply thread on message 500 of a group: replies 1000..1200.
fn thread() -> Server {
    let topic = json!({"@type": "messageTopicThread", "message_thread_id": 500});
    let rows = std::iter::once((500, topic.clone()))
        .chain((1_000..1_200).map(|id| (id, topic.clone())))
        .collect();
    let mut s = Server::supergroup(false, false, false, rows);
    s.open(None);
    s.driver.open_thread(CHAT, MessageId(500)).unwrap();
    let ask = asked(&s, "getMessageThread");
    s.served = s.recorder.snapshot().len();
    let root = s.message(500).unwrap();
    s.ingest(
        &json!({"@type": "messageThreadInfo", "@extra": ask["@extra"], "chat_id": CHAT.0,
        "message_thread_id": 500, "messages": [root],
        "reply_info": {"@type": "messageReplyInfo", "reply_count": 200,
            "last_read_inbox_message_id": 1_199, "last_message_id": 1_199}}),
    );
    s.driver.start_thread_in_open_chat().unwrap();
    s.serve();
    s
}

/// Point 6: the root stays, nothing else is asked beside the page, and a
/// reply arriving meanwhile leaves no gap.
#[test]
fn a_jump_in_a_thread_keeps_its_root_and_leaves_no_gap() {
    let mut s = thread();
    let before = shown(&s);
    s.inside_unserved(1_001);
    assert_eq!(shown(&s), before, "kept while the page is out");
    assert!(!s.driver.thread_needs_start(), "no latest page beside it");
    s.rows.push((
        1_200,
        json!({"@type": "messageTopicThread", "message_thread_id": 500}),
    ));
    let live = s.message(1_200).unwrap();
    s.ingest(&json!({"@type": "updateNewMessage", "message": live}));
    s.serve();
    assert!(!s.driver.thread_needs_start());
    let thread = s.driver.session.thread_for_chat(CHAT).unwrap();
    assert!(thread.root_message().is_some(), "the original message bar");
    let replies: Vec<i64> = shown(&s).into_iter().filter(|id| *id != 500).collect();
    assert!(contiguous(&replies), "{replies:?}");
}

#[test]
fn a_thread_page_is_not_taken_by_another_thread() {
    let mut s = thread();
    s.inside_unserved(1_001);
    let page = asked(&s, "getMessageThreadHistory");
    s.served = s.recorder.snapshot().len();
    s.driver.open_thread(CHAT, MessageId(1_005)).unwrap();
    let ask = asked(&s, "getMessageThread");
    s.served = s.recorder.snapshot().len();
    let root = s.message(1_005).unwrap();
    s.ingest(
        &json!({"@type": "messageThreadInfo", "@extra": ask["@extra"], "chat_id": CHAT.0,
        "message_thread_id": 1_005, "messages": [root]}),
    );
    let mut answer = s.answer(&page).unwrap();
    answer["@extra"] = page["@extra"].clone();
    s.ingest(&answer);
    assert!(!shown(&s).contains(&1_001), "{:?}", shown(&s));
    assert!(!loading(&s));
}

/// A Saved Messages sublist 77 with messages 1000..1200.
fn sublist() -> Server {
    let saved = json!({"@type": "messageTopicSavedMessages", "saved_messages_topic_id": 77});
    let rows = (1_000..1_200).map(|id| (id, saved.clone())).collect();
    let mut s = Server::new(13, rows);
    s.ingest(&json!({"@type": "updateOption", "name": "my_id",
        "value": {"@type": "optionValueInteger", "value": "13"}}));
    s.ingest(
        &json!({"@type": "updateNewChat", "chat": {"id": 13, "title": "Me",
        "type": {"@type": "chatTypePrivate", "user_id": 13}, "unread_count": 0}}),
    );
    s.open(None);
    s.driver.open_saved_sublist(77).unwrap();
    s
}

/// Point 4.
#[test]
fn a_sublist_jump_ends_when_its_page_fails_is_lost_or_is_left() {
    for case in ["refused", "lost", "closed", "another"] {
        let mut s = sublist();
        s.serve();
        s.inside_unserved(1_010);
        assert!(loading(&s), "{case}");
        match case {
            "refused" => refuse(&mut s, "getSavedMessagesTopicHistory"),
            "lost" => lose(&mut s),
            "closed" => {
                let page = asked(&s, "getSavedMessagesTopicHistory");
                s.driver.close_saved_sublist();
                let mut answer = s.answer(&page).unwrap();
                answer["@extra"] = page["@extra"].clone();
                s.ingest(&answer);
            }
            _ => {
                let page = asked(&s, "getSavedMessagesTopicHistory");
                s.served = s.recorder.snapshot().len();
                s.driver.open_saved_sublist(88).unwrap();
                let mut answer = s.answer(&page).unwrap();
                answer["@extra"] = page["@extra"].clone();
                s.ingest(&answer);
                s.serve();
            }
        }
        assert!(!loading(&s), "{case}");
    }
}

#[test]
fn a_jump_while_a_sublist_page_is_out_waits_for_it() {
    let mut s = sublist();
    // The sublist's first page is out.
    let page = asked(&s, "getSavedMessagesTopicHistory");
    s.inside_unserved(1_190);
    let asks = s.recorder.snapshot();
    let pages = asks
        .iter()
        .filter(|raw| raw.contains("getSavedMessagesTopicHistory"))
        .count();
    assert_eq!(pages, 1, "it waits, asking nothing more");
    let mut answer = s.answer(&page).unwrap();
    answer["@extra"] = page["@extra"].clone();
    s.ingest(&answer);
    s.serve();
    assert!(
        s.driver
            .session
            .search
            .chat_search
            .jump
            .is_ready_at(MessageId(1_190)),
        "{:?}",
        s.driver.session.search.chat_search.jump
    );
}

/// The topic list holds only the first 100: a topic outside it is asked for,
/// so its corner buttons count.
#[test]
fn a_jump_to_a_topic_outside_the_list_asks_for_it() {
    let mut s = Server::forum();
    s.open(None);
    s.ingest_topic_list(&[7]);
    jump(&mut s, 1_001);
    s.serve();
    let ask = asked(&s, "getForumTopic");
    assert_eq!(ask["forum_topic_id"], 3);
}
