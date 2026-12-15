//! Display-only copies of ordinary messages deleted from loaded histories.
//! Live histories and all server actions continue to use the normal tombstones.
use super::*;

mod store;
pub use store::{RETAINED_FILE, RetainedPersistence, forget as forget_retained};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum RetainedScope {
    Main,
    Topic(i32),
    Thread(i64),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct RetainedMessage {
    message: HistoryMessage,
    scopes: HashSet<RetainedScope>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RetainedDeletions {
    chats: HashMap<i64, BTreeMap<i64, RetainedMessage>>,
    #[serde(skip)]
    revision: u64,
}

impl RetainedDeletions {
    fn validate_loaded(&self) -> std::io::Result<()> {
        for (chat, messages) in &self.chats {
            for (id, entry) in messages {
                if *id <= 0
                    || entry.message.id.0 != *id
                    || entry.message.chat_id.0 != *chat
                    || entry.scopes.is_empty()
                    || !can_retain(&entry.message)
                {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "invalid retained message",
                    ));
                }
            }
        }
        Ok(())
    }

    fn absorb(&mut self, other: Self) {
        if other.chats.is_empty() {
            return;
        }
        for (chat, messages) in other.chats {
            let target = self.chats.entry(chat).or_default();
            for (id, entry) in messages {
                target
                    .entry(id)
                    .and_modify(|current| current.scopes.extend(entry.scopes.iter().copied()))
                    .or_insert(entry);
            }
        }
        self.revision = next_revision();
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

fn can_retain(message: &HistoryMessage) -> bool {
    if message.self_destruct.is_some()
        || message.auto_delete.is_some()
        || message.ephemeral.is_some()
    {
        return false;
    }
    match &message.content {
        MessageContent::Photo(media) => !media.is_secret,
        MessageContent::Video(media) => !media.is_secret,
        MessageContent::Animation(media) => !media.is_secret,
        MessageContent::VideoNote(media) => !media.is_secret,
        _ => true,
    }
}

impl Session {
    /// Save only copies already loaded when a permanent deletion arrives.
    pub(crate) fn retain_deleted_messages(&mut self, chat: ChatId, ids: &[MessageId]) {
        // Unknown chat types may be secret chats whose metadata has not arrived yet.
        if !self.chats.get(&chat.0).is_some_and(|chat| {
            matches!(
                chat.kind,
                ChatKind::Private { .. }
                    | ChatKind::BasicGroup { .. }
                    | ChatKind::Supergroup { .. }
            )
        }) {
            return;
        }
        let mut copies = Vec::new();
        for &id in ids {
            if id.0 <= 0 {
                continue;
            }
            let Some(message) = self.loaded_message(chat, id) else {
                continue;
            };
            if !can_retain(message) {
                continue;
            }
            let mut scopes = HashSet::new();
            if self.histories.get(&chat.0).is_some_and(|h| h.contains(id)) {
                scopes.insert(RetainedScope::Main);
            }
            for ((topic_chat, topic), history) in &self.threads.topic_histories {
                if *topic_chat == chat.0 && history.messages.contains_key(&id.0) {
                    scopes.insert(RetainedScope::Topic(*topic));
                }
            }
            for thread in self.views_shown().filter_map(|view| view.thread) {
                if thread.chat_id == chat && thread.history.messages.contains_key(&id.0) {
                    scopes.insert(RetainedScope::Thread(thread.thread_id));
                }
            }
            if !scopes.is_empty() {
                copies.push((message.clone(), scopes));
            }
        }
        if copies.is_empty() {
            return;
        }
        let retained = self.retained_deletions.chats.entry(chat.0).or_default();
        for (message, scopes) in copies {
            retained
                .entry(message.id.0)
                .and_modify(|entry| {
                    entry.scopes.extend(scopes.iter().copied());
                })
                .or_insert(RetainedMessage { message, scopes });
        }
        self.retained_deletions.revision = next_revision();
    }

    pub fn retained_deleted(&self, chat: ChatId, id: MessageId) -> Option<&HistoryMessage> {
        self.retained_deletions
            .chats
            .get(&chat.0)?
            .get(&id.0)
            .map(|entry| &entry.message)
    }

    pub fn retained_in(
        &self,
        chat: ChatId,
        scope: RetainedScope,
    ) -> impl Iterator<Item = &HistoryMessage> {
        self.retained_deletions
            .chats
            .get(&chat.0)
            .into_iter()
            .flat_map(|messages| messages.values())
            .filter(move |entry| entry.scopes.contains(&scope))
            .map(|entry| &entry.message)
    }
    /// Restore display copies to the appropriate loaded view in chronological order.
    pub fn merge_retained(
        &self,
        chat: ChatId,
        scope: RetainedScope,
        rows: &mut Vec<HistoryMessage>,
    ) {
        for message in self.retained_in(chat, scope) {
            if rows.iter().any(|row| row.id == message.id) {
                continue;
            }
            let at = rows
                .iter()
                .position(|row| {
                    (row.id.0 > 0 && row.id.0 > message.id.0) || row.id.0 == JOINED_NOTICE_ROW_ID
                })
                .unwrap_or(rows.len());
            rows.insert(at, message.clone());
        }
    }
}
