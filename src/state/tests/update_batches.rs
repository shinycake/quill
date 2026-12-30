//! A poll batch sorts the chat lists once; the result equals sorting after
//! every update. Cheap derived checks agree with the lists they shortcut.
use super::common::*;
use super::*;
use crate::telegram::envelope::ChatList;

fn position_json(chat_id: i64, order: i64, pinned: bool) -> String {
    format!(
        r#"{{"@type":"updateChatPosition","chat_id":{chat_id},"position":{{"@type":"chatPosition","list":{{"@type":"chatListMain"}},"order":"{order}","is_pinned":{pinned}}}}}"#
    )
}

fn feed(session: &mut Session, sink: &Arc<MemorySink>, seq: &AtomicU64) {
    for (chat, order, pinned) in [
        (1, 50, false),
        (2, 90, false),
        (3, 70, true),
        (4, 70, false),
        (5, 10, false),
        (1, 95, false),
        (4, 0, false),
    ] {
        session
            .chats
            .entry(chat)
            .or_insert_with(|| placeholder_chat(ChatId(chat)));
        apply_json(session, seq, sink, &position_json(chat, order, pinned));
    }
}

fn main_ids(session: &Session) -> Vec<i64> {
    session.ordered_chats().iter().map(|c| c.id.0).collect()
}

#[test]
fn main_order_after_a_batch_equals_sorting_after_each_update() {
    let (mut each, each_sink) = session();
    let each_seq = AtomicU64::new(0);
    feed(&mut each, &each_sink, &each_seq);

    let (mut batched, batch_sink) = session();
    let batch_seq = AtomicU64::new(0);
    batched.begin_update_batch();
    feed(&mut batched, &batch_sink, &batch_seq);
    // Nothing was sorted while the batch was open.
    assert!(batched.main_order.is_empty());
    batched.end_update_batch();

    assert_eq!(main_ids(&batched), main_ids(&each));
    assert_eq!(batched.main_order, each.main_order);
    assert_eq!(batched.archive_order, each.archive_order);
    assert!(!main_ids(&each).is_empty());
}

#[test]
fn a_batch_without_order_changes_leaves_the_order_alone() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    feed(&mut session, &sink, &seq);
    let before = session.main_order.clone();
    session.begin_update_batch();
    session.end_update_batch();
    assert_eq!(session.main_order, before);
    assert!(!session.in_update_batch());
}

#[test]
fn reads_after_an_ended_batch_see_later_single_updates() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    session.begin_update_batch();
    feed(&mut session, &sink, &seq);
    session.end_update_batch();
    session
        .chats
        .entry(9)
        .or_insert_with(|| placeholder_chat(ChatId(9)));
    apply_json(&mut session, &seq, &sink, &position_json(9, 1_000, false));
    assert_eq!(main_ids(&session).first(), Some(&9));
}

#[test]
fn cheap_list_checks_agree_with_the_lists() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    assert!(!session.has_archived_chats());
    assert!(!session.has_two_pinned_chats(ChatList::Main));
    feed(&mut session, &sink, &seq);
    assert_eq!(
        session.has_two_pinned_chats(ChatList::Main),
        session.pinned_chat_ids(ChatList::Main).len() >= 2
    );
    session
        .chats
        .entry(6)
        .or_insert_with(|| placeholder_chat(ChatId(6)));
    apply_json(&mut session, &seq, &sink, &position_json(6, 80, true));
    assert!(session.has_two_pinned_chats(ChatList::Main));
    assert_eq!(session.pinned_chat_ids(ChatList::Main).len(), 2);
    assert_eq!(
        session.has_archived_chats(),
        !session.ordered_archived_chats().is_empty()
    );
    if let Some(chat) = session.chats.get_mut(&5) {
        chat.archive.get_or_insert_with(Default::default);
        chat.archive.get_or_insert_with(Default::default).order = 3;
    }
    session.rebuild_main_order();
    assert!(session.has_archived_chats());
    assert_eq!(session.ordered_archived_chats().len(), 1);
}

