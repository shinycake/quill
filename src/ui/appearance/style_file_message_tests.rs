//! What a style file sets in messages and in the message menu, measured in
//! the drawn window: places, sizes, corners and tails, on both bases and in
//! Compact.

use super::tests::{Named, bounds, come_back, follow, frames, open_demo};
use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::chat_theme::{accent_strong, bg_bubble_incoming};
use crate::ui::menu_states::MessageMenuState;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Bounds, Entity, Hsla, Pixels, Quad, TestAppContext, VisualTestContext, point, px};
use quill::density::Density;
use quill::ids::{ChatId, MessageId};
use quill::style::{BubbleTail, SmallCorners};

/// The two sides of the chat: three messages of a run each, the last of the
/// second an answer to a message.
const THEIRS: [u64; 3] = [1001, 1002, 1003];
const OURS: [u64; 3] = [1004, 1005, 1006];

/// The messages example of docs/style-files.md, on `base`.
fn example(base: &str) -> String {
    let page = include_str!("../../../docs/style-files.md").replace("\r\n", "\n");
    let example = page
        .split("```text\n")
        .filter_map(|block| block.split("```").next())
        .find(|block| block.contains("bubble.tail: last_in_run"))
        .expect("the page has the example");
    example
        .replace("format: 1;\n", "")
        .replace("base: classic;", &format!("base: {base};"))
}

fn say(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, id: u64, ours: bool, text: &str) {
    let reply = if id == OURS[2] {
        r#","reply_to":{"@type":"messageReplyToMessage","chat_id":11,"message_id":101,"checklist_task_id":0,"poll_option_id":""}"#
    } else {
        ""
    };
    let json = format!(
        r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":11,"is_outgoing":{ours},"date":1790700000,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"{text}","entities":[]}}}}{reply}}}}}"#
    );
    app.update(vcx, |app, cx| {
        apply(app, &json);
        cx.notify();
    });
}

fn apply(app: &mut QuillApp, json: &str) {
    let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
    let session = app.demo_session.as_mut().expect("a session");
    let seq = std::sync::atomic::AtomicU64::new(session.last_seq);
    let owned =
        quill::telegram::client::copy_and_parse(json, &seq, &sink).expect("the update is read");
    session.apply(owned);
}

fn open(cx: &mut TestAppContext, height: f32) -> (Entity<QuillApp>, VisualTestContext) {
    let (app, mut vcx) = open_demo(cx, "ready-reactions", height);
    app.update(&mut vcx, |app, cx| {
        app.close_message_menu();
        cx.notify();
    });
    for id in THEIRS {
        say(&app, &mut vcx, id, false, "One line of theirs");
    }
    for id in OURS {
        say(&app, &mut vcx, id, true, "One line of ours");
    }
    frames(&mut vcx);
    app.update(&mut vcx, |app, cx| {
        app.history
            .scroller
            .update(cx, |state, cx| state.scroll_to_end(cx));
    });
    frames(&mut vcx);
    (app, vcx)
}

/// The filled quad of a message's bubble, with its place in the window.
fn bubble(vcx: &mut VisualTestContext, id: u64) -> (Bounds<Pixels>, Quad) {
    let row = bounds(vcx, ("row", id));
    let fill = Hsla::from(if OURS.contains(&id) {
        accent_strong()
    } else {
        bg_bubble_incoming()
    });
    vcx.update(|window, _| {
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        let quad = quads
            .into_iter()
            .filter(|quad| {
                quad.background.as_solid() == Some(fill)
                    && row.scale(scale).contains(&quad.bounds.center())
            })
            .max_by(|a, b| {
                let width = |quad: &Quad| quad.bounds.size.width.as_f32();
                width(a).total_cmp(&width(b))
            })
            .expect("the bubble is drawn");
        let at = quad.bounds.map(|side| px(side.as_f32() / scale));
        (at, quad)
    })
}

/// A bubble's corners: top left, top right, bottom right, bottom left.
fn corners(vcx: &mut VisualTestContext, id: u64) -> [f32; 4] {
    let scale = vcx.update(|window, _| window.scale_factor());
    let radii = bubble(vcx, id).1.corner_radii;
    [
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
    ]
    .map(|corner| corner.as_f32() / scale)
}

fn tail(vcx: &mut VisualTestContext, id: u64) -> Option<Bounds<Pixels>> {
    vcx.update(|window, _| {
        window
            .try_find(("bubble-tail", id))
            .map(|tail| tail.bounds())
    })
}

