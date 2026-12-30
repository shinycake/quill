//! `getForumTopic` never feeds itself (#1810): TDLib sends
//! `updateForumTopic`, and `updateForumTopicInfo` for info it did not hold,
//! from inside every `getForumTopic` and before its answer
//! (`ForumTopicManager::on_get_forum_topic_impl`).
use super::super::*;
use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::{AccountKey, ChatId};
use crate::platform::MemorySecretStore;
use crate::state::Session;
use crate::telegram::client::copy_and_parse;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const TOPIC: i32 = 7;

/// What TDLib holds for the topic: the last message and the read position.
#[derive(Clone, Copy)]
struct Server {
    last: i64,
    read: i64,
    unread: i32,
}

const START: Server = Server {
    last: 100,
    read: 100,
    unread: 0,
};

struct Rig {
    driver: ConnectDriver<Arc<RecordingSender>>,
    recorder: Arc<RecordingSender>,
    sink: Arc<dyn DiagnosticSink>,
    seq: AtomicU64,
    chat: i64,
    dir: std::path::PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    /// A forum supergroup with one listed topic.
    fn forum() -> Self {
        let mut rig = Self::new(13);
        rig.ingest(
            json!({"@type": "updateNewChat", "chat": {"id": 13, "title": "g",
            "type": {"@type": "chatTypeSupergroup", "supergroup_id": 13, "is_channel": false},
            "unread_count": 0}}),
        );
        rig.ingest(
            json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
            "id": 13, "is_forum": true,
            "status": {"@type": "chatMemberStatusCreator", "is_member": true}}}),
        );
        rig.list_topics();
        rig
    }

    /// A private chat with a bot that has one listed topic.
    fn bot() -> Self {
        let mut rig = Self::new(41);
        rig.ingest(
            json!({"@type": "updateUser", "user": {"id": 41, "first_name": "Bot",
            "type": {"@type": "userTypeBot", "has_topics": true,
                "allows_users_to_create_topics": true}}}),
        );
        rig.ingest(
            json!({"@type": "updateNewChat", "chat": {"id": 41, "title": "Bot",
            "type": {"@type": "chatTypePrivate", "user_id": 41}, "unread_count": 0,
            "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
                "order": "1", "is_pinned": false}]}}),
        );
        rig.list_topics();
        rig
    }

    fn new(chat: i64) -> Self {
        let store = MemorySecretStore::new();
        let (dir, prepared) = prepared_tmp(&store);
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let recorder = Arc::new(RecordingSender::new());
        let session = Session::new(AccountKey::primary(), sink.clone());
        let driver = ConnectDriver::new(session, recorder.clone(), test_credentials(), prepared);
        let mut rig = Self {
            driver,
            recorder,
            sink,
            seq: AtomicU64::new(0),
            chat,
            dir,
        };
        rig.ingest(json!({"@type": "updateAuthorizationState",
            "authorization_state": {"@type": "authorizationStateReady"}}));
        rig
    }

    fn list_topics(&mut self) {
        self.driver
            .load_forum_topics(ChatId(self.chat))
            .expect("asked");
        let ask = self.sent("getForumTopics").pop().expect("an ask");
        let topic = self.topic(TOPIC, START);
        self.ingest(json!({"@type": "forumTopics", "@extra": ask["@extra"],
            "total_count": 1, "topics": [topic], "next_offset_date": 0,
            "next_offset_message_id": 0, "next_offset_forum_topic_id": 0}));
        assert!(self.asks().is_empty(), "listing asks for no topic");
    }

    fn ingest(&mut self, value: Value) {
        let parsed =
            copy_and_parse(&value.to_string(), &self.seq, &self.sink).expect("a TDLib object");
        self.driver.ingest(parsed).expect("ingested");
    }

    fn sent(&self, kind: &str) -> Vec<Value> {
        self.recorder
            .snapshot()
            .iter()
            .filter_map(|json| serde_json::from_str::<Value>(json).ok())
            .filter(|v| v["@type"] == kind)
            .collect()
    }

    /// The `getForumTopic` requests sent so far.
    fn asks(&self) -> Vec<Value> {
        self.sent("getForumTopic")
    }

    fn info(&self, id: i32, name: &str) -> Value {
        json!({"@type": "forumTopicInfo", "chat_id": self.chat, "forum_topic_id": id,
            "name": name, "is_general": false, "is_closed": false, "is_hidden": false,
            "icon": {"@type": "forumTopicIcon", "color": 1, "custom_emoji_id": "0"}})
    }

    fn message(&self, id: i64) -> Value {
        json!({"@type": "message", "id": id, "chat_id": self.chat, "is_outgoing": false,
            "date": 1, "topic_id": {"@type": "messageTopicForum", "forum_topic_id": TOPIC},
            "content": {"@type": "messageText",
                "text": {"@type": "formattedText", "text": "m", "entities": []}}})
    }

    fn topic(&self, id: i32, server: Server) -> Value {
        json!({"@type": "forumTopic", "info": self.info(id, "T"), "order": "5",
            "is_pinned": false, "unread_count": server.unread,
            "last_read_inbox_message_id": server.read,
            "last_message": self.message(server.last),
            "notification_settings": {"@type": "chatNotificationSettings"}})
    }

    fn update(&self, id: i32, read: i64) -> Value {
        json!({"@type": "updateForumTopic", "chat_id": self.chat, "forum_topic_id": id,
            "is_pinned": false, "last_read_inbox_message_id": read,
            "notification_settings": {"@type": "chatNotificationSettings"}})
    }

    fn update_info(&self, id: i32, name: &str) -> Value {
        json!({"@type": "updateForumTopicInfo", "info": self.info(id, name)})
    }

    fn new_message(&mut self, id: i64) {
        let message = self.message(id);
        self.ingest(json!({"@type": "updateNewMessage", "message": message}));
    }

    fn delete(&mut self, id: i64, from_cache: bool) {
        self.ingest(
            json!({"@type": "updateDeleteMessages", "chat_id": self.chat,
            "message_ids": [id], "is_permanent": !from_cache, "from_cache": from_cache}),
        );
    }

    /// TDLib answers `ask`: the update from inside the request, then the
    /// `forumTopic`.
    fn answer(&mut self, ask: &Value, server: Server) {
        let id = ask["forum_topic_id"].as_i64().expect("a topic") as i32;
        self.ingest(self.update(id, server.read));
        let mut topic = self.topic(id, server);
        topic["@extra"] = ask["@extra"].clone();
        self.ingest(topic);
    }

    /// Answers every ask until none is left, as TDLib would; the number of
    /// asks in all. Bounded, so a loop fails instead of hanging.
    fn settle(&mut self, answered: usize, server: Server) -> usize {
        for ix in answered..10 {
            let Some(ask) = self.asks().get(ix).cloned() else {
                return ix;
            };
            self.answer(&ask, server);
        }
        panic!("getForumTopic feeds itself");
    }

    fn unread(&self) -> i32 {
        self.driver
            .session
            .threads
            .forum_topics
            .topic(self.chat, TOPIC)
            .expect("listed")
            .unread_count
    }
}

