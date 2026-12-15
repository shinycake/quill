use super::common::*;
use super::*;

fn seed(session: &mut Session, seq: &AtomicU64, sink: &Arc<MemorySink>) {
    let mut chat = placeholder_chat(ChatId(1));
    chat.kind = ChatKind::Private {
        user_id: crate::ids::UserId(1),
    };
    session.chats.insert(1, chat);
    session.open_chat(ChatId(1));
    apply_json(
        session,
        seq,
        sink,
        r#"{"@type":"updateNewMessage","message":{"id":9,"chat_id":1,"is_outgoing":false,"content":{"@type":"messageText","text":{"@type":"formattedText","text":"keep this","entities":[]}}}}"#,
    );
}

#[test]
fn permanent_delete_keeps_a_display_copy_without_restoring_the_live_message() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    seed(&mut session, &seq, &sink);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateDeleteMessages","chat_id":1,"message_ids":[9],"is_permanent":true,"from_cache":false}"#,
    );
    assert!(session.loaded_message(ChatId(1), MessageId(9)).is_none());
    let retained = session.retained_deleted(ChatId(1), MessageId(9));
    assert!(retained.is_some_and(|m| m.content == MessageContent::Text("keep this".into())));
    assert!(session.retained_deleted(ChatId(2), MessageId(9)).is_none());
}

#[test]
fn cache_eviction_does_not_mark_messages_deleted() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    seed(&mut session, &seq, &sink);
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateDeleteMessages","chat_id":1,"message_ids":[9],"is_permanent":false,"from_cache":true}"#,
    );
    assert!(session.retained_deleted(ChatId(1), MessageId(9)).is_none());
    assert!(session.loaded_message(ChatId(1), MessageId(9)).is_some());
}

#[test]
fn retained_rows_merge_in_order_without_duplicates() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    seed(&mut session, &seq, &sink);
    let original = session.loaded_message(ChatId(1), MessageId(9)).cloned();
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateDeleteMessages","chat_id":1,"message_ids":[9],"is_permanent":true,"from_cache":false}"#,
    );
    let mut rows: Vec<_> = original.into_iter().collect();
    session.merge_retained(ChatId(1), RetainedScope::Main, &mut rows);
    assert_eq!(rows.len(), 1);
    rows.clear();
    session.merge_retained(ChatId(1), RetainedScope::Main, &mut rows);
    assert_eq!(rows.first().map(|m| m.id), Some(MessageId(9)));
    session.merge_retained(ChatId(1), RetainedScope::Topic(3), &mut rows);
    assert_eq!(rows.len(), 1);
}

#[test]
fn auto_deleting_messages_are_not_retained() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    seed(&mut session, &seq, &sink);
    if let Some(message) = session
        .histories
        .get_mut(&1)
        .and_then(|h| h.messages.get_mut(&9))
    {
        message.auto_delete = Some(crate::telegram::envelope::MessageAutoDelete {
            expires_in_ms: 1000,
            fetched_at_ms: 0,
        });
    }
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateDeleteMessages","chat_id":1,"message_ids":[9],"is_permanent":true,"from_cache":false}"#,
    );
    assert!(session.retained_deleted(ChatId(1), MessageId(9)).is_none());
}

#[test]
fn unknown_and_secret_chats_are_never_retained() {
    for kind in [
        ChatKind::Unknown,
        ChatKind::Secret {
            secret_chat_id: 1,
            user_id: crate::ids::UserId(1),
        },
    ] {
        let (mut session, sink) = session();
        let seq = AtomicU64::new(0);
        seed(&mut session, &seq, &sink);
        if let Some(chat) = session.chats.get_mut(&1) {
            chat.kind = kind;
        }
        apply_json(
            &mut session,
            &seq,
            &sink,
            r#"{"@type":"updateDeleteMessages","chat_id":1,"message_ids":[9],"is_permanent":true,"from_cache":false}"#,
        );
        assert!(session.retained_deleted(ChatId(1), MessageId(9)).is_none());
    }
}
