//! The forward box's topic step and where a forward leaves the view, over a
//! live driver whose `tdjson` only records.
#![cfg(test)]
#![cfg(feature = "demo-capture")]

use crate::ui::forum_rig_tests::*;
use crate::ui::recording_leave_tests::{assert_asks, click};
use crate::ui::task_rig_tests::record;
use crate::ui::topic_jump_tests::{FORUM, Forum, TALK};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use quill::composer::ForwardDraft;
use quill::ids::{ChatId, MessageId, TopicId};
use quill::lang::{keys, tr};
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

fn draw(forum: &mut Forum) {
    forum.vcx.run_until_parked();
    forum.vcx.update(|window, cx| window.render_frame(cx));
}

fn has(forum: &mut Forum, id: &'static str) -> bool {
    draw(forum);
    forum.vcx.update(|window, _| window.try_find(id).is_some())
}

fn escape(forum: &mut Forum) {
    draw(forum);
    forum.vcx.simulate_keystrokes("escape");
    draw(forum);
    forum.serve();
}

/// (box open, asking for a topic, ticked chats, comment)
fn box_state(forum: &mut Forum) -> (bool, bool, usize, String) {
    forum.app.read_with(&forum.vcx, |app, cx| {
        (
            app.share.forward.picker_open(),
            app.forward_topic_step().is_some(),
            app.share.tick_count(),
            app.share.comment_input.read(cx).value().to_string(),
        )
    })
}

#[gpui_kit::test]
fn the_topic_step_has_no_send_or_more(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, OTHER);
    assert!(has(&mut forum, "share-send"));
    assert!(has(&mut forum, "forward-box-more"));
    tick(&mut forum, FORUM.0);
    assert!(!has(&mut forum, "share-send"));
    assert!(!has(&mut forum, "forward-box-more"));
    act(&mut forum, |app, window, cx| {
        app.leave_forward_topic_step(window, cx)
    });
    assert!(has(&mut forum, "share-send"), "back on the chats");
}

#[gpui_kit::test]
fn escape_leaves_the_topic_list_then_closes_the_box(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, OTHER);
    act(&mut forum, |app, window, cx| {
        app.share
            .comment_input
            .update(cx, |input, cx| input.set_value("look", window, cx));
    });
    tick(&mut forum, FORUM.0);
    escape(&mut forum);
    assert_eq!(box_state(&mut forum), (true, false, 1, "look".to_string()));
    escape(&mut forum);
    let (open, ..) = box_state(&mut forum);
    assert!(!open, "the second Escape closes the box");
}

/// The box sends to `dest` while a voice message records in the source chat.
fn forward_while_recording(cx: &mut TestAppContext, dest: i64) -> Forum {
    let mut forum = boxed(cx);
    record(&forum.app.clone(), &mut forum.vcx);
    tick(&mut forum, dest);
    if dest == FORUM.0 {
        forum
            .vcx
            .update(|window, cx| window.click(("forward-topic", TALK as u64), cx));
        forum.serve();
    }
    draw(&mut forum);
    click(&mut forum.vcx, "share-send");
    forum.serve();
    assert_eq!(requests(&mut forum, "forwardMessages").len(), 1);
    let app = forum.app.clone();
    assert_asks(&app, &mut forum.vcx);
    assert_eq!(shown(&mut forum), (Some(ChatId(SOURCE)), None), "held");
    forum
}

fn recording(forum: &mut Forum) -> bool {
    forum
        .app
        .read_with(&forum.vcx, |app, _| app.recording_active())
}

#[gpui_kit::test]
fn keeping_the_recording_stays_after_the_forward(cx: &mut TestAppContext) {
    let mut forum = forward_while_recording(cx, OTHER);
    click(&mut forum.vcx, "keep-recording");
    forum.serve();
    assert!(recording(&mut forum));
    assert_eq!(shown(&mut forum), (Some(ChatId(SOURCE)), None));
    assert!(!box_state(&mut forum).0, "the forward already went");
}

#[gpui_kit::test]
fn discarding_the_recording_opens_the_forwarded_chat(cx: &mut TestAppContext) {
    let mut forum = forward_while_recording(cx, OTHER);
    click(&mut forum.vcx, "discard-record-confirm");
    forum.serve();
    assert!(!recording(&mut forum));
    assert_eq!(shown(&mut forum), (Some(ChatId(OTHER)), None));
}

