//! The font families a bidi line gives its runs.
use super::{BidiSource, text_runs};
use gpui_kit::TextStyle;

/// A right-to-left line's code, with no highlight around it, is in its
/// family: the runs are cut where the range starts and ends.
#[test]
fn a_family_range_needs_no_highlight_of_its_own() {
    let text = "שלום code שלום";
    let from = text.find("code").unwrap_or_default();
    let source = BidiSource {
        highlights: Vec::new(),
        font_families: vec![(from..from + 4, "Mono".into())],
    };
    let mut at = 0;
    let mono: Vec<_> = text_runs(text, &TextStyle::default(), &source)
        .iter()
        .filter_map(|run| {
            let start = at;
            at += run.len;
            (run.font.family == "Mono").then_some(start..at)
        })
        .collect();
    assert_eq!(mono.len(), 1);
    assert_eq!(mono.first(), Some(&(from..from + 4)));
    assert_eq!(at, text.len());
}
