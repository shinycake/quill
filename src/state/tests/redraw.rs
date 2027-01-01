//! State tests: how urgently each TDLib envelope needs a redraw.
use super::common::*;
use super::*;
use crate::telegram::envelope::parse_envelope;

fn need(session: &Session, json: &str) -> RedrawNeed {
    redraw_need(session, &parse_envelope(json).expect("envelope parses"))
}

/// Private chats 11 (Ada) and 12 (Bob), Ada online, Ada's chat open.
fn two_chats() -> Session {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    for (id, name) in [(11, "Ada"), (12, "Bob")] {
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateUser","user":{{"id":{id},"first_name":"{name}","type":{{"@type":"userTypeRegular"}},"status":{{"@type":"userStatusOnline","expires":1}}}}}}"#
            ),
        );
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateNewChat","chat":{{"id":{id},"title":"{name}","type":{{"@type":"chatTypePrivate","user_id":{id}}},"unread_count":0}}}}"#
            ),
        );
    }
    session.open = crate::state::OpenView::of(Some(ChatId(11)));
    session
}

fn status(user_id: i64, status: &str) -> String {
    format!(r#"{{"@type":"updateUserStatus","user_id":{user_id},"status":{status}}}"#)
}

const OFFLINE: &str = r#"{"@type":"userStatusOffline","was_online":100}"#;
const ONLINE: &str = r#"{"@type":"userStatusOnline","expires":200}"#;

#[test]
fn a_status_change_redraws_the_open_chat_header_at_once() {
    let session = two_chats();
    assert_eq!(need(&session, &status(11, OFFLINE)), RedrawNeed::Now);
}

#[test]
fn another_contact_going_offline_only_touches_the_chat_list() {
    let session = two_chats();
    assert_eq!(need(&session, &status(12, OFFLINE)), RedrawNeed::ChatList);
}

#[test]
fn a_status_that_did_not_change_needs_nothing() {
    // Online again with a new expiry: the same `Online` status.
    let session = two_chats();
    assert_eq!(need(&session, &status(12, ONLINE)), RedrawNeed::Nothing);
    // A user Quill never loaded is not drawn anywhere.
    assert_eq!(need(&session, &status(99, OFFLINE)), RedrawNeed::Nothing);
}

#[test]
fn last_seen_changes_wait_for_a_batched_redraw() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateUser","user":{"id":12,"first_name":"Bob","type":{"@type":"userTypeRegular"},"status":{"@type":"userStatusOffline","was_online":1}}}"#,
    );
    assert_eq!(need(&session, &status(12, OFFLINE)), RedrawNeed::Later);
}

#[test]
fn typing_redraws_now_only_in_the_open_chat() {
    let session = two_chats();
    let typing = |chat: i64| {
        format!(
            r#"{{"@type":"updateChatAction","chat_id":{chat},"topic_id":null,"sender_id":{{"@type":"messageSenderUser","user_id":{chat}}},"action":{{"@type":"chatActionTyping"}}}}"#
        )
    };
    assert_eq!(need(&session, &typing(11)), RedrawNeed::Now);
    assert_eq!(need(&session, &typing(12)), RedrawNeed::ChatList);
}

#[test]
fn chat_row_updates_of_other_chats_only_touch_the_chat_list() {
    let session = two_chats();
    let read = |chat: i64| {
        format!(
            r#"{{"@type":"updateChatReadInbox","chat_id":{chat},"last_read_inbox_message_id":5,"unread_count":0}}"#
        )
    };
    assert_eq!(need(&session, &read(11)), RedrawNeed::Now);
    assert_eq!(need(&session, &read(12)), RedrawNeed::ChatList);
    let position = r#"{"@type":"updateChatPosition","chat_id":12,"position":{"@type":"chatPosition","list":{"@type":"chatListMain"},"order":"5","is_pinned":false,"source":null}}"#;
    assert_eq!(need(&session, position), RedrawNeed::ChatList);
}

#[test]
fn the_comment_thread_counts_as_shown() {
    let mut session = two_chats();
    session.open = crate::state::OpenView::of(Some(ChatId(12)));
    let mut thread = ThreadView::resolving(ChatId(12), MessageId(1), RequestId(1));
    thread.chat_id = ChatId(77);
    thread.status = ThreadStatus::Ready;
    session.threads.thread = Some(thread);
    let read = r#"{"@type":"updateChatReadInbox","chat_id":77,"last_read_inbox_message_id":5,"unread_count":0}"#;
    assert_eq!(need(&session, read), RedrawNeed::Now);
}

#[test]
fn unread_totals_and_unknown_updates_need_nothing() {
    let session = two_chats();
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateUnreadMessageCount","chat_list":{"@type":"chatListMain"},"unread_count":3,"unread_unmuted_count":1}"#
        ),
        RedrawNeed::Nothing
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateHavePendingNotifications","have_delayed_notifications":false,"have_unreceived_notifications":false}"#
        ),
        RedrawNeed::Nothing
    );
}

