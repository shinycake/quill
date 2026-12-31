use super::{ADDED_MAX, Beside, Geometry, HEIGHT, MIN_SKIP, STEP, WIDTH, lane, touches};
use gpui_kit::{Bounds, Pixels, point, px, size};

fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

fn beside(bubble: Bounds<Pixels>, left: bool, clear: &[Bounds<Pixels>]) -> Beside<'_> {
    Beside {
        bubble,
        safe: bounds(0., 0., 800., 600.),
        left,
        flush: false,
        clear,
    }
}

fn center(geometry: Geometry) -> (f32, f32) {
    let center = geometry.base.center();
    (f32::from(center.x), f32::from(center.y))
}

/// A bubble with its right edge at 300 and its bottom at 250.
fn bubble() -> Bounds<Pixels> {
    bounds(100., 200., 200., 50.)
}

/// The time of a bubble-less sticker: its right end is the bubble's.
fn sticker_time() -> Bounds<Pixels> {
    bounds(268., 232., 32., 16.)
}

#[test]
fn with_nothing_in_the_way_it_is_on_the_outer_lower_corner() {
    let at = |left, flush| {
        let beside = Beside {
            flush,
            ..beside(bubble(), left, &[])
        };
        center(Geometry::new(beside, 5).expect("shown"))
    };
    assert_eq!(at(false, false), (307., 241.));
    assert_eq!(at(false, true), (300., 241.));
    assert_eq!(at(true, false), (93., 241.));
    // A time inside the bubble, clear of the button, moves nothing.
    let clear = [bounds(250., 232., 38., 16.)];
    let kept = Geometry::new(beside(bubble(), false, &clear), 1).expect("shown");
    assert_eq!(center(kept), (307., 241.));
}

/// The sticker of the report: the old place covers the last digit; 13 px
/// outwards, level, clears the time by 2 px.
#[test]
fn a_time_under_the_button_moves_it_the_least_that_clears_it() {
    let clear = [sticker_time()];
    let old = Geometry::new(beside(bubble(), false, &[]), 1).expect("shown");
    assert!(touches(old.base, &sticker_time(), 0.), "the old geometry");
    let moved = Geometry::new(beside(bubble(), false, &clear), 1).expect("shown");
    assert_eq!(center(moved), (320., 241.));
    assert!(!touches(moved.base, &sticker_time(), 1.9));
    let mirrored = [bounds(100., 232., 32., 16.)];
    let moved = Geometry::new(beside(bubble(), true, &mirrored), 1).expect("shown");
    assert_eq!(center(moved), (80., 241.));
}

#[test]
fn beside_the_share_button_it_moves_from_the_flush_place() {
    let clear = [sticker_time()];
    let beside = Beside {
        flush: true,
        ..beside(bubble(), false, &clear)
    };
    let moved = Geometry::new(beside, 1).expect("shown");
    assert!(!touches(moved.base, &sticker_time(), 1.9));
    // Within the room the corner buttons stand past.
    let lane = lane(bubble(), beside.safe, false).expect("room");
    assert!(moved.base.right() <= lane.right(), "{:?}", moved.base);
}

#[test]
fn a_narrow_window_keeps_the_old_place_or_moves_a_little() {
    // No gutter: held inside the history, on the bubble, as before.
    let wide = bounds(10., 200., 790., 50.);
    let kept = Geometry::new(beside(wide, false, &[]), 3).expect("shown");
    assert_eq!(center(kept), (800. - MIN_SKIP, 241.));
    // Its time under it: a short step over the empty bubble clears it.
    let clear = [bounds(756., 232., 34., 16.)];
    let moved = Geometry::new(beside(wide, false, &clear), 3).expect("shown");
    assert!(!touches(moved.base, clear.first().expect("one"), 1.9));
    let (x, y) = center(moved);
    assert!(
        (x - (800. - MIN_SKIP)).hypot(y - 241.) <= 40.,
        "{:?}",
        moved.base
    );
    // Text all around: no button.
    let full = [bounds(10., 100., 790., 200.)];
    assert_eq!(Geometry::new(beside(wide, false, &full), 3), None);
}

/// The column steps aside from what the collapsed button is already clear of.
#[test]
fn the_open_column_stands_aside_from_a_time_above() {
    let above = [bounds(262., 170., 32., 16.)];
    let geometry = Geometry::new(beside(bubble(), false, &above), 8).expect("shown");
    assert_eq!(center(geometry), (307., 241.), "closed, where it was");
    assert!(geometry.lean > 0. && geometry.lean <= 15., "{geometry:?}");
    let open = geometry.open_box(1.);
    assert!(!touches(open, above.first().expect("one"), 1.9), "{open:?}");
    // Out of a small step's reach: it stays where it was.
    let wide = [bounds(200., 170., 200., 16.)];
    let geometry = Geometry::new(beside(bubble(), false, &wide), 8).expect("shown");
    assert_eq!(geometry.lean, 0.);
}

#[test]
fn the_column_opens_up_unless_only_down_has_room() {
    let up = |y, count| {
        let beside = Beside {
            safe: bounds(0., 100., 800., 500.),
            ..beside(bounds(100., y, 200., 40.), false, &[])
        };
        Geometry::new(beside, count).expect("shown")
    };
    assert!(up(300., 8).up);
    assert!(!up(110., 8).up);
    assert_eq!(up(300., 8).visible, ADDED_MAX);
    assert_eq!(up(300., 8).max_scroll(), 7. * STEP + 4. - ADDED_MAX);
    assert_eq!(up(300., 1).visible, 0.);
}

/// Panes, bubbles and sides with a time in the bubble's lower right: the
/// button shown never touches it and stays in sight across.
#[test]
fn the_button_never_covers_the_time() {
    let (mut kept, mut moved, mut hidden) = (0, 0, 0);
    for pane in (260..=1600).step_by(20) {
        let pane = pane as f32;
        let safe = bounds(0., 0., pane - 12., 600.);
        for share in [0.3_f32, 0.6, 0.8, 0.95, 1.] {
            let width = (pane - 24.) * share;
            for inset in [0., 4., 10.] {
                for left in [false, true] {
                    let x = if left { pane - 12. - width } else { 12. };
                    let bubble = bounds(x, 200., width, 52.);
                    let time = bounds(
                        f32::from(bubble.right()) - inset - 34.,
                        232. - inset / 2.,
                        34.,
                        16.,
                    );
                    let beside = Beside {
                        bubble,
                        safe,
                        left,
                        flush: false,
                        clear: &[time],
                    };
                    let old = Geometry::new(
                        Beside {
                            clear: &[],
                            ..beside
                        },
                        5,
                    )
                    .expect("shown");
                    let Some(geometry) = Geometry::new(beside, 5) else {
                        hidden += 1;
                        continue;
                    };
                    let at = format!("{bubble:?} {left} {inset}");
                    let base = geometry.base;
                    assert!(!touches(base, &time, 0.), "{at}");
                    assert_eq!(base.size, size(px(WIDTH), px(HEIGHT)));
                    assert!(
                        base.left() >= px(0.) && base.right() <= px(pane - 12.),
                        "{at}"
                    );
                    if touches(old.base, &time, 0.) {
                        moved += 1;
                    } else {
                        assert_eq!(base, old.base, "{at}");
                        kept += 1;
                    }
                }
            }
        }
    }
    assert!(kept > 0 && moved > 0, "{kept} {moved} {hidden}");
}