#[test]
fn a_new_message_asks_once_whatever_tdlib_sends_while_answering() {
    // The read position unchanged, then moved on the server meanwhile.
    for read in [100, 101] {
        for mut rig in [Rig::forum(), Rig::bot()] {
            rig.new_message(101);
            let server = Server {
                last: 101,
                read,
                unread: i32::from(read < 101),
            };
            assert_eq!(rig.settle(0, server), 1, "read {read}");
            assert_eq!(rig.unread(), server.unread);
        }
    }
}

#[test]
fn topic_info_sent_while_asking_asks_nothing_more() {
    for name in ["T", "Renamed"] {
        let mut rig = Rig::forum();
        rig.new_message(101);
        rig.ingest(rig.update_info(TOPIC, name));
        let server = Server {
            last: 101,
            read: 100,
            unread: 1,
        };
        assert_eq!(rig.settle(0, server), 1, "{name}");
    }
}

#[test]
fn a_read_elsewhere_asks_once_and_takes_the_count() {
    let mut rig = Rig::forum();
    rig.new_message(103);
    let behind = Server {
        last: 103,
        read: 100,
        unread: 3,
    };
    assert_eq!(rig.settle(0, behind), 1);
    assert_eq!(rig.unread(), 3);

    rig.ingest(rig.update(TOPIC, 102));
    assert_eq!(rig.asks().len(), 2);
    let read = Server {
        read: 102,
        unread: 1,
        ..behind
    };
    assert_eq!(rig.settle(1, read), 2);
    assert_eq!(rig.unread(), 1);
}