#[test]
fn answers_to_requests_redraw_now_except_fire_and_forget_ones() {
    let mut session = two_chats();
    let generation = session.account_generation;
    let view = session
        .requests
        .register(generation, RequestPurpose::ViewMessages, None, None);
    let ok = |id: RequestId| format!(r#"{{"@type":"ok","@extra":"{}"}}"#, id.0);
    assert_eq!(need(&session, &ok(view)), RedrawNeed::Nothing);
    let history = session
        .requests
        .register(generation, RequestPurpose::GetHistory, None, None);
    assert_eq!(need(&session, &ok(history)), RedrawNeed::Now);
}

#[test]
fn automatic_downloads_redraw_later_and_user_downloads_now() {
    let mut session = two_chats();
    let progress = |id: i32| {
        format!(
            r#"{{"@type":"updateFile","file":{{"@type":"file","id":{id},"size":24,"expected_size":24,"local":{{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":true,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":8}},"remote":{{"@type":"remoteFile","id":"r","unique_id":"u","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}}}}}}"#
        )
    };
    session.begin_download(crate::ids::FileId(5));
    assert_eq!(need(&session, &progress(5)), RedrawNeed::Later);
    session.begin_user_download(crate::ids::FileId(5));
    assert_eq!(need(&session, &progress(5)), RedrawNeed::Now);
    // An untracked non-uploading download progress touches nothing drawn.
    assert_eq!(need(&session, &progress(6)), RedrawNeed::Nothing);
    // An active upload moves a progress ring in the conversation (or Later off-screen).
    let upload = r#"{"@type":"updateFile","file":{"@type":"file","id":7,"size":24,"expected_size":24,"local":{"@type":"localFile","path":"/tmp/u","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":true,"download_offset":0,"downloaded_prefix_size":24,"downloaded_size":24},"remote":{"@type":"remoteFile","id":"","unique_id":"","is_uploading_active":true,"is_uploading_completed":false,"uploaded_size":8}}}"#;
    assert_eq!(need(&session, upload), RedrawNeed::Conversation);
    session.note_rows_on_screen(Some(&[]));
    assert_eq!(need(&session, upload), RedrawNeed::Later);
}

#[test]
fn ungraded_updates_redraw_now() {
    let session = two_chats();
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateConnectionState","state":{"@type":"connectionStateUpdating"}}"#
        ),
        RedrawNeed::Now
    );
}

#[test]
fn needs_order_from_nothing_to_now() {
    assert!(RedrawNeed::Nothing < RedrawNeed::ChatList);
    assert!(RedrawNeed::ChatList < RedrawNeed::Later);
    assert!(RedrawNeed::Later < RedrawNeed::Now);
}

fn new_message(chat: i64) -> String {
    format!(
        r#"{{"@type":"updateNewMessage","message":{{"id":7,"chat_id":{chat},"sender_id":{{"@type":"messageSenderUser","user_id":{chat}}},"is_outgoing":false,"date":1700000000,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"hi","entities":[]}}}}}}}}"#
    )
}

fn file(id: i32, completed: bool) -> String {
    format!(
        r#"{{"@type":"updateFile","file":{{"@type":"file","id":{id},"size":24,"expected_size":24,"local":{{"@type":"localFile","path":"{path}","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":{active},"is_downloading_completed":{completed},"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":{size}}},"remote":{{"@type":"remoteFile","id":"r","unique_id":"u","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}}}}}}"#,
        path = if completed {
            "/tmp/quill-redraw-test"
        } else {
            ""
        },
        active = !completed,
        size = if completed { 24 } else { 8 },
    )
}

#[test]
fn a_new_message_redraws_now_only_in_the_chat_shown() {
    let session = two_chats();
    assert_eq!(need(&session, &new_message(11)), RedrawNeed::Now);
    assert_eq!(need(&session, &new_message(12)), RedrawNeed::ChatList);
}

#[test]
fn chat_list_grades_follow_the_open_chat() {
    let mut session = two_chats();
    let read = |chat: i64| {
        format!(
            r#"{{"@type":"updateChatReadOutbox","chat_id":{chat},"last_read_outbox_message_id":9}}"#
        )
    };
    assert_eq!(need(&session, &read(12)), RedrawNeed::ChatList);
    // The user opens Bob's chat: the same update now redraws at once.
    session.open = crate::state::OpenView::of(Some(ChatId(12)));
    assert_eq!(need(&session, &read(12)), RedrawNeed::Now);
    assert_eq!(need(&session, &read(11)), RedrawNeed::ChatList);
    // No chat open: only the chat list shows chats.
    session.open = crate::state::OpenView::of(None);
    assert_eq!(need(&session, &read(11)), RedrawNeed::ChatList);
    assert_eq!(need(&session, &status(11, OFFLINE)), RedrawNeed::ChatList);
}

