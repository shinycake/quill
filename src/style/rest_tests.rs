//! Bots, channels, the chat list's icons and words, the pills between messages
//! and a low title bar: what each value is where no file sets it, what a file
//! may write, and what follows another value.

use super::resolve::{Table, Token};
use super::tokens::REST;
use super::value::{Kind, Value};
use super::*;

const BASES: [&str; 2] = ["classic", "floating"];

/// What Quill drew before each of these could be set, the same in Classic and
/// Floating, Standard and Compact. Written down by hand from the places that
/// draw it.
const BEFORE: &[(&str, &str)] = &[
    ("title_bar.buttons", "own"),
    ("avatar.fill", "soft"),
    ("chat_list.icon.set", "outlined"),
    ("chat_row.album.label", "one"),
    ("chat_row.sticker.label", "emoji"),
    ("chat_row.forward.arrow", "hidden"),
    ("channel_bar.posting_as", "shown"),
    ("bot_keyboard.place", "above_field"),
    ("bot_keyboard.fill", "own"),
    ("message.buttons.place", "in_bubble"),
    ("message.buttons.width", "by_text"),
    ("message.buttons.fill", "own"),
    ("channel_post.own", "outgoing"),
    ("channel_post.name", "hidden"),
    ("reaction.star.zero", "shown"),
    ("service.text.size", "12"),
    ("service.text.weight", "500"),
    ("service.padding", "2 12 2 12"),
    ("service.corner", "auto"),
    ("service.fill", "own"),
    ("menu.icon.color", "text"),
    ("menu.delete.color", "danger"),
    ("menu.date.divider", "line"),
];

fn load(body: &str) -> Loaded {
    Style::parse(format!("format: 1;\n{body}").as_bytes()).expect("used")
}

fn token(name: &str) -> &'static Token<Shape> {
    let found = Shape::TOKENS.iter().find(|token| token.name == name);
    found.unwrap_or_else(|| panic!("{name}"))
}

fn written(name: &str, loaded: &Loaded, density: Density) -> String {
    (token(name).read)(loaded.style.at_full_width(density)).written()
}

#[test]
fn without_a_value_each_is_what_quill_drew_before() {
    for base in BASES {
        let loaded = load(&format!("base: {base};"));
        for (name, before) in BEFORE {
            for density in [Density::Standard, Density::Compact] {
                assert_eq!(written(name, &loaded, density), *before, "{name} {base}");
            }
        }
    }
    let new = Shape::TOKENS.iter().filter(|token| token.since == REST);
    assert_eq!(
        new.count(),
        BEFORE.len(),
        "each new value has its line above"
    );
}

#[test]
fn limits_words_and_wrong_values() {
    for base in BASES {
        for (name, before) in BEFORE {
            let kind = token(name).kind;
            for least in [true, false] {
                let Some(Value::Number(end)) = kind.extreme(least) else {
                    continue;
                };
                let taken = load(&format!("base: {base}; {name}: {end};"));
                assert_eq!(taken.notes, [], "{name} {end}");
                assert_eq!(written(name, &taken, Density::Standard), end.to_string());
                let beyond = if least { end - 1. } else { end + 1. };
                let held = load(&format!("base: {base}; {name}: {beyond};"));
                assert_eq!(held.notes.len(), 1, "{name} {beyond}");
                assert_eq!(written(name, &held, Density::Standard), end.to_string());
            }
            if let Kind::Choice(words) = kind {
                for word in words {
                    let taken = load(&format!("base: {base}; {name}: {word};"));
                    assert_eq!(taken.notes, [], "{name} {word}");
                    assert_eq!(written(name, &taken, Density::Standard), *word);
                }
            }
            let noted = load(&format!("base: {base}; {name}: sideways;"));
            assert_eq!(noted.notes.len(), 1, "{name}");
            assert_eq!(written(name, &noted, Density::Standard), *before, "{name}");
        }
    }
}

#[test]
fn a_pill_s_paddings_are_four_or_one() {
    let written = |body: &str| written("service.padding", &load(body), Density::Standard);
    assert_eq!(written("service.padding: 3 12 4 12;"), "3 12 4 12");
    assert_eq!(written("service.padding: 5;"), "5 5 5 5");
}

/// A bar of 24 holds buttons that go down with it. Without that it grows to
/// hold them, as every file had it.
#[test]
fn a_low_title_bar_takes_its_buttons_down() {
    for base in BASES {
        let shape = |body: &str, density| {
            let loaded = load(&format!("base: {base}; {body}"));
            let shape = loaded.style.at_full_width(density).clone();
            (loaded.notes.len(), shape)
        };
        let (notes, held) = shape("title_bar.height: 24;", Density::Standard);
        assert_eq!((notes, held.title_bar_height), (1, 32.));
        assert_eq!(held.low_title_button(), None);

        let low = "title_bar.height: 24; title_bar.buttons: fit;";
        for density in [Density::Standard, Density::Compact] {
            let (notes, low) = shape(low, density);
            assert_eq!((notes, low.title_bar_height), (0, 24.), "{density:?}");
            assert_eq!(low.low_title_button(), Some(23.), "{density:?}");
        }
        // Where they fit they stay as they are.
        let (_, usual) = shape("title_bar.buttons: fit;", Density::Standard);
        assert_eq!(
            (usual.title_bar_height, usual.low_title_button()),
            (34., None)
        );
    }
}

#[test]
fn the_list_s_icons_follow_the_others_unless_they_are_set() {
    let sets = |body: &str| {
        let loaded = load(body);
        let shape = loaded.style.at_full_width(Density::Standard);
        (shape.icon_set, shape.chat_list_icon_set)
    };
    use IconSet::{Filled, Outlined};
    assert_eq!(sets(""), (Outlined, Outlined));
    assert_eq!(sets("icon.set: filled;"), (Filled, Filled));
    assert_eq!(sets("chat_list.icon.set: filled;"), (Outlined, Filled));
    assert_eq!(
        sets("icon.set: filled; chat_list.icon.set: outlined;"),
        (Filled, Outlined)
    );
}
