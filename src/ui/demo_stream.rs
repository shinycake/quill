//! Performance fixture: `QUILL_DEMO_UPDATE_STREAM=<updates per second>`
//! feeds a screenshot demo a steady stream of synthetic TDLib updates,
//! through the real reducer and the poll loop's redraw policy, so the
//! idle cost of a signed-in account (contacts going on and offline,
//! people typing in other chats, unread totals, automatic downloads) can
//! be measured on a fixture.
//!
//! The mix repeats every eight updates: a contact goes offline, someone
//! starts typing in another chat, an update Quill does not parse, the
//! contact comes back online, the typing stops, the unread totals change,
//! an automatic download progresses, another chat is read elsewhere.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use gpui_kit::*;
use quill::ids::ChatId;
use quill::telegram::client::OwnedEnvelope;
use quill::telegram::envelope::{ChatKind, MessageSender, parse_envelope};
use std::time::Duration;

/// File id the stream reports automatic download progress for.
const STREAM_FILE_ID: i32 = 990_001;

pub(super) fn update_stream_rate() -> Option<u32> {
    std::env::var("QUILL_DEMO_UPDATE_STREAM")
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|rate| *rate > 0)
}

impl QuillApp {
    pub(super) fn spawn_demo_update_stream(&mut self, rate: u32, cx: &mut Context<Self>) {
        // screen-scope: the demo update stream feeds the one demo session, which never switches accounts.
        Self::spawn_app(cx, async move |this, cx| {
            let mut step = 0_u64;
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(1.0 / f64::from(rate)))
                    .await;
                if this
                    .update(cx, |this, cx| this.demo_stream_step(step, cx))
                    .is_err()
                {
                    break;
                }
                step += 1;
            }
        })
        .detach();
    }

    fn demo_stream_step(&mut self, step: u64, cx: &mut Context<Self>) {
        let Some(session) = self.window_demo_mut() else {
            return;
        };
        let open = session.open_chat_id();
        if step.is_multiple_of(2)
            && stream_into_open_chat()
            && let Some(json) = open.and_then(|chat| open_chat_update(session, chat, step / 2))
        {
            apply_json(self, &json, cx);
            return;
        }
        // A private chat and another chat, neither of them open.
        let mut others: Vec<(ChatId, Option<i64>)> = session
            .chats
            .values()
            .filter(|chat| Some(chat.id) != open)
            .map(|chat| {
                let user = match chat.kind {
                    ChatKind::Private { user_id } => Some(user_id.0),
                    _ => None,
                };
                (chat.id, user)
            })
            .collect();
        others.sort_by_key(|(id, _)| id.0);
        let Some(&(private_chat, Some(user))) = others.iter().find(|(_, user)| user.is_some())
        else {
            return;
        };
        let other = others
            .iter()
            .map(|(id, _)| *id)
            .find(|id| *id != private_chat)
            .unwrap_or(private_chat);
        session.begin_download(quill::ids::FileId(STREAM_FILE_ID));
        let json = match step % 8 {
            0 => format!(
                r#"{{"@type":"updateUserStatus","user_id":{user},"status":{{"@type":"userStatusOffline","was_online":{step}}}}}"#
            ),
            1 => typing(other.0, user, "chatActionTyping"),
            2 => r#"{"@type":"updateHavePendingNotifications","have_delayed_notifications":false,"have_unreceived_notifications":false}"#.to_string(),
            3 => format!(
                r#"{{"@type":"updateUserStatus","user_id":{user},"status":{{"@type":"userStatusOnline","expires":{step}}}}}"#
            ),
            4 => typing(other.0, user, "chatActionCancel"),
            5 => format!(
                r#"{{"@type":"updateUnreadChatCount","chat_list":{{"@type":"chatListMain"}},"total_count":40,"unread_count":{},"unread_unmuted_count":1,"marked_as_unread_count":0,"marked_as_unread_unmuted_count":0}}"#,
                step % 5
            ),
            6 => format!(
                r#"{{"@type":"updateFile","file":{{"@type":"file","id":{STREAM_FILE_ID},"size":100000,"expected_size":100000,"local":{{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":true,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":{}}},"remote":{{"@type":"remoteFile","id":"r","unique_id":"u","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":100000}}}}}}"#,
                step % 100_000
            ),
            _ => format!(
                r#"{{"@type":"updateChatReadOutbox","chat_id":{},"last_read_outbox_message_id":{step}}}"#,
                other.0
            ),
        };
        apply_json(self, &json, cx);
    }
}

