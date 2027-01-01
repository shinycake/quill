#![cfg(test)]
#![cfg(feature = "demo-capture")]
//! Each chat list has its own pins (issue 1815): a folder's rows mark, toggle
//! and drag the folder's, never the main list's. Over demos; nothing reaches
//! Telegram.

use crate::ui::app::QuillApp;
use crate::ui::chat_list::pictures::ListForm;
use crate::ui::column_resize::tests::{drag, frames, open};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px};
use quill::ids::ChatId;
use quill::telegram::envelope::ChatList;

const FOLDER: i32 = 1;

fn apply(app: &mut QuillApp, json: &str) {
    let session = app.clients.main_demo_mut().expect("a demo session");
    let envelope = quill::telegram::envelope::parse_envelope(json).expect("an update");
    session.apply(quill::telegram::client::OwnedEnvelope {
        seq: session.last_seq + 1,
        client_id: None,
        envelope,
    });
}

fn position(app: &mut QuillApp, chat: ChatId, list: &str, order: i64, pinned: bool) {
    apply(
        app,
        &format!(
            r#"{{"@type":"updateChatPosition","chat_id":{},"position":{{"@type":"chatPosition","list":{list},"order":"{order}","is_pinned":{pinned}}}}}"#,
            chat.0
        ),
    );
}

const MAIN: &str = r#"{"@type":"chatListMain"}"#;
const IN_FOLDER: &str = r#"{"@type":"chatListFolder","chat_folder_id":1}"#;

/// The window with a folder of two chats. Each chat is pinned in exactly the
/// lists named by `pins`: `(main, folder)` for the first and the second.
fn with_folder(
    cx: &mut TestAppContext,
    pins: [(bool, bool); 2],
) -> (Entity<QuillApp>, VisualTestContext, [ChatId; 2]) {
    let (app, mut vcx) = open(cx, 1100.);
    // A drag only runs in an active window: one that is not ends it.
    vcx.update(|window, _| window.activate_window());
    let chats = app.act(&mut vcx, |app, cx| {
        apply(
            app,
            r#"{"@type":"updateChatFolders","chat_folders":[{"@type":"chatFolderInfo","id":1,"name":{"@type":"chatFolderName","text":{"@type":"formattedText","text":"Work","entities":[]},"animate_custom_emoji":true},"icon":{"@type":"chatFolderIcon","name":"Custom"},"color_id":1,"is_shareable":false,"has_my_invite_links":false}],"main_chat_list_position":0,"are_tags_enabled":false}"#,
        );
        let session = app.main_demo().expect("a demo session");
        let mut ids: Vec<ChatId> = session
            .chats
            .values()
            .filter(|chat| chat.in_main_list())
            .map(|chat| chat.id)
            .collect();
        ids.sort_unstable_by_key(|id| id.0);
        for (n, id) in ids.clone().into_iter().enumerate() {
            let (main, _) = pins.get(n).copied().unwrap_or_default();
            let order = 1_000_000 - n as i64;
            position(app, id, MAIN, order, main);
        }
        let chats = [ids[0], ids[1]];
        for (n, id) in chats.into_iter().enumerate() {
            position(app, id, IN_FOLDER, 500 - n as i64, pins[n].1);
            // A full row draws the unread counter where the pin would be.
            apply(
                app,
                &format!(
                    r#"{{"@type":"updateChatReadInbox","chat_id":{},"last_read_inbox_message_id":0,"unread_count":0}}"#,
                    id.0
                ),
            );
            apply(
                app,
                &format!(
                    r#"{{"@type":"updateChatUnreadMentionCount","chat_id":{},"unread_mention_count":0}}"#,
                    id.0
                ),
            );
            apply(
                app,
                &format!(
                    r#"{{"@type":"updateChatUnreadReactionCount","chat_id":{},"unread_reaction_count":0}}"#,
                    id.0
                ),
            );
        }
        app.notify_chat_list(cx);
        chats
    });
    frames(&mut vcx);
    (app, vcx, chats)
}

fn show(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, folder: Option<i32>) {
    app.act(vcx, |app, cx| app.open_folder_tab(folder, cx));
    frames(vcx);
}