#[test]
fn auth_connection_and_calls_redraw_now() {
    let session = two_chats();
    for json in [
        r#"{"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateWaitPhoneNumber"}}"#,
        r#"{"@type":"updateConnectionState","state":{"@type":"connectionStateReady"}}"#,
        r#"{"@type":"updateCall","call":{"@type":"call","id":77,"unique_id":"99","user_id":12,"is_outgoing":false,"is_video":false,"state":{"@type":"callStatePending","is_created":true,"is_received":false}}}"#,
    ] {
        assert_eq!(need(&session, json), RedrawNeed::Now, "{json}");
    }
}

#[test]
fn errors_answering_our_requests_redraw_now() {
    let mut session = two_chats();
    let generation = session.account_generation;
    let id = session
        .requests
        .register(generation, RequestPurpose::ViewMessages, None, None);
    // A failed `viewMessages` is still an answer the UI may show.
    let error = format!(
        r#"{{"@type":"error","code":400,"message":"CHAT_INVALID","@extra":"{}"}}"#,
        id.0
    );
    assert_eq!(need(&session, &error), RedrawNeed::Now);
    // So is an answer to a request Quill no longer tracks.
    assert_eq!(
        need(&session, r#"{"@type":"ok","@extra":"424242"}"#),
        RedrawNeed::Now
    );
}

#[test]
fn user_records_redraw_now_for_the_open_peer_and_ourselves() {
    let mut session = two_chats();
    let user = |id: i64, name: &str| {
        format!(
            r#"{{"@type":"updateUser","user":{{"id":{id},"first_name":"{name}","type":{{"@type":"userTypeRegular"}},"status":{{"@type":"userStatusOnline","expires":1}}}}}}"#
        )
    };
    assert_eq!(need(&session, &user(11, "Ada L")), RedrawNeed::Now);
    assert_eq!(need(&session, &user(12, "Bob B")), RedrawNeed::Later);
    // Our own record answers profile edits (name, photo, username).
    session.my_user_id = Some(12);
    assert_eq!(need(&session, &user(12, "Bob B")), RedrawNeed::Now);
}

#[test]
fn options_that_change_what_is_drawn_redraw_now() {
    let session = two_chats();
    let option = |name: &str, value: &str| {
        format!(r#"{{"@type":"updateOption","name":"{name}","value":{value}}}"#)
    };
    assert_eq!(
        need(
            &session,
            &option("my_id", r#"{"@type":"optionValueInteger","value":"5"}"#)
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            &option(
                "is_premium",
                r#"{"@type":"optionValueBoolean","value":true}"#
            )
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            &option(
                "message_caption_length_max",
                r#"{"@type":"optionValueInteger","value":"1024"}"#
            )
        ),
        RedrawNeed::Later
    );
}

#[test]
fn group_records_and_online_counts_redraw_now_for_the_open_group() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateNewChat","chat":{"id":-100100,"title":"Group","type":{"@type":"chatTypeSupergroup","supergroup_id":100,"is_channel":false},"unread_count":0}}"#,
    );
    let supergroup = |id: i64| {
        format!(
            r#"{{"@type":"updateSupergroup","supergroup":{{"@type":"supergroup","id":{id},"member_count":5,"is_channel":false}}}}"#
        )
    };
    let online = |chat: i64| {
        format!(
            r#"{{"@type":"updateChatOnlineMemberCount","chat_id":{chat},"online_member_count":3}}"#
        )
    };
    assert_eq!(need(&session, &supergroup(100)), RedrawNeed::Later);
    assert_eq!(need(&session, &online(-100100)), RedrawNeed::Later);
    session.open = crate::state::OpenView::of(Some(ChatId(-100100)));
    assert_eq!(need(&session, &supergroup(100)), RedrawNeed::Now);
    assert_eq!(need(&session, &supergroup(101)), RedrawNeed::Later);
    assert_eq!(need(&session, &online(-100100)), RedrawNeed::Now);
}

#[test]
fn a_finished_download_redraws_now_wherever_it_shows() {
    let mut session = two_chats();
    session.begin_download(crate::ids::FileId(5));
    // An avatar or thumbnail in flight draws nothing yet.
    assert_eq!(need(&session, &file(5, false)), RedrawNeed::Later);
    // The update that completes it shows the picture at once.
    assert_eq!(need(&session, &file(5, true)), RedrawNeed::Now);
}

#[test]
fn the_open_chats_media_downloads_show_live_progress() {
    let mut session = two_chats();
    session.begin_download(crate::ids::FileId(5));
    session.media.downloads.note_open_chat(5, ChatId(11));
    // Progress shows in the conversation only; the update that finishes
    // it can show the picture elsewhere too.
    assert_eq!(need(&session, &file(5, false)), RedrawNeed::Conversation);
    assert_eq!(need(&session, &file(5, true)), RedrawNeed::Now);
    // One the user started also shows in the Downloads panel.
    session.begin_user_download(crate::ids::FileId(5));
    assert_eq!(need(&session, &file(5, false)), RedrawNeed::Now);
}

fn chat_with_two_files() -> Session {
    let mut session = two_chats();
    let (_, sink) = super::common::session();
    // `apply` ignores a sequence number older than those of `two_chats`.
    let seq = AtomicU64::new(100);
    for (id, file_id) in [(21, 5), (22, 6)] {
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":11,"is_outgoing":false,"content":{{"@type":"messageDocument","document":{{"@type":"document","file_name":"d.bin","mime_type":"application/octet-stream","document":{{"@type":"file","id":{file_id},"size":1,"expected_size":1,"local":{{"@type":"localFile","path":"","is_downloading_completed":false,"is_downloading_active":false}},"remote":{{"@type":"remoteFile","id":"x"}}}}}},"caption":{{"@type":"formattedText","text":"","entities":[]}}}}}}}}"#
            ),
        );
        session.begin_download(crate::ids::FileId(file_id));
        session.media.downloads.note_open_chat(file_id, ChatId(11));
    }
    session
}