/// Something of one message, by its name in the row.
fn part(vcx: &mut VisualTestContext, id: u64, name: &'static str) -> Bounds<Pixels> {
    vcx.update(|window, _| window.within(("row", id)).find(name).bounds())
}

fn close(a: impl Into<f32>, b: f32) {
    let a = a.into();
    assert!((a - b).abs() <= 0.51, "{a} is not {b}");
}

fn set(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, density: Density, font: u8) {
    app.update(vcx, |app, cx| {
        app.set_appearance(cx, |appearance| {
            appearance.density = density;
            appearance.font_size_px = font;
        });
    });
    frames(vcx);
}

fn show_menu(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) {
    vcx.update(|window, cx| {
        app.update(cx, |app, cx| {
            let menu = MessageMenuState {
                chat_id: ChatId(11),
                message_id: MessageId(OURS[1] as i64),
                position: point(px(500.), px(200.)),
            };
            app.open_message_menu(menu, window, cx);
        });
    });
    frames(vcx);
}

#[gpui_kit::test]
fn the_example_s_messages_are_drawn_on_both_bases(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-message-example");
    let file = Named::new("message-example");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    for base in ["classic", "floating"] {
        file.write(&example(base));
        follow(&app, vcx, &file);
        let at = |vcx: &mut VisualTestContext, id: u64| bubble(vcx, id).0;
        // A line of 18 between 8 above and 8 below.
        close(at(vcx, THEIRS[0]).size.height, 34.);
        close(at(vcx, OURS[0]).size.height, 34.);
        // 2 inside a run, 8 between two.
        close(at(vcx, THEIRS[1]).top() - at(vcx, THEIRS[0]).bottom(), 2.);
        close(at(vcx, OURS[1]).top() - at(vcx, OURS[0]).bottom(), 2.);
        close(at(vcx, OURS[0]).top() - at(vcx, THEIRS[2]).bottom(), 8.);
        // 16 to the edge on both sides.
        let history = bounds(vcx, ("row", THEIRS[0]));
        close(at(vcx, THEIRS[0]).left() - history.left(), 0.);
        close(history.right() - at(vcx, OURS[0]).right(), 0.);
        app.read_with(vcx, |app, _| {
            assert_eq!(app.shape().message_side_margin, 16.);
        });

        // Small only where two bubbles join, and none under the tail.
        let (big, small) = (16., 6.);
        assert_eq!(corners(vcx, THEIRS[0]), [big, big, big, small], "{base}");
        assert_eq!(corners(vcx, THEIRS[1]), [small, big, big, small]);
        assert_eq!(corners(vcx, THEIRS[2]), [small, big, big, 0.]);
        assert_eq!(corners(vcx, OURS[0]), [big, big, small, big]);
        assert_eq!(corners(vcx, OURS[1]), [big, small, small, big]);
        assert_eq!(corners(vcx, OURS[2]), [big, small, 0., big]);

        // One tail for a run, outside the bubble and level with its foot.
        for id in [THEIRS[0], THEIRS[1], OURS[0], OURS[1]] {
            assert_eq!(tail(vcx, id), None);
        }
        for (id, ours) in [(THEIRS[2], false), (OURS[2], true)] {
            let tail = tail(vcx, id).expect("the last bubble has a tail");
            let bubble = at(vcx, id);
            close(tail.size.width, 6.);
            close(tail.size.height, 10.);
            close(tail.bottom(), bubble.bottom().into());
            if ours {
                close(tail.left(), bubble.right().into());
            } else {
                close(tail.right(), bubble.left().into());
            }
        }

        // The time stands on the text's line, 11 from the edge.
        let time = part(vcx, OURS[0], "time-place");
        let bubble = at(vcx, OURS[0]);
        close(bubble.right() - time.right(), 11.);
        assert!(time.bottom() <= bubble.bottom() && time.top() >= bubble.top());

        // The strip of the reply: its text between 2 and 2.
        let strip = bounds(vcx, ("reply-quote", OURS[2]));
        assert!(strip.left() >= at(vcx, OURS[2]).left() + px(10.5));
    }
}

