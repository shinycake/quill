use super::*;
use crate::diagnostics::{DiagnosticSink, MemorySink};
use crate::ids::{AccountKey, ChatId, UserId};
use crate::state::{RetainedPersistence, RetainedScope, Session};
use crate::telegram::client::copy_and_parse;
use std::sync::{Arc, atomic::AtomicU64};

struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("quill-retained-test-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn paths(&self) -> AccountPaths {
        AccountPaths::for_root(&self.0, &AccountKey::primary())
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn retained() -> RetainedDeletions {
    let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
    let seq = AtomicU64::new(0);
    let mut session = Session::new(AccountKey::primary(), sink.clone());
    let mut chat = crate::state::placeholder_chat(ChatId(1));
    chat.kind = crate::telegram::envelope::ChatKind::Private { user_id: UserId(1) };
    session.chats.insert(1, chat);
    session.open_chat(ChatId(1));
    for json in [
        r#"{"@type":"updateNewMessage","message":{"id":9,"chat_id":1,"content":{"@type":"messageText","text":{"@type":"formattedText","text":"private retained text","entities":[{"@type":"textEntity","offset":0,"length":7,"type":{"@type":"textEntityTypeBold"}}]}}}}"#,
        r#"{"@type":"updateDeleteMessages","chat_id":1,"message_ids":[9],"is_permanent":true,"from_cache":false}"#,
    ] {
        session.apply(copy_and_parse(json, &seq, &sink).unwrap());
    }
    session.retained_deletions
}

#[test]
fn encrypted_round_trip_is_bound_to_key_and_owner() {
    let root = Root::new();
    let paths = root.paths();
    let key = DatabaseKey::generate();
    let data = retained();
    let mut store = RetainedStore::new(&paths, &key, 42);
    store.save(&data).unwrap();
    let file = std::fs::read(paths.root.join(RETAINED_FILE)).unwrap();
    assert!(
        !file
            .windows(b"private retained text".len())
            .any(|part| part == b"private retained text")
    );
    let restored = RetainedStore::new(&paths, &key, 42).read().unwrap();
    let original = data.chats.get(&1).and_then(|chat| chat.get(&9)).unwrap();
    let copy = restored
        .chats
        .get(&1)
        .and_then(|chat| chat.get(&9))
        .unwrap();
    assert_eq!(original.message, copy.message);
    assert!(copy.scopes.contains(&RetainedScope::Main));
    assert!(RetainedStore::new(&paths, &key, 43).read().is_err());
    assert!(
        RetainedStore::new(&paths, &DatabaseKey::generate(), 42)
            .read()
            .is_err()
    );
    let mut damaged = file;
    if let Some(last) = damaged.last_mut() {
        *last ^= 1;
    }
    std::fs::write(paths.root.join(RETAINED_FILE), damaged).unwrap();
    assert!(RetainedStore::new(&paths, &key, 42).read().is_err());
}

#[test]
fn connection_restart_restores_and_logout_cancels_queued_writes() {
    let root = Root::new();
    let paths = root.paths();
    let key = DatabaseKey::generate();
    let mut data = retained();
    {
        let mut persistence = RetainedPersistence::default();
        persistence.sync(&paths, &key, 42, &mut data);
    }
    let mut restored = Default::default();
    let mut persistence = RetainedPersistence::default();
    persistence.sync(&paths, &key, 42, &mut restored);
    assert!(
        restored
            .chats
            .get(&1)
            .and_then(|chat| chat.get(&9))
            .is_some()
    );
    forget(&paths);
    persistence.sync(&paths, &key, 42, &mut restored);
    drop(persistence);
    assert!(!paths.root.join(RETAINED_FILE).exists());
}

#[test]
fn unreadable_store_is_never_overwritten() {
    let root = Root::new();
    let paths = root.paths();
    std::fs::create_dir_all(&paths.root).unwrap();
    let path = paths.root.join(RETAINED_FILE);
    std::fs::write(&path, b"invalid file").unwrap();
    let mut persistence = RetainedPersistence::default();
    persistence.sync(&paths, &DatabaseKey::generate(), 42, &mut retained());
    drop(persistence);
    assert_eq!(std::fs::read(path).unwrap(), b"invalid file");
}
