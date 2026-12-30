//! The forward box's topic step and where a forward leaves the view, over a
//! live driver whose `tdjson` only records.
#![cfg(test)]
#![cfg(feature = "demo-capture")]

use crate::ui::forum_rig_tests::*;
use crate::ui::topic_jump_tests::{FORUM, Forum, TALK};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use quill::composer::ForwardDraft;
use quill::ids::{ChatId, MessageId, TopicId};
use quill::share_box::ShareSend;
use serde_json::{Value, json};

const SOURCE: i64 = 7_801;
const OTHER: i64 = 7_802;
const SAVED: i64 = 500;
const MESSAGE: i64 = 9_000_000;

/// A group holding one message, the forum, another group and Saved
/// Messages; the box is open over that message.
fn boxed(cx: &mut TestAppContext) -> Forum {
    let mut forum = Forum::new(cx);
    forum.take(json!({"@type": "updateOption", "name": "my_id",
        "value": {"@type": "optionValueInteger", "value": "500"}}));
    for (id, title) in [(SOURCE, "Source"), (OTHER, "Other")] {
        chat(&mut forum, id, false, title);
        status(&mut forum, id, false, member());
    }
    forum.take(
        json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": SAVED,
        "title": "Me", "unread_count": 0,
        "type": {"@type": "chatTypePrivate", "user_id": SAVED},
        "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
            "order": "1", "is_pinned": false}]}}),
    );
    // The rig's server only knows the forum's history.
    forum.answer_with(|ask| {
        (ask["@type"] == "getChatHistory" && ask["chat_id"] == SOURCE).then(|| {
            json!({"@type": "messages", "total_count": 1, "messages": [{
                "@type": "message", "id": MESSAGE, "chat_id": SOURCE,
                "is_outgoing": false, "date": 1_790_000_000,
                "sender_id": {"@type": "messageSenderUser", "user_id": 81},
                "content": text("one")}]})
        })
    });
    open(&mut forum, SOURCE);
    forum.serve();
    act(&mut forum, |app, window, cx| {
        if let Some(draft) =
            ForwardDraft::from_message(ChatId(SOURCE), TopicId::None, MessageId(MESSAGE), false)
        {
            app.share.forward = crate::ui::forward_stage::ForwardStage::Selecting(draft);
        }
        app.open_forward_picker(window, cx);
    });
    forum
}

fn tick(forum: &mut Forum, chat: i64) {
    act(forum, |app, window, cx| {
        app.toggle_share_destination(ChatId(chat), window, cx);
    });
    forum.serve();
}

fn send(forum: &mut Forum, mode: ShareSend) {
    act(forum, |app, window, cx| {
        app.submit_share(mode, window, cx);
    });
    forum.serve();
}

fn requests(forum: &mut Forum, kind: &str) -> Vec<Value> {
    sent(forum, kind)
}

fn shown(forum: &mut Forum) -> (Option<ChatId>, Option<i32>) {
    forum.app.read_with(&forum.vcx, |app, _| {
        let session = app.session().expect("session");
        (session.open_chat_id(), session.open_forum_topic())
    })
}

fn ticks(forum: &mut Forum) -> usize {
    forum
        .app
        .read_with(&forum.vcx, |app, _| app.share.tick_count())
}

#[gpui_kit::test]
fn a_forum_is_ticked_with_a_topic_and_one_forward_opens_it(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, FORUM.0);
    assert_eq!(ticks(&mut forum), 0, "not ticked before a topic is chosen");
    let listed = forum.vcx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(("forward-topic", TALK as u64)).is_some()
    });
    assert!(listed, "the forum's topics are listed");
    forum
        .vcx
        .update(|window, cx| window.click(("forward-topic", TALK as u64), cx));
    forum.serve();
    assert_eq!(ticks(&mut forum), 1);
    let name = forum
        .app
        .read_with(&forum.vcx, |app, _| app.ticked_topic_name(FORUM));
    assert_eq!(name.as_deref(), Some("Talk"));
    act(&mut forum, |app, window, cx| {
        app.share
            .comment_input
            .update(cx, |input, cx| input.set_value("look", window, cx));
    });
    send(&mut forum, ShareSend::Normal);
    let forwards = requests(&mut forum, "forwardMessages");
    assert_eq!(forwards.len(), 1);
    assert_eq!(forwards[0]["chat_id"], FORUM.0);
    assert_eq!(forwards[0]["topic_id"]["@type"], "messageTopicForum");
    assert_eq!(forwards[0]["topic_id"]["forum_topic_id"], TALK);
    let comment = requests(&mut forum, "sendMessage");
    assert_eq!(comment.len(), 1);
    assert_eq!(comment[0]["topic_id"]["forum_topic_id"], TALK);
    assert_eq!(shown(&mut forum), (Some(FORUM), Some(TALK)));
}

#[gpui_kit::test]
fn one_plain_chat_is_opened_after_the_forward(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, OTHER);
    send(&mut forum, ShareSend::Silent);
    let forwards = requests(&mut forum, "forwardMessages");
    assert_eq!(forwards.len(), 1);
    assert_eq!(forwards[0]["topic_id"], Value::Null);
    assert_eq!(shown(&mut forum), (Some(ChatId(OTHER)), None));
}

#[gpui_kit::test]
fn several_targets_stay_put_and_are_confirmed(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, OTHER);
    tick(&mut forum, SAVED);
    send(&mut forum, ShareSend::Normal);
    assert_eq!(requests(&mut forum, "forwardMessages").len(), 2);
    assert_eq!(shown(&mut forum), (Some(ChatId(SOURCE)), None));
    let note = forum.app.read_with(&forum.vcx, |app, _| {
        app.connection.status_note().to_string()
    });
    assert!(
        note.contains("forwarded to Other and Saved Messages"),
        "{note}"
    );
}

#[gpui_kit::test]
fn a_forward_to_saved_messages_stays_put(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, SAVED);
    send(&mut forum, ShareSend::Normal);
    assert_eq!(shown(&mut forum), (Some(ChatId(SOURCE)), None));
}

#[gpui_kit::test]
fn leaving_the_topic_list_ticks_nothing_and_a_tick_can_be_taken_back(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, FORUM.0);
    act(&mut forum, |app, window, cx| {
        app.leave_forward_topic_step(window, cx)
    });
    assert_eq!(ticks(&mut forum), 0);
    tick(&mut forum, FORUM.0);
    act(&mut forum, |app, window, cx| {
        app.activate_first_forward_destination(window, cx)
    });
    forum.serve();
    assert_eq!(ticks(&mut forum), 1, "Enter takes the first topic");
    tick(&mut forum, FORUM.0);
    assert_eq!(ticks(&mut forum), 0, "a ticked forum unticks at once");
}

#[gpui_kit::test]
fn a_scheduled_forward_stays_put(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, OTHER);
    send(
        &mut forum,
        ShareSend::Scheduled(quill::composer::ComposerScheduling::at(2_000_000_000)),
    );
    assert_eq!(requests(&mut forum, "forwardMessages").len(), 1);
    assert_eq!(shown(&mut forum), (Some(ChatId(SOURCE)), None));
}
