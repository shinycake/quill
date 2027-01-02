//! Send was pressed, the last words are still coming, and the field is left
//! or filled with something else: each way out.
use super::tests::{Rig, english};
use super::words::Then;
use crate::ui::app::QuillApp;
use crate::ui::on_screen::Farewell as _;
use crate::ui::recording_state::RecordingUi;
use crate::ui::task_rig_tests::{CHANNEL, FORUM, GROUP, frames};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::{Context, TestAppContext, Window};
use quill::composer::{ComposerEdit, ComposerReplyTo};
use quill::ids::{ChatId, MessageId};
use quill::state::DeepLinkAction;
use serde_json::{Value, json};
use std::time::Duration;

/// Id, reply target and text of each message sent.
type Sent = (i64, Option<i64>, String);

const FIRST: i64 = 1 << 20;
const SECOND: i64 = 2 << 20;

impl Rig {
    fn say_and_send(&mut self, text: &str) {
        self.dictate();
        self.hear(text);
        self.press("enter");
        assert!(self.sent_texts().is_empty(), "the last words may come");
        self.look(|app| assert!(app.send_is_waiting()));
    }

    fn went(&mut self) -> Vec<Sent> {
        self.live
            .sent("sendMessage")
            .iter()
            .map(|ask| {
                (
                    ask["chat_id"].as_i64().unwrap_or_default(),
                    ask["reply_to"]["message_id"].as_i64(),
                    ask["input_message_content"]["text"]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                )
            })
            .collect()
    }

    /// Nothing more goes, however long it takes.
    fn sends_no_more(&mut self) {
        let sent = self.went();
        quill::wake::DICTATION.poke();
        self.live
            .vcx
            .executor()
            .advance_clock(Duration::from_secs(20));
        frames(&mut self.live.vcx);
        assert_eq!(self.went(), sent, "once");
        self.look(|app| assert!(!app.send_is_waiting()));
    }

    fn mine(&mut self, id: i64, text: &str) {
        self.live.take(
            json!({"@type": "updateNewMessage", "message": {"@type": "message",
            "id": id, "chat_id": GROUP.0, "is_outgoing": true, "date": 1,
            "sender_id": {"@type": "messageSenderUser", "user_id": 1},
            "content": {"@type": "messageText",
                "text": {"@type": "formattedText", "text": text, "entities": []}}}}),
        );
    }

    fn reply_to(&mut self, id: i64) {
        self.act(|app, window, cx| {
            app.begin_reply_to(ComposerReplyTo::new(GROUP, MessageId(id)), window, cx);
        });
    }

    fn edit(&mut self, id: i64) {
        self.act(|app, window, cx| {
            let edit = app
                .main_session()
                .and_then(|session| session.loaded_message(GROUP, MessageId(id)))
                .and_then(|row| {
                    ComposerEdit::from_own_content(GROUP, row.id, true, false, &row.content)
                })
                .expect("editable");
            app.begin_edit(edit, window, cx);
        });
    }

    fn remote_draft(&mut self, text: &str) {
        self.live.take(
            json!({"@type": "updateChatDraftMessage", "chat_id": GROUP.0, "positions": [],
            "draft_message": {"@type": "draftMessage", "date": 2_000_000_000,
                "content": {"@type": "draftMessageContentText",
                    "text": {"@type": "formattedText", "text": text, "entities": []}}}}),
        );
    }

    fn note(&mut self) -> String {
        self.look(|app| app.connection.status_note().to_owned())
    }

    fn slow_mode(&mut self) {
        self.live.take(
            json!({"@type": "updateSupergroupFullInfo", "supergroup_id": 17,
            "supergroup_full_info": {"@type": "supergroupFullInfo",
                "slow_mode_delay": 60, "slow_mode_delay_expires_in": 50.0}}),
        );
    }
}

fn sent(chat: ChatId, text: &str) -> Vec<Sent> {
    vec![(chat.0, None, text.to_owned())]
}

fn rig(cx: &mut TestAppContext) -> Rig {
    let mut rig = Rig::new(cx, english());
    rig.set_field("", 0..0);
    rig
}

#[gpui_kit::test]
fn another_chat_takes_the_screen(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("see you at");
    rig.live.open(CHANNEL);
    assert_eq!(rig.went(), sent(GROUP, "see you at"));
    assert_eq!(rig.composer(), "");
    rig.sends_no_more();
    rig.live.open(GROUP);
    assert_eq!(rig.composer(), "", "it is no draft any more");
}

