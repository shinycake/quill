//! Driver tests: a new caption for a media message that is still being
//! sent, Up on it, and silent or scheduled media sends.
use super::*;
use crate::composer::{
    AttachmentKind, ComposerAttachment, ComposerEdit, ComposerScheduling, ComposerSnapshot,
    SendOptions,
};

const PENDING: i64 = 90_000_000_001;
const SENT: i64 = 61;

fn photo_json(extra: &str, id: i64, caption: &str, uploading: bool) -> String {
    format!(
        r#"{{"@type":"message","@extra":"{extra}","id":{id},"chat_id":7,"is_outgoing":true,"content":{{"@type":"messagePhoto","photo":{{"@type":"photo","has_stickers":false,"sizes":[{{"@type":"photoSize","type":"m","photo":{{"@type":"file","id":50,"size":3,"expected_size":3,"local":{{"@type":"localFile","path":"","can_be_downloaded":false,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0}},"remote":{{"@type":"remoteFile","id":"x","unique_id":"u","is_uploading_active":{uploading},"is_uploading_completed":false,"uploaded_size":0}}}},"width":100,"height":80,"progressive_sizes":[]}}]}},"caption":{{"@type":"formattedText","text":"{caption}","entities":[]}},"has_spoiler":false,"is_secret":false}}}}"#
    )
}

struct Setup {
    driver: ConnectDriver<Arc<RecordingSender>>,
    recorder: Arc<RecordingSender>,
    seq: AtomicU64,
    sink: Arc<dyn DiagnosticSink>,
    extra: String,
    dir: std::path::PathBuf,
}

impl Setup {
    fn ingest(&mut self, json: &str) {
        self.driver
            .ingest(copy_and_parse(json, &self.seq, &self.sink).unwrap())
            .unwrap();
    }

    fn sent(&self) -> Vec<Value> {
        self.recorder
            .snapshot()
            .iter()
            .map(|json| serde_json::from_str(json).unwrap())
            .collect()
    }
}

/// A photo send is on its way: `sendMessage` went out, the pending message
/// is in the history.
fn photo_in_flight(options: SendOptions) -> Setup {
    let store = MemorySecretStore::new();
    let (dir, prepared) = prepared_tmp(&store);
    let sink = Arc::new(MemorySink::new());
    let dyn_sink: Arc<dyn DiagnosticSink> = sink.clone();
    let recorder = Arc::new(RecordingSender::new());
    let session = Session::new(AccountKey::primary(), dyn_sink.clone());
    let mut driver = ConnectDriver::new(session, recorder.clone(), test_credentials(), prepared);
    let seq = AtomicU64::new(0);
    seed_ready_alice(&mut driver, &seq, &dyn_sink);
    driver.select_chat(ChatId(7)).unwrap();
    let photo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("docs/screenshots/fixtures/demo-thumb.png");
    let attachment = ComposerAttachment::pick(&photo, AttachmentKind::Photo).unwrap();
    let snap = ComposerSnapshot::capture_with_attachment(
        ChatId(7),
        driver.session.view_generation,
        "first",
        Some(attachment),
    )
    .with_send_options(options);
    let extra = driver.send_snapshot(&snap).unwrap().0.to_string();
    let mut setup = Setup {
        driver,
        recorder,
        seq,
        sink: dyn_sink,
        extra,
        dir,
    };
    let pending = photo_json(&setup.extra.clone(), PENDING, "first", true);
    setup.ingest(&pending);
    setup
}

