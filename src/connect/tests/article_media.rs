//! Connect-driver tests: the media of an article. A download the user asks
//! for names the article's message, and the full version of a message that
//! came in part brings the files of its media.
use super::super::*;
use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::{AccountKey, ChatId, FileId, MessageId};
use crate::platform::MemorySecretStore;
use crate::rich::article_items;
use crate::state::Session;
use crate::telegram::client::copy_and_parse;
use crate::telegram::envelope::MessageContent;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const CHAT: ChatId = ChatId(7);
const ARTICLE: MessageId = MessageId(900);

fn document(id: i32) -> Value {
    json!({"@type": "pageBlockDocument", "caption": null, "document": {"@type": "document",
        "file_name": "plan.pdf", "mime_type": "application/pdf", "minithumbnail": null,
        "thumbnail": null, "document": {"@type": "file", "id": id, "size": 10, "expected_size": 10,
            "local": {"@type": "localFile", "path": "", "can_be_downloaded": true,
                "is_downloading_active": false, "is_downloading_completed": false},
            "remote": {"@type": "remoteFile", "id": "r", "unique_id": format!("u{id}"),
                "is_uploading_active": false, "is_uploading_completed": true}}}})
}

fn quoted(blocks: Vec<Value>) -> Value {
    json!([{"@type": "pageBlockBlockQuote", "blocks": blocks, "credit": null}])
}

#[test]
fn a_partial_article_loads_and_its_files_download_from_its_message() {
    let store = MemorySecretStore::new();
    let (dir, prepared) = prepared_tmp(&store);
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let recorder = Arc::new(RecordingSender::new());
    let session = Session::new(AccountKey::primary(), sink.clone());
    let mut driver = ConnectDriver::new(session, recorder.clone(), test_credentials(), prepared);
    let seq = AtomicU64::new(0);
    seed_ready_alice(&mut driver, &seq, &sink);
    let ingest = |driver: &mut ConnectDriver<_>, json: Value| {
        driver
            .ingest(copy_and_parse(&json.to_string(), &seq, &sink).expect("parse"))
            .expect("ingest");
    };
    ingest(
        &mut driver,
        json!({"@type": "updateNewMessage", "message": {"id": ARTICLE.0, "chat_id": CHAT.0,
            "is_outgoing": false, "content": {"@type": "messageRichMessage", "message": {
                "@type": "richMessage", "blocks": quoted(vec![document(301)]), "is_rtl": false,
                "is_full": false}}}}),
    );
    let items = |driver: &ConnectDriver<Arc<RecordingSender>>| match driver
        .session
        .content_of_id(CHAT, ARTICLE)
    {
        Some(MessageContent::RichMessage(rich)) => {
            (article_items(&rich.blocks).count(), rich.is_full)
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(items(&driver), (1, false));

    let extra = driver
        .fetch_full_rich_message(CHAT, ARTICLE)
        .expect("asked");
    ingest(
        &mut driver,
        json!({"@type": "richMessage", "blocks": quoted(vec![document(301), document(302)]),
            "is_rtl": false, "is_full": true, "@extra": extra.0.to_string()}),
    );
    assert_eq!(items(&driver), (2, true));
    assert!(
        driver.session.file(FileId(302)).is_some(),
        "the new file is known"
    );

    driver
        .download_user_file(FileId(302), None)
        .expect("download")
        .expect("sent");
    let request = sent_request(&recorder, "addFileToDownloads");
    assert_eq!(request["file_id"], 302);
    assert_eq!(request["chat_id"], CHAT.0);
    assert_eq!(request["message_id"], ARTICLE.0);
    let _ = std::fs::remove_dir_all(&dir);
}