#[gpui_kit::test]
fn a_search_result_takes_the_screen(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("see you at");
    rig.act(|app, window, cx| app.select_search_chat(CHANNEL, window, cx));
    assert_eq!(rig.went(), sent(GROUP, "see you at"));
    rig.sends_no_more();
    rig.live.open(GROUP);
    assert_eq!(rig.composer(), "");
}

#[gpui_kit::test]
fn another_topic_takes_the_screen(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    for topic in [3, 4] {
        rig.live.take(
            json!({"@type": "updateForumTopicInfo", "info": {"@type": "forumTopicInfo",
            "chat_id": FORUM.0, "forum_topic_id": topic, "name": format!("Topic {topic}"),
            "icon": {"@type": "forumTopicIcon", "color": 1, "custom_emoji_id": "0"},
            "is_general": false, "is_closed": false, "is_hidden": false}}),
        );
    }
    rig.live.open(FORUM);
    rig.act(|app, _, cx| app.select_topic_ui(3, cx));
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("for three");
    rig.act(|app, window, cx| {
        app.submit_from_send_button(Default::default(), window, cx);
        assert!(app.send_is_waiting());
    });
    rig.act(|app, _, cx| app.select_topic_ui(4, cx));
    let asks = rig.live.sent("sendMessage");
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0]["topic_id"]["forum_topic_id"], 3);
    assert_eq!(rig.composer(), "");
    rig.sends_no_more();
}

#[gpui_kit::test]
fn another_account_takes_the_screen(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("see you at");
    rig.act(RecordingUi::farewell);
    assert_eq!(rig.went(), sent(GROUP, "see you at"));
    rig.sends_no_more();
}

#[gpui_kit::test]
fn its_window_closes(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.act(|app, window, cx| app.open_chat_in_new_window(CHANNEL, window, cx));
    rig.live.vcx.run_until_parked();
    let (view, (key, handle)) = rig
        .look(|app| {
            app.windows
                .view_for(CHANNEL)
                .zip(app.windows.open_windows().next())
        })
        .expect("the chat window");
    rig.act(|app, _, cx| app.in_window_scope(key, cx, |app, cx| app.toggle_dictation(cx)));
    rig.live.vcx.run_until_parked();
    rig.act(|app, _, cx| {
        app.in_window_scope(key, cx, |app, _| {
            let words = app.words().expect("a dictation in the chat window");
            words.recognizer.say(quill::dictation::worker::Output::of(
                "from the window",
                "en",
                quill::dictation::worker::KnownBy::Speech,
                quill::dictation::worker::Stage::Listening,
            ));
        })
    });
    quill::wake::DICTATION.poke();
    rig.live.vcx.run_until_parked();
    rig.act(|app, _, cx| {
        app.in_window_scope(key, cx, |app, cx| {
            app.finish_dictation(Then::Send(Default::default()), cx)
        })
    });
    assert!(rig.went().is_empty());
    handle
        .update(&mut rig.live.vcx, |_, window, cx| {
            view.update(cx, |view, cx| view.close(window, cx));
        })
        .expect("open until now");
    frames(&mut rig.live.vcx);
    assert_eq!(rig.went(), sent(CHANNEL, "from the window"));
    rig.sends_no_more();
}

#[gpui_kit::test]
fn an_edit_takes_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.mine(FIRST, "Old text");
    rig.say_and_send("see you at");
    rig.edit(FIRST);
    assert_eq!(rig.went(), sent(GROUP, "see you at"));
    assert_eq!(rig.composer(), "Old text");
    rig.sends_no_more();
    assert!(
        rig.live.sent("editMessageText").is_empty(),
        "the other message stays as it is"
    );
    rig.act(|app, window, cx| app.clear_edit(window, cx));
    assert_eq!(rig.composer(), "");
}

