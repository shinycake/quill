//! Painting a selectable paragraph's text with its selection.
use gpui_kit::base::input::bidi_paragraph::BidiParagraph;
use gpui_kit::*;

/// The text with `selected` in `highlight`: over the runs' own fills (a code
/// chip's) and under the glyphs.
pub(super) fn text(
    paragraph: Option<&BidiParagraph>,
    styled: &mut StyledText,
    (selected, highlight): (&[Bounds<Pixels>], Hsla),
    (global_id, inspector_id, bounds): (
        Option<&GlobalElementId>,
        Option<&InspectorElementId>,
        Bounds<Pixels>,
    ),
    window: &mut Window,
    cx: &mut App,
) {
    let lit = |window: &mut Window| {
        for quad in selected {
            window.paint_quad(fill(*quad, highlight));
        }
    };
    match paragraph {
        Some(paragraph) => {
            paragraph.paint_background(bounds.origin, bounds.size.width, window, cx);
            lit(window);
            paragraph.paint_foreground(bounds.origin, bounds.size.width, window, cx);
        }
        None if selected.is_empty() => {
            styled.paint(
                global_id,
                inspector_id,
                bounds,
                &mut (),
                &mut (),
                window,
                cx,
            );
        }
        None => {
            let text = styled.layout();
            // Both fail only for text never measured or placed, which
            // `request_layout` and `prepaint` have done by now.
            let _ = text.paint_background(window, cx);
            lit(window);
            let _ = text.paint_foreground(window, cx);
        }
    }
}
