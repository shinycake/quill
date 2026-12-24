//! Whole sending tasks, through the real window over a live driver whose
//! `tdjson` only records: what is typed, sent, left and come back to.
//! Needs the `demo-capture` feature.
#![cfg(all(test, feature = "demo-capture"))]

use crate::ui::app::{PaneMode, QuillApp};
use crate::ui::scheduled::ScheduleTarget;
use crate::ui::topic_jump_tests::{FORUM, Forum, TALK};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Focusable, TestAppContext};
use quill::composer::ComposerScheduling;
use quill::ids::{ChatId, MessageId};
use serde_json::{Value, json};
use std::time::Duration;

const CLUB: i64 = 7_701;
const CHANNEL: i64 = 13;
const DISCUSSION: i64 = 14;
const POST: i64 = 1_048_576;

fn text(text: &str) -> Value {
    json!({"@type": "messageText",
        "text": {"@type": "formattedText", "text": text, "entities": []}})
}

fn chat(forum: &mut Forum, id: i64, channel: bool, title: &str) {
    forum.take(
        json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": id,
        "title": title, "unread_count": 0,
        "type": {"@type": "chatTypeSupergroup", "supergroup_id": id, "is_channel": channel},
        "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
            "order": id.to_string(), "is_pinned": false}]}}),
    );
}

fn status(forum: &mut Forum, id: i64, channel: bool, status: Value) {
    forum.take(
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
        "id": id, "is_channel": channel, "is_forum": id == 16, "member_count": 3,
        "has_linked_chat": id == CHANNEL || id == DISCUSSION,
        "join_to_send_messages": false, "status": status}}),
    );
}

fn member() -> Value {
    json!({"@type": "chatMemberStatusMember"})
}

/// A group with 30 s slow mode; `left` seconds of a wait are running.
fn slow_club(cx: &mut TestAppContext, left: i64) -> Forum {
    let mut forum = Forum::new(cx);
    chat(&mut forum, CLUB, false, "Slow Club");
    status(&mut forum, CLUB, false, member());
    forum.take(
        json!({"@type": "updateSupergroupFullInfo", "supergroup_id": CLUB,
        "supergroup_full_info": {"@type": "supergroupFullInfo", "description": "",
            "member_count": 3, "slow_mode_delay": 30,
            "slow_mode_delay_expires_in": left, "linked_chat_id": 0}}),
    );
    open(&mut forum, CLUB);
    forum
}

fn act(
    forum: &mut Forum,
    f: impl FnOnce(&mut QuillApp, &mut gpui_kit::Window, &mut gpui_kit::Context<QuillApp>),
) {
    forum.app.update_in(&mut forum.vcx, |app, window, cx| {
        f(app, window, cx);
        cx.notify();
    });
    forum.vcx.run_until_parked();
}

