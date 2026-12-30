//! Share box and forward bar logic (tdesktop `ShareBox`,
//! `HistoryView::ForwardPanel`), kept pure so it is unit tested.
#![deny(clippy::indexing_slicing)]

use crate::composer::{ComposerScheduling, SendOptions};
use crate::ids::{ChatId, TopicId};

/// How the share box sends: its Send button, the "Send without sound" menu
/// entry and the schedule picker (`SendMenu::Action` in tdesktop).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShareSend {
    #[default]
    Normal,
    Silent,
    /// A send time, with its repeat period.
    Scheduled(ComposerScheduling),
}

impl ShareSend {
    /// The `messageSendOptions` the choice maps to.
    pub fn options(self) -> SendOptions {
        match self {
            ShareSend::Normal => SendOptions::default(),
            ShareSend::Silent => SendOptions {
                disable_notification: true,
                ..SendOptions::default()
            },
            ShareSend::Scheduled(scheduling) => SendOptions {
                scheduling,
                ..SendOptions::default()
            },
        }
    }
}

/// What one ticked chat still needs from a send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatSend {
    /// Nothing has gone out: the comment (if any) and the forward are due.
    Due,
    /// The comment landed but the forward did not: a retry sends only the
    /// forward, so the comment is never posted twice.
    CommentSent,
}

/// One ticked destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareTick {
    pub chat: ChatId,
    /// The forum topic (or direct-messages conversation) chosen for the
    /// chat; `TopicId::None` sends to the chat itself.
    pub topic: TopicId,
    /// What a retry still owes it.
    pub stage: ChatSend,
}

/// Destinations ticked in the share box, in tick order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShareSelection {
    chats: Vec<ShareTick>,
}

impl ShareSelection {
    /// Tick or untick `chat`; returns whether it is now ticked.
    pub fn toggle(&mut self, chat: ChatId) -> bool {
        if self.contains(chat) {
            self.untick(chat);
            false
        } else {
            self.tick(chat, TopicId::None);
            true
        }
    }

    /// Tick `chat` with the chosen `topic`; a chat already ticked takes the
    /// new topic and keeps its place and stage.
    pub fn tick(&mut self, chat: ChatId, topic: TopicId) {
        match self.chats.iter_mut().find(|tick| tick.chat == chat) {
            Some(tick) => tick.topic = topic,
            None => self.chats.push(ShareTick {
                chat,
                topic,
                stage: ChatSend::Due,
            }),
        }
    }

    pub fn untick(&mut self, chat: ChatId) {
        self.chats.retain(|tick| tick.chat != chat);
    }

    pub fn contains(&self, chat: ChatId) -> bool {
        self.chats.iter().any(|tick| tick.chat == chat)
    }

    /// The topic ticked for `chat`, if the chat is ticked.
    pub fn topic_of(&self, chat: ChatId) -> Option<TopicId> {
        self.chats
            .iter()
            .find(|tick| tick.chat == chat)
            .map(|tick| tick.topic)
    }

    /// The ticked destinations with what each still needs, in tick order.
    pub fn entries(&self) -> &[ShareTick] {
        &self.chats
    }

    /// The ticked chats, in tick order.
    pub fn chats(&self) -> Vec<ChatId> {
        self.chats.iter().map(|tick| tick.chat).collect()
    }

