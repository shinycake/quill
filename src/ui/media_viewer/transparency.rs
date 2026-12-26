//! The checkerboard under a picture with see-through pixels, as tdesktop
//! paints it (`_staticContentTransparent`, `TransparentPlaceholder`):
//! `mediaviewTransparentBg` and `mediaviewTransparentFg` squares of
//! `transparentPlaceholderSize`, under the picture only.

use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

const LIGHT: u32 = 0xffffff;
const DARK: u32 = 0xcccccc;
/// tdesktop `transparentPlaceholderSize`.
const SQUARE: f32 = 4.;

/// Whether the last decoded picture looked at has see-through pixels, so a
/// frame does not scan it again.
pub(in crate::ui) type AlphaProbe = Rc<Cell<Option<(ImageId, bool)>>>;

/// tdesktop `IsSemitransparent` over decoded pixels (four bytes each,
/// alpha last).
fn semitransparent(pixels: &[u8]) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] != 0xff)
}

fn probed(probe: &AlphaProbe, image: &RenderImage) -> bool {
    match probe.get() {
        Some((id, found)) if id == image.id => found,
        _ => {
            let found = image.as_bytes(0).is_some_and(semitransparent);
            probe.set(Some((image.id, found)));
            found
        }
    }
}

fn decoded(source: &ImageSource, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    match source {
        ImageSource::Custom(load) => load(window, cx)?.ok(),
        ImageSource::Render(image) => Some(image.clone()),
        ImageSource::Resource(_) | ImageSource::Image(_) => None,
    }
}

/// The layer under a picture drawn `ObjectFit::Contain` in the same box:
/// nothing until the picture is decoded, and nothing for an opaque one.
pub(in crate::ui) fn checkerboard_under(
    source: ImageSource,
    probe: AlphaProbe,
) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            decoded(&source, window, cx)
                .filter(|image| probed(&probe, image))
                .map(|image| image.size(0))
        },
        move |bounds, size, window, _| {
            let Some(size) = size else {
                return;
            };
            let under = ObjectFit::Contain.get_bounds(bounds, size);
            window.paint_quad(fill(under, rgb(LIGHT)));
            window.paint_quad(fill(under, checkerboard(rgb(DARK), SQUARE)));
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::semitransparent;

    #[test]
    fn one_see_through_pixel_is_enough() {
        assert!(!semitransparent(&[1, 2, 3, 255, 4, 5, 6, 255]));
        assert!(semitransparent(&[1, 2, 3, 255, 4, 5, 6, 254]));
        assert!(semitransparent(&[0, 0, 0, 0]));
        assert!(!semitransparent(&[]));
    }
}
