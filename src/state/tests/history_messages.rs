//! `HistoryMessages` tells a view which messages changed in place and
//! when the set of messages changed, so one edit costs one row.
use super::{ChatId, HistoryMessages, MessageContent, MessageId, ParsedMessage, history_message};

fn message(id: i64, text: &str) -> super::HistoryMessage {
    history_message(
        ParsedMessage {
            sender: None,
            id: MessageId(id),
            chat_id: ChatId(1),
            date: 0,
            is_outgoing: false,
            is_pinned: false,
            ephemeral: None,
            media_album_id: 0,
            author_signature: None,
            scheduling_state: None,
            send_state: Default::default(),
            content: MessageContent::Text(text.into()),
            files: Vec::new(),
            reply_to: None,
            forward_info: None,
            extras: Default::default(),
            interaction_info: None,
            reply_markup: None,
            self_destruct: None,
            auto_delete: None,
        },
        false,
    )
}

fn three() -> HistoryMessages {
    let mut messages = HistoryMessages::default();
    for id in 1..=3 {
        messages.insert(id, message(id, "m"));
    }
    messages
}

#[test]
fn an_edit_names_only_its_message_and_keeps_the_ids() {
    let mut messages = three();
    let (revision, ids) = (messages.revision(), messages.ids_revision());
    if let Some(edited) = messages.get_mut(&2) {
        edited.content = MessageContent::Text("edited".into());
    }
    assert!(messages.revision() > revision);
    assert_eq!(messages.ids_revision(), ids);
    assert_eq!(messages.changed_since(revision), vec![2]);
    // A new snapshot of a known message is a change in place too.
    let revision = messages.revision();
    messages.insert(3, message(3, "again"));
    assert_eq!(messages.ids_revision(), ids);
    assert_eq!(messages.changed_since(revision), vec![3]);
}

#[test]
fn asking_for_a_missing_message_changes_nothing() {
    let mut messages = three();
    let revision = messages.revision();
    assert!(messages.get_mut(&99).is_none());
    assert_eq!(messages.revision(), revision);
    messages.retain(|_, _| true);
    assert_eq!(messages.revision(), revision);
}

#[test]
fn a_message_coming_or_going_moves_the_ids_revision() {
    let mut messages = three();
    let ids = messages.ids_revision();
    messages.insert(4, message(4, "new"));
    let added = messages.ids_revision();
    assert!(added > ids);
    messages.remove(&1);
    assert!(messages.ids_revision() > added);
    let before = messages.ids_revision();
    messages.retain(|id, _| *id != 2);
    assert!(messages.ids_revision() > before);
    assert_eq!(messages.keys().copied().collect::<Vec<_>>(), vec![3, 4]);
    assert!(
        messages
            .changed_since(0)
            .iter()
            .all(|id| *id == 3 || *id == 4)
    );
}

#[test]
fn changes_name_the_messages_added_and_removed() {
    let mut messages = three();
    let revision = messages.revision();
    messages.insert(4, message(4, "new"));
    messages.remove(&2);
    assert_eq!(
        messages.changes_since(messages.instance(), revision),
        Some(super::HistoryChanges {
            changed: vec![4],
            removed: vec![2],
        })
    );
    // A send that succeeded: the pending id goes, the server id comes.
    let revision = messages.revision();
    messages.remove(&4);
    messages.insert(5, message(5, "new"));
    assert_eq!(
        messages.changes_since(messages.instance(), revision),
        Some(super::HistoryChanges {
            changed: vec![5],
            removed: vec![4],
        })
    );
}

#[test]
fn removals_too_far_back_are_not_listed() {
    let mut messages = HistoryMessages::default();
    for id in 1..=200 {
        messages.insert(id, message(id, "m"));
    }
    let revision = messages.revision();
    for id in 1..=100 {
        messages.remove(&id);
    }
    assert_eq!(
        messages.changes_since(messages.instance(), revision),
        None,
        "100 removals"
    );
    let recent = messages.revision();
    messages.remove(&150);
    assert_eq!(
        messages
            .changes_since(messages.instance(), recent)
            .map(|c| c.removed),
        Some(vec![150])
    );
    let before_clear = messages.revision();
    messages.clear();
    assert_eq!(
        messages.changes_since(messages.instance(), before_clear),
        None,
        "a cleared window"
    );
}

