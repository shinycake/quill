//! The registry's per-file download index agrees with its pending map.
use super::*;
use crate::clock::Instant;
use std::time::Duration;

const FILES: i32 = 8;

fn scan(registry: &RequestRegistry, file_id: i32) -> bool {
    registry
        .pending
        .values()
        .any(|p| p.purpose == RequestPurpose::DownloadFile && p.file_id() == Some(file_id))
}

fn assert_matches_scan(registry: &RequestRegistry) {
    for file_id in 0..FILES {
        assert_eq!(
            registry.has_download(FileId(file_id)),
            scan(registry, file_id),
            "file {file_id}"
        );
    }
}

#[test]
fn download_index_follows_register_take_sweep_and_settle_all() {
    let generation = AccountGeneration(1);
    let mut registry = RequestRegistry::default();
    let first = registry.register_download(generation, FileId(3));
    let second = registry.register_download(generation, FileId(3));
    registry.register(generation, RequestPurpose::GetHistory, None, None);
    assert!(registry.has_download(FileId(3)));
    registry.take(first);
    assert!(registry.has_download(FileId(3)), "one request is still out");
    registry.take(second);
    assert!(!registry.has_download(FileId(3)));
    registry.register_download(generation, FileId(5));
    let swept = registry.sweep_stale(
        Instant::now() + Duration::from_secs(3600),
        Duration::ZERO,
        |_| false,
    );
    assert_eq!(swept.len(), 1, "only the history lookup is swept");
    assert!(registry.has_download(FileId(5)));
    registry.drain_all();
    assert!(!registry.has_download(FileId(5)));
    assert_matches_scan(&registry);
}

#[test]
fn download_index_matches_a_scan_over_a_seeded_random_sequence() {
    let generation = AccountGeneration(1);
    let mut registry = RequestRegistry::default();
    let mut ids: Vec<RequestId> = Vec::new();
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..5_000 {
        let roll = next();
        match roll % 10 {
            0..=3 => ids.push(
                registry.register_download(generation, FileId((next() % FILES as u64) as i32)),
            ),
            4 => ids.push(registry.register(generation, RequestPurpose::GetHistory, None, None)),
            5 => {
                ids.push(registry.register(generation, RequestPurpose::SetPhoneNumber, None, None))
            }
            6..=7 if !ids.is_empty() => {
                let id = ids.swap_remove((next() % ids.len() as u64) as usize);
                registry.take(id);
            }
            8 => {
                registry.take_purpose(RequestPurpose::DownloadFile);
            }
            9 if roll % 7 == 0 => {
                registry.sweep_stale(
                    Instant::now() + Duration::from_secs(3600),
                    Duration::ZERO,
                    |_| false,
                );
            }
            9 if roll % 11 == 0 => registry.invalidate_auth(),
            9 if roll % 13 == 0 => {
                registry.drain_all();
            }
            _ => {}
        }
        assert_matches_scan(&registry);
    }
}

#[test]
fn chat_index_matches_a_scan_over_a_seeded_random_sequence() {
    const CHATS: i64 = 6;
    let purposes = [
        RequestPurpose::GetHistory,
        RequestPurpose::GetPinnedMessages,
        RequestPurpose::EditMessage,
        RequestPurpose::GetChatMember,
    ];
    let generation = AccountGeneration(1);
    let mut registry = RequestRegistry::default();
    let mut ids: Vec<RequestId> = Vec::new();
    let mut state: u64 = 0xD1B5_4A32_D192_ED03;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let check_all = |registry: &RequestRegistry| {
        for chat_raw in 1..=CHATS {
            let chat = ChatId(chat_raw);
            for &purpose in &purposes {
                let scan_has = registry
                    .pending
                    .values()
                    .any(|p| p.purpose == purpose && p.chat_id == Some(chat));
                assert_eq!(
                    registry.has_purpose_for_chat(purpose, chat),
                    scan_has,
                    "has_purpose_for_chat({purpose:?}, {chat:?})"
                );
                assert_eq!(
                    registry.id_for_purpose_for_chat(purpose, chat).is_some(),
                    scan_has
                );
                assert_eq!(
                    registry.pending_extra_for(purpose, Some(chat)).is_some(),
                    scan_has
                );
            }
            let query_pair = [
                RequestPurpose::GetHistory,
                RequestPurpose::GetPinnedMessages,
            ];
            let mut indexed_ids = registry.ids_for_chat(&query_pair, chat);
            indexed_ids.sort_by_key(|id| id.0);
            let mut scanned_ids: Vec<RequestId> = registry
                .pending
                .values()
                .filter(|p| p.chat_id == Some(chat) && query_pair.contains(&p.purpose))
                .map(|p| p.id)
                .collect();
            scanned_ids.sort_by_key(|id| id.0);
            assert_eq!(indexed_ids, scanned_ids);
            for msg_raw in 1..=3i64 {
                let msg = MessageId(msg_raw);
                let scan_edit = registry.pending.values().any(|p| {
                    p.purpose == RequestPurpose::EditMessage
                        && p.chat_id == Some(chat)
                        && p.around_message_id() == Some(msg)
                });
                assert_eq!(registry.media_edit_pending(chat, msg), scan_edit);
            }
        }
    };
    for _ in 0..3_000 {
        let roll = next();
        let chat = ChatId(1 + (next() % CHATS as u64) as i64);
        let purpose = match next() % 4 {
            0 => RequestPurpose::GetHistory,
            1 => RequestPurpose::GetPinnedMessages,
            2 => RequestPurpose::EditMessage,
            _ => RequestPurpose::GetChatMember,
        };
        match roll % 12 {
            0..=3 => {
                // Flood with unrelated downloads so chat index must skip them.
                ids.push(
                    registry.register_download(generation, FileId((next() % FILES as u64) as i32)),
                );
            }
            4..=6 => {
                let id = registry.register(generation, purpose, Some(chat), None);
                if purpose == RequestPurpose::EditMessage {
                    registry.correlate(
                        id,
                        Correlation::HistoryPage {
                            window_epoch: 0,
                            from: Some(MessageId(1 + (next() % 3) as i64)),
                        },
                    );
                }
                ids.push(id);
            }
            7 => {
                ids.push(registry.register_around(
                    generation,
                    chat,
                    ViewGeneration::default(),
                    MessageId(1 + (next() % 3) as i64),
                ));
            }
            8 if !ids.is_empty() => {
                let id = ids.swap_remove((next() % ids.len() as u64) as usize);
                if let Some(taken) = registry.take(id)
                    && next() % 5 == 0
                {
                    registry.readmit(taken);
                    ids.push(id);
                }
            }
            9 => registry.take_purpose_for_chat(purpose, chat),
            10 if roll % 7 == 0 => {
                registry.sweep_stale(
                    Instant::now() + Duration::from_secs(3600),
                    Duration::ZERO,
                    |_| false,
                );
            }
            11 if roll % 13 == 0 => {
                registry.drain_all();
                ids.clear();
            }
            _ => {}
        }
        check_all(&registry);
    }
}
