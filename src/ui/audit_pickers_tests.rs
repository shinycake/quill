//! Whole tasks around the pickers, autocomplete, bot keyboards and voice
//! recording (issue #1689). Two rigs: the `ready-chats` demo, and the same
//! window over a live driver whose `tdjson` only records.
#![cfg(all(test, feature = "demo-capture"))]
#![allow(clippy::unwrap_used, reason = "test code")]

use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::media_panel::PanelTab;
use crate::ui::recording_state::{CaptureFor, CaptureMedia};
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, px, size,
};
use quill::composer::ComposerReplyTo;
use quill::connect::{LiveConnect, prepare_connect};
use quill::credentials::TelegramCredentials;
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::ids::{AccountKey, ChatId, FileId, MessageId, RequestId};
use quill::platform::MemorySecretStore;
use quill::telegram::client::{OwnedEnvelope, copy_and_parse};
use quill::telegram::envelope::{MessageContent, StickerFormat, StickerItem};
use quill::voice::VoiceCapture;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

// ------------------------------------------------------------ the demo rig

pub(super) const CHAT: ChatId = ChatId(11);
pub(super) const OTHER: ChatId = ChatId(12);
const EMOJI: &str = "\u{1fae0}";

pub(super) fn window_with(
    cx: &mut TestAppContext,
    demo: &'static str,
) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1200.), px(800.)), move |window, cx| {
        let view = cx
            .new(|cx| QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named(demo))));
        let focus = view.focus_handle(cx);
        window.focus(&focus, cx);
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().unwrap();
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|window, _| window.activate_window());
    frames(&mut vcx);
    (app, vcx)
}

pub(super) fn demo_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    let (app, mut vcx) = window_with(cx, "ready-chats");
    app.update_in(&mut vcx, |app, window, cx| {
        app.select_listed_chat(CHAT, window, cx)
    });
    frames(&mut vcx);
    (app, vcx)
}

pub(super) fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.update(|window, cx| window.render_frame(cx));
        vcx.run_until_parked();
    }
}

pub(super) fn focus_field(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update_in(vcx, |app, window, cx| {
        app.composer.update(cx, |input, cx| input.focus(window, cx));
    });
}

pub(super) fn typed(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, text: &str) {
    focus_field(app, vcx);
    vcx.simulate_input(text);
    frames(vcx);
}