#[test]
fn changes_are_only_known_to_the_instance_that_made_them() {
    let mut old = three();
    let revision = old.revision();
    let mut replaced = HistoryMessages::default();
    replaced.insert(4, message(4, "new"));
    assert_ne!(old.instance(), replaced.instance());
    assert_eq!(
        replaced.changes_since(old.instance(), revision),
        None,
        "a revision of another history"
    );
    old.insert(4, message(4, "new"));
    assert!(old.changes_since(old.instance(), revision).is_some());
}

#[test]
fn the_log_holds_exactly_its_size_in_removals() {
    let mut messages = HistoryMessages::default();
    for id in 1..=200 {
        messages.insert(id, message(id, "m"));
    }
    let revision = messages.revision();
    for id in 1..=64 {
        messages.remove(&id);
    }
    let removed = messages
        .changes_since(messages.instance(), revision)
        .map(|changes| changes.removed.len());
    assert_eq!(removed, Some(64), "64 removals still listed");
    messages.remove(&65);
    assert_eq!(
        messages.changes_since(messages.instance(), revision),
        None,
        "the 65th pushes the first out"
    );
}

/// Which messages a history replies to is collected once per change, so
/// updates of chats it never replies to walk none of its messages.
#[test]
fn replies_follow_inserts_edits_and_removals() {
    use crate::telegram::envelope::{MessageReplyTo, ReplyToMessage};
    let reply = |chat: i64, id: i64| {
        MessageReplyTo::Message(ReplyToMessage {
            chat_id: ChatId(chat),
            message_id: MessageId(id),
            quote_text: None,
            quote_entities: Vec::new(),
            content_preview: None,
            origin: None,
            origin_send_date: 0,
            content: None,
        })
    };
    let mut messages = three();
    assert!(!messages.replies_to(8, 30));
    let mut answer = message(4, "re");
    answer.reply_to = Some(reply(8, 30));
    messages.insert(4, answer);
    assert!(messages.replies_to(8, 30));
    assert!(!messages.replies_to(8, 31));
    if let Some(answer) = messages.get_mut(&4) {
        answer.reply_to = Some(reply(8, 31));
    }
    assert!(messages.replies_to(8, 31));
    assert!(!messages.replies_to(8, 30));
    messages.remove(&4);
    assert!(!messages.replies_to(8, 31));
}

#[test]
fn changed_since_ring_tracks_64_edits_and_falls_back_on_overflow() {
    let mut messages = HistoryMessages::default();
    for id in 1..=120 {
        messages.insert(id, message(id, "m"));
    }
    let rev = messages.revision();
    for id in 1..=64 {
        if let Some(m) = messages.get_mut(&id) {
            m.content = MessageContent::Text("edited".into());
        }
    }
    let exact = messages.try_changed_since(rev);
    assert_eq!(exact, Some((1..=64).collect()));
    assert_eq!(messages.changed_since(rev), (1..=64).collect::<Vec<_>>());
    assert_eq!(
        messages
            .changes_since(messages.instance(), rev)
            .map(|c| c.changed.len()),
        Some(64),
        "64 edits stay inside the changed ring buffer"
    );

    // The 65th edit overflows the ring buffer for `rev`: exact queries return
    // `None` and `changed_since` safely falls back to all loaded ids.
    if let Some(m) = messages.get_mut(&65) {
        m.content = MessageContent::Text("overflow".into());
    }
    assert_eq!(messages.try_changed_since(rev), None);
    assert_eq!(messages.changes_since(messages.instance(), rev), None);
    assert_eq!(messages.changed_since(rev), (1..=120).collect::<Vec<_>>());

    // A revision taken after the overflow still uses the ring in O(k).
    let recent = messages.revision();
    if let Some(m) = messages.get_mut(&10) {
        m.content = MessageContent::Text("recent".into());
    }
    assert_eq!(messages.try_changed_since(recent), Some(vec![10]));
    assert_eq!(messages.changed_since(recent), vec![10]);

    // `values_mut` over > 64 entries marks the ring as overflowed cleanly.
    let before_bulk = messages.revision();
    for m in messages.values_mut() {
        m.is_pinned = true;
    }
    assert_eq!(messages.try_changed_since(before_bulk), None);
    assert_eq!(
        messages.changed_since(before_bulk),
        (1..=120).collect::<Vec<_>>()
    );
}