#[gpui_kit::test]
fn a_save_goes_to_its_own_message(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.mine(FIRST, "One");
    rig.mine(SECOND, "Two");
    for round in 0..3 {
        rig.edit(FIRST);
        rig.say_and_send("more");
        match round {
            0 => {
                rig.edit(SECOND);
                assert_eq!(rig.composer(), "Two");
            }
            1 => {
                rig.reply_to(SECOND);
                assert_eq!(rig.composer(), "");
                let reply = rig.look(|app| app.chat_ui.reply().map(|one| one.message_id));
                assert_eq!(reply, Some(MessageId(SECOND)));
                rig.act(|app, _, cx| app.clear_reply(cx));
            }
            _ => rig.live.open(CHANNEL),
        }
        let saved: Vec<(Value, Value)> = rig
            .live
            .sent("editMessageText")
            .iter()
            .map(|ask| {
                let text = ask["input_message_content"]["text"]["text"].clone();
                (ask["message_id"].clone(), text)
            })
            .collect();
        let one = (json!(FIRST), json!("One more"));
        assert_eq!(saved, vec![one; 1 + round]);
        rig.sends_no_more();
        rig.act(|app, window, cx| {
            if app.chat_ui.is_editing() {
                app.clear_edit(window, cx);
            }
        });
    }
    assert!(rig.went().is_empty(), "and is no message of its own");
}

#[gpui_kit::test]
fn closing_the_edit_calls_its_save_back(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.mine(FIRST, "One");
    rig.set_field("a draft", 7..7);
    rig.edit(FIRST);
    rig.say_and_send("more");
    rig.act(|app, window, cx| app.clear_edit(window, cx));
    assert_eq!(rig.composer(), "a draft");
    rig.sends_no_more();
    assert!(rig.went().is_empty(), "the draft was not sent for it");
    assert!(rig.live.sent("editMessageText").is_empty());
}

#[gpui_kit::test]
fn another_reply_target_takes_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.mine(FIRST, "One");
    rig.mine(SECOND, "Two");
    rig.reply_to(FIRST);
    rig.say_and_send("to the first");
    rig.reply_to(SECOND);
    assert_eq!(
        rig.went(),
        [(GROUP.0, Some(FIRST), "to the first".to_owned())]
    );
    assert_eq!(rig.composer(), "");
    let reply = rig.look(|app| app.chat_ui.reply().map(|reply| reply.message_id));
    assert_eq!(reply, Some(MessageId(SECOND)), "the new one stays");
    rig.sends_no_more();
}

#[gpui_kit::test]
fn another_draft_takes_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("from here");
    rig.act(|app, window, cx| app.prefill_link_draft("from a link", window, cx));
    assert_eq!(rig.went(), sent(GROUP, "from here"));
    assert_eq!(rig.composer(), "from a link");
    rig.sends_no_more();
}

#[gpui_kit::test]
fn a_draft_from_another_device_takes_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.dictate();
    rig.hear("from here");
    // The draft is saved, and the save answered.
    rig.act(|app, _, cx| app.note_open_draft(false, cx));
    rig.live
        .answer("setChatDraftMessage", json!({"@type": "ok"}));
    rig.press("enter");
    rig.look(|app| assert!(app.send_is_waiting()));
    rig.remote_draft("from a phone");
    assert_eq!(rig.went(), sent(GROUP, "from here"));
    assert_eq!(rig.composer(), "from a phone");
    rig.sends_no_more();
}

#[gpui_kit::test]
fn what_cannot_be_sent_stays_in_its_chat_and_is_told(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("wait for me");
    rig.slow_mode();
    rig.live.open(CHANNEL);
    assert!(rig.went().is_empty());
    assert!(rig.note().contains("Chat 17"), "{}", rig.note());
    assert_eq!(rig.composer(), "");
    rig.sends_no_more();
    rig.live.open(GROUP);
    assert_eq!(rig.composer(), "wait for me");
}

#[gpui_kit::test]
fn a_chat_that_goes_by_itself_is_told_too(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("wait for me");
    rig.act(|app, _, cx| {
        if let Some(session) = app.main_session_mut() {
            session.open_chat(CHANNEL);
        }
        cx.notify();
    });
    assert!(rig.went().is_empty());
    assert!(rig.note().contains("Chat 17"), "{}", rig.note());
    rig.sends_no_more();
}

impl Rig {
    /// A suggested post of ours in the group, and its text.
    fn suggestion(&mut self, id: i64, text: &str) {
        self.live.take(
            json!({"@type": "updateNewMessage", "message": {"@type": "message",
            "id": id, "chat_id": GROUP.0, "is_outgoing": true, "date": 1,
            "sender_id": {"@type": "messageSenderUser", "user_id": 1},
            "suggested_post_info": {"@type": "suggestedPostInfo", "price": null,
                "send_date": 0, "state": {"@type": "suggestedPostStatePending"},
                "can_be_approved": false, "can_be_declined": false},
            "content": {"@type": "messageText",
                "text": {"@type": "formattedText", "text": text, "entities": []}}}}),
        );
    }

