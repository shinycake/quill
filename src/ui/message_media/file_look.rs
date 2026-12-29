//! What a style file says about the rows of files, music and voice messages,
//! the same in every bubble.
#![deny(clippy::indexing_slicing)]

use gpui_kit::*;
use quill::style::{FilePicture, Shape, Shorten, Shown};
use std::cell::Cell;

/// `None` is Quill's own.
#[derive(Clone, Copy)]
pub(in crate::ui) struct FileLook {
    pub(in crate::ui) name_size: Option<f32>,
    pub(in crate::ui) status_size: Option<f32>,
    pub(in crate::ui) gap: Option<f32>,
    pub(in crate::ui) top: Option<f32>,
    pub(in crate::ui) middle: bool,
    pub(in crate::ui) details: bool,
    pub(in crate::ui) audio_size: bool,
    pub(in crate::ui) picture_row: bool,
}

const USUAL: FileLook = FileLook {
    name_size: None,
    status_size: None,
    gap: None,
    top: None,
    middle: false,
    details: true,
    audio_size: false,
    picture_row: false,
};

thread_local! {
    static LOOK: Cell<FileLook> = const { Cell::new(USUAL) };
}

/// Draw file rows as `shape` says from now on.
pub(in crate::ui) fn apply(shape: &Shape) {
    LOOK.with(|look| {
        look.set(FileLook {
            name_size: shape.file_name_size,
            status_size: shape.file_status_size,
            gap: shape.file_gap,
            top: shape.file_top_padding,
            middle: shape.file_name_shorten == Shorten::Middle,
            details: shape.file_details == Shown::Shown,
            audio_size: shape.audio_file_size == Shown::Shown,
            picture_row: shape.file_picture == FilePicture::Row,
        })
    });
}

pub(in crate::ui) fn look() -> FileLook {
    LOOK.with(Cell::get)
}

/// Whether this file is drawn as the photo it holds.
pub(in crate::ui) fn framed_as_photo(doc: &quill::telegram::envelope::DocumentContent) -> bool {
    !look().picture_row && quill::media_viewer::shows_as_photo(doc)
}

/// The space between a row's circle and its text.
pub(super) fn gapped(row: Div, usual: f32) -> Div {
    row.gap(px(look().gap.unwrap_or(usual)))
}

/// The space above a row.
pub(super) fn topped<E: Styled>(row: E) -> E {
    match look().top {
        Some(top) => row.mt(px(top)),
        None => row.mt_1(),
    }
}

/// A name in the style's size.
pub(super) fn name_size<E: Styled>(element: E) -> E {
    match look().name_size {
        Some(size) => element.text_size(px(size)),
        None => element.text_sm(),
    }
}

/// A status line in the style's size.
pub(super) fn status_size<E: Styled>(element: E) -> E {
    match look().status_size {
        Some(size) => element.text_size(px(size)),
        None => element.text_xs(),
    }
}

/// How many letters before the extension stay with it.
const KEPT: usize = 4;

/// `name` cut in two where it is shortened in the middle: the second part,
/// the last letters and the extension, is always shown. `None` where it is
/// too short for that.
fn split_for_middle(name: &str) -> Option<(&str, &str)> {
    let extension = name
        .rfind('.')
        .filter(|&dot| dot > 0 && name.len() - dot <= 8)
        .unwrap_or(name.len());
    let stem = name.get(..extension)?;
    let (cut, _) = stem.char_indices().rev().nth(KEPT - 1)?;
    // A space at the start of the second part would not be drawn.
    let cut = name.get(..cut)?.trim_end().len();
    Some((name.get(..cut)?, name.get(cut..)?)).filter(|(head, _)| !head.is_empty())
}

/// `element` holding `name`, shortened as the style says.
pub(super) fn named(element: Stateful<Div>, name: String) -> Stateful<Div> {
    let parts = look()
        .middle
        .then(|| split_for_middle(&name))
        .flatten()
        .map(|(head, tail)| (head.to_string(), tail.to_string()));
    match parts {
        None => element.truncate().child(name),
        Some((head, tail)) => element
            .flex()
            .whitespace_nowrap()
            .overflow_hidden()
            .child(div().min_w_0().truncate().child(head))
            .child(div().flex_none().child(tail)),
    }
}

#[cfg(test)]
mod tests {
    use super::split_for_middle;

    #[test]
    fn the_extension_and_a_few_letters_stay() {
        assert_eq!(
            split_for_middle("A very long report name.pdf"),
            Some(("A very long report", " name.pdf"))
        );
        assert_eq!(split_for_middle("abcdefgh"), Some(("abcd", "efgh")));
        assert_eq!(split_for_middle("ab.pdf"), None);
        assert_eq!(
            split_for_middle("שלום עולם.pdf"),
            Some(("שלום", " עולם.pdf"))
        );
    }
}