pub(super) fn field(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> String {
    app.read_with(vcx, |app, cx| app.composer.read(cx).value().to_string())
}

/// A voice message being recorded in the open chat (no microphone).
pub(super) fn record(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update(vcx, |app, cx| {
        let path = std::env::temp_dir().join("quill-pickers-audit.ogg");
        app.hold_capture(
            CaptureMedia::Voice(VoiceCapture::preview(path, 42, vec![4, 8, 12])),
            CaptureFor::Message,
        );
        cx.notify();
    });
    frames(vcx);
}

/// The captions of the voice messages in the open demo chat.
fn voice_captions(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Vec<String> {
    app.read_with(vcx, |app, _| {
        app.session()
            .and_then(|session| session.histories.get(&CHAT.0))
            .map(|history| {
                history
                    .ordered()
                    .into_iter()
                    .filter_map(|message| match &message.content {
                        MessageContent::VoiceNote(voice) => Some(voice.caption.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    })
}

pub(super) fn edit_last(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update_in(vcx, |app, window, cx| {
        let edit = app
            .session()
            .and_then(|session| session.last_editable_message(CHAT))
            .expect("the chat has an own message");
        app.begin_edit(edit, window, cx);
    });
    frames(vcx);
}

fn sticker(id: i64) -> StickerItem {
    StickerItem {
        custom_emoji_id: None,
        id,
        set_id: 1,
        emoji: EMOJI.into(),
        width: 512,
        height: 512,
        format: StickerFormat::Webp,
        file_id: FileId(0),
        thumb_file_id: None,
        thumb_width: 0,
        thumb_height: 0,
        premium: None,
    }
}

// ------------------------------------------------------------ the live rig

pub(super) const FORUM: ChatId = ChatId(-1_000_016);
pub(super) const GROUP: ChatId = ChatId(-1_000_017);
pub(super) const CHANNEL: ChatId = ChatId(-1_000_018);
pub(super) const BOT_CHAT: ChatId = ChatId(71);

pub(super) struct Live {
    pub(super) app: Entity<QuillApp>,
    pub(super) vcx: VisualTestContext,
    answers: std::sync::mpsc::Sender<OwnedEnvelope>,
    seq: AtomicU64,
    sink: Arc<dyn DiagnosticSink>,
    dir: std::path::PathBuf,
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Live {
    /// Signed in with a forum, a group, a channel of ours and a bot.
    pub(super) fn new(cx: &mut TestAppContext) -> Self {
        let (app, mut vcx) = window_with(cx, "ready-chats");
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let dir = quill::scratch::unique_dir("quill-pickers-audit");
        let credentials = TelegramCredentials {
            api_id: 99,
            api_hash: "unit-test-hash-not-for-network".into(),
        };
        let prepared = prepare_connect(
            &dir,
            AccountKey::primary(),
            &MemorySecretStore::new(),
            &credentials,
        )
        .expect("prepare");
        let (live, answers) = LiveConnect::stub(credentials, prepared, sink.clone()).expect("stub");
        app.update(&mut vcx, |app, cx| {
            app.demo_session = None;
            app.live = Some(live);
            cx.notify();
        });
        let mut rig = Self {
            app,
            vcx,
            answers,
            seq: AtomicU64::new(0),
            sink,
            dir,
        };
        rig.take(json!({"@type": "updateAuthorizationState",
            "authorization_state": {"@type": "authorizationStateReady"}}));
        for (id, first, username) in [(81, "Alice", "alice_a"), (82, "Bob", "bob_b")] {
            rig.take(
                json!({"@type": "updateUser", "user": {"@type": "user", "id": id,
                "first_name": first, "last_name": "", "type": {"@type": "userTypeRegular"},
                "usernames": {"@type": "usernames", "active_usernames": [username],
                    "disabled_usernames": [], "editable_username": username}}}),
            );
        }
        rig.take(
            json!({"@type": "updateUser", "user": {"@type": "user", "id": 71,
            "first_name": "Orders", "last_name": "", "type": {"@type": "userTypeBot"}}}),
        );
        for (id, forum, channel, status) in [
            (16, true, false, json!({"@type": "chatMemberStatusMember"})),
            (17, false, false, json!({"@type": "chatMemberStatusMember"})),
            (
                18,
                false,
                true,
                json!({"@type": "chatMemberStatusCreator", "is_member": true}),
            ),
        ] {
            rig.take(
                json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
                "id": id, "is_forum": forum, "is_channel": channel, "status": status}}),
            );
            rig.take(json!({"@type": "updateNewChat", "chat": {"@type": "chat",
                "id": -1_000_000 - id, "title": format!("Chat {id}"), "unread_count": 0,
                "view_as_topics": forum,
                "default_disable_notification": channel,
                "permissions": {"@type": "chatPermissions", "can_send_basic_messages": true,
                    "can_send_other_messages": true},
                "type": {"@type": "chatTypeSupergroup", "supergroup_id": id,
                    "is_channel": channel},
                "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
                    "order": id.to_string(), "is_pinned": false}]}}));
        }
        rig.take(
            json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": 71,
            "title": "Orders", "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": 71},
            "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
                "order": "9", "is_pinned": false}]}}),
        );
        rig
    }

    pub(super) fn take(&mut self, value: Value) {
        let parsed =
            copy_and_parse(&value.to_string(), &self.seq, &self.sink).expect("a parsed update");
        self.answers.send(parsed).expect("the app holds the bridge");
        self.app.update(&mut self.vcx, |app, cx| {
            app.poll_pass(cx);
        });
        frames(&mut self.vcx);
    }

    pub(super) fn open(&mut self, chat: ChatId) {
        self.app.update_in(&mut self.vcx, |app, window, cx| {
            app.select_listed_chat(chat, window, cx)
        });
        frames(&mut self.vcx);
    }

    /// Every request of `kind` sent so far, oldest first.
    pub(super) fn sent(&mut self, kind: &str) -> Vec<Value> {
        self.app.read_with(&self.vcx, |app, _| {
            app.live
                .as_ref()
                .map(|live| live.stub_sent())
                .unwrap_or_default()
                .iter()
                .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
                .filter(|ask| ask["@type"] == kind)
                .collect()
        })
    }

    /// TDLib answers the newest request of `kind`.
    pub(super) fn answer(&mut self, kind: &str, mut value: Value) {
        let ask = self.sent(kind).pop().unwrap_or_else(|| panic!("no {kind}"));
        value["@extra"] = ask["@extra"].clone();
        self.take(value);
    }
}