fn succeed(setup: &mut Setup, caption: &str) {
    let message = photo_json("0", SENT, caption, false).replace(r#","@extra":"0""#, "");
    setup.ingest(&format!(
        r#"{{"@type":"updateMessageSendSucceeded","message":{message},"old_message_id":{PENDING}}}"#
    ));
}

#[test]
fn up_on_a_pending_media_message_edits_its_caption_and_sends_it_with_the_real_id() {
    let mut s = photo_in_flight(SendOptions::default());
    // The last message is still being sent: Up opens its caption.
    let edit = s
        .driver
        .session
        .last_editable_message(ChatId(7))
        .expect("the pending photo opens for editing");
    assert_eq!(edit.message_id, MessageId(PENDING));
    assert!(!edit.allows_replace(), "the file cannot be swapped yet");

    let sent_before = s.sent().len();
    s.driver.edit_pending_caption(&edit, " second ").unwrap();
    // Nothing goes out while the message has only a temporary id, and the
    // row shows the new caption at once.
    assert_eq!(s.sent().len(), sent_before);
    let row = s.driver.session.histories[&7].messages[&PENDING].clone();
    assert!(row.pending());
    assert_eq!(row.content.preview(), "second");

    // The upload finishes: the caption is sent as an edit of the real id.
    succeed(&mut s, "first");
    let edit = s.sent().into_iter().last().unwrap();
    assert_eq!(edit["@type"], "editMessageCaption");
    assert_eq!(edit["chat_id"], 7);
    assert_eq!(edit["message_id"], SENT);
    assert_eq!(edit["caption"]["text"], "second");
    assert!(s.driver.session.messages.deferred_captions.is_empty());
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn an_unchanged_caption_or_a_failed_send_sends_no_edit() {
    let mut s = photo_in_flight(SendOptions::default());
    let edit = s.driver.session.last_editable_message(ChatId(7)).unwrap();
    s.driver.edit_pending_caption(&edit, "first").unwrap();
    let before = s.sent().len();
    succeed(&mut s, "first");
    assert_eq!(s.sent().len(), before, "same caption: no edit");

    let mut s = photo_in_flight(SendOptions::default());
    let edit = s.driver.session.last_editable_message(ChatId(7)).unwrap();
    s.driver.edit_pending_caption(&edit, "other").unwrap();
    let before = s.sent().len();
    let failed = photo_json("0", PENDING, "first", false).replace(r#","@extra":"0""#, "");
    s.ingest(&format!(
        r#"{{"@type":"updateMessageSendFailed","message":{failed},"old_message_id":{PENDING},"error":{{"@type":"error","code":400,"message":"nope"}}}}"#
    ));
    assert_eq!(s.sent().len(), before);
    assert!(s.driver.session.messages.deferred_captions.is_empty());
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn up_leaves_a_pending_text_alone() {
    let mut s = photo_in_flight(SendOptions::default());
    // A pending text message after the photo: Up scrolls instead.
    s.ingest(&format!(
        r#"{{"@type":"updateNewMessage","message":{{"id":{},"chat_id":7,"is_outgoing":true,"sending_state":{{"@type":"messageSendingStatePending"}},"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"typing","entities":[]}}}}}}}}"#,
        PENDING + 1
    ));
    let history = &mut s.driver.session.histories.get_mut(&7).unwrap().messages;
    history.get_mut(&(PENDING + 1)).unwrap().send = crate::state::SendState::Unconfirmed;
    assert!(s.driver.session.last_editable_message(ChatId(7)).is_none());
    assert!(
        ComposerEdit::from_pending_media(
            ChatId(7),
            MessageId(PENDING + 1),
            &s.driver.session.histories[&7].messages[&(PENDING + 1)].content
        )
        .is_none()
    );
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn silent_and_scheduled_media_sends_carry_their_options() {
    let s = photo_in_flight(SendOptions {
        disable_notification: true,
        scheduling: ComposerScheduling::at(2_000_000_000).repeating(86_400),
        ..SendOptions::default()
    });
    let send = s
        .sent()
        .into_iter()
        .find(|v| v["@type"] == "sendMessage")
        .expect("sendMessage");
    assert_eq!(send["input_message_content"]["@type"], "inputMessagePhoto");
    assert_eq!(send["options"]["disable_notification"], true);
    let state = &send["options"]["scheduling_state"];
    assert_eq!(state["@type"], "messageSchedulingStateSendAtDate");
    assert_eq!(state["send_date"], 2_000_000_000);
    assert_eq!(state["repeat_period"], 86_400);
    let _ = std::fs::remove_dir_all(&s.dir);

    // A plain send keeps `options: null`.
    let plain = photo_in_flight(SendOptions::default());
    let send = plain
        .sent()
        .into_iter()
        .find(|v| v["@type"] == "sendMessage")
        .unwrap();
    assert!(send["options"].is_null());
    let _ = std::fs::remove_dir_all(&plain.dir);
}

#[test]
fn up_skips_forwarded_messages_and_goes_on_to_older_ones() {
    let mut s = photo_in_flight(SendOptions::default());
    // The photo has gone; two own messages are left, the newer forwarded.
    succeed(&mut s, "first");
    s.driver
        .session
        .histories
        .get_mut(&7)
        .unwrap()
        .messages
        .clear();
    for (id, text, forwarded) in [(50, "mine", false), (55, "forwarded", true)] {
        let forward = if forwarded {
            r#","forward_info":{"@type":"messageForwardInfo","origin":{"@type":"messageOriginHiddenUser","sender_name":"x"},"date":1,"source":null}"#
        } else {
            ""
        };
        s.ingest(&format!(
            r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":7,"is_outgoing":true{forward},"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"{text}","entities":[]}}}}}}}}"#
        ));
    }
    let edit = s
        .driver
        .session
        .last_editable_message(ChatId(7))
        .expect("an editable message");
    assert_eq!(edit.message_id, MessageId(50));
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn a_deferred_caption_keeps_the_caption_it_replaced_and_goes_with_its_message() {
    let mut s = photo_in_flight(SendOptions::default());
    let edit = s.driver.session.last_editable_message(ChatId(7)).unwrap();
    s.driver.edit_pending_caption(&edit, "second").unwrap();
    s.driver.edit_pending_caption(&edit, "third").unwrap();
    // The caption from before the first choice is what a failed edit
    // puts back.
    let held = &s.driver.session.messages.deferred_captions;
    assert_eq!(held.len(), 1);
    assert_eq!(
        (held[0].text.text.as_str(), held[0].previous.text.as_str()),
        ("third", "first")
    );

    // The message leaves the history with no send outcome (the chat was
    // deleted): its caption has nothing to wait for.
    s.driver
        .session
        .histories
        .get_mut(&7)
        .map(|history| history.messages.remove(&PENDING));
    let unrelated = photo_json("0", 62, "other", false).replace(r#","@extra":"0""#, "");
    s.ingest(&format!(
        r#"{{"@type":"updateNewMessage","message":{unrelated}}}"#
    ));
    assert!(s.driver.session.messages.deferred_captions.is_empty());
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// The message as TDLib holds it while it is being sent, or after the send
/// failed, under `id`.
fn unsent_json(id: i64, caption: &str, state: &str) -> String {
    photo_json("0", id, caption, false).replace(
        r#""@extra":"0""#,
        &format!(r#""sending_state":{{"@type":"{state}","can_retry":true}}"#),
    )
}

fn edit_second(s: &mut Setup) {
    let edit = s.driver.session.last_editable_message(ChatId(7)).unwrap();
    s.driver.edit_pending_caption(&edit, "second").unwrap();
}

/// The user jumps to a message that is not loaded: the window is replaced.
fn jump_away(s: &mut Setup) {
    s.driver.jump_to_message_from_outside(MessageId(5)).unwrap();
    assert!(
        s.driver
            .session
            .loaded_message(ChatId(7), MessageId(PENDING))
            .is_none()
    );
}

fn caption_edits(s: &Setup) -> Vec<(i64, String)> {
    s.sent()
        .iter()
        .filter(|v| v["@type"] == "editMessageCaption")
        .map(|v| {
            (
                v["message_id"].as_i64().unwrap(),
                v["caption"]["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn row_caption(s: &Setup, id: i64) -> String {
    s.driver
        .session
        .loaded_message(ChatId(7), MessageId(id))
        .expect("row")
        .content
        .preview()
}

fn fail_send(s: &mut Setup) {
    let failed = unsent_json(PENDING + 1, "first", "messageSendingStateFailed");
    s.ingest(&format!(
        r#"{{"@type":"updateMessageSendFailed","message":{failed},"old_message_id":{PENDING},"error":{{"@type":"error","code":400,"message":"nope"}}}}"#
    ));
}

fn delete_update(s: &mut Setup, id: i64, is_permanent: bool, from_cache: bool) {
    s.ingest(&format!(
        r#"{{"@type":"updateDeleteMessages","chat_id":7,"message_ids":[{id}],"is_permanent":{is_permanent},"from_cache":{from_cache}}}"#
    ));
}

/// TDLib's `resendMessages`: the failed message goes, a new pending one
/// comes, then the answer names it.
fn resend(s: &mut Setup, failed: i64, new: i64) {
    let extra = s
        .driver
        .resend_failed_message(ChatId(7), MessageId(failed))
        .unwrap()
        .0;
    delete_update(s, failed, true, false);
    let message = unsent_json(new, "first", "messageSendingStatePending");
    s.ingest(&format!(
        r#"{{"@type":"updateNewMessage","message":{message}}}"#
    ));
    s.ingest(&format!(
        r#"{{"@type":"messages","@extra":"{extra}","total_count":1,"messages":[{message}]}}"#
    ));
}

fn succeed_from(s: &mut Setup, old: i64) {
    let message = photo_json("0", SENT, "first", false).replace(r#","@extra":"0""#, "");
    s.ingest(&format!(
        r#"{{"@type":"updateMessageSendSucceeded","message":{message},"old_message_id":{old}}}"#
    ));
}

#[test]
fn a_held_caption_survives_a_jump_elsewhere() {
    let mut s = photo_in_flight(SendOptions::default());
    edit_second(&mut s);
    jump_away(&mut s);
    succeed_from(&mut s, PENDING);
    assert_eq!(caption_edits(&s), [(SENT, "second".to_owned())]);
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn a_reloaded_pending_row_shows_the_held_caption() {
    let mut s = photo_in_flight(SendOptions::default());
    edit_second(&mut s);
    jump_away(&mut s);
    let message = unsent_json(PENDING, "first", "messageSendingStatePending");
    s.ingest(&format!(
        r#"{{"@type":"updateNewMessage","message":{message}}}"#
    ));
    assert_eq!(row_caption(&s, PENDING), "second");
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn retry_after_a_failed_send_sends_the_edited_caption() {
    for jumped in [false, true] {
        let mut s = photo_in_flight(SendOptions::default());
        edit_second(&mut s);
        fail_send(&mut s);
        assert_eq!(row_caption(&s, PENDING + 1), "second", "what Retry sends");
        resend(&mut s, PENDING + 1, PENDING + 2);
        assert_eq!(row_caption(&s, PENDING + 2), "second");
        if jumped {
            s.driver.jump_to_message_from_outside(MessageId(5)).unwrap();
        }
        // It fails once more, and the second Retry still has it.
        let failed = unsent_json(PENDING + 3, "first", "messageSendingStateFailed");
        s.ingest(&format!(
            r#"{{"@type":"updateMessageSendFailed","message":{failed},"old_message_id":{},"error":{{"@type":"error","code":400,"message":"nope"}}}}"#,
            PENDING + 2
        ));
        resend(&mut s, PENDING + 3, PENDING + 4);
        succeed_from(&mut s, PENDING + 4);
        assert_eq!(caption_edits(&s), [(SENT, "second".to_owned())], "{jumped}");
        let _ = std::fs::remove_dir_all(&s.dir);
    }
}

#[test]
fn a_refused_retry_keeps_the_caption_for_the_next_one() {
    let mut s = photo_in_flight(SendOptions::default());
    edit_second(&mut s);
    fail_send(&mut s);
    let extra = s
        .driver
        .resend_failed_message(ChatId(7), MessageId(PENDING + 1))
        .unwrap()
        .0;
    s.ingest(&format!(
        r#"{{"@type":"error","@extra":"{extra}","code":400,"message":"Message can't be re-sent yet"}}"#
    ));
    resend(&mut s, PENDING + 1, PENDING + 2);
    succeed_from(&mut s, PENDING + 2);
    assert_eq!(caption_edits(&s), [(SENT, "second".to_owned())]);
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn a_deleted_or_cancelled_message_drops_its_held_caption() {
    for failed in [false, true] {
        let mut s = photo_in_flight(SendOptions::default());
        edit_second(&mut s);
        let id = if failed {
            fail_send(&mut s);
            PENDING + 1
        } else {
            PENDING
        };
        // TDLib only unloading its copy is not a delete.
        delete_update(&mut s, id, false, true);
        assert_eq!(s.driver.session.messages.deferred_captions.len(), 1);
        delete_update(&mut s, id, true, false);
        assert!(s.driver.session.messages.deferred_captions.is_empty());
        let _ = std::fs::remove_dir_all(&s.dir);
    }
}

#[test]
fn a_refused_edit_shows_the_caption_the_message_has() {
    for (error, shown) in [
        ("MEDIA_CAPTION_TOO_LONG", "first"),
        ("MESSAGE_NOT_MODIFIED", "second"),
    ] {
        let mut s = photo_in_flight(SendOptions::default());
        edit_second(&mut s);
        succeed_from(&mut s, PENDING);
        assert_eq!(row_caption(&s, SENT), "second", "on its way");
        let extra = s.sent().last().unwrap()["@extra"]
            .as_str()
            .unwrap()
            .to_owned();
        s.ingest(&format!(
            r#"{{"@type":"error","@extra":"{extra}","code":400,"message":"{error}"}}"#
        ));
        assert_eq!(row_caption(&s, SENT), shown, "{error}");
        assert!(s.driver.session.messages.deferred_captions.is_empty());
        let _ = std::fs::remove_dir_all(&s.dir);
    }
}

#[test]
fn an_album_member_keeps_its_held_caption() {
    let mut s = photo_in_flight(SendOptions::default());
    let second = unsent_json(PENDING + 10, "", "messageSendingStatePending")
        .replace(r#""chat_id":7"#, r#""chat_id":7,"media_album_id":"5""#);
    s.ingest(&format!(
        r#"{{"@type":"updateNewMessage","message":{second}}}"#
    ));
    let edit = ComposerEdit::from_pending_media(
        ChatId(7),
        MessageId(PENDING + 10),
        &s.driver.session.histories[&7].messages[&(PENDING + 10)].content,
    )
    .unwrap();
    s.driver.edit_pending_caption(&edit, "album").unwrap();
    edit_second_of(&mut s, PENDING);
    jump_away(&mut s);
    succeed_from(&mut s, PENDING);
    let message = photo_json("0", SENT + 1, "", false).replace(r#","@extra":"0""#, "");
    s.ingest(&format!(
        r#"{{"@type":"updateMessageSendSucceeded","message":{message},"old_message_id":{}}}"#,
        PENDING + 10
    ));
    assert_eq!(
        caption_edits(&s),
        [(SENT, "second".to_owned()), (SENT + 1, "album".to_owned())]
    );
    let _ = std::fs::remove_dir_all(&s.dir);
}

fn edit_second_of(s: &mut Setup, id: i64) {
    let edit = ComposerEdit::from_pending_media(
        ChatId(7),
        MessageId(id),
        &s.driver.session.histories[&7].messages[&id].content,
    )
    .unwrap();
    s.driver.edit_pending_caption(&edit, "second").unwrap();
}

#[test]
fn a_chat_window_keeps_its_held_caption_across_a_jump() {
    let mut s = photo_in_flight(SendOptions::default());
    s.driver.open_chat_window(ChatId(7)).unwrap();
    s.driver.deselect_chat().unwrap();
    s.driver.with_window_chat(ChatId(7), |driver| {
        let edit = driver.session.last_editable_message(ChatId(7)).unwrap();
        driver.edit_pending_caption(&edit, "second").unwrap();
        driver.jump_to_message_from_outside(MessageId(5)).unwrap();
    });
    fail_send(&mut s);
    s.driver.with_window_chat(ChatId(7), |_| ());
    resend(&mut s, PENDING + 1, PENDING + 2);
    succeed_from(&mut s, PENDING + 2);
    assert_eq!(caption_edits(&s), [(SENT, "second".to_owned())]);
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn a_forum_topic_message_keeps_its_held_caption() {
    let mut s = photo_in_flight(SendOptions::default());
    s.ingest(r#"{"@type":"updateNewChat","chat":{"id":16,"title":"Forum","type":{"@type":"chatTypeSupergroup","supergroup_id":16,"is_channel":false},"unread_count":0}}"#);
    s.ingest(r#"{"@type":"updateSupergroup","supergroup":{"@type":"supergroup","id":16,"is_forum":true,"status":{"@type":"chatMemberStatusMember"}}}"#);
    s.driver.select_chat(ChatId(16)).unwrap();
    s.driver.select_topic(3).unwrap();
    let in_topic = |json: String| {
        json.replace(
            r#""chat_id":7"#,
            r#""chat_id":16,"topic_id":{"@type":"messageTopicForum","forum_topic_id":3}"#,
        )
    };
    let pending = in_topic(unsent_json(
        PENDING + 20,
        "first",
        "messageSendingStatePending",
    ));
    s.ingest(&format!(
        r#"{{"@type":"updateNewMessage","message":{pending}}}"#
    ));
    let content = s
        .driver
        .session
        .loaded_message(ChatId(16), MessageId(PENDING + 20))
        .unwrap()
        .content
        .clone();
    let edit =
        ComposerEdit::from_pending_media(ChatId(16), MessageId(PENDING + 20), &content).unwrap();
    s.driver.edit_pending_caption(&edit, "second").unwrap();
    s.driver.select_chat(ChatId(7)).unwrap();
    s.driver
        .session
        .histories
        .get_mut(&16)
        .map(|history| history.messages.clear());
    s.driver.session.threads.topic_histories.clear();
    let sent = in_topic(photo_json("0", SENT + 2, "first", false).replace(r#","@extra":"0""#, ""));
    s.ingest(&format!(
        r#"{{"@type":"updateMessageSendSucceeded","message":{sent},"old_message_id":{}}}"#,
        PENDING + 20
    ));
    assert_eq!(caption_edits(&s), [(SENT + 2, "second".to_owned())]);
    let _ = std::fs::remove_dir_all(&s.dir);
}