    fn edit_suggestion(&mut self, id: i64) {
        self.act(|app, window, cx| {
            app.begin_suggest_edit(GROUP, MessageId(id), window, cx);
        });
    }

    fn has_bar(&mut self) -> bool {
        self.look(|app| {
            app.main_session()
                .is_some_and(|session| session.suggest_bar(GROUP).is_some())
        })
    }
}

#[gpui_kit::test]
fn changing_a_suggested_post_takes_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.mine(FIRST, "One");
    rig.suggestion(SECOND, "An offer");
    rig.reply_to(FIRST);
    rig.say_and_send("to the first");
    rig.edit_suggestion(SECOND);
    assert_eq!(
        rig.went(),
        [(GROUP.0, Some(FIRST), "to the first".to_owned())]
    );
    assert_eq!(rig.composer(), "An offer");
    rig.sends_no_more();
    assert_eq!(rig.composer(), "An offer", "nobody asked to send it");
}

#[gpui_kit::test]
fn what_cannot_be_sent_is_not_replaced_by_a_suggested_post(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.suggestion(SECOND, "An offer");
    rig.say_and_send("wait for me");
    rig.slow_mode();
    rig.edit_suggestion(SECOND);
    assert_eq!(rig.composer(), "wait for me");
    assert!(!rig.has_bar());
    rig.sends_no_more();
}

#[gpui_kit::test]
fn cancelling_the_change_of_a_suggested_post_calls_its_send_back(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.suggestion(SECOND, "An offer");
    rig.edit_suggestion(SECOND);
    rig.say_and_send("and more");
    rig.act(|app, window, cx| app.cancel_suggest_bar(GROUP, window, cx));
    assert_eq!(rig.composer(), "");
    rig.sends_no_more();
    assert!(rig.went().is_empty());
    rig.edit_suggestion(SECOND);
    rig.dictate();
    rig.act(|app, window, cx| app.cancel_suggest_bar(GROUP, window, cx));
    rig.look(|app| assert!(!app.recording_busy(), "the dictation ended"));
}

#[gpui_kit::test]
fn a_waiting_message_does_not_become_a_suggestion(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("just text");
    rig.act(|app, _, cx| app.toggle_suggest_post(GROUP, cx));
    assert_eq!(rig.went(), sent(GROUP, "just text"));
    assert!(rig.has_bar(), "for the next one");
    assert_eq!(rig.composer(), "", "not sent twice");
    rig.sends_no_more();
}

#[gpui_kit::test]
fn a_remote_draft_waits_where_the_send_was_refused(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.dictate();
    rig.hear("from here");
    rig.act(|app, _, cx| app.note_open_draft(false, cx));
    rig.live
        .answer("setChatDraftMessage", json!({"@type": "ok"}));
    rig.press("enter");
    rig.slow_mode();
    rig.remote_draft("from a phone");
    assert!(rig.went().is_empty());
    assert_eq!(rig.composer(), "from here", "as the person was told");
    rig.sends_no_more();
}

#[gpui_kit::test]
fn a_remote_draft_waits_while_somebody_dictates(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.dictate();
    rig.hear("from here");
    rig.act(|app, _, cx| app.note_open_draft(false, cx));
    rig.live
        .answer("setChatDraftMessage", json!({"@type": "ok"}));
    rig.remote_draft("from a phone");
    assert_eq!(rig.composer(), "from here");
    rig.hear("from here on");
    assert_eq!(rig.composer(), "from here on");
}

#[gpui_kit::test]
fn a_sticker_does_not_take_the_reply_away(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.mine(FIRST, "One");
    rig.reply_to(FIRST);
    rig.say_and_send("to the first");
    let reply = rig.act(|app, _, cx| {
        let reply = app.send_reply_for(GROUP, cx);
        app.consume_sent_reply(GROUP, cx);
        reply
    });
    assert!(reply.is_none(), "the text had it");
    assert_eq!(
        rig.went(),
        [(GROUP.0, Some(FIRST), "to the first".to_owned())]
    );
    assert_eq!(rig.composer(), "", "and is no draft again");
    rig.sends_no_more();
    rig.live.open(CHANNEL);
    rig.live.open(GROUP);
    assert_eq!(rig.composer(), "");
}

