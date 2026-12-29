//! The choice of the reaction selector's place, over plain boxes.

use super::{Fit, GAP, MARGIN, MIN_HEIGHT, overlaps, place};
use gpui_kit::{Bounds, Pixels, point, px, size};

const PANEL: (f32, f32) = (404., 452.);

fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// A 1400x900 window with the chat right of a 300 px list.
fn fit(message: Bounds<Pixels>, click: (f32, f32)) -> Fit {
    Fit {
        window: size(px(1400.), px(900.)),
        chat: bounds(300., 60., 1100., 780.),
        message,
        panel: size(px(PANEL.0), px(PANEL.1)),
        click: point(px(click.0), px(click.1)),
    }
}

fn clear(at: Bounds<Pixels>, fit: &Fit) -> bool {
    !overlaps(at, fit.message.intersect(&fit.chat).dilate(px(GAP)))
}

fn in_window(at: Bounds<Pixels>, fit: &Fit) -> bool {
    at.left() >= px(MARGIN)
        && at.top() >= px(MARGIN)
        && at.right() <= fit.window.width - px(MARGIN)
        && at.bottom() <= fit.window.height - px(MARGIN)
}

#[test]
fn an_incoming_message_gets_it_beside_on_the_right() {
    let fit = fit(bounds(320., 300., 360., 100.), (600., 350.));
    let at = place(fit).expect("placed");
    assert_eq!(at.left(), px(680. + GAP));
    assert_eq!(at.size.height, px(PANEL.1));
    assert!(clear(at, &fit) && in_window(at, &fit), "{at:?}");
}

#[test]
fn an_outgoing_message_gets_it_beside_on_the_left() {
    let fit = fit(bounds(1020., 300., 360., 100.), (1080., 350.));
    let at = place(fit).expect("placed");
    assert_eq!(at.right(), px(1020. - GAP));
    assert!(clear(at, &fit), "{at:?}");
}

#[test]
fn a_wide_bubble_gets_it_above_or_below() {
    let below = fit(bounds(320., 80., 1060., 120.), (700., 180.));
    let at = place(below).expect("placed");
    assert_eq!(at.top(), px(200. + GAP));
    assert!(clear(at, &below), "{at:?}");
    let above = fit(bounds(320., 700., 1060., 120.), (700., 720.));
    let at = place(above).expect("placed");
    assert_eq!(at.bottom(), px(700. - GAP));
    assert!(clear(at, &above), "{at:?}");
}

#[test]
fn of_two_free_sides_the_click_decides() {
    let message = bounds(760., 300., 180., 80.);
    let left = place(fit(message, (770., 340.))).expect("placed");
    assert_eq!(left.right(), px(760. - GAP));
    let right = place(fit(message, (930., 340.))).expect("placed");
    assert_eq!(right.left(), px(940. + GAP));
}

#[test]
fn it_goes_beyond_the_chat_only_when_the_chat_has_no_room() {
    // The message takes the chat; the chat list is all that is left.
    let mut narrow = fit(bounds(310., 80., 1080., 740.), (500., 400.));
    narrow.window = size(px(1400.), px(900.));
    narrow.chat = bounds(420., 60., 980., 780.);
    narrow.message = bounds(420., 80., 980., 740.);
    let at = place(narrow).expect("placed");
    assert!(at.left() < narrow.chat.left(), "{at:?}");
    assert!(clear(at, &narrow) && in_window(at, &narrow), "{at:?}");
}

#[test]
fn it_is_made_lower_to_fit_and_no_lower_than_that() {
    // 340 px free below a wide message near the top.
    let fit = fit(bounds(320., 60., 1060., 444.), (700., 400.));
    let at = place(fit).expect("placed");
    assert!(clear(at, &fit), "{at:?}");
    assert!(
        at.size.height >= px(MIN_HEIGHT) && at.size.height < px(PANEL.1),
        "{at:?}"
    );
}

