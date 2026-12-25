//! Searching with a forum topic open stays in that topic (issue 1689;
//! tdesktop `ChatWidget::searchInTopic`): the real window over a live driver
//! whose `tdjson` answers as TDLib does. Needs the `demo-capture` feature.

use crate::ui::topic_jump_tests::{Forum, PHOTOS};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use serde_json::{Value, json};
use std::time::Duration;

/// The search's quiet window passes and everything asked is answered.
fn settle(forum: &mut Forum) {
    forum.vcx.executor().advance_clock(Duration::from_secs(2));
    forum.serve();
}

fn topic_open(forum: &mut Forum) -> Option<i32> {
    forum.app.read_with(&forum.vcx, |app, _| {
        app.session().and_then(|s| s.open_forum_topic())
    })
}

/// The `topic_id` of every message search sent so far.
fn searched(forum: &mut Forum) -> Vec<Value> {
    forum
        .sent()
        .into_iter()
        .filter(|ask| ask["@type"] == "searchChatMessages" && ask["query"] == "mes")
        .map(|ask| ask["topic_id"].clone())
        .collect()
}

fn type_keys(forum: &mut Forum, keys: &str) {
    forum.vcx.simulate_keystrokes(keys);
    forum.serve();
}

fn assert_stays(forum: &mut Forum, step: &str) {
    assert_eq!(topic_open(forum), Some(PHOTOS), "{step}: the open topic");
}

fn in_photos() -> Value {
    json!({"@type": "messageTopicForum", "forum_topic_id": PHOTOS})
}

fn in_topic(forum: &mut Forum) -> Forum_hits {
    forum.app.read_with(&forum.vcx, |app, _| {
        let session = app.session().expect("session");
        let search = &session.search.chat_search;
        Forum_hits {
            total: search.total_count(),
            ids: search.hits().iter().map(|hit| hit.message_id.0).collect(),
        }
    })
}

#[allow(non_camel_case_types)]
struct Forum_hits {
    total: i32,
    ids: Vec<i64>,
}

fn search_from_the_header(cx: &mut TestAppContext, way: &str) {
    let mut forum = Forum::new(cx);
    forum.open_forum();
    forum.open_topic(PHOTOS);
    match way {
        "button" => {
            forum
                .vcx
                .update(|window, cx| window.click("chat-find", cx));
            forum.serve();
        }
        "shortcut" => {
            // The shortcut acts on the chat that holds the keyboard.
            forum.update(|app, window, cx| app.focus_opened_chat(window, cx));
            type_keys(&mut forum, "secondary-f");
        }
        _ => forum.update(|app, window, cx| app.open_chat_search_ui(window, cx)),
    }
    assert!(
        forum
            .app
            .read_with(&forum.vcx, |app, _| app.chat_search_is_open()),
        "{way}: the search opened"
    );
    assert_stays(&mut forum, "opening the search");
    type_keys(&mut forum, "m e s");
    assert_stays(&mut forum, "typing");
    settle(&mut forum);
    assert_stays(&mut forum, "results arriving");
    assert_eq!(searched(&mut forum), [in_photos()], "the request names the topic");
    let hits = in_topic(&mut forum);
    assert!(!hits.ids.is_empty());
    assert!(hits.ids.iter().all(|id| *id < 2_000), "only this topic's");
    assert_eq!(usize::try_from(hits.total).ok(), Some(110), "the counter too");
    forum.update(|app, _, cx| app.chat_search_older(cx));
    assert_stays(&mut forum, "going through results");
    forum.update(|app, _, cx| app.chat_search_newer(cx));
    assert_stays(&mut forum, "back down");
    let second = in_topic(&mut forum).ids[1];
    forum.update(|app, _, cx| {
        app.jump_chat_search_message(quill::ids::MessageId(second), cx)
    });
    assert_stays(&mut forum, "clicking a result");
    forum.update(|app, window, cx| app.close_chat_search_ui(window, cx));
    assert_stays(&mut forum, "closing the search");
}

#[gpui_kit::test]
fn a_topic_search_stays_in_the_topic(cx: &mut TestAppContext) {
    search_from_the_header(cx, "button");
}

#[gpui_kit::test]
fn a_topic_search_opened_by_shortcut_stays(cx: &mut TestAppContext) {
    search_from_the_header(cx, "shortcut");
}

#[gpui_kit::test]
fn typing_in_the_field_above_the_list_moves_no_topic(cx: &mut TestAppContext) {
    let mut forum = Forum::new(cx);
    forum.open_forum();
    forum.open_topic(PHOTOS);
    forum.update(|app, window, cx| app.open_search_ui(window, cx));
    type_keys(&mut forum, "m e s");
    settle(&mut forum);
    assert_stays(&mut forum, "the global search");
}
