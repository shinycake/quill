//! Connect-driver tests: a chat marked as unread while it is on screen is
//! left unread. TDLib clears the mark on the next `viewMessages` of the
//! chat (`MessagesManager::view_messages`), so none may go out for it.
use super::super::*;
use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::ChatId;
use crate::platform::MemorySecretStore;
use crate::telegram::client::copy_and_parse;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const CHAT: i64 = 7;

struct Fixture {
    driver: ConnectDriver<Arc<RecordingSender>>,
    recorder: Arc<RecordingSender>,
    dyn_sink: Arc<dyn DiagnosticSink>,
    seq: AtomicU64,
    dir: std::path::PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    /// Private chat 7 open, its one message loaded and viewed.
    fn open() -> Self {
        let store = MemorySecretStore::new();
        let (dir, prepared) = prepared_tmp(&store);
        let sink = Arc::new(MemorySink::new());
        let dyn_sink: Arc<dyn DiagnosticSink> = sink.clone();
        let recorder = Arc::new(RecordingSender::new());
        let seq = AtomicU64::new(0);
        let driver = ready_driver(&recorder, prepared, &dyn_sink, &seq);
        let mut f = Self {
            driver,
            recorder,
            dyn_sink,
            seq,
            dir,
        };
        f.ingest(r#"{"@type":"updateNewChat","chat":{"id":7,"title":"A","type":{"@type":"chatTypePrivate","user_id":7},"unread_count":0}}"#);
        f.driver.select_chat(ChatId(CHAT)).unwrap();
        let extra = f.extra("getChatHistory");
        f.ingest(&format!(
            r#"{{"@type":"messages","@extra":"{extra}","total_count":1,"messages":[{}]}}"#,
            message(10)
        ));
        f.answer_views();
        f
    }

    fn ingest(&mut self, json: &str) {
        self.driver
            .ingest(copy_and_parse(json, &self.seq, &self.dyn_sink).unwrap())
            .unwrap();
    }

    fn sent(&self, ty: &str) -> Vec<Value> {
        self.recorder
            .snapshot()
            .into_iter()
            .map(|j| serde_json::from_str::<Value>(&j).unwrap())
            .filter(|v| v["@type"] == ty)
            .collect()
    }

    fn extra(&self, ty: &str) -> String {
        self.sent(ty).last().unwrap()["@extra"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn answer_views(&mut self) {
        let extra = self.extra("viewMessages");
        self.ingest(&format!(r#"{{"@type":"ok","@extra":"{extra}"}}"#));
    }

    fn mark(&mut self, marked: bool) {
        self.ingest(&format!(
            r#"{{"@type":"updateChatIsMarkedAsUnread","chat_id":{CHAT},"is_marked_as_unread":{marked}}}"#
        ));
    }

    fn new_message(&mut self, id: i64) {
        self.ingest(&format!(
            r#"{{"@type":"updateNewMessage","message":{}}}"#,
            message(id)
        ));
    }

    fn views(&self) -> usize {
        self.sent("viewMessages").len()
    }
}

fn message(id: i64) -> String {
    format!(
        r#"{{"id":{id},"chat_id":{CHAT},"is_outgoing":false,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"m","entities":[]}}}}}}"#
    )
}

#[test]
fn nothing_is_viewed_in_a_chat_marked_as_unread_while_open() {
    let mut f = Fixture::open();
    let before = f.views();
    f.mark(true);
    f.new_message(11);
    assert_eq!(f.views(), before, "a view would clear the mark everywhere");
}

/// Our own "Mark as unread" on the open chat keeps the mark the same way.
#[test]
fn nothing_is_viewed_after_marking_the_open_chat_here() {
    let mut f = Fixture::open();
    let before = f.views();
    f.driver
        .toggle_chat_marked_as_unread(ChatId(CHAT), true)
        .unwrap();
    f.new_message(11);
    assert_eq!(f.views(), before);
}

#[test]
fn viewing_goes_on_once_the_mark_is_removed_elsewhere() {
    let mut f = Fixture::open();
    let before = f.views();
    f.mark(true);
    f.mark(false);
    f.new_message(11);
    assert_eq!(f.views(), before + 1);
}

/// Opening a chat that is already marked reads it, which clears the mark
/// (Telegram Desktop `HistoryWidget::showHistory`).
#[test]
fn opening_a_marked_chat_views_it() {
    let mut f = Fixture::open();
    f.driver.deselect_chat().unwrap();
    f.mark(true);
    let before = f.views();
    f.driver.select_chat(ChatId(CHAT)).unwrap();
    f.new_message(11);
    assert!(f.views() > before);
}

/// A forum's row never shows the chat's own mark, and an open topic is not
/// the chat's history: neither is left.
#[test]
fn a_forum_and_its_open_topic_are_not_left() {
    for topic in [false, true] {
        let mut f = Fixture::open();
        f.ingest(r#"{"@type":"updateNewChat","chat":{"id":16,"title":"F","type":{"@type":"chatTypeSupergroup","supergroup_id":16,"is_channel":false},"unread_count":0}}"#);
        f.ingest(r#"{"@type":"updateSupergroup","supergroup":{"@type":"supergroup","id":16,"is_forum":true}}"#);
        f.driver.select_chat(ChatId(16)).unwrap();
        if topic {
            f.driver.select_topic(3).unwrap();
        }
        f.ingest(
            r#"{"@type":"updateChatIsMarkedAsUnread","chat_id":16,"is_marked_as_unread":true}"#,
        );
        assert!(!f.driver.session.take_marked_while_shown(), "topic {topic}");
    }
}