#[test]
fn a_message_taller_than_the_window_is_covered_little_and_the_click_is_kept() {
    let message = bounds(320., -400., 1060., 1800.);
    for click in [(400., 200.), (900., 700.), (1300., 450.)] {
        let fit = fit(message, click);
        let at = place(fit).expect("placed");
        assert!(in_window(at, &fit), "{at:?}");
        assert!(!at.contains(&fit.click), "{click:?}: {at:?}");
        assert!(at.size.height >= px(MIN_HEIGHT), "{at:?}");
    }
}

#[test]
fn a_small_window_keeps_it_inside() {
    let mut small = fit(bounds(10., 40., 300., 200.), (100., 100.));
    small.window = size(px(360.), px(280.));
    small.chat = bounds(0., 40., 360., 200.);
    let at = place(small).expect("placed");
    assert!(in_window(at, &small), "{at:?}");
}

#[test]
fn only_the_visible_part_counts_and_none_of_it_means_no_choice() {
    // Scrolled up: the hidden part may be covered.
    let half = fit(bounds(320., -300., 1060., 460.), (700., 100.));
    let at = place(half).expect("placed");
    assert_eq!(at.top(), px(160. + GAP));
    assert_eq!(place(fit(bounds(320., -500., 400., 300.), (0., 0.))), None);
}

/// Over many windows, messages and clicks: the box stays in the window,
/// and never touches the message when a free place exists.
#[test]
fn the_panel_and_the_message_never_overlap_whenever_a_free_place_exists() {
    let mut with_room = 0;
    for (w, h) in [(420., 500.), (700., 600.), (1000., 760.), (1600., 1000.)] {
        for mw in [120., 360., 640., 1000.] {
            for mh in [40., 200., 420., 900.] {
                for (fx, fy) in [(0., 0.), (0.5, 0.2), (1., 0.5), (0.3, 1.), (1., 1.)] {
                    let chat = bounds(w * 0.2, 50., w * 0.8, h - 100.);
                    let mw = f32::min(mw, w * 0.8);
                    let x = f32::from(chat.left()) + (w * 0.8 - mw) * fx;
                    let y = 50. + (h - 100. - mh) * fy;
                    let fit = Fit {
                        window: size(px(w), px(h)),
                        chat,
                        message: bounds(x, y, mw, mh),
                        panel: size(px(PANEL.0), px(PANEL.1)),
                        click: point(px(x + mw / 3.), px(y + 20.)),
                    };
                    let Some(at) = place(fit) else {
                        continue;
                    };
                    assert!(in_window(at, &fit), "{fit:?} {at:?}");
                    // The room, worked out from the four sides.
                    let message = fit.message.intersect(&fit.chat);
                    let width = f32::min(PANEL.0, w - 2. * MARGIN);
                    let height = MIN_HEIGHT.min(PANEL.1).min(h - 2. * MARGIN);
                    let [left, right, top, bottom] = [
                        message.left(),
                        message.right(),
                        message.top(),
                        message.bottom(),
                    ]
                    .map(f32::from);
                    let free = left - GAP - MARGIN >= width
                        || w - MARGIN - right - GAP >= width
                        || top - GAP - MARGIN >= height
                        || h - MARGIN - bottom - GAP >= height;
                    if free {
                        with_room += 1;
                        assert!(clear(at, &fit), "{fit:?} {at:?}");
                    }
                }
            }
        }
    }
    assert!(with_room > 100, "{with_room}");
}

/// With under 300 px on every side the panel is made lower still before it
/// covers the message, and a larger place wins over that.
#[test]
fn a_small_window_squeezes_it_before_it_covers_the_message() {
    let mut small = fit(bounds(20., 250., 300., 90.), (100., 290.));
    small.window = size(px(460.), px(580.));
    small.chat = bounds(0., 50., 460., 480.);
    let at = place(small).expect("placed");
    assert!(clear(at, &small) && in_window(at, &small), "{at:?}");
    assert!(at.size.height < px(MIN_HEIGHT), "{at:?}");
    small.window.height = px(720.);
    let at = place(small).expect("placed");
    assert!(clear(at, &small), "{at:?}");
    assert!(at.size.height >= px(MIN_HEIGHT), "{at:?}");
}