/// P1. A GIF or picture picked from `@gif cats` in a forum topic, as a reply.
#[gpui_kit::test]
fn an_inline_result_goes_to_the_open_topic_and_the_reply(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(FORUM);
    rig.app
        .update(&mut rig.vcx, |app, cx| app.select_topic_ui(3, cx));
    frames(&mut rig.vcx);
    rig.app.update_in(&mut rig.vcx, |app, window, cx| {
        app.chat_ui
            .set_reply(Some(ComposerReplyTo::new(FORUM, MessageId(1_001))));
        app.send_inline_pick(5, "result-1".into(), window, cx);
    });
    frames(&mut rig.vcx);
    let sent = rig.sent("sendInlineQueryResultMessage").pop().unwrap();
    assert_eq!(
        sent["topic_id"]["forum_topic_id"], 3,
        "the topic on screen, not General: {sent}"
    );
    assert_eq!(sent["reply_to"]["message_id"], 1_001, "the reply: {sent}");
    let reply = rig
        .app
        .read_with(&rig.vcx, |app, _| app.chat_ui.reply().is_some());
    assert!(!reply, "the reply bar goes with the message it was for");
}

/// P2. Text typed in a bot's chat outlives a press on the bot's keyboard.
#[gpui_kit::test]
fn a_bot_keyboard_press_keeps_the_typed_text(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(BOT_CHAT);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "a long question");
    // The typing pause ends: the draft is saved and TDLib says so.
    rig.vcx.executor().advance_clock(Duration::from_secs(5));
    frames(&mut rig.vcx);
    rig.answer("setChatDraftMessage", json!({"@type": "ok"}));

    rig.app.update(&mut rig.vcx, |app, cx| {
        app.press_custom_keyboard_text(BOT_CHAT, MessageId(304), "Yes", false, cx)
    });
    frames(&mut rig.vcx);
    let sent = rig.sent("sendMessage").pop().unwrap();
    // TDLib drops the chat's draft when the send asks for it, and says so.
    if sent["input_message_content"]["clear_draft"] == true {
        rig.take(
            json!({"@type": "updateChatDraftMessage", "chat_id": BOT_CHAT.0,
            "draft_message": null, "positions": []}),
        );
    }
    assert_eq!(field(&app, &mut rig.vcx), "a long question");
}

/// P3. A bot in a group reads a keyboard press only as a reply to it.
#[gpui_kit::test]
fn a_keyboard_press_in_a_group_replies_to_the_bots_message(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(GROUP);
    rig.app.update(&mut rig.vcx, |app, cx| {
        app.press_custom_keyboard_text(GROUP, MessageId(304), "Yes", false, cx)
    });
    frames(&mut rig.vcx);
    let sent = rig.sent("sendMessage").pop().unwrap();
    assert_eq!(sent["reply_to"]["message_id"], 304, "{sent}");
}

/// P4. "Send silently" of a channel covers its stickers and GIFs too.
#[gpui_kit::test]
fn a_silent_channels_sticker_is_silent(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(CHANNEL);
    let sent = rig.app.update(&mut rig.vcx, |app, cx| {
        assert!(
            app.composer_effective_silent(),
            "the channel posts silently"
        );
        app.send_sticker_pick(FileId(41), EMOJI.into(), 512, 512, None, cx)
    });
    assert!(sent, "the sticker went out");
    let sent = rig.sent("sendMessage").pop().unwrap();
    assert_eq!(sent["options"]["disable_notification"], true, "{sent}");
}

