//! The values that make messages, files and media look as they do in other
//! clients: what they are where no file sets them, what a file may write, and
//! what reaches the bubbles.

use super::resolve::{Table, Token};
use super::tokens::MESSAGES;
use super::value::{Kind, Value};
use super::*;

const BASES: [&str; 2] = ["classic", "floating"];

/// What Quill drew before each of these could be set, the same in Classic and
/// Floating, Standard and Compact. Written down by hand from the places that
/// draw it.
const BEFORE: &[(&str, &str)] = &[
    ("message.time.color.outgoing", "quiet"),
    ("message.time.color.incoming", "quiet"),
    ("message.time.place", "own_line"),
    ("message.media.edge", "padded"),
    ("message.file.picture", "photo"),
    ("message.file.name.text.size", "auto"),
    ("message.file.name.shorten", "end"),
    ("message.file.status.text.size", "auto"),
    ("message.file.gap", "auto"),
    ("message.file.top_padding", "auto"),
    ("message.file.details", "shown"),
    ("message.audio.file_size", "hidden"),
    ("message.album.inner_corner", "6"),
    ("reply.sticker.place", "above"),
    ("message.forward.color", "name"),
    ("message.forward.text.size", "auto"),
    ("message.forward.photo", "hidden"),
    ("message.saved.sender", "hidden"),
    ("message.code.color", "text"),
    ("message.code.font", "\"\""),
    ("message.code_block.color", "text"),
    ("message.code_block.fill", "filled"),
    ("message.code_block.line", "hidden"),
    ("message.code_block.header", "language"),
];

fn load(body: &str) -> Loaded {
    Style::parse(format!("format: 1;\n{body}").as_bytes()).expect("used")
}

fn shape(body: &str, density: Density) -> Arc<Shape> {
    load(body).style.at_full_width(density).clone()
}

fn token(name: &str) -> &'static Token<Shape> {
    let found = Shape::TOKENS.iter().find(|token| token.name == name);
    found.unwrap_or_else(|| panic!("{name}"))
}

fn written(name: &str, shape: &Shape) -> String {
    (token(name).read)(shape).written()
}

#[test]
fn without_a_file_each_is_what_quill_drew_before() {
    for base in BASES {
        for density in [Density::Standard, Density::Compact] {
            let shape = shape(&format!("base: {base};"), density);
            for (name, before) in BEFORE {
                assert_eq!(written(name, &shape), *before, "{name} {base}");
            }
        }
    }
    let new = Shape::TOKENS.iter().filter(|token| token.since == MESSAGES);
    assert_eq!(
        new.count(),
        BEFORE.len(),
        "each new value has its line above"
    );
}

/// A file that names what the base has anyway draws the base's bubbles.
#[test]
fn naming_what_quill_draws_changes_no_bubble() {
    let all: String = BEFORE
        .iter()
        .map(|(name, before)| format!("{name}: {before};\n"))
        .collect();
    for base in BASES {
        for density in [Density::Standard, Density::Compact] {
            let named = shape(&format!("base: {base};\n{all}"), density);
            let plain = shape(&format!("base: {base};"), density);
            for setting in [12., 14., 20.] {
                assert_eq!(named.bubble_sizes(setting), plain.bubble_sizes(setting));
            }
        }
    }
}

#[test]
fn both_ends_are_taken_and_wrong_values_are_noted() {
    for base in BASES {
        for (name, before) in BEFORE {
            let kind = token(name).kind;
            for least in [true, false] {
                let Some(Value::Number(end)) = kind.extreme(least) else {
                    continue;
                };
                let taken = load(&format!("base: {base}; {name}: {end};"));
                let about = taken.notes.iter().filter(|note| note.name == *name);
                assert_eq!(about.count(), 0, "{name} {end} {:?}", taken.notes);
                let shape = taken.style.at_full_width(Density::Standard);
                assert_eq!(written(name, shape), end.to_string(), "{name}");
                let beyond = if least { end - 1. } else { end + 1. };
                let held = load(&format!("base: {base}; {name}: {beyond};"));
                let mut about = held.notes.iter().filter(|note| note.name == *name);
                assert_eq!(about.next().and_then(|note| note.line), Some(2), "{name}");
            }
            if let Kind::Choice(words) = kind {
                for word in words {
                    let taken = load(&format!("base: {base}; {name}: {word};"));
                    assert_eq!(taken.notes, [], "{name} {word}");
                    let shape = taken.style.at_full_width(Density::Standard);
                    assert_eq!(written(name, shape), *word, "{name}");
                }
            }
            for wrong in ["sideways", "1 2 3 4"] {
                let noted = load(&format!("base: {base}; {name}: {wrong};"));
                assert_eq!(noted.notes.len(), 1, "{name}: {wrong}");
                assert_eq!(noted.notes[0].line, Some(2), "{name}: {wrong}");
                let shape = noted.style.at_full_width(Density::Standard);
                assert_eq!(written(name, shape), *before, "{name}: {wrong}");
            }
        }
    }
}

/// `message.time.color` sets both kinds of bubble; each can have its own.
#[test]
fn the_time_s_color_is_each_bubble_s_own() {
    for base in BASES {
        for density in [Density::Standard, Density::Compact] {
            let colors = |body: &str| {
                let sizes = shape(&format!("base: {base}; {body}"), density).bubble_sizes(14.);
                (sizes.outgoing_time_color, sizes.incoming_time_color)
            };
            let both = "message.time.color: accent;";
            assert_eq!(colors(both), (MetaColor::Accent, MetaColor::Accent));
            let out = format!("{both} message.time.color.outgoing: muted;");
            assert_eq!(colors(&out), (MetaColor::Muted, MetaColor::Accent));
            assert_eq!(
                colors("message.time.color.incoming: muted;"),
                (MetaColor::Quiet, MetaColor::Muted)
            );
        }
    }
}

/// Inline code and blocks have their own values; `message.code.fill` still
/// sets both.
#[test]
fn code_s_fill_carries_blocks_that_have_none_of_their_own() {
    let fills = |body: &str| {
        let sizes = shape(body, Density::Standard).bubble_sizes(14.);
        (sizes.code_fill, sizes.code_block_fill)
    };
    let (filled, none) = (CodeFill::Filled, CodeFill::None);
    assert_eq!(fills("message.code.fill: none;"), (none, none));
    assert_eq!(
        fills("message.code.fill: none; message.code_block.fill: filled;"),
        (none, filled)
    );
    assert_eq!(fills("message.code_block.fill: none;"), (filled, none));
}

/// `message.media.edge` carries albums with it, which keep their own value.
#[test]
fn media_s_edge_carries_albums_that_have_no_value_of_their_own() {
    let edges = |body: &str| {
        let sizes = shape(body, Density::Standard).bubble_sizes(14.);
        (sizes.media_edge, sizes.album_edge)
    };
    let (padded, to_edge) = (AlbumEdge::Padded, AlbumEdge::ToEdge);
    assert_eq!(edges("message.media.edge: to_edge;"), (to_edge, to_edge));
    // A file from before has albums to the edge and pictures as they were.
    assert_eq!(edges("message.album.edge: to_edge;"), (padded, to_edge));
    assert_eq!(
        edges("message.media.edge: to_edge; message.album.edge: padded;"),
        (to_edge, padded)
    );
}
