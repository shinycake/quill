//! The buttons beside the hovered bubble, measured in the drawn window: big
//! enough to hit, whole and in sight, clear of the scrollbar, and held while
//! the pointer is on them. Over the demo; nothing reaches Telegram.

use super::scrollbar_room;
use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::history::demo_chat::{A, frames, select};
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Bounds, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point,
    px, size,
};
use quill::density::Density;
use quill::folder_icons::FolderTabsView;
use quill::glass::Material;
use quill::ids::{ChatId, MessageId};
use quill::layout_style::LayoutStyle;
use quill::settings::{AppearancePrefs, ThemeChoice};
use std::time::Duration;

const CHANNEL: ChatId = ChatId(13);
/// `ready-post-summary`: a long post with a summary, so with every button.
const POST: i64 = 260;
const LONG: &str = "Enough words to fill the widest bubble there is and go on to a second line, \
    then a third one, whatever the width of the chat they are read in is, so that it wraps";

const SHORT_THEIRS: i64 = 3_001;
const SHORT_OURS: i64 = 3_002;
const LONG_THEIRS: i64 = 3_003;
const LONG_OURS: i64 = 3_004;
const LINE_THEIRS: i64 = 3_005;
const LINE_OURS: i64 = 3_006;
const CODE_THEIRS: i64 = 3_007;
const CODE_OURS: i64 = 3_008;
const RTL_THEIRS: i64 = 3_009;
const LAST_OURS: i64 = 3_010;
const ALL: [i64; 10] = [
    SHORT_THEIRS,
    SHORT_OURS,
    LONG_THEIRS,
    LONG_OURS,
    LINE_THEIRS,
    LINE_OURS,
    CODE_THEIRS,
    CODE_OURS,
    RTL_THEIRS,
    LAST_OURS,
];