#[test]
fn progress_of_a_row_off_screen_waits_for_a_batched_redraw() {
    let mut session = chat_with_two_files();
    session.note_rows_on_screen(Some(&[MessageId(21)]));
    assert_eq!(need(&session, &file(5, false)), RedrawNeed::Conversation);
    assert_eq!(need(&session, &file(6, false)), RedrawNeed::Later);
    assert_eq!(need(&session, &file(6, true)), RedrawNeed::Now);
    session.note_rows_on_screen(None);
    assert_eq!(need(&session, &file(6, false)), RedrawNeed::Conversation);
}

/// Sweep 05-195: a chat window reports no rows, so the auto-download of a
/// chat it draws shows live progress there.
#[test]
fn a_chat_windows_auto_download_shows_live_progress() {
    let mut session = two_chats();
    session.begin_download(crate::ids::FileId(5));
    session.media.downloads.note_open_chat(5, ChatId(12));
    session.note_rows_on_screen(Some(&[]));
    assert_eq!(need(&session, &file(5, false)), RedrawNeed::Later);
    session.open_window_chat(ChatId(12));
    assert_eq!(need(&session, &file(5, false)), RedrawNeed::Conversation);
}

fn interaction(chat: i64, message: i64) -> String {
    format!(
        r#"{{"@type":"updateMessageInteractionInfo","chat_id":{chat},"message_id":{message},"interaction_info":{{"@type":"messageInteractionInfo","view_count":3,"forward_count":0,"reply_info":null,"reactions":null}}}}"#
    )
}

#[test]
fn views_and_reactions_redraw_only_the_row_that_shows_them() {
    let mut session = chat_with_two_files();
    session.note_rows_on_screen(Some(&[MessageId(21)]));
    assert_eq!(
        need(&session, &interaction(11, 21)),
        RedrawNeed::Conversation
    );
    assert_eq!(need(&session, &interaction(11, 22)), RedrawNeed::Later);
    assert_eq!(need(&session, &interaction(12, 21)), RedrawNeed::Nothing);
    session.open_window_chat(ChatId(12));
    assert_eq!(
        need(&session, &interaction(12, 21)),
        RedrawNeed::Conversation
    );
}

#[test]
fn download_manager_updates_redraw_now_for_downloads_the_user_started() {
    let mut session = two_chats();
    let download = r#"{"@type":"updateFileDownload","file_id":31,"complete_date":0,"is_paused":false,"counts":{"@type":"downloadedFileCounts","being_downloaded":1,"recently_downloaded":0}}"#;
    assert_eq!(need(&session, download), RedrawNeed::Later);
    session.begin_user_download(crate::ids::FileId(31));
    assert_eq!(need(&session, download), RedrawNeed::Now);
}