/// P10. "@bob" and Enter before the server answered for "bob".
#[gpui_kit::test]
fn enter_never_mentions_someone_the_typed_name_does_not_match(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(GROUP);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "thanks @");
    let member = |id: i64| {
        json!({"@type": "chatMember",
        "member_id": {"@type": "messageSenderUser", "user_id": id},
        "inviter_user_id": 0, "joined_chat_date": 1,
        "status": {"@type": "chatMemberStatusMember"}})
    };
    rig.answer(
        "searchChatMembers",
        json!({"@type": "chatMembers", "total_count": 2, "members": [member(81), member(82)]}),
    );
    rig.vcx.simulate_input("bob");
    // The answer for "bob" is still on its way.
    rig.vcx.update(|window, cx| window.press("enter", cx));
    let text = field(&app, &mut rig.vcx);
    assert!(
        !text.contains("alice"),
        "Alice is not who was typed: {text:?}"
    );
}

/// P5. Another chat opened while a voice message records.
#[gpui_kit::test]
fn opening_another_chat_does_not_throw_a_recording_away(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.select_listed_chat(OTHER, window, cx)
    });
    frames(vcx);
    assert!(
        app.read_with(vcx, |app, _| app.recording_active()),
        "tdesktop asks before it discards a recording"
    );
}

/// P6. The emoji button beside the recording.
#[gpui_kit::test]
fn the_emoji_button_does_not_throw_a_recording_away(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    app.update(vcx, |app, cx| app.toggle_media_panel(PanelTab::Emoji, cx));
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.recording_active()));
}

/// P7. A message edited while a voice message records.
#[gpui_kit::test]
fn an_edited_message_does_not_become_the_voice_messages_caption(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    let before = voice_captions(&app, vcx).len();
    edit_last(&app, vcx);
    app.update_in(vcx, |app, window, cx| app.send_recording(window, cx));
    frames(vcx);
    let captions = voice_captions(&app, vcx);
    assert_eq!(captions.len(), before + 1, "the voice message went");
    assert_eq!(
        captions.last().map(String::as_str),
        Some(""),
        "without the edited message's text"
    );
}

/// P8. The round button while recording: tdesktop's is Send then.
#[gpui_kit::test]
fn the_microphone_pressed_again_sends_the_recording(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    let before = voice_captions(&app, vcx).len();
    let at = vcx.update(|window, _| window.find("composer-send").bounds().center());
    vcx.simulate_click(at, Modifiers::default());
    frames(vcx);
    assert_eq!(voice_captions(&app, vcx).len(), before + 1);
}

/// P9. The limit reached while "Discard recording?" waits for its answer.
#[gpui_kit::test]
fn the_time_limit_does_not_send_what_the_user_is_discarding(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    let before = voice_captions(&app, vcx).len();
    app.update(vcx, |app, cx| {
        app.request_discard_recording(cx);
        app.send_recording_at_time_limit(cx);
    });
    frames(vcx);
    assert_eq!(voice_captions(&app, vcx).len(), before, "nothing was sent");
}

/// P11. `/` with a row chosen, then more typing: the list starts over.
#[gpui_kit::test]
fn a_narrowed_command_list_highlights_its_first_row(cx: &mut TestAppContext) {
    // /start, /help and /ping.
    let (app, mut vcx) = window_with(cx, "ready-bot-chat");
    let vcx = &mut vcx;
    typed(&app, vcx, "/");
    vcx.simulate_keystrokes("down down");
    // Back to "/" with another letter: every row but the filter changed.
    vcx.simulate_input("s");
    vcx.simulate_keystrokes("backspace");
    frames(vcx);
    let selected = app.read_with(vcx, |app, _| app.chat_ui.command_menu.selected());
    assert_eq!(selected, 0, "tdesktop `clearSel` on every filter change");
}

