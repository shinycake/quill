//! Offline capture of a deleted message retained in the conversation.
use super::demo::seed_ready_chats_session;
use super::screenshot_demo::{DemoSpec, register_demos};
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::ids::ChatId;
use quill::state::Session;
use quill::telegram::client::copy_and_parse;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

register_demos![DemoSpec::ready(
    "ready-retained-deletion",
    seed_retained_deletion,
    "Conversation with a retained deleted message"
)];

fn seed_retained_deletion(sink: Arc<MemorySink>) -> Session {
    let mut session = seed_ready_chats_session(sink.clone());
    session.open_chat(ChatId(11));
    let seq = AtomicU64::new(session.last_seq);
    let sink: Arc<dyn DiagnosticSink> = sink;
    let updates = [
        r#"{"@type":"updateNewMessage","message":{"id":900001,"chat_id":11,"is_outgoing":false,"date":1790000000,"content":{"@type":"messageText","text":{"@type":"formattedText","text":"This message will be deleted","entities":[]}}}}"#,
        r#"{"@type":"updateDeleteMessages","chat_id":11,"message_ids":[900001],"is_permanent":true,"from_cache":false}"#,
    ];
    for update in updates {
        if let Some(owned) = copy_and_parse(update, &seq, &sink) {
            session.apply(owned);
        }
    }
    session
}