#[test]
fn web_proxy_relay_traffic_never_redraws() {
    let mut session = two_chats();
    let generation = session.account_generation;
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateWebProxyCarrierData","carrier_id":3,"data":"AAAA"}"#
        ),
        RedrawNeed::Nothing
    );
    let relay = crate::proxy_carrier::CARRIER_RELAY_EXTRA.as_extra();
    assert_eq!(
        need(&session, &format!(r#"{{"@type":"ok","@extra":"{relay}"}}"#)),
        RedrawNeed::Nothing
    );
    assert_eq!(
        need(
            &session,
            &format!(r#"{{"@type":"error","@extra":"{relay}","code":400,"message":"x"}}"#)
        ),
        RedrawNeed::Nothing
    );
    let id = session.requests.register(
        generation,
        RequestPurpose::Settings(crate::state::SettingsPurpose::ReportWebProxyCarrier),
        None,
        None,
    );
    assert_eq!(
        need(
            &session,
            &format!(r#"{{"@type":"ok","@extra":"{}"}}"#, id.0)
        ),
        RedrawNeed::Nothing
    );
}

/// Round 11 (area A): a chat shown only in its own window redraws for its
/// own updates as the main window's chat does; the main window then
/// shows nothing.
#[test]
fn a_chat_window_redraws_for_its_own_chat() {
    let mut session = two_chats();
    session.open = crate::state::OpenView::of(None);
    session.open_window_chat(ChatId(12));
    let typing = r#"{"@type":"updateChatAction","chat_id":12,"topic_id":null,"sender_id":{"@type":"messageSenderUser","user_id":12},"action":{"@type":"chatActionTyping"}}"#;
    let read_out =
        r#"{"@type":"updateChatReadOutbox","chat_id":12,"last_read_outbox_message_id":7}"#;
    assert_eq!(need(&session, typing), RedrawNeed::Now);
    assert_eq!(need(&session, &new_message(12)), RedrawNeed::Now);
    assert_eq!(need(&session, read_out), RedrawNeed::Now);
    assert_eq!(need(&session, &status(12, OFFLINE)), RedrawNeed::Now);
    // Ada is in no window: her row only.
    assert_eq!(need(&session, &new_message(11)), RedrawNeed::ChatList);
    // The same while the window's own view is in place: the main
    // window's chat still counts.
    session.open = crate::state::OpenView::of(Some(ChatId(11)));
    assert!(session.enter_view(Some(ChatId(12))));
    assert_eq!(need(&session, &new_message(11)), RedrawNeed::Now);
    assert_eq!(need(&session, &new_message(12)), RedrawNeed::Now);
}

/// A comment thread open in a chat window counts as shown too.
#[test]
fn a_chat_windows_thread_counts_as_shown() {
    let mut session = two_chats();
    session.open_window_chat(ChatId(12));
    assert!(session.enter_view(Some(ChatId(12))));
    let mut thread = ThreadView::resolving(ChatId(12), MessageId(1), RequestId(1));
    thread.chat_id = ChatId(77);
    session.threads.thread = Some(thread);
    assert!(session.enter_view(None));
    let read = r#"{"@type":"updateChatReadInbox","chat_id":77,"last_read_inbox_message_id":5,"unread_count":0}"#;
    assert_eq!(need(&session, read), RedrawNeed::Now);
}

#[test]
fn request_replies_grade_download_forum_and_load_chats_precisely() {
    let mut session = two_chats();
    let (_, sink) = super::common::session();
    let seq = AtomicU64::new(100);
    let generation = session.account_generation;

    // Give closed chat 12 an avatar file (id 50) and open chat 11 an avatar (id 51).
    for (chat_id, file_id) in [(12, 50), (11, 51)] {
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateChatPhoto","chat_id":{chat_id},"photo":{{"@type":"chatPhotoInfo","small":{{"@type":"file","id":{file_id},"size":24,"expected_size":24,"local":{{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0}},"remote":{{"@type":"remoteFile","id":"r{file_id}","unique_id":"u{file_id}","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}}}},"big":{{"@type":"file","id":{file_id},"size":24,"expected_size":24,"local":{{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0}},"remote":{{"@type":"remoteFile","id":"r{file_id}","unique_id":"u{file_id}","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}}}},"has_animation":false,"is_personal":false}}}}"#
            ),
        );
    }

    // DownloadFile reply delegates to `file_need`: off-screen avatar start -> Later,
    // avatar completion (shared across panels, senders, and stories) -> Now, error -> Now.
    session.begin_download(crate::ids::FileId(50));
    let dl_off = session.request_download(crate::ids::FileId(50));
    let file_reply = |extra: RequestId, id: i32, completed: bool| {
        format!(
            r#"{{"@type":"file","@extra":"{}","id":{id},"size":24,"expected_size":24,"local":{{"@type":"localFile","path":"{path}","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":{active},"is_downloading_completed":{completed},"download_offset":0,"downloaded_prefix_size":{done},"downloaded_size":{done}}},"remote":{{"@type":"remoteFile","id":"r{id}","unique_id":"u{id}","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}}}}"#,
            extra.0,
            path = if completed { "/tmp/quill-avatar" } else { "" },
            active = !completed,
            done = if completed { 24 } else { 8 },
        )
    };
    assert_eq!(
        need(&session, &file_reply(dl_off, 50, false)),
        RedrawNeed::Later
    );
    assert_eq!(
        need(&session, &file_reply(dl_off, 50, true)),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            &format!(
                r#"{{"@type":"error","@extra":"{}","code":400,"message":"X"}}"#,
                dl_off.0
            )
        ),
        RedrawNeed::Now
    );
    let dl_open = session.request_download(crate::ids::FileId(51));
    assert_eq!(
        need(&session, &file_reply(dl_open, 51, true)),
        RedrawNeed::Now
    );

    // GetForumTopics / GetForumTopic: Now when shown, ChatList when closed, Now on error.
    let topics_closed = session.requests.register(
        generation,
        RequestPurpose::GetForumTopics,
        Some(ChatId(12)),
        None,
    );
    let topics_open = session.requests.register(
        generation,
        RequestPurpose::GetForumTopics,
        Some(ChatId(11)),
        None,
    );
    let topic_closed = session.requests.register(
        generation,
        RequestPurpose::Threads(ThreadsPurpose::GetForumTopic { forum_topic_id: 2 }),
        Some(ChatId(12)),
        None,
    );
    let topics_json = |extra: RequestId| {
        format!(
            r#"{{"@type":"forumTopics","@extra":"{}","total_count":0,"topics":[],"next_offset_date":0,"next_offset_message_id":0,"next_offset_forum_topic_id":0}}"#,
            extra.0
        )
    };
    assert_eq!(
        need(&session, &topics_json(topics_closed)),
        RedrawNeed::ChatList
    );
    assert_eq!(need(&session, &topics_json(topics_open)), RedrawNeed::Now);
    assert_eq!(
        need(
            &session,
            &format!(
                r#"{{"@type":"error","@extra":"{}","code":400,"message":"FAIL"}}"#,
                topics_closed.0
            )
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            &format!(
                r#"{{"@type":"forumTopic","@extra":"{}","info":{{"@type":"forumTopicInfo","chat_id":12,"forum_topic_id":2,"name":"General","icon":{{"@type":"forumTopicIcon","color":0,"custom_emoji_id":"0"}},"is_general":true,"is_closed":false,"is_hidden":false}},"order":"1","is_pinned":false,"unread_count":0,"last_read_inbox_message_id":0}}"#,
                topic_closed.0
            )
        ),
        RedrawNeed::ChatList
    );

    // LoadChats / LoadArchiveChats / LoadFolderChats: ChatList on ok, Now on error.
    for purpose in [
        RequestPurpose::LoadChats,
        RequestPurpose::LoadArchiveChats,
        RequestPurpose::LoadFolderChats,
    ] {
        let req = session.requests.register(generation, purpose, None, None);
        assert_eq!(
            need(
                &session,
                &format!(r#"{{"@type":"ok","@extra":"{}"}}"#, req.0)
            ),
            RedrawNeed::ChatList
        );
        assert_eq!(
            need(
                &session,
                &format!(
                    r#"{{"@type":"error","@extra":"{}","code":404,"message":"Not Found"}}"#,
                    req.0
                )
            ),
            RedrawNeed::Now
        );
    }
}

#[test]
fn message_edits_deletes_pins_polls_forums_and_stories_grade_precisely() {
    let mut session = two_chats();
    let (_, sink) = super::common::session();
    let seq = AtomicU64::new(100);

    // Give closed chat 12 a known last message (id 50).
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateChatLastMessage","chat_id":12,"last_message":{"id":50,"chat_id":12,"is_outgoing":false,"date":1700000000,"content":{"@type":"messageText","text":{"@type":"formattedText","text":"last","entities":[]}}},"positions":[]}"#,
    );

    // updateDeleteMessages: cache eviction -> Nothing even for open chat;
    // permanent delete -> Now for open chat, Nothing for closed chat.
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateDeleteMessages","chat_id":11,"message_ids":[1],"is_permanent":false,"from_cache":true}"#
        ),
        RedrawNeed::Nothing
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateDeleteMessages","chat_id":11,"message_ids":[1],"is_permanent":true,"from_cache":false}"#
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateDeleteMessages","chat_id":12,"message_ids":[1],"is_permanent":true,"from_cache":false}"#
        ),
        RedrawNeed::Nothing
    );

    // updateMessageEdited & updateMessageIsPinned: Now when shown, Nothing when closed.
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateMessageEdited","chat_id":11,"message_id":5,"edit_date":10,"reply_markup":null}"#
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateMessageEdited","chat_id":12,"message_id":5,"edit_date":10,"reply_markup":null}"#
        ),
        RedrawNeed::Nothing
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateMessageIsPinned","chat_id":11,"message_id":5,"is_pinned":true}"#
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateMessageIsPinned","chat_id":12,"message_id":5,"is_pinned":true}"#
        ),
        RedrawNeed::Nothing
    );

    // updateMessageContent: Now when open, ChatList for closed chat's last_message,
    // Nothing for closed chat's older message, Now if loaded as reply target in open chat.
    let content = |chat: i64, msg: i64| {
        format!(
            r#"{{"@type":"updateMessageContent","chat_id":{chat},"message_id":{msg},"new_content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"edited","entities":[]}}}}}}"#
        )
    };
    assert_eq!(need(&session, &content(11, 5)), RedrawNeed::Now);
    assert_eq!(need(&session, &content(12, 50)), RedrawNeed::ChatList);
    assert_eq!(need(&session, &content(12, 49)), RedrawNeed::Nothing);
    let reply_msg = ParsedMessage {
        sender: None,
        id: MessageId(49),
        chat_id: ChatId(12),
        date: 0,
        is_outgoing: false,
        is_pinned: false,
        ephemeral: None,
        media_album_id: 0,
        author_signature: None,
        scheduling_state: None,
        send_state: Default::default(),
        content: MessageContent::Text("orig".into()),
        files: Vec::new(),
        reply_to: None,
        forward_info: None,
        extras: Default::default(),
        interaction_info: None,
        reply_markup: None,
        self_destruct: None,
        auto_delete: None,
    };
    session.messages.reply_targets.insert(
        (11, 7),
        ReplyTarget::Loaded(Box::new(history_message(reply_msg, false))),
    );
    assert_eq!(need(&session, &content(12, 49)), RedrawNeed::Now);
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateMessageEdited","chat_id":12,"message_id":49,"edit_date":11,"reply_markup":null}"#
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateDeleteMessages","chat_id":12,"message_ids":[49],"is_permanent":true,"from_cache":false}"#
        ),
        RedrawNeed::Now
    );

    // "Reply in Another Chat" backed by a held closed-chat history (no composer_reply_fetch):
    // content edit, message edit, and delete all redraw Now while held, and Nothing once lifted.
    let held_msg = ParsedMessage {
        sender: None,
        id: MessageId(60),
        chat_id: ChatId(12),
        date: 0,
        is_outgoing: false,
        is_pinned: false,
        ephemeral: None,
        media_album_id: 0,
        author_signature: None,
        scheduling_state: None,
        send_state: Default::default(),
        content: MessageContent::Text("held".into()),
        files: Vec::new(),
        reply_to: None,
        forward_info: None,
        extras: Default::default(),
        interaction_info: None,
        reply_markup: None,
        self_destruct: None,
        auto_delete: None,
    };
    session.upsert_message(held_msg, false);
    assert_eq!(need(&session, &content(12, 60)), RedrawNeed::Nothing);
    session.set_history_holds([ChatId(12)]);
    assert_eq!(need(&session, &content(12, 60)), RedrawNeed::Now);
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateMessageEdited","chat_id":12,"message_id":60,"edit_date":12,"reply_markup":null}"#
        ),
        RedrawNeed::Now
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateDeleteMessages","chat_id":12,"message_ids":[60],"is_permanent":true,"from_cache":false}"#
        ),
        RedrawNeed::Now
    );
    session.set_history_holds([]);
    assert_eq!(need(&session, &content(12, 60)), RedrawNeed::Nothing);

    // updatePoll: Nothing when only in closed chat, Now when in open chat.
    let poll = r#"{"@type":"updatePoll","poll":{"@type":"poll","id":9001,"question":{"@type":"formattedText","text":"Lunch?","entities":[]},"options":[],"total_voter_count":1,"is_anonymous":true,"allows_multiple_answers":false,"allows_revoting":false,"is_closed":false,"type":{"@type":"pollTypeRegular"}}}"#;
    assert_eq!(need(&session, poll), RedrawNeed::Nothing);
    session
        .messages
        .poll_messages
        .entry(9001)
        .or_default()
        .insert((12, 1));
    assert_eq!(need(&session, poll), RedrawNeed::Nothing);
    session
        .messages
        .poll_messages
        .entry(9001)
        .or_default()
        .insert((11, 2));
    assert_eq!(need(&session, poll), RedrawNeed::Now);

    // updateForumTopic & updateForumTopicInfo: Now when open, ChatList when closed.
    let topic_upd = |chat: i64| {
        format!(
            r#"{{"@type":"updateForumTopic","chat_id":{chat},"forum_topic_id":3,"is_pinned":false,"last_read_inbox_message_id":1,"last_read_outbox_message_id":0,"unread_mention_count":0,"unread_reaction_count":0,"unread_poll_vote_count":0,"notification_settings":{{"@type":"chatNotificationSettings"}},"draft_message":null}}"#
        )
    };
    let topic_info = |chat: i64| {
        format!(
            r#"{{"@type":"updateForumTopicInfo","info":{{"@type":"forumTopicInfo","chat_id":{chat},"forum_topic_id":3,"name":"T","icon":{{"@type":"forumTopicIcon","color":0,"custom_emoji_id":"0"}},"is_general":false,"is_closed":false,"is_hidden":false}}}}"#
        )
    };
    assert_eq!(need(&session, &topic_upd(11)), RedrawNeed::Now);
    assert_eq!(need(&session, &topic_upd(12)), RedrawNeed::ChatList);
    assert_eq!(need(&session, &topic_info(11)), RedrawNeed::Now);
    assert_eq!(need(&session, &topic_info(12)), RedrawNeed::ChatList);

    // updateChatActiveStories -> Now (ProfileCover & Story slices also read it).
    let stories = r#"{"@type":"updateChatActiveStories","active_stories":{"@type":"chatActiveStories","chat_id":12,"list":{"@type":"storyListMain"},"order":1,"max_read_story_id":0,"stories":[]}}"#;
    assert_eq!(need(&session, stories), RedrawNeed::Now);

    // updateUnreadChatCount: Archive -> ChatList (feeds archive row badge), Main -> Nothing.
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateUnreadChatCount","chat_list":{"@type":"chatListArchive"},"total_count":10,"unread_count":3,"unread_unmuted_count":0,"marked_as_unread_count":0,"marked_as_unread_unmuted_count":0}"#
        ),
        RedrawNeed::ChatList
    );
    assert_eq!(
        need(
            &session,
            r#"{"@type":"updateUnreadChatCount","chat_list":{"@type":"chatListMain"},"total_count":10,"unread_count":3,"unread_unmuted_count":1,"marked_as_unread_count":0,"marked_as_unread_unmuted_count":0}"#
        ),
        RedrawNeed::Nothing
    );
}