#[gpui_kit::test]
fn discarding_the_recording_opens_the_forwarded_topic(cx: &mut TestAppContext) {
    let mut forum = forward_while_recording(cx, FORUM.0);
    click(&mut forum.vcx, "discard-record-confirm");
    forum.serve();
    assert!(!recording(&mut forum));
    assert_eq!(shown(&mut forum), (Some(FORUM), Some(TALK)));
}

/// Only Escape steps back: the close button still closes from the topic list.
#[gpui_kit::test]
fn the_close_button_closes_the_box_from_the_topic_list(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, FORUM.0);
    draw(&mut forum);
    click(&mut forum.vcx, "close");
    forum.serve();
    assert!(!box_state(&mut forum).0);
}

/// The `esc_stack` layer steps back the same way, for an Escape that does not
/// reach the dialog.
#[gpui_kit::test]
fn the_escape_layer_leaves_the_topic_list_first(cx: &mut TestAppContext) {
    let mut forum = boxed(cx);
    tick(&mut forum, OTHER);
    tick(&mut forum, FORUM.0);
    act(&mut forum, |app, window, cx| {
        assert!(app.dismiss_topmost_layer(window, cx));
    });
    assert_eq!(box_state(&mut forum), (true, false, 1, String::new()));
    act(&mut forum, |app, window, cx| {
        assert!(app.dismiss_topmost_layer(window, cx));
    });
    assert!(!box_state(&mut forum).0);
}

fn placeholder(forum: &mut Forum) -> String {
    draw(forum);
    forum.app.read_with(&forum.vcx, |app, cx| {
        app.share
            .search_input
            .read(cx)
            .presentation()
            .placeholder()
            .to_string()
    })
}

/// The one search field says what it filters on each step.
#[gpui_kit::test]
fn the_search_field_names_what_it_filters(cx: &mut TestAppContext) {
    let chats = tr(keys::Q_MISC_SEARCH_CHATS);
    let topics = tr(keys::DLG_FILTER);
    let mut forum = boxed(cx);
    assert_eq!(placeholder(&mut forum), chats);
    // Left by Escape.
    tick(&mut forum, FORUM.0);
    assert_eq!(placeholder(&mut forum), topics);
    escape(&mut forum);
    assert_eq!(placeholder(&mut forum), chats);
    // Left by picking a topic.
    tick(&mut forum, FORUM.0);
    assert_eq!(placeholder(&mut forum), topics);
    forum
        .vcx
        .update(|window, cx| window.click(("forward-topic", TALK as u64), cx));
    forum.serve();
    assert_eq!(placeholder(&mut forum), chats);
    // The box closed from the topic list, then opened again.
    tick(&mut forum, FORUM.0);
    tick(&mut forum, FORUM.0);
    assert_eq!(placeholder(&mut forum), topics);
    act(&mut forum, |app, window, cx| {
        app.close_forward_picker(window, cx)
    });
    assert_eq!(placeholder(&mut forum), chats);
    act(&mut forum, |app, window, cx| {
        app.open_forward_picker(window, cx)
    });
    assert_eq!(placeholder(&mut forum), chats);
}

/// A channel's direct messages ask for a conversation the same way.
#[gpui_kit::test]
fn the_search_field_filters_direct_messages_conversations(cx: &mut TestAppContext) {
    const DIRECT: i64 = 7_803;
    let mut forum = boxed(cx);
    chat(&mut forum, DIRECT, false, "Direct");
    forum.take(
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
        "id": DIRECT, "is_channel": false, "is_direct_messages_group": true,
        "is_administered_direct_messages_group": true,
        "status": {"@type": "chatMemberStatusAdministrator", "can_be_edited": false,
            "rights": {"@type": "chatAdministratorRights",
                "can_manage_direct_messages": true}}}}),
    );
    tick(&mut forum, DIRECT);
    assert!(box_state(&mut forum).1, "asks for a conversation");
    assert_eq!(placeholder(&mut forum), tr(keys::DLG_FILTER));
    escape(&mut forum);
    assert_eq!(placeholder(&mut forum), tr(keys::Q_MISC_SEARCH_CHATS));
}
