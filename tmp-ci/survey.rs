//! TEMPORARY: how DirectWrite shapes a tag sequence.
#![cfg(target_os = "windows")]
#![allow(clippy::unwrap_used)]
use gpui::{FontRun, font, px};
use std::borrow::Cow;

#[test]
fn survey_tags() {
    let system = gpui_platform_windows::shaping_text_system().unwrap();
    system
        .add_fonts(vec![
            Cow::Borrowed(quill_flag_font_bytes()),
            Cow::Borrowed(include_bytes!("../../../tmp-ci/a.ttf")),
            Cow::Borrowed(include_bytes!("../../../tmp-ci/b.ttf")),
        ])
        .unwrap();
    let tags = "\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}";
    let england = format!("\u{1F3F4}{tags}");
    let private = format!("\u{100000}{tags}");
    for (family, text) in [
        ("Quill Flags", &england),
        ("Variant A", &england),
        ("Variant B", &private),
        ("Quill Flags", &"\u{1F3F4}".to_string()),
        ("Quill Flags", &tags.to_string()),
        ("Segoe UI", &england),
    ] {
        let font_id = system.font_id(&font(family)).unwrap();
        let layout = system.layout_line(text, px(32.), &[FontRun { len: text.len(), font_id }]);
        let glyphs: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|g| (run.font_id.0, g.id.0, g.index, g.is_emoji)))
            .collect();
        println!("SURVEY {family} len={} width={:?}: {glyphs:?}", text.len(), layout.width);
    }
}

fn quill_flag_font_bytes() -> &'static [u8] {
    include_bytes!("../../../crates/flag-font/assets/QuillFlags.ttf")
}
