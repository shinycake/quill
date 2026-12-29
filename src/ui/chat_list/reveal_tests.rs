//! A chat opened by any path is scrolled into view in the chat list, by the
//! least scroll, through real keys and rows; one the list does not show
//! leaves the list where it is (issue 1789). Over demos; nothing reaches
//! Telegram.

use crate::ui::app::{ChatListFilter, QuillApp};
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::chat_list_state::SidebarTab;
use crate::ui::chat_row::ChatListItem;
use crate::ui::keybindings::bind_keys;
use crate::ui::links_state::PendingOpen;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::topic_jump_tests::Forum;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Entity, Pixels, TestAppContext, VisualTestContext, point, px, size,
};
use quill::density::Density;
use quill::diagnostics::{DiagnosticSink, MemorySink};
use quill::folder_icons::FolderTabsView;
use quill::glass::Material;
use quill::ids::{ChatId, MessageId};
use quill::layout_style::LayoutStyle;
use quill::state::DeepLinkAction;
use quill::telegram::client::copy_and_parse;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

const FOLDER: i32 = 7;
/// Stress chats: ids from 10,000, the highest first in the list.
const STRESS: usize = 40;
/// In the middle of the list, far from both ends.
const MIDDLE: ChatId = ChatId(10_020);

fn frames(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    for _ in 0..3 {
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

/// A list of `STRESS` more chats than fit, in a window `width` wide.
fn open(cx: &mut TestAppContext, width: f32) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(width), px(600.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    app.update(&mut vcx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            crate::ui::demo::add_stress_chats(session, STRESS);
        }
        app.notify_sidebar(cx);
        cx.notify();
    });
    // The keys go to the message field, as after any open.
    app.update_in(&mut vcx, |app, window, cx| {
        app.focus_opened_chat(window, cx)
    });
    frames(&mut vcx);
    (app, vcx)
}

fn apply(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, json: &str) {
    app.update(vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("a demo session");
        let sink: Arc<dyn DiagnosticSink> = Arc::new(MemorySink::new());
        let seq = AtomicU64::new(session.last_seq);
        let update = copy_and_parse(json, &seq, &sink).expect("a TDLib update");
        session.apply(update);
        app.notify_sidebar(cx);
        cx.notify();
    });
}

/// Puts `chat` in `list` (a TDLib chat list's JSON) at `order`; 0 takes it out.
fn place(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    chat: ChatId,
    list: &str,
    order: i64,
    pinned: bool,
) {
    let position = format!(
        r#"{{"@type":"updateChatPosition","chat_id":{},"position":{{"@type":"chatPosition","list":{list},"order":"{order}","is_pinned":{pinned}}}}}"#,
        chat.0
    );
    apply(app, vcx, &position);
}

const MAIN: &str = r#"{"@type":"chatListMain"}"#;
const ARCHIVE: &str = r#"{"@type":"chatListArchive"}"#;