#[gpui_kit::test]
fn a_reply_that_moves_to_another_chat_leaves_the_waiting_one(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.mine(FIRST, "One");
    rig.reply_to(FIRST);
    rig.say_and_send("to the first");
    rig.act(|app, window, cx| app.choose_reply_chat(CHANNEL, window, cx));
    assert_eq!(
        rig.went(),
        [(GROUP.0, Some(FIRST), "to the first".to_owned())]
    );
    rig.sends_no_more();
}

#[gpui_kit::test]
fn a_text_handed_over_takes_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let hand = |rig: &mut Rig| {
        rig.act(|app, window, cx| {
            app.chat_ui.compose_after_open = Some("shared".into());
            app.apply_compose_after_open(window, cx);
        });
    };
    rig.say_and_send("from here");
    hand(&mut rig);
    assert_eq!(rig.went(), sent(GROUP, "from here"));
    assert_eq!(rig.composer(), "shared");
    rig.sends_no_more();
    rig.set_field("", 0..0);
    rig.dictate();
    rig.hear("wait for me");
    rig.press("enter");
    rig.slow_mode();
    hand(&mut rig);
    assert_eq!(rig.composer(), "wait for me\nshared", "neither is lost");
}

#[gpui_kit::test]
fn an_answered_inline_question_is_not_sent(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("@gif cats");
    rig.act(|app, window, cx| app.send_inline_pick(1, "a".into(), window, cx));
    assert_eq!(rig.composer(), "");
    rig.sends_no_more();
    assert!(rig.went().is_empty());
}

#[gpui_kit::test]
fn the_agents_send_ends_what_the_field_held(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("the same");
    rig.act(|app, window, cx| {
        let account = app.main_session().expect("signed in").account.clone();
        app.agent_composer_sent(&account, GROUP.0, "the same", window, cx);
    });
    assert_eq!(rig.composer(), "");
    rig.sends_no_more();
    assert!(rig.went().is_empty(), "the agent sent it");
}

#[gpui_kit::test]
fn the_rich_editor_takes_the_field(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("plain words");
    rig.act(|app, window, cx| app.open_rich_editor_with_field(window, cx));
    assert_eq!(rig.went(), sent(GROUP, "plain words"));
    assert_eq!(rig.composer(), "");
    rig.sends_no_more();
}

#[gpui_kit::test]
fn a_comment_to_a_deleted_post_is_copied_and_goes_nowhere(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("a comment");
    rig.act(|app, window, cx| app.leave_deleted_thread(window, cx));
    rig.sends_no_more();
    assert!(rig.went().is_empty());
}

#[gpui_kit::test]
fn a_voice_message_does_not_take_the_text_as_its_caption(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("just text");
    rig.record();
    rig.act(|app, window, cx| app.send_recording_here(window, cx));
    assert_eq!(rig.went().first(), sent(GROUP, "just text").first());
    rig.sends_no_more();
}

impl Rig {
    /// Text may no longer be sent here; voice and video messages may.
    fn no_text(&mut self) {
        self.live
            .take(json!({"@type": "updateChatPermissions", "chat_id": GROUP.0,
            "permissions": {"@type": "chatPermissions", "can_send_basic_messages": false,
                "can_send_voice_notes": true, "can_send_video_notes": true}}));
    }

    fn markup(&mut self) -> String {
        let app = self.live.app.clone();
        app.peek(&self.live.vcx, |app, cx| app.composer_markup(cx))
    }

    /// What the next frames make of the field.
    fn stays(&mut self, text: &str) {
        frames(&mut self.live.vcx);
        assert_eq!(self.composer(), text);
        self.sends_no_more();
        assert_eq!(self.composer(), text);
    }
}

#[gpui_kit::test]
fn a_link_into_the_same_chat_keeps_what_it_brings(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    for start in [true, false] {
        rig.set_field("", 0..0);
        let before = rig.went().len();
        rig.dictate();
        rig.hear("from here");
        rig.press("enter");
        rig.act(|app, window, cx| {
            let action = if start {
                DeepLinkAction::OpenUsername {
                    domain: "chat17".into(),
                    start_param: Some("abc".into()),
                    post: None,
                    story_id: None,
                }
            } else {
                DeepLinkAction::ShareDraft {
                    text: "from a link".into(),
                }
            };
            app.open_deep_link_chat_now(GROUP, &action, Default::default(), window, cx);
        });
        assert_eq!(rig.went().len(), before + 1, "it went first");
        rig.stays(if start { "/start abc" } else { "from a link" });
    }
}