#[test]
fn avatar_completion_and_file_eviction_redraw_now_while_repeat_needs_nothing() {
    let mut session = two_chats();
    let (_, sink) = super::common::session();
    let seq = AtomicU64::new(100);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateChatPhoto","chat_id":12,"photo":{"@type":"chatPhotoInfo","small":{"@type":"file","id":50,"size":24,"expected_size":24,"local":{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0},"remote":{"@type":"remoteFile","id":"r","unique_id":"u","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}},"big":{"@type":"file","id":50,"size":24,"expected_size":24,"local":{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0},"remote":{"@type":"remoteFile","id":"r","unique_id":"u","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}},"has_animation":false,"is_personal":false}}"#,
    );
    // Avatar completion redraws Now (avatars are shared across senders, stories, and profiles).
    assert_eq!(need(&session, &file(50, true)), RedrawNeed::Now);
    apply_json(&mut session, &seq, &sink, &file(50, true));
    // Already completed and no longer requested: repeat update needs nothing.
    assert_eq!(need(&session, &file(50, true)), RedrawNeed::Nothing);
    // Eviction of a previously completed local file redraws Now.
    let evicted = r#"{"@type":"updateFile","file":{"@type":"file","id":50,"size":24,"expected_size":24,"local":{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0},"remote":{"@type":"remoteFile","id":"r","unique_id":"u","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":24}}}"#;
    assert_eq!(need(&session, evicted), RedrawNeed::Now);
    // Untracked incomplete file needs nothing.
    assert_eq!(need(&session, &file(99, false)), RedrawNeed::Nothing);
}