#[test]
fn an_update_that_leaves_the_count_alone_asks_nothing() {
    let mut rig = Rig::forum();
    // Identical; an older read position; pinned and muted elsewhere.
    rig.ingest(rig.update(TOPIC, 100));
    rig.ingest(rig.update(TOPIC, 90));
    let mut pinned = rig.update(TOPIC, 100);
    pinned["is_pinned"] = json!(true);
    pinned["notification_settings"]["mute_for"] = json!(3600);
    rig.ingest(pinned);
    rig.ingest(rig.update_info(TOPIC, "Renamed"));
    assert!(rig.asks().is_empty());
    let topic = rig
        .driver
        .session
        .threads
        .forum_topics
        .topic(13, TOPIC)
        .expect("listed");
    assert!(topic.is_pinned);
    assert_eq!(topic.notification_settings.mute_for, 3600);
    assert_eq!(topic.name, "Renamed");
}

#[test]
fn a_message_while_asking_asks_once_more_and_stops() {
    let mut rig = Rig::forum();
    rig.new_message(101);
    rig.new_message(102);
    rig.new_message(103);
    assert_eq!(rig.asks().len(), 1, "one in flight at a time");
    let server = Server {
        last: 103,
        read: 100,
        unread: 3,
    };
    assert_eq!(rig.settle(0, server), 2);
    assert_eq!(rig.unread(), 3);
}

#[test]
fn a_read_the_answer_predates_asks_once_more() {
    let mut rig = Rig::forum();
    rig.new_message(103);
    // Read on another device after the server built the answer.
    rig.ingest(rig.update(TOPIC, 102));
    let ask = rig.asks()[0].clone();
    rig.answer(
        &ask,
        Server {
            last: 103,
            read: 100,
            unread: 3,
        },
    );
    assert_eq!(rig.asks().len(), 2);
    let server = Server {
        last: 103,
        read: 102,
        unread: 1,
    };
    assert_eq!(rig.settle(1, server), 2);
    assert_eq!(rig.unread(), 1);
}

#[test]
fn an_answer_still_behind_the_held_read_position_does_not_repeat() {
    let mut rig = Rig::forum();
    rig.new_message(103);
    rig.driver
        .session
        .mark_forum_topic_read_locally(ChatId(13), TOPIC);
    let lagging = Server {
        last: 103,
        read: 100,
        unread: 3,
    };
    assert_eq!(rig.settle(0, lagging), 1);
    assert_eq!(rig.unread(), 0);
}

#[test]
fn a_new_topic_is_asked_once_and_listed() {
    let mut rig = Rig::forum();
    rig.ingest(rig.update_info(8, "New"));
    let server = Server {
        last: 110,
        read: 105,
        unread: 2,
    };
    assert_eq!(rig.settle(0, server), 1);
    // A topic only its `updateForumTopic` names, too.
    rig.ingest(rig.update(9, 105));
    assert_eq!(rig.settle(1, server), 2);
    let listed = rig.driver.session.threads.forum_topics.get(&13);
    assert_eq!(listed.map(Vec::len), Some(3));
}

