//! The channels hidden from the recommended feed (`getNewsfeedHiddenChats`),
//! as the Newsfeed settings list them.
use crate::ids::RequestId;
use crate::state::fetch::{ChangeNote, Fetch};
use crate::telegram::envelope::NewsfeedHiddenChats;

/// Which page of the list a `getNewsfeedHiddenChats` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HiddenPage {
    /// From the start: the list is replaced.
    First,
    /// After the last channel held.
    More,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HiddenChannels {
    /// What the list is searched for; empty lists every hidden channel.
    pub query: String,
    /// The pages held as one, with the offset of the next.
    pub list: Fetch<NewsfeedHiddenChats>,
    /// The last refused "Unhide".
    pub note: ChangeNote,
}

impl HiddenChannels {
    /// The offset `page` starts at; `None` when there is nothing to ask:
    /// the list ended, or a page is in flight.
    pub(crate) fn offset(&self, page: HiddenPage) -> Option<String> {
        match page {
            HiddenPage::First => Some(String::new()),
            HiddenPage::More if self.list.is_loading() => None,
            HiddenPage::More => self
                .list
                .data()
                .map(|list| list.next_offset.clone())
                .filter(|offset| !offset.is_empty()),
        }
    }

    pub(crate) fn answered(
        &mut self,
        page: HiddenPage,
        request: RequestId,
        answer: NewsfeedHiddenChats,
    ) {
        if !self.list.waits_for(request) {
            return;
        }
        let list = match (page, self.list.data_mut().map(std::mem::take)) {
            (HiddenPage::More, Some(mut held)) => {
                for chat in answer.chats {
                    if !held.chats.iter().any(|old| old.chat_id == chat.chat_id) {
                        held.chats.push(chat);
                    }
                }
                held.total_count = answer.total_count;
                held.next_offset = answer.next_offset;
                held
            }
            _ => answer,
        };
        self.list.answered(Some(request), list);
    }

    /// The server shows `chat_id` again: it leaves the list. A page in
    /// flight may still name it, so the list is then owed a refetch.
    /// `true` when it is.
    pub(crate) fn shown_again(&mut self, chat_id: i64) -> bool {
        if let Some(list) = self.list.data_mut() {
            let before = list.chats.len();
            list.chats.retain(|chat| chat.chat_id != chat_id);
            if list.chats.len() < before {
                list.total_count = list.total_count.saturating_sub(1).max(0);
            }
        }
        let stale = self.list.is_loading();
        if stale {
            self.list.outdate();
        }
        stale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::envelope::NewsfeedHiddenChat;

    fn page(ids: &[i64], total: i32, next: &str) -> NewsfeedHiddenChats {
        NewsfeedHiddenChats {
            total_count: total,
            chats: ids
                .iter()
                .map(|id| NewsfeedHiddenChat {
                    chat_id: *id,
                    hide_date: 1,
                })
                .collect(),
            next_offset: next.into(),
        }
    }

    fn ids(hidden: &HiddenChannels) -> Vec<i64> {
        let list = hidden.list.data().unwrap();
        list.chats.iter().map(|chat| chat.chat_id).collect()
    }

    #[test]
    fn pages_append_in_order_and_end() {
        let mut hidden = HiddenChannels::default();
        assert_eq!(hidden.offset(HiddenPage::More), None);
        hidden.list.begin_with(RequestId(1));
        assert_eq!(hidden.offset(HiddenPage::More), None, "in flight");
        hidden.answered(HiddenPage::First, RequestId(9), page(&[7], 1, ""));
        assert!(hidden.list.data().is_none(), "another request's answer");
        hidden.answered(HiddenPage::First, RequestId(1), page(&[1, 2], 3, "next"));
        assert_eq!(hidden.offset(HiddenPage::More).as_deref(), Some("next"));
        hidden.list.begin_with(RequestId(2));
        hidden.answered(HiddenPage::More, RequestId(2), page(&[2, 3], 3, ""));
        assert_eq!(ids(&hidden), [1, 2, 3]);
        assert_eq!(hidden.offset(HiddenPage::More), None, "the end");
    }

    #[test]
    fn a_channel_shown_again_leaves_and_a_page_in_flight_is_asked_again() {
        let mut hidden = HiddenChannels::default();
        hidden.list.begin_with(RequestId(1));
        hidden.answered(HiddenPage::First, RequestId(1), page(&[1, 2], 5, "next"));
        assert!(!hidden.shown_again(1));
        assert_eq!(ids(&hidden), [2]);
        assert_eq!(hidden.list.data().unwrap().total_count, 4);
        hidden.list.begin_with(RequestId(2));
        assert!(hidden.shown_again(2));
        assert!(hidden.list.wants_fetch());
        hidden.answered(HiddenPage::More, RequestId(2), page(&[2], 4, ""));
        assert!(ids(&hidden).is_empty(), "the stale page is dropped");
    }
}