fn apply_json(app: &mut QuillApp, json: &str, cx: &mut Context<QuillApp>) {
    let Some(session) = app.clients.window_demo_mut(app.screen.windows.in_place) else {
        return;
    };
    let Ok(envelope) = parse_envelope(json) else {
        return;
    };
    let need = quill::state::redraw_need(session, &envelope);
    let seq = app.demo_ui.next_seq(session.last_seq);
    session.apply(OwnedEnvelope {
        seq,
        client_id: None,
        envelope,
    });
    app.redraw_polled(need, false, cx);
}

/// `QUILL_DEMO_STREAM_OPEN=1`: every other update of the stream goes to
/// the open chat, a busy chat: a new message, a reaction on the newest,
/// and now and then the message above the newest deleted.
fn stream_into_open_chat() -> bool {
    std::env::var_os("QUILL_DEMO_STREAM_OPEN").is_some_and(|value| value == "1")
}

/// Text of the messages the stream posts.
const STREAM_TEXT: &str = "Stream message";

fn open_chat_update(session: &quill::state::Session, chat: ChatId, step: u64) -> Option<String> {
    let history = session.histories.get(&chat.0)?;
    let mut newest = history.messages.values().rev();
    let last = newest.next()?;
    let chat_id = chat.0;
    Some(match step % 6 {
        0 | 2 | 4 => {
            // Two from whoever wrote last that is not the user, then one
            // of the user's own, so runs form and break.
            let incoming = history
                .messages
                .values()
                .rev()
                .find(|message| !message.is_outgoing)
                .filter(|_| step % 6 != 4);
            let outgoing = incoming.is_none();
            let sender =
                incoming
                    .and_then(|message| message.sender)
                    .map_or(String::new(), |sender| match sender {
                        MessageSender::User { user_id } => format!(
                            r#""sender_id":{{"@type":"messageSenderUser","user_id":{user_id}}},"#
                        ),
                        MessageSender::Chat { chat_id } => format!(
                            r#""sender_id":{{"@type":"messageSenderChat","chat_id":{chat_id}}},"#
                        ),
                    });
            let date = quill::local_time::now_unix();
            format!(
                r#"{{"@type":"updateNewMessage","message":{{"id":{},"chat_id":{chat_id},{sender}"is_outgoing":{outgoing},"date":{date},"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"{STREAM_TEXT} {step}","entities":[]}}}}}}}}"#,
                last.id.0 + 1
            )
        }
        1 | 3 => format!(
            r#"{{"@type":"updateMessageInteractionInfo","chat_id":{chat_id},"message_id":{},"interaction_info":{{"@type":"messageInteractionInfo","view_count":{step},"forward_count":0,"reactions":{{"@type":"messageReactions","reactions":[{{"@type":"messageReaction","type":{{"@type":"reactionTypeEmoji","emoji":"👍"}},"total_count":{},"is_chosen":false,"recent_sender_ids":[]}}],"are_tags":false}}}}}}"#,
            last.id.0,
            step / 2 + 1
        ),
        _ => {
            // Only a message the stream posted, never the demo's own.
            let above = newest.next()?;
            let posted = quill::state::effective_preview(above).starts_with(STREAM_TEXT);
            if !posted {
                return None;
            }
            format!(
                r#"{{"@type":"updateDeleteMessages","chat_id":{chat_id},"message_ids":[{}],"is_permanent":true,"from_cache":false}}"#,
                above.id.0
            )
        }
    })
}

fn typing(chat_id: i64, user_id: i64, action: &str) -> String {
    format!(
        r#"{{"@type":"updateChatAction","chat_id":{chat_id},"topic_id":null,"sender_id":{{"@type":"messageSenderUser","user_id":{user_id}}},"action":{{"@type":"{action}"}}}}"#
    )
}