fn open(forum: &mut Forum, id: i64) {
    act(forum, |app, window, cx| {
        app.select_listed_chat(ChatId(id), window, cx);
        let focus = app.composer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
}

fn typed(forum: &mut Forum, text: &str) {
    forum.vcx.simulate_input(text);
    forum.vcx.run_until_parked();
}

fn keys(forum: &mut Forum, keys: &str) {
    forum.vcx.simulate_keystrokes(keys);
    forum.vcx.run_until_parked();
}

fn field(forum: &mut Forum) -> String {
    forum.app.read_with(&forum.vcx, |app, cx| {
        app.composer.read(cx).value().to_string()
    })
}

fn sent(forum: &mut Forum, kind: &str) -> Vec<Value> {
    let mut sent = forum.sent();
    sent.retain(|request| request["@type"] == kind);
    sent
}

/// TDLib takes the last `sendMessage`: its temporary message comes back.
fn accept_send(forum: &mut Forum, chat: i64, temporary: i64, content: Value) {
    let request = sent(forum, "sendMessage").pop().expect("a send went out");
    forum.take(
        json!({"@type": "message", "@extra": request["@extra"].clone(),
        "id": temporary, "chat_id": chat, "is_outgoing": true, "date": 1_790_000_000,
        "sender_id": {"@type": "messageSenderUser", "user_id": 1},
        "sending_state": {"@type": "messageSendingStatePending", "sending_id": 0},
        "content": content}),
    );
}

fn can_write(forum: &mut Forum) -> bool {
    forum
        .app
        .read_with(&forum.vcx, |app, _| app.composer_available(PaneMode::Ready))
}

/// SEND-1. A caption typed for a file is saved as the chat's draft after a
/// quiet second. Once the file is sent, that draft must go from Telegram
/// too: `inputMessageDocument`, `...Photo` and `...Video` have no
/// `clear_draft`, so `setChatDraftMessage` with null has to follow.
#[gpui_kit::test]
fn a_sent_caption_is_not_left_as_a_draft(cx: &mut TestAppContext) {
    let mut forum = Forum::new(cx);
    chat(&mut forum, CLUB, false, "Club");
    status(&mut forum, CLUB, false, member());
    open(&mut forum, CLUB);

    typed(&mut forum, "the report");
    forum.vcx.executor().advance_clock(Duration::from_secs(1));
    forum.vcx.run_until_parked();
    let saves = sent(&mut forum, "setChatDraftMessage");
    let save = saves.last().expect("the caption was saved as a draft");
    assert_eq!(
        save["draft_message"]["content"]["text"]["text"],
        "the report"
    );
    let extra = save["@extra"].clone();
    forum.take(json!({"@type": "ok", "@extra": extra}));

    let dir = quill::scratch::unique_dir("quill-send-caption");
    let file = dir.join("report.txt");
    std::fs::write(&file, b"report").expect("a fixture");
    act(&mut forum, move |app, window, cx| {
        app.attach_dropped_files(&[file], cx);
        app.submit_from_send_button(Default::default(), window, cx);
    });
    assert_eq!(field(&mut forum), "", "the caption went");
    let caption = json!({"@type": "messageText",
        "text": {"@type": "formattedText", "text": "the report", "entities": []}});
    accept_send(&mut forum, CLUB, 5, caption.clone());
    forum.take(
        json!({"@type": "updateMessageSendSucceeded", "old_message_id": 5,
        "message": {"@type": "message", "id": POST, "chat_id": CLUB, "is_outgoing": true,
            "date": 1_790_000_000,
            "sender_id": {"@type": "messageSenderUser", "user_id": 1},
            "content": caption}}),
    );
    act(&mut forum, |_, _, _| {});

    let last = sent(&mut forum, "setChatDraftMessage")
        .pop()
        .expect("a draft request");
    assert!(
        last["draft_message"].is_null(),
        "the sent caption is still this chat's draft on the server: {last}"
    );
}

/// SEND-2. Comments of a channel post are open to people who never joined
/// the discussion group (tdesktop `Data::CanSendAnyOf`: `HasLink` and not
/// `JoinToWrite`; `BottomControls::isJoinGroup` is false then).
#[gpui_kit::test]
fn comments_can_be_written_without_joining_the_group(cx: &mut TestAppContext) {
    let mut forum = Forum::new(cx);
    chat(&mut forum, CHANNEL, true, "News");
    status(&mut forum, CHANNEL, true, member());
    chat(&mut forum, DISCUSSION, false, "News chat");
    status(
        &mut forum,
        DISCUSSION,
        false,
        json!({"@type": "chatMemberStatusLeft"}),
    );
    open(&mut forum, CHANNEL);
    act(&mut forum, |app, window, cx| {
        app.open_thread_view(ChatId(CHANNEL), MessageId(POST), window, cx)
    });
    let ask = sent(&mut forum, "getMessageThread")
        .pop()
        .expect("the thread is asked for");
    forum.take(
        json!({"@type": "messageThreadInfo", "@extra": ask["@extra"].clone(),
        "chat_id": DISCUSSION, "message_thread_id": 2_097_152,
        "reply_info": {"@type": "messageReplyInfo", "reply_count": 0,
            "recent_replier_ids": [], "last_read_inbox_message_id": 0,
            "last_read_outbox_message_id": 0, "last_message_id": 0},
        "unread_message_count": 0,
        "messages": [{"@type": "message", "id": 2_097_152, "chat_id": DISCUSSION,
            "is_outgoing": false, "date": 1_790_000_000,
            "sender_id": {"@type": "messageSenderChat", "chat_id": CHANNEL},
            "content": text("the post")}],
        "draft_message": null}),
    );
    act(&mut forum, |_, _, _| {});
    act(&mut forum, |_, _, _| {});
    let chat = forum.app.read_with(&forum.vcx, |app, _| app.open_chat_id());
    assert_eq!(chat, Some(ChatId(DISCUSSION)), "the comments are on screen");
    assert!(
        can_write(&mut forum),
        "the comment field is replaced by \"Join group\""
    );
}

fn no_texts(forum: &mut Forum) {
    forum.take(json!({"@type": "updateChatPermissions", "chat_id": FORUM.0,
        "permissions": {"@type": "chatPermissions", "can_send_basic_messages": false}}));
}

fn creator() -> Value {
    json!({"@type": "chatMemberStatusCreator", "is_anonymous": false, "is_member": true})
}

/// SEND-3. The group's default rights bind its members, not its owner and
/// admins (tdesktop `Data::CanSendAnyOf`: `channel->hasAdminRights()`).
#[gpui_kit::test]
fn an_owner_writes_in_a_topic_where_members_may_not(cx: &mut TestAppContext) {
    let mut forum = Forum::new(cx);
    status(&mut forum, 16, false, creator());
    no_texts(&mut forum);
    forum.open_forum();
    forum.open_topic(TALK);
    assert!(can_write(&mut forum), "the owner has no field in the topic");
}

/// SEND-4. A closed topic stays open to those who can reopen it (tdesktop
/// `CanSendAnyOf(thread)`: `!topic->closed() || topic->canToggleClosed()`).
#[gpui_kit::test]
fn an_owner_writes_in_a_closed_topic(cx: &mut TestAppContext) {
    let mut forum = Forum::new(cx);
    status(&mut forum, 16, false, creator());
    forum.open_forum();
    forum.open_topic(TALK);
    forum.take(json!({"@type": "updateForumTopicInfo", "info": {
        "@type": "forumTopicInfo", "chat_id": FORUM.0, "forum_topic_id": TALK,
        "name": "Talk", "icon": {"@type": "forumTopicIcon", "color": 16766590,
            "custom_emoji_id": "0"},
        "is_general": false, "is_closed": true, "is_hidden": false}}));
    act(&mut forum, |_, _, _| {});
    assert!(
        can_write(&mut forum),
        "the owner has no field in the closed topic"
    );
    act(&mut forum, |app, window, cx| {
        app.submit_composer("closing note".into(), Default::default(), window, cx)
    });
    assert_eq!(
        sent(&mut forum, "sendMessage").len(),
        1,
        "the note went out"
    );
}

/// SEND-5. Slow mode: while one message is still being sent, a second is
/// refused and its text stays (tdesktop `showSlowmodeError`,
/// `latestSendingMessage`).
#[gpui_kit::test]
fn slow_mode_holds_a_second_message_while_the_first_is_sent(cx: &mut TestAppContext) {
    let mut forum = slow_club(cx, 0);
    typed(&mut forum, "one");
    keys(&mut forum, "enter");
    accept_send(&mut forum, CLUB, 5, text("one"));
    typed(&mut forum, "two");
    // `press`, not `keys`: a simulated keystroke that no send consumes
    // also types its newline, which no platform does for Enter.
    forum.vcx.update(|window, cx| window.press("enter", cx));
    forum.vcx.run_until_parked();
    assert_eq!(
        sent(&mut forum, "sendMessage").len(),
        1,
        "the second message went out and the server refuses it"
    );
    assert_eq!(field(&mut forum), "two", "its text stays in the field");
}

/// SEND-6. A slow-mode wait does not hold a scheduled message (tdesktop
/// `HistoryWidget::send`: `if (!options.scheduled)` around the check).
#[gpui_kit::test]
fn a_message_is_scheduled_during_the_slow_mode_wait(cx: &mut TestAppContext) {
    let mut forum = slow_club(cx, 25);
    typed(&mut forum, "for tomorrow");
    act(&mut forum, |app, window, cx| {
        let at = quill::local_time::now_unix() + 24 * 3600;
        app.apply_schedule(
            ScheduleTarget::ComposerThenSend { effect: 0 },
            ComposerScheduling::at(at),
            window,
            cx,
        );
    });
    let out = sent(&mut forum, "sendMessage");
    assert_eq!(out.len(), 1, "the scheduled message was refused");
    assert_eq!(
        out[0]["options"]["scheduling_state"]["@type"],
        "messageSchedulingStateSendAtDate"
    );
}

/// SEND-7. Text typed in a forum shown as one list ("View as Messages", the
/// "All" tab) is still there after a look at another chat.
#[gpui_kit::test]
fn text_typed_in_a_forums_all_view_survives_a_chat_switch(cx: &mut TestAppContext) {
    let mut forum = Forum::viewed(cx, false);
    chat(&mut forum, CLUB, false, "Club");
    status(&mut forum, CLUB, false, member());
    open(&mut forum, FORUM.0);
    assert!(can_write(&mut forum), "the All view has a field");
    typed(&mut forum, "half a thought");
    open(&mut forum, CLUB);
    assert_eq!(
        field(&mut forum),
        "",
        "it does not follow to the other chat"
    );
    open(&mut forum, FORUM.0);
    assert_eq!(field(&mut forum), "half a thought", "the text is lost");
}

/// SEND-8. With "Send with Enter", Ctrl/Cmd+Enter starts a new line
/// (lib_ui `InputField::ShouldSubmit` is false for it, and
/// `keyPressEventInner` drops the modifier and lets the field break the line).
#[gpui_kit::test]
fn ctrl_enter_breaks_the_line_when_enter_sends(cx: &mut TestAppContext) {
    let mut forum = Forum::new(cx);
    chat(&mut forum, CLUB, false, "Club");
    status(&mut forum, CLUB, false, member());
    open(&mut forum, CLUB);
    typed(&mut forum, "one");
    keys(&mut forum, "secondary-enter");
    typed(&mut forum, "two");
    assert!(
        sent(&mut forum, "sendMessage").is_empty(),
        "nothing is sent"
    );
    assert_eq!(field(&mut forum), "one\ntwo");
}

/// SEND-10. A scheduled message Telegram refused does not read as one that
/// will go out.
#[gpui_kit::test]
fn a_refused_scheduled_message_does_not_look_scheduled(cx: &mut TestAppContext) {
    use crate::ui::scheduled::scheduled_message_label;
    use quill::schedule::ScheduleKind;
    let mut forum = Forum::new(cx);
    chat(&mut forum, CLUB, false, "Club");
    status(&mut forum, CLUB, false, member());
    open(&mut forum, CLUB);
    let message = |id: i64, state: Value| {
        json!({"@type": "message", "id": id, "chat_id": CLUB, "is_outgoing": true,
            "date": 1_790_000_000, "sending_state": state,
            "sender_id": {"@type": "messageSenderUser", "user_id": 1},
            "scheduling_state": {"@type": "messageSchedulingStateSendAtDate",
                "send_date": 1_800_000_000, "repeat_period": 0},
            "content": text("happy birthday")})
    };
    let label = |forum: &mut Forum| {
        forum.app.read_with(&forum.vcx, |app, _| {
            let session = app.session().expect("a session");
            let row = session.scheduled_in(ChatId(CLUB)).next().expect("the row");
            scheduled_message_label(row, ScheduleKind::Schedule)
        })
    };
    forum.take(json!({"@type": "updateNewMessage", "message":
        message(5, json!({"@type": "messageSendingStatePending", "sending_id": 0}))}));
    let waiting = label(&mut forum);
    let error = json!({"@type": "error", "code": 400, "message": "SCHEDULE_TOO_MUCH"});
    forum.take(
        json!({"@type": "updateMessageSendFailed", "old_message_id": 5,
        "error": error, "message": message(6, json!({
            "@type": "messageSendingStateFailed", "error": error,
            "can_retry": false, "need_another_sender": false,
            "need_another_reply_quote": false, "need_drop_reply": false,
            "required_paid_message_star_count": 0, "retry_after": 0}))}),
    );
    assert_ne!(
        label(&mut forum),
        waiting,
        "the refused row reads as scheduled"
    );
}