#[test]
fn a_refused_ask_is_not_repeated_forever() {
    let mut rig = Rig::forum();
    rig.new_message(101);
    rig.ingest(rig.update(TOPIC, 101));
    let ask = rig.asks()[0].clone();
    rig.ingest(json!({"@type": "error", "@extra": ask["@extra"], "code": 500, "message": "x"}));
    assert_eq!(rig.asks().len(), 2, "the owed read is asked once");
    let ask = rig.asks()[1].clone();
    rig.ingest(json!({"@type": "error", "@extra": ask["@extra"], "code": 500, "message": "x"}));
    assert_eq!(rig.asks().len(), 2);
}

#[test]
fn deleting_an_unread_message_asks_once_and_takes_the_count() {
    for mut rig in [Rig::forum(), Rig::bot()] {
        rig.new_message(101);
        rig.new_message(102);
        let server = Server {
            last: 102,
            read: 100,
            unread: 2,
        };
        let asked = rig.settle(0, server);
        assert_eq!(rig.unread(), 2);
        // The last message goes; TDLib sends nothing else for it.
        rig.delete(102, false);
        assert_eq!(rig.asks().len(), asked + 1);
        let server = Server {
            last: 101,
            read: 100,
            unread: 1,
        };
        assert_eq!(rig.settle(asked, server), asked + 1);
        assert_eq!(rig.unread(), 1);
    }
}

#[test]
fn a_held_message_deleted_asks_for_its_own_topic_only() {
    let mut rig = Rig::forum();
    rig.driver.select_chat(ChatId(13)).expect("opened");
    rig.driver.select_topic(TOPIC).expect("selected");
    rig.new_message(101);
    rig.new_message(102);
    let server = Server {
        last: 102,
        read: 100,
        unread: 2,
    };
    let asked = rig.settle(0, server);
    // Not the last message, and held: still its topic.
    rig.delete(101, false);
    let server = Server {
        unread: 1,
        ..server
    };
    assert_eq!(rig.settle(asked, server), asked + 1);
    assert_eq!(rig.unread(), 1);
}

#[test]
fn a_deletion_that_changes_no_count_asks_nothing() {
    let mut rig = Rig::forum();
    // Already read, another chat's id, and TDLib only dropping its copy.
    rig.delete(90, false);
    rig.delete(500, false);
    rig.delete(100, true);
    assert!(rig.asks().is_empty());
}

#[test]
fn a_deletion_while_asking_asks_once_more() {
    let mut rig = Rig::forum();
    rig.new_message(101);
    rig.delete(101, false);
    assert_eq!(rig.asks().len(), 1);
    assert_eq!(rig.settle(0, START), 2);
}

#[test]
fn a_forgotten_topic_owes_nothing() {
    let mut rig = Rig::forum();
    rig.new_message(101);
    rig.new_message(102);
    let topics = &mut rig.driver.session.threads.forum_topics;
    assert_eq!(topics.owed(), vec![(13, TOPIC)]);
    topics.forget_topic(13, TOPIC);
    assert!(topics.owed().is_empty());
}

/// Direct-message (monoforum) topics arrive whole as
/// `updateDirectMessagesChatTopic`; nothing asks for one.
#[test]
fn a_direct_messages_topic_update_asks_nothing() {
    let mut rig = Rig::forum();
    rig.ingest(json!({"@type": "updateDirectMessagesChatTopic", "topic": {
        "@type": "directMessagesChatTopic", "chat_id": 13, "id": 5,
        "sender_id": {"@type": "messageSenderUser", "user_id": 5}, "order": "1",
        "unread_count": 1, "last_read_inbox_message_id": 1}}));
    assert!(rig.asks().is_empty());
    assert!(rig.sent("getDirectMessagesChatTopic").is_empty());
}