#[gpui_kit::test]
fn the_example_s_menu_is_drawn_on_both_bases(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-menu-example");
    let file = Named::new("menu-example");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    for base in ["classic", "floating"] {
        file.write(&example(base));
        follow(&app, vcx, &file);
        show_menu(&app, vcx);
        let panel = bounds(vcx, "message-menu-panel");
        let first = bounds(vcx, "menu-reply");
        let copy = bounds(vcx, "menu-copy");
        for row in [first, copy] {
            assert_eq!(row.size.height, px(33.), "{base}");
            // From edge to edge, inside the menu's line.
            close(row.left() - panel.left(), 1.);
            close(panel.right() - row.right(), 1.);
        }
        app.read_with(vcx, |app, _| {
            let menu = app.menu_look().sizes;
            assert_eq!((menu.row_side(), menu.text), (15., 13.));
            assert_eq!(menu.row_side() + 16. + menu.row_gap(), 54.);
        });
        app.update(vcx, |app, cx| {
            app.close_message_menu();
            cx.notify();
        });
        frames(vcx);
    }
}

#[gpui_kit::test]
fn every_choice_of_a_bubble_goes_both_ways_on_both_bases(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-message-choices");
    let file = Named::new("message-choices");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    for base in ["classic", "floating"] {
        for (with_tail, joined) in [(true, false), (false, true), (true, true), (false, false)] {
            let choice = if joined {
                "where_joined"
            } else {
                "always_below"
            };
            let last = if with_tail { "last_in_run" } else { "none" };
            file.write(&format!(
                "base: {base}; bubble.corner: 14; bubble.small_corner: 4;
                bubble.small_corner.where: {choice}; bubble.tail: {last};"
            ));
            follow(&app, vcx, &file);
            for id in [THEIRS[2], OURS[2]] {
                assert_eq!(tail(vcx, id).is_some(), with_tail, "{base} {id}");
            }
            let below = match (with_tail, joined) {
                (true, _) => 0.,
                (false, true) => 14.,
                (false, false) => 4.,
            };
            assert_eq!(corners(vcx, THEIRS[2]), [4., 14., 14., below]);
            assert_eq!(corners(vcx, OURS[2]), [14., 4., below, 14.]);
            // Inside the run the lower corner is small either way.
            assert_eq!(corners(vcx, THEIRS[1]), [4., 14., 14., 4.]);
        }
        file.write(&format!("base: {base};"));
        follow(&app, vcx, &file);
        app.read_with(vcx, |app, _| {
            let shape = app.shape();
            assert_eq!(shape.bubble_tail, BubbleTail::None);
            assert_eq!(shape.bubble_small_corners, SmallCorners::AlwaysBelow);
        });
        assert_eq!(tail(vcx, OURS[2]), None);
    }
}

/// Each size by itself moves what it names.
#[gpui_kit::test]
fn every_size_of_a_message_is_drawn(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-message-sizes");
    let file = Named::new("message-sizes");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    file.write("");
    follow(&app, vcx, &file);
    let before = bubble(vcx, OURS[0]).0;
    let was_time = part(vcx, OURS[0], "time-place").size;
    let height = |vcx: &mut VisualTestContext| f32::from(bubble(vcx, OURS[0]).0.size.height);
    let width = |vcx: &mut VisualTestContext| f32::from(bubble(vcx, OURS[0]).0.size.width);
    let write = |vcx: &mut VisualTestContext, body: &str| {
        file.write(body);
        come_back(vcx);
    };
    let (tall, wide) = (height(vcx), width(vcx));

    write(vcx, "bubble.vertical_padding: 14;");
    close(height(vcx), tall + 10.);
    write(vcx, "bubble.side_padding: 20;");
    close(width(vcx), wide + 14.);
    write(vcx, "message.text.line_height: 30;");
    close(height(vcx), tall + 10.);
    write(vcx, "message.text.size: 18;");
    assert!(height(vcx) > tall && width(vcx) > wide);
    write(vcx, "message.time.text.size: 16;");
    let time = part(vcx, OURS[0], "time-place").size;
    assert!(time.width > was_time.width && time.height > was_time.height);
    assert!(width(vcx) > wide, "the text leaves the time its room");
    write(vcx, "message.side_margin: 24;");
    close(before.right() - bubble(vcx, OURS[0]).0.right(), 12.);
    write(vcx, "message.vertical_padding: 6;");
    let gap = bubble(vcx, OURS[1]).0.top() - bubble(vcx, OURS[0]).0.bottom();
    write(vcx, "message.vertical_padding: 2;");
    let less = bubble(vcx, OURS[1]).0.top() - bubble(vcx, OURS[0]).0.bottom();
    close(gap - less, 8.);

    // A tail wider than the margin pushes the margin out, and the row stays
    // as high as it was.
    let row = bounds(vcx, ("row", OURS[2])).size.height;
    write(
        vcx,
        "bubble.tail: last_in_run; bubble.tail.width: 16; bubble.tail.height: 20;
        message.side_margin: 4;",
    );
    let at = tail(vcx, OURS[2]).expect("a tail");
    assert_eq!((at.size.width, at.size.height), (px(16.), px(20.)));
    app.read_with(vcx, |app, _| {
        assert_eq!(app.shape().message_side_margin, 18.);
    });
    assert_eq!(bounds(vcx, ("row", OURS[2])).size.height, row);

    // The strip of a reply.
    write(vcx, "");
    let strip = |vcx: &mut VisualTestContext| {
        vcx.update(|window, _| window.find(("reply-quote", OURS[2])).bounds().size.height)
    };
    let was = strip(vcx);
    write(vcx, "reply.padding: 10 8 12 10;");
    close(strip(vcx) - was, 14.);
    write(vcx, "reply.text.size: 18;");
    assert!(strip(vcx) > was);
}