/// The chats of `chats` whose row draws a pin mark.
fn marked(vcx: &mut VisualTestContext, chats: [ChatId; 2]) -> Vec<ChatId> {
    let Some(mark) = vcx.debug_bounds("row-pin-mark") else {
        return Vec::new();
    };
    chats
        .into_iter()
        .filter(|id| {
            vcx.update(|window, _| window.find(("chat-row", id.0 as u64)).bounds())
                .contains(&mark.center())
        })
        .collect()
}

fn pinned(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, list: ChatList) -> Vec<i64> {
    app.peek(vcx, |app, _| {
        app.main_session()
            .map(|session| session.pinned_chat_ids(list))
            .unwrap_or_default()
    })
}

#[gpui_kit::test]
fn each_view_marks_its_own_pins(cx: &mut TestAppContext) {
    // The first chat is pinned in Main only, the second in the folder only.
    let (app, mut vcx, chats) = with_folder(cx, [(true, false), (false, true)]);
    let [in_main, in_folder] = chats;
    assert_eq!(marked(&mut vcx, chats), vec![in_main]);
    show(&app, &mut vcx, Some(FOLDER));
    assert_eq!(marked(&mut vcx, chats), vec![in_folder]);
    show(&app, &mut vcx, None);
    assert_eq!(marked(&mut vcx, chats), vec![in_main]);
}

#[gpui_kit::test]
fn the_pictures_list_marks_the_folder_pin(cx: &mut TestAppContext) {
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-folder-pin-pictures");
    let (app, mut vcx, chats) = with_folder(cx, [(true, false), (false, true)]);
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    drag(&mut vcx, "sidebar-resize-hit", -900.);
    assert_eq!(
        app.peek(&vcx, |app, _| app.frame.list_column.form()),
        ListForm::Pictures
    );
    let [in_main, in_folder] = chats;
    assert_eq!(marked(&mut vcx, chats), vec![in_main]);
    show(&app, &mut vcx, Some(FOLDER));
    assert_eq!(marked(&mut vcx, chats), vec![in_folder]);
}

#[gpui_kit::test]
fn pin_and_unpin_in_a_folder_change_the_folder_pin_only(cx: &mut TestAppContext) {
    let (app, mut vcx, chats) = with_folder(cx, [(true, false), (false, false)]);
    let [first, _] = chats;
    show(&app, &mut vcx, Some(FOLDER));
    let offers_unpin = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.peek(vcx, |app, _| {
            let chat = app.main_session().and_then(|s| s.chats.get(&first.0));
            chat.is_some_and(|chat| app.chat_swipe_facts(chat).pinned)
        })
    };
    assert!(!offers_unpin(&app, &mut vcx), "pinned in Main is not here");
    for pin in [true, false] {
        app.act(&mut vcx, |app, cx| app.toggle_chat_pin(first, cx));
        frames(&mut vcx);
        assert_eq!(offers_unpin(&app, &mut vcx), pin);
        assert_eq!(
            marked(&mut vcx, chats),
            if pin { vec![first] } else { Vec::new() }
        );
        assert_eq!(pinned(&app, &mut vcx, ChatList::Main), vec![first.0]);
    }
}

#[gpui_kit::test]
fn dragging_in_a_folder_reorders_the_folder_pins(cx: &mut TestAppContext) {
    let (app, mut vcx, chats) = with_folder(cx, [(true, true), (true, true)]);
    let [first, second] = chats;
    show(&app, &mut vcx, Some(FOLDER));
    let folder = ChatList::Folder(FOLDER);
    assert_eq!(pinned(&app, &mut vcx, folder), vec![first.0, second.0]);
    let main = pinned(&app, &mut vcx, ChatList::Main);
    let row = |vcx: &mut VisualTestContext, id: ChatId| {
        vcx.update(|window, _| window.find(("chat-row", id.0 as u64)).bounds())
    };
    let height = row(&mut vcx, first).size.height;
    let from = row(&mut vcx, second).center();
    let to = gpui_kit::point(from.x, from.y - height * 0.8);
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for point in [gpui_kit::point(from.x, from.y - px(12.)), to] {
        vcx.simulate_mouse_move(point, MouseButton::Left, Modifiers::default());
        frames(&mut vcx);
    }
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    frames(&mut vcx);
    assert_eq!(pinned(&app, &mut vcx, folder), vec![second.0, first.0]);
    assert_eq!(pinned(&app, &mut vcx, ChatList::Main), main);
}
