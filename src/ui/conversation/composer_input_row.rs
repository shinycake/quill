//! The row with the message field: the buttons before it, the field, the
//! buttons after it.
//!
//! Dictation and AI writing added two buttons. In a narrow window they left
//! the field three or four words a line, so there the field takes a line of
//! its own and the buttons stand under it, each at the side it was. Whether
//! it does depends on the window and the chat, never on what is written:
//! the first letter moves nothing.
#![deny(clippy::indexing_slicing)]

use super::*;
use crate::ui::chrome::bars::{beside_field, field_button, field_row};
use gpui_kit::component::button::Button;
use quill::style::EmojiPlace;

/// The field keeps at least this much beside its buttons.
const FIELD_MIN: f32 = 220.;

/// What the row is built from.
#[derive(Clone, Copy)]
pub(super) struct FieldRow {
    pub(super) show_attach: bool,
    pub(super) sendable: bool,
    /// The send box holds the field.
    pub(super) boxed: bool,
    pub(super) polls_allowed: Option<bool>,
}

/// Whether the field takes its own line: it has `room` with its `buttons`,
/// each of which takes `button` with the gap beside it, and `added` of which
/// came with dictation and AI writing. Without those the row stays as it
/// always was.
fn stacks(room: f32, buttons: usize, added: usize, button: f32) -> bool {
    added > 0 && room > 0. && room - buttons as f32 * button < FIELD_MIN
}

impl QuillApp {
    pub(super) fn composer_input_row(
        &self,
        of: FieldRow,
        rich_preview: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let FieldRow {
            show_attach,
            sendable,
            boxed,
            polls_allowed,
        } = of;
        let shape = self.shape();
        let button = shape.composer_button();
        let rich = rich_preview.is_some();

        let mut before: Vec<AnyElement> = Vec::new();
        let emoji = |cx: &mut Context<Self>| -> AnyElement {
            field_button(self.composer_emoji_button(cx), button).into_any_element()
        };
        if show_attach {
            before.extend(
                self.bot_menu_button(cx)
                    .map(|menu| beside_field(menu, &shape)),
            );
            let attach = self.attach_menu_button(polls_allowed, cx);
            before.push(self.ai_compose_attach_column(attach.into_any_element(), cx));
            if shape.composer_emoji_place == EmojiPlace::First {
                before.push(emoji(cx));
            }
            if !rich && shape.format_button() {
                before.push(self.format_menu_button(cx).into_any_element());
            }
        }

        let mut after: Vec<AnyElement> = Vec::new();
        // Scheduled-messages button while the chat has any
        // (`updateChatHasScheduledMessages`).
        after.extend(self.scheduled_messages_button(cx));
        // Show / hide the bot's reply keyboard, or tdesktop's `/` button,
        // which goes with the first letter: it is not counted below.
        let bot = self.composer_bot_button(cx);
        let uncounted = usize::from(bot.is_some());
        let square = |one: Button| field_button(one, button).into_any_element();
        after.extend(bot.map(square));
        after.extend(self.suggest_post_toggle(cx).map(square));
        // "Send as" identity of the chat (`chat.message_sender_id`).
        after.extend(
            self.send_as_button(cx)
                .map(|sender| beside_field(sender, &shape)),
        );
        if show_attach && shape.composer_emoji_place == EmojiPlace::Last {
            after.push(emoji(cx));
        }
        let usual = before.len() + after.len() - uncounted + 1;
        // Counted whether or not it is drawn now: a dictation takes the AI
        // button's place away and does not move the field for it.
        let added = if boxed {
            0
        } else {
            usize::from(self.ai_tools_here()) + usize::from(self.dictation_offered_here())
        };
        let room =
            f32::from(self.slices.window.composer_width.get()) - 2. * shape.composer_side_padding;
        let each = button.width + shape.composer_gap;
        let stacked = !rich && !boxed && stacks(room, usual + added, added, each);
        if !boxed {
            after.extend(self.ai_compose_button(cx));
            after.extend(self.dictation_button(cx));
        }
        // Telegram Desktop's round button: the mic while there's nothing to
        // send, Send once there is, Save when editing, the slow-mode
        // countdown while the chat is rate-limited.
        after.push(self.composer_send_button(show_attach, sendable, cx));

        // The field, or its empty seat while the send box holds it.
        let field = if boxed {
            div().flex_1().min_w_0().into_any_element()
        } else {
            self.composer_field(cx).into_any_element()
        };
        // Emoji for `:word` or a pointed-at word, as wide as the row.
        let overlay = (!boxed).then(|| self.emoji_bar_overlay(cx)).flatten();
        let gap = px(shape.composer_gap);
        let row = div()
            .id("composer-input-row")
            .debug_selector(|| "composer-input-row".into())
            .test_support()
            .relative()
            .flex();
        if stacked {
            return row
                .flex_col()
                .gap_1()
                .child(div().flex().w_full().min_w_0().child(field))
                .child(
                    div()
                        .debug_selector(|| "composer-buttons-row".into())
                        .flex()
                        .items_end()
                        .gap(gap)
                        .map(|row| field_row(row, show_attach, &shape))
                        .children(before)
                        .child(div().flex_1())
                        .children(after),
                )
                .children(overlay)
                .into_any_element();
        }
        row.items_end()
            .gap(gap)
            .map(|row| field_row(row, show_attach, &shape))
            .children(before)
            .children(rich_preview)
            .child(field)
            .children(after)
            .children(overlay)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::stacks;

    #[test]
    fn the_field_takes_its_own_line_only_where_the_new_buttons_squeeze_it() {
        // 400 points: attach, emoji, format, AI, dictation, Send.
        assert!(stacks(376., 6, 2, 40.));
        assert!(stacks(376., 5, 1, 40.), "with one of them too");
        assert!(!stacks(376., 4, 0, 40.), "as before without them");
        assert!(!stacks(576., 6, 2, 40.));
        // 36 wide with 4 between them: the gaps count.
        assert!(stacks(459., 6, 2, 36. + 4.));
        assert!(!stacks(460., 6, 2, 36. + 4.));
        assert!(!stacks(0., 6, 2, 40.), "not laid out yet");
    }
}