/// P12. Esc over a lone "@" with the recent inline bots.
#[gpui_kit::test]
fn escape_closes_the_recent_bots_of_a_lone_at_sign(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.take(
        json!({"@type": "updateUser", "user": {"@type": "user", "id": 90,
        "first_name": "Gif", "last_name": "", "type": {"@type": "userTypeBot", "is_inline": true},
        "usernames": {"@type": "usernames", "active_usernames": ["gif"],
            "disabled_usernames": [], "editable_username": "gif"}}}),
    );
    rig.open(BOT_CHAT);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "@");
    rig.answer(
        "getRecentInlineBots",
        json!({"@type": "users", "total_count": 1, "user_ids": [90]}),
    );
    let rows =
        |vcx: &mut VisualTestContext| app.update(vcx, |app, cx| app.mention_menu_items(cx).len());
    assert_eq!(rows(&mut rig.vcx), 1, "the recent bot is offered");
    rig.vcx.simulate_keystrokes("escape");
    frames(&mut rig.vcx);
    assert_eq!(rows(&mut rig.vcx), 0, "Esc closes the list");
}

/// P13. "@alice_a hello" to a person is no inline query.
#[gpui_kit::test]
fn a_message_that_starts_with_a_persons_name_opens_no_bot_panel(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(GROUP);
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "@alice_a hello");
    rig.vcx.executor().advance_clock(Duration::from_secs(1));
    frames(&mut rig.vcx);
    if !rig.sent("searchPublicChat").is_empty() {
        rig.answer(
            "searchPublicChat",
            json!({"@type": "chat", "id": 81, "title": "Alice", "unread_count": 0,
                "type": {"@type": "chatTypePrivate", "user_id": 81}, "positions": []}),
        );
    }
    let shown = app.update(&mut rig.vcx, |app, cx| {
        app.inline_results_dropdown(cx).is_some()
    });
    assert!(!shown, "no \"@alice_a is not a bot\" over the field");
}

/// P14. A message that starts with "@gif …", edited.
#[gpui_kit::test]
fn an_edited_message_runs_no_inline_query(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    edit_last(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.composer
            .update(cx, |input, cx| input.set_value("", window, cx));
    });
    typed(&app, vcx, "@gif cats");
    assert!(
        !app.read_with(vcx, |app, _| app.chat_ui.inline.is_open()),
        "tdesktop `parseInlineBotQuery` is empty while editing"
    );
}

/// P15. A message that ends with an emoji, edited.
#[gpui_kit::test]
fn an_edited_message_offers_no_stickers(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    edit_last(&app, vcx);
    typed(&app, vcx, &format!(" {EMOJI}"));
    app.update(vcx, |app, cx| {
        let session = app.demo_session.as_mut().unwrap();
        session.stickers.stickers.suggest_for = quill::state::SuggestFor::Asked {
            emoji: EMOJI.into(),
            request: RequestId(0),
        };
        session.stickers.stickers.suggestions = vec![sticker(1)];
        cx.notify();
    });
    let shown = app.update(vcx, |app, cx| app.sticker_suggestions_row(cx).is_some());
    assert!(
        !shown,
        "a click there would send a sticker and cut the edit"
    );
}

/// P16. Esc closes the command list; Enter then sends what was typed.
#[gpui_kit::test]
fn enter_after_escape_sends_the_typed_command(cx: &mut TestAppContext) {
    let (app, mut vcx) = window_with(cx, "ready-bot-chat");
    let vcx = &mut vcx;
    typed(&app, vcx, "/st");
    vcx.simulate_keystrokes("escape");
    frames(vcx);
    assert!(
        !app.read_with(vcx, |app, _| app.chat_ui.command_menu.is_open()),
        "Esc closed the list"
    );
    vcx.update(|window, cx| window.press("enter", cx));
    frames(vcx);
    let last = app.read_with(vcx, |app, _| {
        let session = app.session()?;
        let history = session.histories.get(&session.open_chat_id()?.0)?;
        match &history.ordered().last()?.content {
            MessageContent::Text(text) => Some(text.text.clone()),
            _ => None,
        }
    });
    assert_eq!(last.as_deref(), Some("/st"), "not the row Esc closed");
}

