//! Connect driver: how recommended Newsfeed posts are translated and the
//! list of channels hidden from the recommended feed.
use super::*;
use crate::ids::RequestId;
use crate::state::fetch::Fetch;
use crate::state::{HiddenPage, NewsfeedPurpose, PostText, RequestPurpose};
use crate::telegram::envelope::NewsfeedTranslationRules;
use crate::telegram::requests::{
    NEWSFEED_HIDDEN_CHATS_PAGE_MAX, get_newsfeed_hidden_chats,
    set_recommended_newsfeed_translation_settings, translate_newsfeed_messages,
};

impl<S: JsonSender> ConnectDriver<S> {
    /// `setRecommendedNewsfeedTranslationSettings`: the language recommended
    /// posts are translated to (empty: off) and the languages left alone,
    /// here and on the account's other devices.
    pub fn set_newsfeed_translation(
        &mut self,
        rules: NewsfeedTranslationRules,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        if !self.chats_path_active() {
            return Err(ConnectSendError::InvalidRequest);
        }
        if !self.session.newsfeed_available() || *self.session.newsfeed.translation_rules() == rules
        {
            return Ok(None);
        }
        let purpose = RequestPurpose::Newsfeed(NewsfeedPurpose::SetTranslation);
        let extra = self.session.request(purpose, None);
        let json = set_recommended_newsfeed_translation_settings(
            extra,
            &rules.language_code,
            &rules.do_not_translate,
        );
        let sent = self.send_json_request(extra, &json)?;
        self.session.newsfeed.translation_changes.begin(sent, rules);
        Ok(Some(sent))
    }

    /// `translateNewsfeedMessages`: the next batch of the recommended posts
    /// shown (in their order) that the account's rules translate. Nothing
    /// goes out while a batch is in flight or when every post is settled.
    pub fn translate_newsfeed_posts(
        &mut self,
        shown: &[PostText<'_>],
    ) -> Result<Option<RequestId>, ConnectSendError> {
        if !self.chats_path_active() {
            return Err(ConnectSendError::InvalidRequest);
        }
        if !self.session.newsfeed_available() {
            return Ok(None);
        }
        let rules = self.session.newsfeed.translation_rules().clone();
        let mut translations = std::mem::take(&mut self.session.newsfeed.translations);
        let asked = translations.ask(&rules, shown, |posts| {
            let purpose = RequestPurpose::Newsfeed(NewsfeedPurpose::TranslatePosts);
            let extra = self.session.request(purpose, None);
            let json = translate_newsfeed_messages(extra, posts, &rules.language_code)
                .ok_or(ConnectSendError::InvalidRequest)?;
            self.send_json_request(extra, &json)
        });
        self.session.newsfeed.translations = translations;
        asked
    }

    /// `getNewsfeedHiddenChats`: the channels hidden from the recommended
    /// feed whose title or username matches `query`, from the start. A new
    /// ask replaces the one in flight.
    pub fn fetch_newsfeed_hidden_chats(
        &mut self,
        query: &str,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        let hidden = &mut self.session.newsfeed.hidden_channels;
        let query = query.trim();
        if hidden.query != query {
            hidden.query = query.to_string();
            hidden.list = Fetch::Idle;
        }
        self.fetch_hidden_page(HiddenPage::First)
    }

    /// The next page of the list held.
    pub fn fetch_more_newsfeed_hidden_chats(
        &mut self,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        self.fetch_hidden_page(HiddenPage::More)
    }

    fn fetch_hidden_page(
        &mut self,
        page: HiddenPage,
    ) -> Result<Option<RequestId>, ConnectSendError> {
        if !self.chats_path_active() {
            return Err(ConnectSendError::InvalidRequest);
        }
        let hidden = &self.session.newsfeed.hidden_channels;
        let Some(offset) = hidden.offset(page) else {
            return Ok(None);
        };
        let query = hidden.query.clone();
        if !self.session.newsfeed_available() {
            return Ok(None);
        }
        let purpose = RequestPurpose::Newsfeed(NewsfeedPurpose::GetHiddenChats { page });
        let extra = self.session.request(purpose, None);
        let json =
            get_newsfeed_hidden_chats(extra, &query, &offset, NEWSFEED_HIDDEN_CHATS_PAGE_MAX);
        let list = &mut self.session.newsfeed.hidden_channels.list;
        list.begin_with(extra);
        match self.send_json_request(extra, &json) {
            Ok(extra) => Ok(Some(extra)),
            Err(err) => {
                let list = &mut self.session.newsfeed.hidden_channels.list;
                *list = list.take_data().map_or(Fetch::Idle, Fetch::Ready);
                Err(err)
            }
        }
    }
}