    /// Keep only the chats the send did not finish, each at the stage it
    /// reached; everything else is done and unticked.
    pub fn keep_unfinished(&mut self, unfinished: &[(ChatId, ChatSend)]) {
        self.chats
            .retain(|tick| unfinished.iter().any(|(id, _)| *id == tick.chat));
        for tick in &mut self.chats {
            if let Some((_, reached)) = unfinished.iter().find(|(id, _)| *id == tick.chat) {
                tick.stage = *reached;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.chats.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chats.is_empty()
    }

    pub fn clear(&mut self) {
        self.chats.clear();
    }

    /// The only ticked chat (the forward bar can follow it).
    pub fn single(&self) -> Option<ChatId> {
        match self.chats.as_slice() {
            [only] => Some(only.chat),
            _ => None,
        }
    }
}

/// The forward bar's two lines: who the messages are from and a preview.
/// tdesktop `ForwardPanel::checkTexts`: hidden sender names say "Sender names
/// removed", two names join with "and", more show the first and a count;
/// one message previews its text, several only count.
pub fn forward_bar_lines(
    senders: &[String],
    count: usize,
    hide_sender: bool,
    preview: &str,
) -> (String, String) {
    let from = match senders {
        _ if hide_sender => "Sender names removed".to_string(),
        [] => "Sender names removed".to_string(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, _, _] => format!("{first} and 2 others"),
        [first, rest @ ..] => format!("{first} and {} others", rest.len()),
    };
    let text = if count < 2 {
        preview.to_string()
    } else {
        format!("{count} forwarded messages")
    };
    (from, text)
}

/// Confirmation after a share box send (tdesktop `lng_share_message_to_*`).
pub fn share_done_label(messages: usize, destinations: &[String]) -> String {
    let noun = if messages == 1 { "Message" } else { "Messages" };
    match destinations {
        [] => format!("{noun} not sent"),
        [one] => format!("{noun} forwarded to {one}."),
        [a, b] => format!("{noun} forwarded to {a} and {b}."),
        many => format!("{noun} forwarded to {} chats.", many.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retry_keeps_each_chat_at_the_stage_it_reached() {
        let mut selection = ShareSelection::default();
        for id in [1, 2, 3] {
            selection.toggle(ChatId(id));
        }
        selection.keep_unfinished(&[
            (ChatId(1), ChatSend::CommentSent),
            (ChatId(2), ChatSend::Due),
        ]);
        let reached: Vec<_> = selection
            .entries()
            .iter()
            .map(|tick| (tick.chat, tick.stage))
            .collect();
        assert_eq!(
            reached,
            [
                (ChatId(1), ChatSend::CommentSent),
                (ChatId(2), ChatSend::Due)
            ]
        );
    }

    #[test]
    fn selection_toggles_in_tick_order() {
        let mut selection = ShareSelection::default();
        assert!(selection.toggle(ChatId(5)));
        assert!(selection.toggle(ChatId(2)));
        assert_eq!(selection.chats(), vec![ChatId(5), ChatId(2)]);
        assert_eq!(selection.single(), None);
        assert!(!selection.toggle(ChatId(5)));
        assert_eq!(selection.single(), Some(ChatId(2)));
        assert!(selection.contains(ChatId(2)));
        selection.clear();
        assert!(selection.is_empty());
    }

    #[test]
    fn a_tick_keeps_its_topic_through_a_retry_and_loses_it_when_unticked() {
        let mut selection = ShareSelection::default();
        selection.tick(ChatId(1), TopicId::forum(4));
        selection.tick(ChatId(2), TopicId::None);
        selection.tick(ChatId(1), TopicId::forum(9));
        assert_eq!(selection.chats(), vec![ChatId(1), ChatId(2)]);
        selection.keep_unfinished(&[(ChatId(1), ChatSend::Due)]);
        assert_eq!(selection.topic_of(ChatId(1)), Some(TopicId::forum(9)));
        assert!(!selection.toggle(ChatId(1)));
        assert_eq!(selection.topic_of(ChatId(1)), None);
    }

    #[test]
    fn send_modes_map_to_options() {
        assert_eq!(ShareSend::Normal.options(), SendOptions::default());
        assert!(ShareSend::Silent.options().disable_notification);
        let scheduled = ShareSend::Scheduled(ComposerScheduling::at(9).repeating(86_400)).options();
        assert_eq!(scheduled.scheduling.repeat_period(), 86_400);
        assert_eq!(
            scheduled.scheduling,
            ComposerScheduling::at(9).repeating(86_400)
        );
        assert!(!scheduled.disable_notification);
    }

    #[test]
    fn forward_bar_wording_follows_tdesktop() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            forward_bar_lines(&names(&["Ada"]), 1, false, "Hi"),
            ("Ada".into(), "Hi".into())
        );
        assert_eq!(
            forward_bar_lines(&names(&["Ada", "Bob"]), 2, false, "Hi"),
            ("Ada and Bob".into(), "2 forwarded messages".into())
        );
        assert_eq!(
            forward_bar_lines(&names(&["Ada", "Bob", "Cy"]), 3, false, "").0,
            "Ada and 2 others"
        );
        assert_eq!(
            forward_bar_lines(&names(&["Ada", "Bob", "Cy", "Di"]), 4, false, "").0,
            "Ada and 3 others"
        );
        assert_eq!(
            forward_bar_lines(&names(&["Ada"]), 1, true, "Hi").0,
            "Sender names removed"
        );
    }

    #[test]
    fn done_label_names_one_or_two_chats_then_counts() {
        let n = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            share_done_label(1, &n(&["Ada"])),
            "Message forwarded to Ada."
        );
        assert_eq!(
            share_done_label(2, &n(&["Ada", "Bob"])),
            "Messages forwarded to Ada and Bob."
        );
        assert_eq!(
            share_done_label(1, &n(&["A", "B", "C"])),
            "Message forwarded to 3 chats."
        );
    }
}
