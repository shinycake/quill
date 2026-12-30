//! A folder keeps its own pins, apart from the main list's (issue 1815).
use super::common::*;
use super::*;
use crate::telegram::envelope::ChatList;

fn position(list: ChatList, order: i64, is_pinned: bool) -> ChatPositionUpdate {
    ChatPositionUpdate {
        chat_id: ChatId(5),
        list,
        order,
        is_pinned,
        promotion: None,
    }
}

#[test]
fn a_folder_position_carries_its_own_pin() {
    let (mut session, _sink) = session();
    let folder = ChatList::Folder(3);
    session.apply_position_fields(position(ChatList::Main, 10, false));
    session.apply_position_fields(position(folder, 20, true));
    let pinned = |session: &Session, list| {
        session
            .chats
            .get(&5)
            .is_some_and(|chat| chat.is_pinned_in(list))
    };
    assert!(pinned(&session, folder));
    assert!(!pinned(&session, ChatList::Main));
    assert!(!pinned(&session, ChatList::Folder(4)));
    assert_eq!(session.pinned_chat_ids(folder), vec![5]);
    assert!(session.pinned_chat_ids(ChatList::Main).is_empty());

    // Unpinned at the same order, then pinned in Main only.
    session.apply_position_fields(position(folder, 20, false));
    session.apply_position_fields(position(ChatList::Main, 10, true));
    assert!(!pinned(&session, folder));
    assert!(pinned(&session, ChatList::Main));

    // Order 0 takes the chat, and its pin, out of the folder.
    session.apply_position_fields(position(folder, 20, true));
    session.apply_position_fields(position(folder, 0, false));
    assert!(!pinned(&session, folder));

    // A full set of positions drops the folders it leaves out.
    session.apply_position_fields(position(folder, 20, true));
    session.replace_main_list_from_positions(ChatId(5), &[position(ChatList::Main, 10, true)]);
    assert!(!pinned(&session, folder));
    session.replace_main_list_from_positions(ChatId(5), &[position(folder, 30, true)]);
    assert!(pinned(&session, folder));
    assert!(!pinned(&session, ChatList::Main));
}
