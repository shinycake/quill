//! The filled icons (`quill::filled_icons`) against the icons Quill has: none is
//! forgotten, and each is as large as the one it stands for.

use crate::quill_assets::QuillAssets;
use gpui_kit::gpui::AssetSource;
use quill::filled_icons::{NOT_DRAWN, STAYS, path_for, paths};
use std::collections::BTreeSet;
use std::path::Path;

/// The icons Quill can draw at all: a new one is in this list before anything
/// shows it.
fn icons() -> BTreeSet<String> {
    let listed = QuillAssets.list("icons/").expect("a list");
    let names = listed.iter().filter_map(|path| {
        let icon = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
        Some(icon.to_string())
    });
    names.collect()
}

#[test]
fn every_icon_is_mapped_or_stays_for_a_reason() {
    let icons = icons();
    for icon in &icons {
        let mapped = path_for(&format!("icons/{icon}.svg")).is_some();
        let stays = STAYS.iter().any(|(name, _)| name == icon);
        let idle = NOT_DRAWN.contains(&icon.as_str());
        assert!(
            mapped || stays || idle,
            "{icon}: add its Material Symbol to src/filled_icons/table.rs, \
             or the reason why it stays to src/filled_icons/stays.rs"
        );
    }
    // And nothing is there for an icon that is gone.
    let filled = paths().filter_map(|path| path.strip_prefix("icons/filled/"));
    let mapped = filled.filter_map(|file| file.strip_suffix(".svg"));
    let others = STAYS.iter().map(|(icon, _)| *icon);
    for icon in mapped.chain(others).chain(NOT_DRAWN.iter().copied()) {
        assert!(icons.contains(icon), "Quill has no icon {icon}");
    }
}

/// The name of an icon in code, `ArrowDownAZ`, as its file has it.
fn file_name(name: &str) -> String {
    let mut file = String::new();
    for letter in name.chars() {
        let new_word = letter.is_uppercase() || letter.is_ascii_digit();
        if new_word && !file.is_empty() {
            file.push('-');
        }
        file.extend(letter.to_lowercase());
    }
    file
}

fn names_in(folder: &Path, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).expect("a folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            names_in(&path, found);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            let code = std::fs::read_to_string(&path).expect("a file");
            for rest in code.split("IconName::").skip(1) {
                let letters = rest.chars().take_while(char::is_ascii_alphanumeric);
                let name: String = letters.collect();
                if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    found.insert(file_name(&name));
                }
            }
        }
    }
}

/// An icon listed as drawn nowhere is named nowhere in Quill's interface.
#[test]
fn an_icon_that_is_drawn_has_a_place() {
    let mut named = BTreeSet::new();
    names_in(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui"),
        &mut named,
    );
    assert!(named.contains("arrow-down-a-z") && named.contains("bell"));
    for icon in NOT_DRAWN {
        assert!(!named.contains(*icon), "{icon} is drawn: give it a symbol");
    }
}

/// How much of each side of its box a drawing leaves free, and that it has one.
fn ink(path: &str) -> [f32; 4] {
    const SIDE: usize = 96;
    let bytes = QuillAssets.load(path).expect("loads").expect(path);
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_data(&bytes, &options, &resolvers).expect(path);
    assert_eq!((tree.size().width(), tree.size().height()), (24., 24.));
    let mut picture = tiny_skia::Pixmap::new(SIDE as u32, SIDE as u32).expect("a picture");
    let scale = tiny_skia::Transform::from_scale(SIDE as f32 / 24., SIDE as f32 / 24.);
    resvg::render(&tree, scale, &mut picture.as_mut());
    let mut ink = [SIDE, SIDE, 0, 0];
    for (at, pixel) in picture.pixels().iter().enumerate() {
        if pixel.alpha() > 127 {
            let (x, y) = (at % SIDE, at / SIDE);
            ink = [
                ink[0].min(x),
                ink[1].min(y),
                ink[2].max(x + 1),
                ink[3].max(y + 1),
            ];
        }
    }
    assert!(ink[2] > ink[0], "{path} draws nothing");
    ink.map(|edge| edge as f32 * 24. / SIDE as f32)
}

/// Every filled icon can be drawn, fits its box, and is as large as the icon
/// it stands for, around the same middle.
#[test]
fn a_filled_icon_is_as_large_as_todays() {
    for path in paths() {
        let icon = path.replace("icons/filled/", "icons/");
        let (old, new) = (ink(&icon), ink(path));
        let size = |ink: [f32; 4]| (ink[2] - ink[0]).max(ink[3] - ink[1]);
        let ratio = size(new) / size(old);
        assert!((0.8..1.2).contains(&ratio), "{icon}: {ratio} as large");
        for axis in [0, 1] {
            let middle = |ink: [f32; 4]| (ink[axis] + ink[axis + 2]) / 2.;
            let off = middle(new) - middle(old);
            assert!(off.abs() <= 1.6, "{icon}: moved by {off} of 24");
        }
    }
}