fn listed(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Vec<ChatId> {
    app.read_with(vcx, |app, _| {
        app.chat_list
            .items
            .iter()
            .filter_map(|item| match item {
                ChatListItem::Chat { id, .. } => Some(*id),
                _ => None,
            })
            .collect()
    })
}

fn open_chat(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<ChatId> {
    app.read_with(vcx, |app, _| app.session().and_then(|s| s.open_chat_id()))
}

fn top(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Pixels {
    app.read_with(vcx, |app, _| app.chat_list.scroll.offset().y)
}

fn scroll_to(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, y: Pixels) {
    app.update(vcx, |app, cx| {
        app.chat_list.scroll.set_offset(point(px(0.), y));
        app.notify_sidebar(cx);
    });
    frames(vcx);
}

fn scroll_to_end(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Pixels {
    scroll_to(app, vcx, px(-100_000.));
    let end = top(app, vcx);
    assert!(end < px(-600.), "the list scrolls: {end:?}");
    end
}

/// The row of `chat` is drawn whole inside the list.
fn row_shown(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, chat: ChatId) -> bool {
    let list = app.read_with(vcx, |app, _| app.chat_list.scroll.bounds());
    vcx.update(|window, _| {
        // A row far from the view is not drawn at all.
        window
            .try_find(("chat-row", chat.0 as u64))
            .is_some_and(|row| {
                let row = row.bounds();
                row.top() >= list.top() - px(0.5) && row.bottom() <= list.bottom() + px(0.5)
            })
    })
}

#[track_caller]
fn assert_opened(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, chat: ChatId) {
    assert_eq!(open_chat(app, vcx), Some(chat));
    assert!(
        row_shown(app, vcx, chat),
        "{chat:?} is open and its row is out of view, the list at {:?}",
        top(app, vcx)
    );
}

fn press(vcx: &mut VisualTestContext, keys: &str) {
    vcx.simulate_keystrokes(keys);
    frames(vcx);
}

fn select(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, chat: ChatId) {
    app.update_in(vcx, |app, window, cx| {
        app.select_listed_chat(chat, window, cx)
    });
    frames(vcx);
}

fn open_search(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    app.update_in(vcx, |app, window, cx| app.open_search_ui(window, cx));
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.search_is_open()));
    assert!(listed(app, vcx).is_empty(), "the results replace the rows");
}

#[gpui_kit::test]
fn the_first_and_last_chat_keys_scroll_to_the_chat(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    let ids = listed(&app, vcx);
    let (first, last) = (ids[0], ids[ids.len() - 1]);
    press(vcx, "secondary-alt-end");
    assert_opened(&app, vcx, last);
    press(vcx, "secondary-alt-home");
    assert_opened(&app, vcx, first);
    // Scrolled away from by hand, the chat already open comes back too.
    scroll_to_end(&app, vcx);
    assert!(!row_shown(&app, vcx, first));
    press(vcx, "secondary-alt-home");
    assert_opened(&app, vcx, first);
}

#[gpui_kit::test]
fn the_pinned_chat_keys_scroll_to_the_chat(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    let pins: Vec<ChatId> = (0..8).map(|n| ChatId(10_000 + n)).collect();
    for (n, chat) in pins.iter().enumerate() {
        place(&app, vcx, *chat, MAIN, 9_000_000_000 - n as i64, true);
    }
    frames(vcx);
    for (n, chat) in pins.iter().enumerate() {
        scroll_to_end(&app, vcx);
        assert!(!row_shown(&app, vcx, *chat));
        press(vcx, &format!("secondary-{}", n + 1));
        assert_opened(&app, vcx, *chat);
    }
}

#[gpui_kit::test]
fn the_saved_messages_key_scrolls_to_the_chat(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    app.update(vcx, |app, _| {
        let session = app.demo_session.as_mut().expect("a demo session");
        session.my_user_id = Some(MIDDLE.0);
    });
    assert!(!row_shown(&app, vcx, MIDDLE));
    press(vcx, "secondary-0");
    assert_opened(&app, vcx, MIDDLE);
}

/// The least scroll: a row in view moves nothing, one below comes in at the
/// bottom edge and one above at the top edge.
#[gpui_kit::test]
fn an_open_scrolls_no_further_than_it_must(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    let edges = |vcx: &mut VisualTestContext| {
        let list = app.read_with(vcx, |app, _| app.chat_list.scroll.bounds());
        let row = vcx.update(|window, _| window.find(("chat-row", MIDDLE.0 as u64)).bounds());
        (
            f32::from(row.top() - list.top()),
            f32::from(list.bottom() - row.bottom()),
        )
    };
    select(&app, vcx, MIDDLE);
    assert_opened(&app, vcx, MIDDLE);
    let (_, below) = edges(vcx);
    assert!(below.abs() < 1., "at the bottom edge: {below}");

    let stays = top(&app, vcx);
    select(&app, vcx, ChatId(MIDDLE.0 + 1));
    assert_eq!(top(&app, vcx), stays, "the row above it was in view");

    scroll_to_end(&app, vcx);
    select(&app, vcx, MIDDLE);
    assert_opened(&app, vcx, MIDDLE);
    let (above, _) = edges(vcx);
    assert!(above.abs() < 1., "at the top edge: {above}");
}

#[gpui_kit::test]
fn a_chat_or_message_opened_from_search_is_scrolled_to(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    scroll_to_end(&app, vcx);
    open_search(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.select_search_chat(MIDDLE, window, cx)
    });
    frames(vcx);
    assert!(!app.read_with(vcx, |app, _| app.search_is_open()));
    assert_opened(&app, vcx, MIDDLE);

    scroll_to(&app, vcx, px(0.));
    open_search(&app, vcx);
    let other = ChatId(10_010);
    app.update_in(vcx, |app, window, cx| {
        app.select_search_message(other, MessageId(1), window, cx)
    });
    frames(vcx);
    assert_opened(&app, vcx, other);
}

/// Contacts and Calls stay up after they open a chat: the list scrolls to it
/// when its rows come back, even with the old top row noted and the rows
/// drawn at another height since.
#[gpui_kit::test]
fn a_chat_opened_over_contacts_or_calls_waits_for_the_rows(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-reveal-tabs");
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    for (tab, density) in [
        (SidebarTab::Contacts, Density::Compact),
        (SidebarTab::Calls, Density::Standard),
    ] {
        scroll_to_end(&app, vcx);
        app.update(vcx, |app, cx| {
            app.chat_list.show_tab(tab);
            assert!(app.chat_list.left_top.is_some(), "the top row is noted");
            cx.notify();
        });
        frames(vcx);
        select(&app, vcx, MIDDLE);
        assert!(listed(&app, vcx).is_empty(), "{tab:?} stays up");
        app.update(vcx, |app, cx| {
            app.set_appearance(cx, |appearance| appearance.density = density);
            app.chat_list.show_tab(SidebarTab::Chats);
            cx.notify();
        });
        frames(vcx);
        assert_opened(&app, vcx, MIDDLE);
    }
}

/// The rows change height in the frame the chat opens in: the noted top row
/// goes back first, and the opened chat is still in view.
#[gpui_kit::test]
fn an_open_wins_over_the_kept_top_row(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-reveal-keep-top");
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    scroll_to_end(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.set_appearance(cx, |appearance| appearance.density = Density::Compact);
        assert!(app.chat_list.keep_top.is_some(), "the top row is noted");
        app.select_listed_chat(MIDDLE, window, cx);
    });
    frames(vcx);
    assert_opened(&app, vcx, MIDDLE);
}

