//! TEMPORARY: which emoji Windows' own fonts can't draw as one picture.
#![cfg(target_os = "windows")]
#![allow(clippy::unwrap_used)]
use gpui::{FontRun, font, px};

#[test]
fn survey_emoji_without_flags() {
    let system = gpui_platform_windows::shaping_text_system().unwrap();
    let font_id = system.font_id(&font("Segoe UI")).unwrap();
    let mut total = 0;
    let mut bad = Vec::new();
    for line in include_str!("../../../assets/emoji/emoji-17.tsv").lines() {
        let mut fields = line.split('\t');
        let (Some(group), Some(emoji), Some(name)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if group.starts_with('#') || (group == "Flags" && name.starts_with("flag: ")) {
            continue;
        }
        total += 1;
        let layout = system.layout_line(
            emoji,
            px(32.),
            &[FontRun { len: emoji.len(), font_id }],
        );
        let glyphs: Vec<_> = layout.runs.iter().flat_map(|run| &run.glyphs).collect();
        let shown = glyphs.iter().filter(|g| g.id.0 != 0).count();
        if glyphs.len() != 1 || shown != 1 || !glyphs[0].is_emoji {
            bad.push(format!("{name}\t{} glyphs\tcolor={}", glyphs.len(), glyphs.iter().any(|g| g.is_emoji)));
        }
    }
    println!("SURVEY total={total} not-one-color-glyph={}", bad.len());
    for line in bad {
        println!("SURVEY {line}");
    }
}