#[test]
fn replies_to_skips_rebuild_when_edits_leave_reply_to_unchanged() {
    use crate::telegram::envelope::{MessageReplyTo, ReplyToMessage};

    let reply = |chat: i64, id: i64| {
        MessageReplyTo::Message(ReplyToMessage {
            chat_id: ChatId(chat),
            message_id: MessageId(id),
            quote_text: None,
            quote_entities: Vec::new(),
            content_preview: None,
            origin: None,
            origin_send_date: 0,
            content: None,
        })
    };

    let mut messages = HistoryMessages::default();
    for id in 1..=1500 {
        let mut msg = message(id, "m");
        if id % 10 == 0 {
            msg.reply_to = Some(reply(8, id));
        }
        messages.insert(id, msg);
    }
    // Two distinct messages replying to the same target verify ref-counting.
    let mut dup = message(1501, "dup");
    dup.reply_to = Some(reply(8, 500));
    messages.insert(1501, dup);

    assert!(messages.replies_to(8, 10));
    assert!(messages.replies_to(8, 500));
    assert!(!messages.replies_to(8, 999_999));
    assert_eq!(messages.replies_rebuilds(), 1, "initial index build");

    // 500 `get_mut` reaction/pin/text edits without touching `reply_to`.
    for id in 1..=500 {
        if let Some(m) = messages.get_mut(&id) {
            m.is_pinned = !m.is_pinned;
            m.content = MessageContent::Text("reacted".into());
        }
    }
    // 500 snapshot `insert` replacements preserving `reply_to`.
    for id in 501..=1000 {
        let mut msg = message(id, "updated");
        if id % 10 == 0 {
            msg.reply_to = Some(reply(8, id));
        }
        messages.insert(id, msg);
    }
    // Inserting and removing a message without `reply_to`.
    messages.insert(2000, message(2000, "plain"));
    messages.remove(&2000);

    assert!(messages.replies_to(8, 10));
    assert!(messages.replies_to(8, 500));
    assert!(!messages.replies_to(8, 999_999));
    assert_eq!(
        messages.replies_rebuilds(),
        1,
        "edits that keep reply_to unchanged must not rebuild the reply index"
    );

    // 100 `get_mut` edits where 5 actually change `reply_to` (crosses the
    // 64-entry dirty batch threshold without triggering a full rebuild).
    for id in 1..=100 {
        if let Some(m) = messages.get_mut(&id) {
            if id % 20 == 0 {
                m.reply_to = Some(reply(8, id + 10_000));
            } else {
                m.is_pinned = true;
            }
        }
    }
    for id in [20, 40, 60, 80, 100] {
        assert!(!messages.replies_to(8, id), "old target {id} cleared");
        assert!(
            messages.replies_to(8, id + 10_000),
            "new target {} indexed",
            id + 10_000
        );
    }
    assert_eq!(
        messages.replies_rebuilds(),
        1,
        "in-place dirty reconciliation avoids rebuilding 1,500 messages"
    );

    // Ref-counted target `(8, 500)` stays present until both repliers leave.
    messages.remove(&1501);
    assert!(messages.replies_to(8, 500));
    messages.remove(&500);
    assert!(!messages.replies_to(8, 500));

    messages.clear();
    assert!(!messages.replies_to(8, 10));
}
