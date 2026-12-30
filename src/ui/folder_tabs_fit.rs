//! Pure decisions behind the folder tab strip fitting its sidebar: which
//! edges show a fade and when the selected tab must be scrolled into view.
#![deny(clippy::indexing_slicing)]

/// Width of the fade drawn over a clipped edge of the strip.
pub(super) const FADE_WIDTH: f32 = 28.;
/// Scroll distance below which an edge counts as reached.
const EDGE_EPSILON: f32 = 0.5;

/// Fade widths in px on each clipped edge of the strip (`0.` when hidden).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) struct FadeEdges {
    pub start: f32,
    pub end: f32,
}

/// `offset` is the scroll offset (zero or negative while scrolled right) and
/// `max_offset` the overflow width (zero when everything fits).
pub(super) fn fade_edges(offset: f32, max_offset: f32) -> FadeEdges {
    if max_offset <= EDGE_EPSILON {
        return FadeEdges::default();
    }
    let scrolled = (-offset).clamp(0., max_offset);
    let remaining = (max_offset - scrolled).max(0.);
    FadeEdges {
        start: if scrolled > EDGE_EPSILON {
            scrolled.min(FADE_WIDTH)
        } else {
            0.
        },
        end: if remaining > EDGE_EPSILON {
            remaining.min(FADE_WIDTH)
        } else {
            0.
        },
    }
}

/// How strongly to draw a tab where no fade can lie over the strip's edge
/// (glass): whole tabs fully, a tab cut by an edge less the more of it is
/// cut, and not at all with half of it gone, so no stump of a name is left.
/// A tab wider than the strip counts as whole once it fills the strip.
pub(super) fn cut_tab_opacity(tab: (f32, f32), strip: (f32, f32)) -> f32 {
    let whole = (tab.1 - tab.0).min(strip.1 - strip.0);
    if whole <= EDGE_EPSILON {
        return 1.;
    }
    let shown = tab.1.min(strip.1) - tab.0.max(strip.0);
    if shown >= whole - EDGE_EPSILON {
        return 1.;
    }
    (shown / whole * 2. - 1.).clamp(0., 1.)
}

/// What the last reveal was computed for. The selected tab is scrolled into
/// view only when this changes, so the user's own scrolling is not undone on
/// every render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RevealKey {
    pub selected: usize,
    pub tab_count: usize,
    pub strip_width: i32,
}

pub(super) fn needs_reveal(last: Option<RevealKey>, now: RevealKey) -> bool {
    last != Some(now)
}

#[cfg(test)]
mod tests {
    use super::{FADE_WIDTH, FadeEdges, RevealKey, cut_tab_opacity, fade_edges, needs_reveal};

    #[test]
    fn no_fade_when_everything_fits() {
        assert_eq!(fade_edges(0., 0.), FadeEdges::default());
    }

    #[test]
    fn fades_follow_scroll_position_proportionally() {
        assert_eq!(
            fade_edges(0., 120.),
            FadeEdges {
                start: 0.,
                end: FADE_WIDTH,
            }
        );
        assert_eq!(
            fade_edges(-6., 120.),
            FadeEdges {
                start: 6.,
                end: FADE_WIDTH,
            }
        );
        assert_eq!(
            fade_edges(-60., 120.),
            FadeEdges {
                start: FADE_WIDTH,
                end: FADE_WIDTH,
            }
        );
        assert_eq!(
            fade_edges(-120., 120.),
            FadeEdges {
                start: FADE_WIDTH,
                end: 0.,
            }
        );
        // Slight end overflow scales proportionally too, and overscroll is clamped.
        assert_eq!(
            fade_edges(-112., 120.),
            FadeEdges {
                start: FADE_WIDTH,
                end: 8.,
            }
        );
        assert_eq!(fade_edges(-200., 120.).end, 0.);
    }

    #[test]
    fn a_cut_tab_goes_before_its_name_is_a_stump() {
        let strip = (10., 190.);
        assert_eq!(cut_tab_opacity((10., 60.), strip), 1.);
        assert_eq!(cut_tab_opacity((130., 190.), strip), 1.);
        assert_eq!(cut_tab_opacity((145., 205.), strip), 0.5);
        assert_eq!(cut_tab_opacity((165., 225.), strip), 0.);
        assert_eq!(cut_tab_opacity((-20., 40.), strip), 0.);
        assert_eq!(cut_tab_opacity((200., 260.), strip), 0.);
        // Wider than the strip, and before the first layout.
        assert_eq!(cut_tab_opacity((0., 300.), strip), 1.);
        assert_eq!(cut_tab_opacity((0., 0.), (0., 0.)), 1.);
    }

    #[test]
    fn reveal_only_when_inputs_change() {
        let key = RevealKey {
            selected: 2,
            tab_count: 5,
            strip_width: 240,
        };
        assert!(needs_reveal(None, key));
        assert!(!needs_reveal(Some(key), key));
        assert!(needs_reveal(Some(key), RevealKey { selected: 3, ..key }));
        assert!(needs_reveal(
            Some(key),
            RevealKey {
                strip_width: 300,
                ..key
            }
        ));
    }
}