#[gpui_kit::test]
fn a_text_handed_over_leaves_the_formatting_of_what_stays(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.act(|app, window, cx| app.set_composer_markup("**bold** ", window, cx));
    rig.act(|app, window, cx| {
        app.composer.update(cx, |input, cx| {
            let end = input.value().len();
            input.set_selected_range(end..end, cx);
            input.focus(window, cx);
        });
    });
    rig.dictate();
    rig.hear("and more");
    rig.press("enter");
    rig.slow_mode();
    let before = rig.markup();
    assert!(before.contains("**bold**"), "{before}");
    rig.act(|app, window, cx| {
        app.chat_ui.compose_after_open = Some("*shared*".into());
        app.apply_compose_after_open(window, cx);
    });
    assert!(rig.markup().starts_with(&before), "{}", rig.markup());
    rig.stays("bold and more\n*shared*");
    assert!(rig.went().is_empty());
}

#[gpui_kit::test]
fn a_recording_goes_without_the_text_that_stays(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.say_and_send("just text");
    rig.record();
    rig.no_text();
    let caption = rig.act(|app, window, cx| {
        app.send_recording_here(window, cx);
        app.composer_markup(cx)
    });
    assert_eq!(caption, "just text", "the recording left it");
    rig.look(|app| assert!(!app.recording_active(), "and is on its way"));
    rig.sends_no_more();
    assert!(
        rig.went().iter().all(|(_, _, text)| text != "just text"),
        "{:?}",
        rig.went()
    );
    assert_eq!(rig.composer(), "just text");
}

/// What a person, a bot or a menu adds to the field of a waiting Send.
type Add = fn(&mut QuillApp, &mut Window, &mut Context<QuillApp>);

const ADDITIONS: [(Add, &str); 3] = [
    (
        |app, window, cx| app.insert_switch_inline_query("@gif cats", window, cx),
        "@gif cats",
    ),
    (
        |app, window, cx| app.insert_bot_command("help", window, cx),
        "/help",
    ),
    (
        |app, window, cx| app.mention_member(81, window, cx),
        "@alice_a",
    ),
];

#[gpui_kit::test]
fn what_is_added_while_a_send_waits_is_the_next_message(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    for (round, (add, text)) in ADDITIONS.into_iter().enumerate() {
        rig.set_field("", 0..0);
        rig.dictate();
        rig.hear("from here");
        rig.press("enter");
        rig.act(add);
        let went = rig.went();
        assert_eq!(went.len(), round + 1);
        assert_eq!(went[round].2, "from here", "{text} is not in it");
        rig.sends_no_more();
        assert_eq!(rig.composer().trim(), text);
    }
}

#[gpui_kit::test]
fn what_is_added_joins_a_text_that_could_not_go(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.slow_mode();
    for (add, text) in ADDITIONS {
        rig.set_field("", 0..0);
        rig.dictate();
        rig.hear("wait for me");
        rig.act(|app, _, cx| {
            app.finish_dictation(Then::Send(Default::default()), cx);
            assert!(app.send_is_waiting());
        });
        rig.act(add);
        let field = rig.composer();
        assert!(
            field.contains("wait for me") && field.contains(text),
            "{field}"
        );
        rig.sends_no_more();
        assert_eq!(rig.composer(), field);
    }
    assert!(rig.went().is_empty());
}

#[gpui_kit::test]
fn what_fills_the_field_after_a_send_without_the_window_stays(cx: &mut TestAppContext) {
    let fills: [Add; 3] = [
        |app, window, cx| app.prefill_link_draft("the next", window, cx),
        |app, window, cx| {
            app.chat_ui.compose_after_open = Some("the next".into());
            app.apply_compose_after_open(window, cx);
        },
        |app, window, cx| app.set_composer_markup("the next", window, cx),
    ];
    let mut rig = rig(cx);
    for (round, fill) in fills.into_iter().enumerate() {
        rig.set_field("", 0..0);
        rig.dictate();
        rig.hear("from here");
        rig.press("enter");
        rig.act(|app, window, cx| {
            assert!(app.send_waiting_words(cx), "it went");
            fill(app, window, cx);
        });
        assert_eq!(rig.went().len(), round + 1);
        rig.stays("the next");
    }
}
