//! A link that fits on a line stays in one piece, with or without the room
//! kept for the time at the end of the bubble.
use super::{keep_footer_room, paragraph_text};
use gpui_kit::{SharedString, TestAppContext, TextStyle, VisualTestContext, px};
use quill::text::{TextEntity, styled_runs};
use std::collections::HashMap;

const FONT: f32 = 14.;

/// The byte offsets a paragraph wraps at.
fn wraps(cx: &mut VisualTestContext, text: &str, reserve: Option<f32>, width: f32) -> Vec<usize> {
    let mut paragraph = paragraph_text(
        &styled_runs(text, &[] as &[TextEntity]),
        0,
        (1, 1),
        false,
        &Default::default(),
        &HashMap::new(),
        &HashMap::new(),
    );
    if let Some(reserve) = reserve {
        keep_footer_room(
            &mut paragraph.text,
            &mut paragraph.highlights,
            px(reserve),
            px(FONT),
        );
    }
    let run = TextStyle::default().to_run(paragraph.text.len());
    cx.update(|window, _| {
        let lines = window
            .text_system()
            .shape_text(
                SharedString::from(paragraph.text),
                px(FONT),
                &[run],
                Some(px(width)),
                None,
            )
            .expect("shaped");
        lines
            .iter()
            .flat_map(|line| {
                line.wrap_boundaries().iter().filter_map(|boundary| {
                    let run = line.runs().get(boundary.run_ix)?;
                    Some(run.glyphs.get(boundary.glyph_ix)?.index)
                })
            })
            .collect()
    })
}

fn width_of(cx: &mut VisualTestContext, text: &str) -> f32 {
    cx.update(|window, _| {
        let run = TextStyle::default().to_run(text.len());
        let lines = window
            .text_system()
            .shape_text(
                SharedString::from(text.to_string()),
                px(FONT),
                &[run],
                None,
                None,
            )
            .expect("shaped");
        lines.first().map_or(0., |line| f32::from(line.width()))
    })
}

/// Every width from the link's own to past the whole text, with no room for
/// the time, an incoming bubble's and an outgoing one's (its ticks included).
#[gpui_kit::test]
fn a_link_that_fits_on_a_line_is_never_broken(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    for link in [
        "https://mail.example/",
        "https://mail.example/inbox/unread?from=quill-team",
        "mail.example/inbox",
        "www.mail-box.example",
        "www.mail-box.example.",
        "(mail-box.example)",
        "mail-box.example,",
        "mail-box.example:8080/path",
        "https://ru.wikipedia.org/wiki/Москва",
        "https://пример.рф/путь",
        "пример.рф/путь-к-файлу",
    ] {
        for before in ["", "see ", "the whole link fits on a line: "] {
            let text = format!("{before}{link}");
            let from = before.len();
            let least = width_of(cx, link).ceil() as i32;
            let most = width_of(cx, &text).ceil() as i32 + 80;
            for reserve in [None, Some(38.), Some(58.)] {
                for width in least..=most {
                    let cuts = wraps(cx, &text, reserve, width as f32);
                    assert!(
                        cuts.iter().all(|&cut| cut <= from || cut >= text.len()),
                        "{text:?} reserve {reserve:?} width {width}: {cuts:?}"
                    );
                }
            }
        }
    }
}

#[gpui_kit::test]
fn a_link_too_long_for_a_line_still_breaks(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    let link = "https://mail.example/inbox/unread";
    let width = width_of(cx, "https://mail");
    let cuts = wraps(cx, link, Some(38.), width);
    assert!(cuts.len() >= 2, "{cuts:?}");
}

#[gpui_kit::test]
fn a_slash_between_words_still_breaks(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    let width = width_of(cx, "aaa incoming/").ceil();
    assert_eq!(wraps(cx, "aaa incoming/outgoing", None, width), [13]);
}

/// Chinese and Japanese are written without spaces: text standing against a
/// link still breaks between its characters.
#[gpui_kit::test]
fn text_without_spaces_beside_a_link_still_breaks(cx: &mut TestAppContext) {
    let cx = cx.add_empty_window();
    let link = "https://mail.example/";
    for words in ["看看看看", "こんにちは"] {
        let after = format!("{link}{words}");
        let two: String = words.chars().take(2).collect();
        let width = width_of(cx, &format!("{link}{two}")).ceil();
        let cuts = wraps(cx, &after, None, width);
        assert_eq!(cuts.first(), Some(&(link.len() + two.len())), "{after}");

        let before = format!("{words}{link}");
        let width = width_of(cx, &two).ceil();
        let cuts = wraps(cx, &before, None, width);
        assert_eq!(cuts.first(), Some(&two.len()), "{before}");
    }
}