/// The chat lists kept up to date by placing moved chats equal a full
/// sort, across moves, ties, leaving and rejoining both lists.
#[test]
fn placing_moved_chats_matches_a_full_sort() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    for chat in 1..=200 {
        session
            .chats
            .entry(chat)
            .or_insert_with(|| placeholder_chat(ChatId(chat)));
        apply_json(
            &mut session,
            &seq,
            &sink,
            &position_json(chat, chat * 10, false),
        );
    }
    let mut state: u64 = 7;
    let mut next = |below: u64| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) % below
    };
    for round in 0..300 {
        session.begin_update_batch();
        for _ in 0..1 + next(4) {
            let chat = 1 + next(200) as i64;
            let order = match next(5) {
                0 => 0,
                1 => 1_000,
                _ => next(3_000) as i64,
            };
            let list = if next(3) == 0 {
                "chatListArchive"
            } else {
                "chatListMain"
            };
            apply_json(
                &mut session,
                &seq,
                &sink,
                &format!(
                    r#"{{"@type":"updateChatPosition","chat_id":{chat},"position":{{"@type":"chatPosition","list":{{"@type":"{list}"}},"order":"{order}","is_pinned":false}}}}"#
                ),
            );
        }
        session.end_update_batch();
        let placed = (session.main_order.clone(), session.archive_order.clone());
        session.rebuild_main_order();
        assert_eq!(
            placed,
            (session.main_order.clone(), session.archive_order.clone()),
            "round {round}"
        );
    }
}

#[test]
fn archive_row_summary_sorts_by_date_ignores_stale_ids_and_uses_totals() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    assert!(session.archive_row_summary().is_none());
    assert_eq!(session.archive_unread_count(), 0);

    let add_archived = |session: &mut Session,
                        id: i64,
                        title: &str,
                        unread: i32,
                        order: i64,
                        pinned: bool,
                        date: i64| {
        apply_json(
            session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateNewChat","chat":{{"id":{id},"title":"{title}","type":{{"@type":"chatTypePrivate","user_id":{id}}},"unread_count":{unread}}}}}"#
            ),
        );
        apply_json(
            session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateChatLastMessage","chat_id":{id},"last_message":{{"id":{id}1,"chat_id":{id},"is_outgoing":false,"date":{date},"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"x","entities":[]}}}}}},"positions":[{{"@type":"chatPosition","list":{{"@type":"chatListArchive"}},"order":"{order}","is_pinned":{pinned}}}]}}"#
            ),
        );
    };

    // Pinned archived chat has higher TDLib order (9999) but older last-message date (50):
    // preview must still sort by last-message date descending (matching `ArchiveRowSummary::build`).
    add_archived(&mut session, 1, "PinnedOld", 0, 9_999, true, 50);
    add_archived(&mut session, 2, "Newest", 2, 10, false, 300);
    add_archived(&mut session, 3, "Middle", 1, 20, false, 200);
    let summary = session.archive_row_summary().expect("archive summary");
    assert_eq!(summary.text(), "Newest, Middle, PinnedOld");
    assert_eq!(summary.unread_chats, 2);
    assert_eq!(session.archive_unread_count(), 2);

    // Add 6 more chats (9 total live -> 8th dropped, "and 2 more") plus a stale id in archive_order.
    for id in 4..=9i64 {
        add_archived(
            &mut session,
            id,
            &format!("Arc{id}"),
            0,
            id,
            false,
            100 + id,
        );
    }
    session.archive_order.push(ChatId(9_999));
    let nine = session.archive_row_summary().expect("9 live chats");
    assert_eq!(nine.names.len(), 7);
    assert_eq!(nine.more, 2);
    assert_eq!(nine.names.first().map(|n| n.title.as_str()), Some("Newest"));

    // Add 3 more chats (12 total live -> 8 names, "and 4 more").
    for id in 10..=12i64 {
        add_archived(
            &mut session,
            id,
            &format!("Arc{id}"),
            1,
            id,
            false,
            400 + id,
        );
    }
    let twelve = session.archive_row_summary().expect("12 live chats");
    assert_eq!(twelve.names.len(), 8);
    assert_eq!(twelve.more, 4);
    assert_eq!(
        twelve.names.first().map(|n| n.title.as_str()),
        Some("Arc12")
    );
    assert_eq!(session.archive_unread_count(), 5);
    assert_eq!(twelve.unread_chats, 5);

    // Once TDLib sends updateUnreadChatCount for archive, both methods use it in O(1).
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateUnreadChatCount","chat_list":{"@type":"chatListArchive"},"total_count":50,"unread_count":17,"unread_unmuted_count":2,"marked_as_unread_count":0,"marked_as_unread_unmuted_count":0}"#,
    );
    assert_eq!(session.archive_unread_count(), 17);
    assert_eq!(
        session.archive_row_summary().expect("summary").unread_chats,
        17
    );
}