/// Compact is the smaller of the file's value and the base's; the text size
/// setting scales the file's text and its line.
#[gpui_kit::test]
fn compact_and_the_text_size_setting_count(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-message-compact");
    let file = Named::new("message-compact");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    file.write(&example("classic"));
    follow(&app, vcx, &file);
    let height = |vcx: &mut VisualTestContext| f32::from(bubble(vcx, THEIRS[0]).0.size.height);
    let standard = height(vcx);
    set(&app, vcx, Density::Compact, 14);
    assert!(height(vcx) <= standard);
    assert_eq!(corners(vcx, THEIRS[1]), [6., 16., 16., 6.]);
    assert!(tail(vcx, THEIRS[2]).is_some());
    set(&app, vcx, Density::Standard, 20);
    // 18.57 with lines of 25.7, between 8 and 8.
    let large = height(vcx);
    assert!((41. ..=42.5).contains(&large), "{large}");
    set(&app, vcx, Density::Standard, 12);
    let small = height(vcx);
    assert!((32. ..=33.5).contains(&small), "{small}");
}

/// Reading far up in a long chat, with newer messages below: another style
/// leaves the same message at the top, as far into it as before.
#[gpui_kit::test]
fn a_reload_keeps_the_place_far_up_in_a_long_chat(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-message-place");
    let file = Named::new("message-place");
    let (app, mut vcx) = open(cx, 500.);
    let vcx = &mut vcx;
    file.write("");
    follow(&app, vcx, &file);
    for id in 2000..2120 {
        say(&app, vcx, id, id % 5 == 0, "Another line of a long chat");
    }
    frames(vcx);
    let place = |vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, cx| {
            app.history.scroller.read(cx).logical_scroll_top()
        })
    };
    app.update(vcx, |app, cx| {
        app.history.scroller.update(cx, |state, cx| {
            state.scroll_to_item(40, cx);
            state.scroll_by(px(12.), cx);
        });
    });
    frames(vcx);
    let was = place(vcx);
    assert_eq!(was.item_ix, 40);
    for base in ["classic", "floating"] {
        file.write(&example(base));
        come_back(vcx);
        assert_eq!(place(vcx).item_ix, 40, "{base}");
        let offset = f32::from(place(vcx).offset_in_item);
        assert!((0. ..20.).contains(&offset), "{offset}");
    }
    file.write("");
    come_back(vcx);
    let now = place(vcx);
    assert_eq!(now.item_ix, 40);
    assert!((now.offset_in_item - was.offset_in_item).abs() <= px(2.));
}

/// With every message on the left, ours hang there too: their tail and their
/// small corners change sides.
#[gpui_kit::test]
fn the_wide_layout_puts_every_tail_on_the_left(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-message-wide");
    let file = Named::new("message-wide");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    vcx.simulate_resize(gpui_kit::size(px(1600.), px(900.)));
    app.update(vcx, |app, cx| {
        app.appearance.adaptive_for_wide = true;
        cx.notify();
    });
    file.write(&example("classic"));
    follow(&app, vcx, &file);
    assert!(app.read_with(vcx, |app, _| app.chat_wide()));
    assert_eq!(corners(vcx, OURS[1]), [6., 16., 16., 6.]);
    assert_eq!(corners(vcx, OURS[2]), [6., 16., 16., 0.]);
    let at = tail(vcx, OURS[2]).expect("a tail");
    close(at.right(), bubble(vcx, OURS[2]).0.left().into());
}
