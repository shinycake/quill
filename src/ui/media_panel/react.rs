//! The panel as a reaction selector: opening it for a message or for the
//! quick reaction, and what a picked cell does then.
#![deny(clippy::indexing_slicing)]

use super::*;
use quill::ids::ChatMessage;

impl QuillApp {
    /// Telegram Desktop's expanded reaction selector: the emoji panel in
    /// reaction mode, where the message menu was.
    pub(in crate::ui) fn open_reaction_selector(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Not `close_message_menu`: the selector shows this message's
        // reaction options, which that would drop.
        self.message_ui.menu.close_menu();
        self.pickers.reaction_search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        self.retry_reaction_art();
        let target = ReactionTarget {
            chat_id,
            message_id,
            position,
            fitted: None,
        };
        self.enter_selector_mode(PanelMode::Reaction(target, Default::default()));
        // And not the button on the hovered message, under the layer now.
        // After the mode is set: the options it gives up are the selector's.
        self.hover_reaction_drop(cx);
        // Chosen once, here: it does not follow the chat afterwards.
        if let Some(fitted) = self.fit_selector(target, window) {
            let target = ReactionTarget {
                fitted: Some(fitted),
                ..target
            };
            self.set_media_panel_mode(PanelMode::Reaction(target, Default::default()));
        }
        if let Some(live) = self.window_client_mut() {
            // Loads the installed custom emoji packs.
            let _ = live.driver.open_media_panel();
        }
        cx.notify();
    }

    /// The selector's box clear of its message, when that was painted.
    fn fit_selector(&self, target: ReactionTarget, window: &Window) -> Option<Bounds<Pixels>> {
        let chat = self.history.viewport.get()?.readable;
        let message = self.painted_message(target.chat_id, target.message_id)?;
        selector_fit::place(selector_fit::Fit {
            window: window.viewport_size(),
            chat,
            message,
            panel: size(px(self.media_panel_width()), px(PANEL_HEIGHT)),
            click: target.position,
        })
    }

    /// The box of a message's bubble as last painted: a whole album's, for
    /// one of its items, and the row of a message without a bubble.
    fn painted_message(&self, chat_id: ChatId, message_id: MessageId) -> Option<Bounds<Pixels>> {
        let album = self.album_of(chat_id, message_id);
        let grouped = self
            .window_session()
            .and_then(|s| s.loaded_message(chat_id, message_id))
            .map(|m| m.media_album_id)
            .filter(|id| *id != 0 && album.len() > 1);
        let bubble = grouped.map_or(message_id, MessageId);
        let (row, bubble) = crate::ui::vanish::painted_now(ChatMessage::new(chat_id, bubble))?;
        // A service message has no bubble: its row is kept clear.
        Some(bubble.unwrap_or(row))
    }

    /// Settings, "Quick reaction": the full selector, for Premium.
    pub(in crate::ui) fn open_quick_reaction_selector(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pickers.reaction_search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        self.retry_reaction_art();
        self.enter_selector_mode(PanelMode::QuickReaction(position));
        if let Some(live) = self.window_client_mut() {
            // Loads the installed custom emoji packs.
            let _ = live.driver.open_media_panel();
        }
        cx.notify();
    }

    /// In reaction mode a cell reacts (and closes) instead of inserting.
    pub(in crate::ui) fn react_from_panel(
        &mut self,
        choice: quill::state::ReactionChoice,
        from: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        // A cell draws an emoji with U+FE0F; the reaction goes by the name
        // TDLib offered it under, or a pick is refused.
        let choice = match (choice, self.window_session()) {
            (quill::state::ReactionChoice::Emoji(shown), Some(session)) => {
                let target = self.pickers.media_panel.reaction();
                let name = session.reaction_name(target.map(|t| (t.chat_id, t.message_id)), &shown);
                quill::state::ReactionChoice::Emoji(name)
            }
            (choice, _) => choice,
        };
        if self.pickers.media_panel.quick_reaction() {
            self.set_default_reaction(choice, cx);
            self.close_media_panel(cx);
            return true;
        }
        let Some(target) = self.pickers.media_panel.reaction() else {
            return false;
        };
        // React first: the Premium gate reads the message's options, which
        // closing the panel forgets.
        self.pick_reaction(target.chat_id, target.message_id, choice, from, cx);
        self.close_media_panel(cx);
        true
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "selector_open_tests.rs"]
mod tests;
