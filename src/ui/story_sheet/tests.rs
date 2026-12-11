//! The sheet's layout choice (`SheetShape::of`).
use super::{MAX_HEIGHT, SIDE_MAX, SheetShape};
use gpui_kit::{px, size};

#[test]
fn a_wide_window_splits_and_the_preview_is_9_16() {
    let (shape, height) = SheetShape::of(size(px(1400.), px(900.)));
    assert_eq!(height, px(MAX_HEIGHT));
    let split = match shape {
        SheetShape::Split { media, side } => Some((media, side)),
        SheetShape::Stacked { .. } => None,
    };
    assert!(split.is_some(), "a 1400 x 900 window splits: {shape:?}");
    let Some((media, side)) = split else {
        return;
    };
    let ratio = f32::from(media.width) / f32::from(media.height);
    assert!((ratio - 9. / 16.).abs() < 0.001, "{ratio}");
    assert_eq!(side, px(SIDE_MAX));
}

#[test]
fn a_narrow_or_short_window_stacks() {
    let (narrow, _) = SheetShape::of(size(px(600.), px(900.)));
    assert!(matches!(narrow, SheetShape::Stacked { .. }), "{narrow:?}");
    let (short, _) = SheetShape::of(size(px(1400.), px(420.)));
    assert!(matches!(short, SheetShape::Stacked { .. }), "{short:?}");
}