/// P17. "Send with Ctrl+Enter": plain Enter still takes the highlighted row.
#[gpui_kit::test]
fn enter_picks_a_mention_when_ctrl_enter_sends(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-pickers-audit");
    let mut rig = Live::new(cx);
    rig.open(GROUP);
    rig.app.update(&mut rig.vcx, |app, cx| {
        app.set_chat_prefs(cx, |prefs| {
            prefs.send_key_mode = quill::composer::SendKeyMode::CtrlEnter
        });
    });
    let app = rig.app.clone();
    typed(&app, &mut rig.vcx, "hi @");
    rig.answer(
        "searchChatMembers",
        json!({"@type": "chatMembers", "total_count": 1, "members": [{"@type": "chatMember",
            "member_id": {"@type": "messageSenderUser", "user_id": 81},
            "inviter_user_id": 0, "joined_chat_date": 1,
            "status": {"@type": "chatMemberStatusMember"}}]}),
    );
    rig.vcx.update(|window, cx| window.press("enter", cx));
    frames(&mut rig.vcx);
    assert_eq!(field(&app, &mut rig.vcx), "hi @alice_a ");
}

/// Discard carries out the move that was asked for; Keep drops it.
#[gpui_kit::test]
fn the_discard_answer_decides_the_chat_switch(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    let open = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| app.open_chat_id())
    };
    let ask = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        record(app, vcx);
        app.update_in(vcx, |app, window, cx| {
            app.select_listed_chat(OTHER, window, cx)
        });
        frames(vcx);
    };
    ask(&app, vcx);
    assert_eq!(open(&app, vcx), Some(CHAT), "the chat waits for the answer");
    app.update(vcx, |app, cx| app.keep_recording(cx));
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.recording_active()));
    app.update_in(vcx, |app, window, cx| {
        app.confirm_discard_recording(window, cx)
    });
    frames(vcx);
    assert_eq!(open(&app, vcx), Some(CHAT), "keeping dropped the switch");
    ask(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.confirm_discard_recording(window, cx)
    });
    frames(vcx);
    assert!(!app.read_with(vcx, |app, _| app.recording_active()));
    assert_eq!(open(&app, vcx), Some(OTHER));
}

/// The silent choice covers every kind of send, GIFs and voice messages
/// included, and a send toggled to sound stays with sound.
#[gpui_kit::test]
fn a_silent_channels_gif_and_voice_message_are_silent(cx: &mut TestAppContext) {
    let mut rig = Live::new(cx);
    rig.open(CHANNEL);
    rig.app.update(&mut rig.vcx, |app, cx| {
        app.send_gif_pick(FileId(42), 2, 320, 240, cx)
    });
    let sent = rig.sent("sendMessage").pop().unwrap();
    assert_eq!(sent["options"]["disable_notification"], true, "GIF: {sent}");
    let path = quill::scratch::unique_dir("quill-silent-voice").join("v.ogg");
    std::fs::write(&path, b"ogg").unwrap();
    rig.app.update(&mut rig.vcx, |app, _| {
        let draft = quill::voice::VoiceDraft {
            path,
            duration_secs: 1,
            bars: vec![1, 2],
        };
        let live = app.live.as_mut().unwrap();
        live.driver
            .send_voice_note(&draft, "", None, false)
            .expect("sent");
    });
    let sent = rig.sent("sendMessage").pop().unwrap();
    assert_eq!(
        sent["options"]["disable_notification"], true,
        "voice: {sent}"
    );
    rig.app
        .update(&mut rig.vcx, |app, _| app.toggle_composer_silent());
    rig.app.update(&mut rig.vcx, |app, cx| {
        app.send_sticker_pick(FileId(41), EMOJI.into(), 512, 512, None, cx)
    });
    let sent = rig.sent("sendMessage").pop().unwrap();
    assert_eq!(sent["options"]["disable_notification"], false, "{sent}");
}

/// Esc closes a list for the text it was closed on; typing on opens it again.
#[gpui_kit::test]
fn typing_on_reopens_a_list_that_escape_closed(cx: &mut TestAppContext) {
    let (app, mut vcx) = window_with(cx, "ready-bot-chat");
    let vcx = &mut vcx;
    let open = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| app.chat_ui.command_menu.is_open())
    };
    typed(&app, vcx, "/");
    vcx.simulate_keystrokes("escape");
    frames(vcx);
    assert!(!open(&app, vcx));
    typed(&app, vcx, "st");
    assert!(open(&app, vcx), "the list is back for \"/st\"");
}