/// The pictures and files of an article on screen are its row's media.
#[test]
fn an_articles_downloads_show_live_progress_while_its_row_is_on_screen() {
    let mut session = two_chats();
    let (_, sink) = super::common::session();
    let seq = AtomicU64::new(100);
    let file_of = |id: i32| {
        format!(
            r#"{{"@type":"file","id":{id},"size":1,"expected_size":1,"local":{{"@type":"localFile","path":"","is_downloading_completed":false,"is_downloading_active":false}},"remote":{{"@type":"remoteFile","id":"x"}}}}"#
        )
    };
    let photo = format!(
        r#"{{"@type":"pageBlockPhoto","caption":null,"url":"","has_spoiler":false,"photo":{{"@type":"photo","has_stickers":false,"minithumbnail":null,"sizes":[{{"@type":"photoSize","type":"y","width":9,"height":9,"progressive_sizes":[],"photo":{}}}]}}}}"#,
        file_of(5)
    );
    let quoted = format!(
        r#"{{"@type":"pageBlockBlockQuote","credit":null,"blocks":[{{"@type":"pageBlockDocument","caption":null,"document":{{"@type":"document","file_name":"d.bin","mime_type":"application/octet-stream","document":{}}}}}]}}"#,
        file_of(6)
    );
    apply_json(
        &mut session,
        &seq,
        &sink,
        &format!(
            r#"{{"@type":"updateNewMessage","message":{{"id":21,"chat_id":11,"is_outgoing":false,"content":{{"@type":"messageRichMessage","message":{{"@type":"richMessage","is_rtl":false,"is_full":true,"blocks":[{photo},{quoted}]}}}}}}}}"#
        ),
    );
    for id in [5, 6] {
        session.begin_download(crate::ids::FileId(id));
        session.media.downloads.note_open_chat(id, ChatId(11));
        session.note_rows_on_screen(Some(&[MessageId(21)]));
        assert_eq!(need(&session, &file(id, false)), RedrawNeed::Conversation);
        session.note_rows_on_screen(Some(&[]));
        assert_eq!(need(&session, &file(id, false)), RedrawNeed::Later);
    }
}
