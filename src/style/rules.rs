//! The rules between a style's values. They correct in one direction: the
//! container grows, text and pictures are never cut or shrunk.

use super::Shape;
use super::resolve::Changes;

/// One line of a row's title and of the smaller text under it at the font's
/// own line height, 1.618 (the golden ratio) times 14 and 12.
const NATURAL_TITLE: f32 = 22.7;
const NATURAL_LINE: f32 = 19.5;
/// The unread count beside the last line of a row.
const BADGE: f32 = 20.;
/// The strip of folder tags with the space over it. The limits hold it; it can
/// only fall short by rounding.
const TAGS: f32 = 24.;

impl Shape {
    /// Text lines of a list row: the title and one line under it, which has
    /// the unread count beside it.
    fn row_text(&self) -> f32 {
        let (title, line) = match self.chat_row_line_height {
            Some(line) => (line, line),
            None => (NATURAL_TITLE, NATURAL_LINE),
        };
        title + self.chat_row_text_gap + line.max(BADGE)
    }

    pub(super) fn apply_rules(&mut self, changes: &mut Changes<'_>) {
        // Rows that go with the chat rows follow a smaller photo unless the
        // file says otherwise.
        if !changes.is_written("archive_row.photo") {
            self.archive_row_photo = self.archive_row_photo.min(self.chat_row_photo);
        }

        let text = self.row_text();
        let photo = self.chat_row_photo.max(self.archive_row_photo);
        changes.grow(
            "chat_row.height",
            &mut self.chat_row_height,
            photo,
            &["chat_row.photo", "archive_row.photo"],
            "a row holds its picture",
        );
        let text_parts = &["chat_row.text.line_height", "chat_row.text.gap"];
        changes.grow(
            "chat_row.height",
            &mut self.chat_row_height,
            text,
            text_parts,
            "a row holds two lines of text",
        );
        // Three lines and two gaps in the row with a third line.
        let line = self.chat_row_line_height.unwrap_or(NATURAL_LINE);
        let three = text + self.chat_row_text_gap + line;
        changes.grow(
            "chat_row.extra_line",
            &mut self.chat_row_extra_line,
            three - self.chat_row_height,
            &["chat_row.height", text_parts[0], text_parts[1]],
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
            text_parts,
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