#[gpui_kit::test]
fn a_chat_the_list_does_not_show_leaves_it_where_it_is(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    let archived = ChatId(10_005);
    place(&app, vcx, archived, MAIN, 0, false);
    place(&app, vcx, archived, ARCHIVE, 50, false);
    // The folder holds every other chat, so it scrolls too.
    let in_folder = format!(r#"{{"@type":"chatListFolder","chat_folder_id":{FOLDER}}}"#);
    for n in 0..STRESS as i64 {
        let chat = ChatId(10_000 + n);
        if chat != MIDDLE {
            place(&app, vcx, chat, &in_folder, 1_000 + n, false);
        }
    }
    frames(vcx);
    let waiting = |vcx: &mut VisualTestContext| app.read_with(vcx, |app, _| app.chat_list.reveal);
    let view = |vcx: &mut VisualTestContext, filter, folder| {
        app.update(vcx, |app, cx| {
            app.set_chat_list_view(filter, folder);
            app.notify_sidebar(cx);
            cx.notify();
        });
        frames(vcx);
    };

    // Archived, over the main list.
    scroll_to(&app, vcx, px(-500.));
    select(&app, vcx, archived);
    assert_eq!(open_chat(&app, vcx), Some(archived));
    assert_eq!(top(&app, vcx), px(-500.));
    assert_eq!(waiting(vcx), None, "nothing waits for a later view");

    // Not in the folder shown, from its rows and from the search over them.
    view(vcx, ChatListFilter::All, Some(FOLDER));
    assert!(!listed(&app, vcx).contains(&MIDDLE));
    scroll_to(&app, vcx, px(-300.));
    select(&app, vcx, MIDDLE);
    assert_eq!(top(&app, vcx), px(-300.));
    open_search(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.select_search_chat(MIDDLE, window, cx)
    });
    frames(vcx);
    assert_eq!(open_chat(&app, vcx), Some(MIDDLE));
    assert_eq!(top(&app, vcx), px(-300.));
    assert_eq!(waiting(vcx), None, "nothing waits for a later view");

    // The main list, which has the chat, does not jump to it afterwards.
    scroll_to(&app, vcx, px(0.));
    view(vcx, ChatListFilter::All, None);
    assert!(listed(&app, vcx).contains(&MIDDLE));
    assert_eq!(top(&app, vcx), px(0.));
}