#[test]
fn pinned_index_and_zero_alloc_folder_diff_stay_exact() {
    let (mut session, sink) = session();
    let seq = AtomicU64::new(0);
    for id in [1i64, 2, 3] {
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateNewChat","chat":{{"id":{id},"title":"C{id}","type":{{"@type":"chatTypePrivate","user_id":{id}}},"unread_count":0}}}}"#
            ),
        );
    }
    // Pin 1 & 2 in main, 2 & 3 in archive.
    apply_json(&mut session, &seq, &sink, &position_json(1, 100, true));
    assert!(!session.has_two_pinned_chats(ChatList::Main));
    apply_json(&mut session, &seq, &sink, &position_json(2, 90, true));
    assert!(session.has_two_pinned_chats(ChatList::Main));
    assert!(!session.has_two_pinned_chats(ChatList::Archive));
    for id in [2i64, 3] {
        apply_json(
            &mut session,
            &seq,
            &sink,
            &format!(
                r#"{{"@type":"updateChatPosition","chat_id":{id},"position":{{"@type":"chatPosition","list":{{"@type":"chatListArchive"}},"order":"50","is_pinned":true}}}}"#
            ),
        );
    }
    assert!(session.has_two_pinned_chats(ChatList::Archive));

    // Replacing positions via updateChatLastMessage drops main pin for chat 2 and updates folders.
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateChatLastMessage","chat_id":2,"last_message":null,"positions":[{"@type":"chatPosition","list":{"@type":"chatListArchive"},"order":"50","is_pinned":true},{"@type":"chatPosition","list":{"@type":"chatListFolder","chat_folder_id":7},"order":"20","is_pinned":false},{"@type":"chatPosition","list":{"@type":"chatListFolder","chat_folder_id":8},"order":"30","is_pinned":false}]}"#,
    );
    assert!(!session.has_two_pinned_chats(ChatList::Main));
    assert!(session.has_two_pinned_chats(ChatList::Archive));
    let chat2 = session.chats.get(&2).expect("chat 2");
    assert_eq!(chat2.order_in(ChatList::Folder(7)), 20);
    assert_eq!(chat2.order_in(ChatList::Folder(8)), 30);

    // Drop folder 7, keep folder 8, add folder 9; then drop all folders.
    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateChatLastMessage","chat_id":2,"last_message":null,"positions":[{"@type":"chatPosition","list":{"@type":"chatListFolder","chat_folder_id":8},"order":"35","is_pinned":false},{"@type":"chatPosition","list":{"@type":"chatListFolder","chat_folder_id":9},"order":"40","is_pinned":false}]}"#,
    );
    assert!(!session.has_two_pinned_chats(ChatList::Archive));
    let chat2 = session.chats.get(&2).expect("chat 2");
    assert!(!chat2.folder_positions.contains_key(&7));
    assert_eq!(chat2.order_in(ChatList::Folder(8)), 35);
    assert_eq!(chat2.order_in(ChatList::Folder(9)), 40);

    apply_json(
        &mut session,
        &seq,
        &sink,
        r#"{"@type":"updateChatLastMessage","chat_id":2,"last_message":null,"positions":[]}"#,
    );
    assert!(
        session
            .chats
            .get(&2)
            .expect("chat 2")
            .folder_positions
            .is_empty()
    );

    // Direct optimistic pin toggle & rollback (as done by ConnectDriver / RequestRollback)
    // stays exact without any duplicate pin index.
    apply_json(&mut session, &seq, &sink, &position_json(3, 50, false));
    assert!(!session.has_two_pinned_chats(ChatList::Main));
    if let Some(pos) = session
        .chats
        .get_mut(&3)
        .and_then(|chat| chat.position_mut(ChatList::Main))
    {
        pos.is_pinned = true;
    }
    assert!(session.has_two_pinned_chats(ChatList::Main));
    if let Some(pos) = session
        .chats
        .get_mut(&3)
        .and_then(|chat| chat.position_mut(ChatList::Main))
    {
        pos.is_pinned = false;
    }
    assert!(!session.has_two_pinned_chats(ChatList::Main));
}
