//! A deleted account is named "Deleted Account", as Telegram Desktop names it.
use super::common::*;
use super::*;
use crate::telegram::envelope::MessageSender;

const GONE: i64 = 895_500;

fn user(kind: &str, first: &str) -> String {
    format!(
        r#"{{"@type":"updateUser","user":{{"id":{GONE},"first_name":"{first}","last_name":"","type":{{"@type":"{kind}"}}}}}}"#
    )
}

fn private_chat() -> String {
    format!(
        r#"{{"@type":"updateNewChat","chat":{{"id":{GONE},"title":"","type":{{"@type":"chatTypePrivate","user_id":{GONE}}},"unread_count":0}}}}"#
    )
}

fn names(session: &Session) -> Vec<String> {
    let sender = MessageSender::User { user_id: GONE };
    vec![
        session.chat_title_for_id(ChatId(GONE)),
        session
            .user(GONE)
            .map(|u| u.display_name())
            .unwrap_or_default(),
        session
            .sender_name_and_accent(Some(sender))
            .0
            .unwrap_or_default(),
        session.sender_label(sender),
        session.sender_first_name(sender),
    ]
}

#[test]
fn a_deleted_account_is_named_everywhere_its_name_is_read() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    let secret = format!(
        r#"{{"@type":"updateNewChat","chat":{{"id":-2000000000001,"title":"","type":{{"@type":"chatTypeSecret","secret_chat_id":1,"user_id":{GONE}}},"unread_count":0}}}}"#
    );
    for json in [user("userTypeDeleted", ""), private_chat(), secret] {
        apply_json(&mut session, &seq, &sink, &json);
    }
    assert_eq!(names(&session), ["Deleted Account"; 5]);
    assert_eq!(
        session.chat_title_for_id(ChatId(-2_000_000_000_001)),
        "Deleted Account"
    );
    assert_eq!(
        session.user(GONE).map(|u| u.initials()).as_deref(),
        Some("DA")
    );
}

#[test]
fn an_account_deleted_while_its_chat_is_loaded_is_renamed_and_stays_named() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(&mut session, &seq, &sink, &user("userTypeRegular", "Ada"));
    apply_json(&mut session, &seq, &sink, &private_chat());
    apply_json(&mut session, &seq, &sink, &user("userTypeDeleted", ""));
    assert_eq!(session.chat_title_for_id(ChatId(GONE)), "Deleted Account");
    // TDLib follows with the account's own, empty title.
    apply_json(
        &mut session,
        &seq,
        &sink,
        &format!(r#"{{"@type":"updateChatTitle","chat_id":{GONE},"title":""}}"#),
    );
    assert_eq!(session.chat_title_for_id(ChatId(GONE)), "Deleted Account");
}

#[test]
fn an_account_that_is_not_loaded_is_not_called_deleted() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(&mut session, &seq, &sink, &private_chat());
    assert_eq!(session.chat_title_for_id(ChatId(GONE)), "");
    assert_eq!(
        session
            .sender_name_and_accent(Some(MessageSender::User { user_id: GONE }))
            .0,
        None
    );
}

#[test]
fn a_deleted_account_is_renamed_with_the_interface_language() {
    use crate::lang::{PackValue, Snapshot, install, isolate_thread};
    isolate_thread();
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(&mut session, &seq, &sink, &user("userTypeDeleted", ""));
    apply_json(&mut session, &seq, &sink, &private_chat());

    let mut pack = Snapshot::new("ru", "ru", false);
    pack.layer([(
        "lng_deleted",
        &PackValue::Ordinary("Удалённый аккаунт".into()),
    )]);
    install(Some(pack));
    session.localize_titles();
    assert_eq!(names(&session), ["Удалённый аккаунт"; 5]);

    install(None);
    session.localize_titles();
    assert_eq!(names(&session), ["Deleted Account"; 5]);
}

/// TDLib: `userTypeUnknown` "must be handled like a deleted user".
#[test]
fn a_user_of_unknown_type_is_named_as_a_deleted_one() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(&mut session, &seq, &sink, &user("userTypeUnknown", ""));
    apply_json(&mut session, &seq, &sink, &private_chat());
    assert_eq!(session.user(GONE).map(|u| u.is_deleted), Some(true));
    assert_eq!(names(&session), ["Deleted Account"; 5]);
}

#[test]
fn deleted_account_renames_private_and_secret_chats_without_affecting_others() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    apply_json(&mut session, &seq, &sink, &user("userTypeRegular", "Ada"));
    apply_json(&mut session, &seq, &sink, &private_chat());
    // Secret chat and a distinct-id private chat for GONE, plus an unrelated chat.
    let secret = format!(
        r#"{{"@type":"updateNewChat","chat":{{"id":-2000000000002,"title":"Ada","type":{{"@type":"chatTypeSecret","secret_chat_id":2,"user_id":{GONE}}},"unread_count":0}}}}"#
    );
    let distinct = format!(
        r#"{{"@type":"updateNewChat","chat":{{"id":999,"title":"Ada","type":{{"@type":"chatTypePrivate","user_id":{GONE}}},"unread_count":0}}}}"#
    );
    let other = r#"{"@type":"updateNewChat","chat":{"id":42,"title":"Bob","type":{"@type":"chatTypePrivate","user_id":42},"unread_count":0}}"#;
    for json in [secret, distinct, other.to_string()] {
        apply_json(&mut session, &seq, &sink, &json);
    }
    apply_json(&mut session, &seq, &sink, &user("userTypeDeleted", ""));
    assert_eq!(session.chat_title_for_id(ChatId(GONE)), "Deleted Account");
    assert_eq!(
        session.chat_title_for_id(ChatId(-2_000_000_000_002)),
        "Deleted Account"
    );
    assert_eq!(session.chat_title_for_id(ChatId(999)), "Deleted Account");
    assert_eq!(session.chat_title_for_id(ChatId(42)), "Bob");
}