/// A chat an answer opened in the driver (a contact with no listed chat,
/// Saved Messages before it loads) went through no open of the view's own.
#[gpui_kit::test]
fn a_chat_opened_by_an_answer_is_scrolled_to(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    app.update(vcx, |app, cx| {
        let session = app.demo_session.as_mut().expect("a demo session");
        session.open_chat(MIDDLE);
        app.notify_sidebar(cx);
        cx.notify();
    });
    frames(vcx);
    assert_opened(&app, vcx, MIDDLE);
}

/// A story's link to a message opens its chat past `select_chat_request`.
#[gpui_kit::test]
fn a_chat_opened_from_a_story_is_scrolled_to(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    assert!(!row_shown(&app, vcx, MIDDLE));
    app.update(vcx, |app, cx| {
        app.story_area_open_message(MIDDLE, MessageId(1), cx);
    });
    frames(vcx);
    assert_opened(&app, vcx, MIDDLE);
}

/// A link opens its chat in the signed-in app only: over a stub of TDLib.
#[gpui_kit::test]
fn a_chat_opened_by_a_link_is_scrolled_to(cx: &mut TestAppContext) {
    let mut live = Forum::new(cx);
    for n in 0..STRESS as i64 {
        let id = 10_000 + n;
        live.take(
            json!({"@type": "updateNewChat", "chat": {"@type": "chat", "id": id,
            "title": format!("Chat {n}"), "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": id},
            "positions": [{"@type": "chatPosition", "list": {"@type": "chatListMain"},
                "order": (100 + n).to_string(), "is_pinned": false}]}}),
        );
    }
    live.serve();
    let far = ChatId(10_005);
    let app = live.app.clone();
    frames(&mut live.vcx);
    assert!(listed(&app, &mut live.vcx).contains(&far));
    assert!(!row_shown(&app, &mut live.vcx, far));
    live.update(|app, window, cx| {
        let open = PendingOpen {
            chat_id: far,
            action: DeepLinkAction::OpenUsername {
                domain: "someone".into(),
                start_param: None,
                post: None,
                story_id: None,
            },
            from_agent: false,
            flow: None,
        };
        app.open_deep_link_chat(open, window, cx);
    });
    frames(&mut live.vcx);
    assert_opened(&app, &mut live.vcx, far);
}

/// One column: the list is off screen under the chat, and shows the chat's
/// row when it comes back.
#[gpui_kit::test]
fn one_column_shows_the_row_on_the_way_back(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 420.);
    let vcx = &mut vcx;
    app.update_in(vcx, |app, window, cx| app.back_to_chat_list(window, cx));
    frames(vcx);
    open_search(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.select_search_chat(MIDDLE, window, cx)
    });
    frames(vcx);
    assert_eq!(open_chat(&app, vcx), Some(MIDDLE));
    app.update_in(vcx, |app, window, cx| app.back_to_chat_list(window, cx));
    frames(vcx);
    assert!(row_shown(&app, vcx, MIDDLE));
}

/// Every look puts the row inside the list, clear of its header.
#[gpui_kit::test]
fn every_look_scrolls_to_the_chat(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-reveal-looks");
    let (app, mut vcx) = open(cx, 1400.);
    let vcx = &mut vcx;
    let folders = format!(
        r#"{{"@type":"updateChatFolders","chat_folders":[{{"@type":"chatFolderInfo","id":{FOLDER},"name":{{"@type":"chatFolderName","text":{{"@type":"formattedText","text":"Work","entities":[]}}}},"icon":{{"@type":"chatFolderIcon","name":"Work"}}}}],"main_chat_list_position":0}}"#
    );
    apply(&app, vcx, &folders);
    for layout in [LayoutStyle::Classic, LayoutStyle::Floating] {
        for material in [Material::Solid, Material::Glass] {
            for density in [Density::Standard, Density::Compact] {
                for tabs in [FolderTabsView::Top, FolderTabsView::Left] {
                    app.update(vcx, |app, cx| {
                        app.set_appearance(cx, |a| {
                            a.layout = layout;
                            a.material = material;
                            a.density = density;
                            a.folder_tabs_view = tabs;
                        });
                    });
                    frames(vcx);
                    scroll_to(&app, vcx, px(0.));
                    select(&app, vcx, MIDDLE);
                    assert_opened(&app, vcx, MIDDLE);
                    scroll_to_end(&app, vcx);
                    press(vcx, "secondary-alt-home");
                    let first = listed(&app, vcx)[0];
                    assert_opened(&app, vcx, first);
                }
            }
        }
    }
}