fn open(cx: &mut TestAppContext, width: f32) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named("ready-post-summary");
    let handle = cx.open_window(size(px(width), px(1100.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    let code = format!("let line = \\\"{}\\\";", "wide ".repeat(16));
    app.update(&mut vcx, |app, cx| {
        for id in ALL {
            let (ours, text) = match id {
                SHORT_THEIRS => (false, "ok"),
                SHORT_OURS | LAST_OURS => (true, "ok"),
                LONG_THEIRS => (false, LONG),
                LONG_OURS => (true, LONG),
                // About one full line in a chat of 380.
                LINE_THEIRS => (false, "Just about one line, no more"),
                LINE_OURS => (true, "Just about one line, no more"),
                CODE_THEIRS => (false, code.as_str()),
                CODE_OURS => (true, code.as_str()),
                _ => (false, "שלום לכולם"),
            };
            let entities = match id {
                CODE_THEIRS | CODE_OURS => format!(
                    r#"[{{"@type":"textEntity","offset":0,"length":{},"type":{{"@type":"textEntityTypePre"}}}}]"#,
                    text.replace("\\\"", "\"").len()
                ),
                _ => "[]".to_string(),
            };
            say(app, id, ours, text, &entities);
        }
        cx.notify();
    });
    frames(&mut vcx);
    (app, vcx)
}

fn say(app: &mut QuillApp, id: i64, ours: bool, text: &str, entities: &str) {
    let json = format!(
        r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":11,"is_outgoing":{ours},"date":1790700000,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"{text}","entities":{entities}}}}}}}}}"#
    );
    let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
    let session = app.demo_session.as_mut().expect("a session");
    let seq = std::sync::atomic::AtomicU64::new(session.last_seq);
    let owned = quill::telegram::client::copy_and_parse(&json, &seq, &sink);
    session.apply(owned.expect("the update is read"));
}

/// A pointer comes to `at` in more than one move: the reaction button may
/// show up under it on the way.
fn point_at(vcx: &mut VisualTestContext, at: Point<Pixels>) {
    for by in [1., 0.] {
        vcx.simulate_mouse_move(at + point(px(by), px(0.)), None, Modifiers::default());
        frames(vcx);
    }
}

/// The buttons a reader sees beside message `id`.
fn buttons(vcx: &mut VisualTestContext, id: i64) -> Vec<Bounds<Pixels>> {
    vcx.update(|window, _| {
        ["summary", "fast-share", "reply", "actions"]
            .iter()
            .filter_map(|name| window.try_find(format!("message-{name}-{id}")))
            .map(|found| found.bounds())
            .collect()
    })
}

/// The rows of the messages in sight, first to last: id, and a point on it.
fn rows(app: &Entity<QuillApp>, vcx: &VisualTestContext) -> Vec<(i64, Point<Pixels>)> {
    app.read_with(vcx, |app, _| {
        let view = app.history.viewport.get().expect("a history").readable;
        // The space under a message belongs to no row.
        let gap = app.shape().message_gap;
        let rows = app.history.hit_rows.borrow();
        rows.iter()
            .filter_map(|(ix, bounds)| {
                let row = app.history.rows.get(*ix)?;
                let first = row.first_message()?;
                if crate::ui::service_row::is_service_row(&first.content) {
                    return None;
                }
                let seen = bounds.intersect(&view);
                // A date over the row is part of it, and one floats in the
                // middle of the history's top: not at the row's lower left.
                let at = point(seen.left() + px(20.), seen.bottom() - px(gap + 8.));
                (seen.size.height > px(gap + 20.)).then_some((first.id.0, at))
            })
            .collect()
    })
}

/// Point at every row in sight and check its buttons; how many were seen.
fn check_rows(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, look: &str) -> usize {
    let mut seen = 0;
    for (id, at) in rows(app, vcx) {
        point_at(vcx, at);
        let all = buttons(vcx, id);
        assert!(!all.is_empty(), "{look}: {id} has none at {at:?}");
        let (view, room) = vcx.update(|_, cx| {
            let view = app.read(cx).history.viewport.get().expect("a history");
            (view, scrollbar_room(cx))
        });
        for (ix, button) in all.iter().enumerate() {
            let here = format!("{look}: {id}, {ix} of {all:?} in {view:?}");
            assert!(button.size.width >= px(28.), "{here}");
            assert!(button.size.height >= px(28.), "{here}");
            assert!(button.left() >= view.readable.left(), "{here}");
            assert!(button.right() <= view.readable.right(), "{here}");
            assert!(button.right() <= view.full.right() - room, "{here}");
            assert!(button.top() >= view.readable.top(), "{here}");
            assert!(button.bottom() <= view.readable.bottom(), "{here}");
            for other in all.iter().skip(ix + 1) {
                assert!(!button.intersects(other), "{here}");
            }
        }
        // The pointer goes to the outer ones and finds them there still.
        for button in all.iter().take(1).chain(all.last()) {
            point_at(vcx, button.center());
            assert_eq!(buttons(vcx, id), all, "{look}: {id} at {button:?}");
        }
        seen += all.len();
    }
    seen
}

fn set(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    change: impl FnOnce(&mut AppearancePrefs),
) {
    app.update(vcx, |app, cx| app.set_appearance(cx, change));
    frames(vcx);
    app.update(vcx, |_, cx| cx.notify());
    frames(vcx);
}

/// Each chat in one look, both bubbles and plain rows.
fn check_look(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, look: &str) {
    for bubbles in [true, false] {
        set(app, vcx, |prefs| prefs.bubbles = bubbles);
        for chat in [A, CHANNEL] {
            select(app, vcx, chat);
            // Floating crosses from chat to chat, and the page takes no
            // pointer until that is over.
            vcx.executor().advance_clock(Duration::from_secs(1));
            frames(vcx);
            let look = format!("{look}, bubbles {bubbles}, chat {}", chat.0);
            assert!(check_rows(app, vcx, &look) > 2, "{look}: rows in sight");
        }
    }
}

/// Every look of a window `width` wide in `layout`.
fn check_window(cx: &mut TestAppContext, layout: LayoutStyle, width: f32, folders: FolderTabsView) {
    let _prefs = own_appearance_prefs(&format!("quill-corner-{layout:?}-{width}"));
    let (app, mut vcx) = open(cx, width);
    let vcx = &mut vcx;
    for (density, material, theme) in [
        (Density::Standard, Material::Solid, ThemeChoice::Light),
        (Density::Compact, Material::Glass, ThemeChoice::Dark),
    ] {
        set(&app, vcx, |prefs| {
            prefs.layout = layout;
            prefs.density = density;
            prefs.material = material;
            prefs.theme = theme;
            prefs.folder_tabs_view = folders;
        });
        let look = format!("{width}, {layout:?}, {density:?}, {material:?}, {theme:?}");
        check_look(&app, vcx, &look);
    }
}

/// A window this narrow draws Classic whatever is chosen.
#[gpui_kit::test]
fn the_buttons_fit_a_narrow_chat(cx: &mut TestAppContext) {
    check_window(cx, LayoutStyle::Classic, 380., FolderTabsView::Top);
}

#[gpui_kit::test]
fn the_buttons_fit_a_medium_classic_window(cx: &mut TestAppContext) {
    check_window(cx, LayoutStyle::Classic, 760., FolderTabsView::Left);
}

#[gpui_kit::test]
fn the_buttons_fit_a_medium_floating_window(cx: &mut TestAppContext) {
    check_window(cx, LayoutStyle::Floating, 760., FolderTabsView::Top);
}

#[gpui_kit::test]
fn the_buttons_fit_a_wide_classic_window(cx: &mut TestAppContext) {
    check_window(cx, LayoutStyle::Classic, 1500., FolderTabsView::Top);
}

#[gpui_kit::test]
fn the_buttons_fit_a_wide_floating_window(cx: &mut TestAppContext) {
    check_window(cx, LayoutStyle::Floating, 1500., FolderTabsView::Left);
}

#[gpui_kit::test]
fn a_long_post_has_its_buttons_in_one_column(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-corner-post");
    let (app, mut vcx) = open(cx, 1100.);
    let vcx = &mut vcx;
    select(&app, vcx, CHANNEL);
    let post = app.read_with(vcx, |app, _| {
        app.history.painted_row_center(MessageId(POST))
    });
    point_at(vcx, post);
    let all = buttons(vcx, POST);
    assert_eq!(all.len(), 4, "summary, share, reply and more: {all:?}");
    for (upper, lower) in all.iter().zip(all.iter().skip(1)) {
        assert_eq!(upper.left(), lower.left(), "{all:?}");
        assert!(upper.bottom() < lower.top(), "{all:?}");
    }
}

/// In a narrow chat a line about as wide as it gets has no room for its
/// buttons side by side: the first lies over the row above, and a click
/// there is still the button's, for the message it belongs to.
#[gpui_kit::test]
fn a_button_over_the_row_above_is_its_own_message_s(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-corner-over");
    let (app, mut vcx) = open(cx, 380.);
    let vcx = &mut vcx;
    select(&app, vcx, A);
    // One of these is that wide, whatever the font's widths.
    app.update(vcx, |app, cx| {
        for words in 10..26 {
            let text = "in ".repeat(words as usize);
            say(app, 3_100 + words, false, text.trim_end(), "[]");
        }
        cx.notify();
    });
    frames(vcx);
    let mut found = None;
    for (id, at) in rows(&app, vcx) {
        point_at(vcx, at);
        let row = app.read_with(vcx, |app, _| app.history.painted_row_center(MessageId(id)));
        let all = buttons(vcx, id);
        let column = all.first().copied().filter(|_| all.len() == 2);
        if let Some(reply) = column.filter(|reply| reply.top() < row.y - px(32.)) {
            found = Some((id, reply));
            break;
        }
    }
    let (id, reply) = found.expect("a line with its buttons over the row above");
    let at = point(reply.center().x, reply.top() + px(3.));
    point_at(vcx, at);
    vcx.simulate_click(at, Modifiers::default());
    frames(vcx);
    app.read_with(vcx, |app, _| {
        let reply = app.chat_ui.reply().expect("a reply started");
        assert_eq!(reply.message_id, MessageId(id));
    });
}
