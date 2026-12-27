//! The rules between a style's values. They correct in one direction: the
//! container grows, text and pictures are never cut or shrunk.

use super::resolve::Changes;
use super::{RowLines, Shape};

/// The strip of folder tags with the space over it. The limits hold it; it can
/// only fall short by rounding.
const TAGS: f32 = 24.;

/// The least height of a line for each pixel of its text.
const LEAST_LINE: f32 = 8. / 7.;
const TEXT_SIZES: &[&str] = &[
    "chat_row.name.text.size",
    "chat_row.preview.text.size",
    "chat_row.time.text.size",
];
/// What the room for two lines of a row's text is made of.
const TEXT_PARTS: &[&str] = &[
    "chat_row.text.line_height",
    "chat_row.text.gap",
    "chat_row.name.text.size",
    "chat_row.preview.text.size",
    "chat_row.time.text.size",
    "chat_row.counter.height",
    "chat_row.mention.size",
    "chat_row.preview.top",
    "chat_row.name.top",
    "chat_row.lines",
];
/// The same with a third line.
const EXTRA_LINE_PARTS: &[&str] = &[
    "chat_row.height",
    "chat_row.text.line_height",
    "chat_row.text.gap",
    "chat_row.name.text.size",
    "chat_row.preview.text.size",
    "chat_row.time.text.size",
    "chat_row.counter.height",
    "chat_row.mention.size",
    "chat_row.lines",
];

impl Shape {
    pub(super) fn apply_rules(&mut self, changes: &mut Changes<'_>) {
        // Rows that go with the chat rows follow a smaller photo unless the
        // file says otherwise.
        if !changes.is_written("archive_row.photo") {
            self.archive_row_photo = self.archive_row_photo.min(self.chat_row_photo);
        }

        // Text is never cut: a line is at least as high as 16 is for 14, and
        // the counter as its number.
        let largest = (self.chat_row_name_size)
            .max(self.chat_row_preview_size)
            .max(self.chat_row_time_size);
        if let Some(line) = &mut self.chat_row_line_height {
            changes.grow(
                "chat_row.text.line_height",
                line,
                largest * LEAST_LINE,
                TEXT_SIZES,
                "a line holds its text",
            );
        }
        changes.grow(
            "chat_row.counter.height",
            &mut self.chat_row_counter_height,
            self.chat_row_counter_size * LEAST_LINE,
            &["chat_row.counter.text.size"],
            "the counter holds its number",
        );

        let sizes = self.chat_sizes();
        if self.chat_row_lines == RowLines::Fixed {
            let under_name = self.least_second_top(&sizes);
            changes.grow(
                "chat_row.preview.top",
                &mut self.chat_row_preview_top,
                under_name,
                TEXT_PARTS,
                "the second line stands under the name",
            );
        }
        let text = self.text_room(&sizes);
        let photo = self.chat_row_photo.max(self.archive_row_photo);
        changes.grow(
            "chat_row.height",
            &mut self.chat_row_height,
            photo,
            &["chat_row.photo", "archive_row.photo"],
            "a row holds its picture",
        );
        changes.grow(
            "chat_row.height",
            &mut self.chat_row_height,
            text,
            TEXT_PARTS,
            "a row holds two lines of text",
        );
        let third = self.extra_line_room(&sizes);
        changes.grow(
            "chat_row.extra_line",
            &mut self.chat_row_extra_line,
            third,
            EXTRA_LINE_PARTS,
            "a row holds its third line of text",
        );
        changes.grow(
            "chat_row.tags",
            &mut self.chat_row_tags,
            TAGS,
            &[],
            "the strip holds its tags",
        );
        changes.grow(
            "topic_row.height",
            &mut self.topic_row_height,
            self.topic_row_photo,
            &["topic_row.photo"],
            "a row holds its picture",
        );
        changes.grow(
            "topic_row.height",
            &mut self.topic_row_height,
            text,
            TEXT_PARTS,
            "a row holds two lines of text",
        );

        changes.grow(
            "title_bar.height",
            &mut self.title_bar_height,
            self.controls.icon_button(),
            &["controls.size"],
            "the title bar holds its buttons",
        );
        let pinned = self.pinned_bar_content();
        changes.grow(
            "pinned_bar.height",
            &mut self.pinned_bar_height,
            pinned,
            &["pinned_bar.text.line_height", "pinned_bar.stripe"],
            "the pinned bar holds two lines of text and its stripe",
        );
    }
}
