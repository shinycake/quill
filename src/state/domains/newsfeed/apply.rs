//! Applies the Newsfeed updates and the answers to the Newsfeed requests.
//! `getNewsfeed` (`messages`), `reportNewsfeedSponsoredMessage`
//! (`ReportSponsoredResult`) and `toggleChatIsHiddenFromChatLists`
//! (`ChatJoinResult`) answer with types other domains parse; the hub sends
//! every answer to a Newsfeed request here by its purpose.
use crate::state::*;
use crate::telegram::envelope::{
    GroupsPayload, MessagesPayload, NewsfeedPayload, NewsfeedRecommendations,
    NewsfeedSponsoredMessages,
};

impl Session {
    /// Applies a Newsfeed payload that is not the answer to a Newsfeed
    /// request (an update, or an answer whose request is gone); called by [`Session::apply_payload`].
    pub(crate) fn apply_newsfeed_payload(
        &mut self,
        payload: NewsfeedPayload,
        pending: Option<&PendingRequest>,
        _extra: Option<RequestId>,
        seq: u64,
    ) {
        match payload {
            NewsfeedPayload::UpdateReadPosition(read_position) => {
                self.newsfeed.read_position = Some(read_position);
            }
            NewsfeedPayload::UpdateSettings(settings) => self.newsfeed.apply_settings(settings),
            NewsfeedPayload::Recommendations(_)
            | NewsfeedPayload::InterestCategories(_)
            | NewsfeedPayload::SponsoredMessages(_)
            | NewsfeedPayload::HiddenChats(_)
            | NewsfeedPayload::TranslatedTexts(_) => {
                self.diagnostics.record(Diagnostic {
                    category: "reducer",
                    type_name: Some("newsfeed".into()),
                    extra: pending.map(|p| p.id.0),
                    seq: Some(seq),
                    note: "newsfeed-answer-unasked",
                });
            }
        }
    }

    /// The answer to a Newsfeed request, whatever domain parsed it. Only
    /// the stage that holds the request takes it.
    pub(crate) fn apply_newsfeed_answer(
        &mut self,
        purpose: NewsfeedPurpose,
        payload: EnvelopePayload,
        pending: &PendingRequest,
        seq: u64,
    ) {
        let asked = pending.id;
        match (purpose, payload) {
            (
                NewsfeedPurpose::GetFeed { page },
                EnvelopePayload::Messages(MessagesPayload::Messages { messages, .. }),
            ) => self.apply_feed_page(page, asked, messages),
            (
                NewsfeedPurpose::GetRecommended { append, .. },
                EnvelopePayload::Newsfeed(NewsfeedPayload::Recommendations(list)),
            ) => self.apply_recommended(append, asked, list),
            (
                NewsfeedPurpose::SearchRecommended,
                EnvelopePayload::Newsfeed(NewsfeedPayload::Recommendations(results)),
            ) => {
                for item in &results.items {
                    for message in item.messages() {
                        self.remember_message_files(&message.files);
                    }
                }
                if let RecommendedSearch::Loading { query, request } = &mut self.newsfeed.search
                    && *request == asked
                {
                    let query = std::mem::take(query);
                    self.newsfeed.search = RecommendedSearch::Ready { query, results };
                }
            }
            (
                NewsfeedPurpose::GetInterestCategories,
                EnvelopePayload::Newsfeed(NewsfeedPayload::InterestCategories(categories)),
            ) => {
                self.newsfeed.interests.answered(Some(asked), categories);
            }
            (NewsfeedPurpose::SetInterestCategories, EnvelopePayload::Ok) => {
                if let InterestSave::Saving {
                    request,
                    category_ids,
                } = &mut self.newsfeed.interest_save
                    && *request == asked
                {
                    let chosen = std::mem::take(category_ids);
                    self.newsfeed.interest_save = InterestSave::Idle;
                    if let Some(interests) = self.newsfeed.interests.data_mut() {
                        interests.selected_category_ids = chosen;
                    }
                }
            }
            (
                NewsfeedPurpose::GetSponsored {
                    for_recommendations,
                },
                EnvelopePayload::Newsfeed(NewsfeedPayload::SponsoredMessages(ads)),
            ) => self.apply_newsfeed_ads(for_recommendations, asked, ads),
            (
                NewsfeedPurpose::ReportSponsored { message_id },
                EnvelopePayload::Messages(MessagesPayload::ReportSponsoredResult(result)),
            ) => {
                let hide = matches!(
                    result,
                    ReportSponsoredResult::Ok | ReportSponsoredResult::AdsHidden
                );
                if let Some(report) = self.newsfeed.reports.get_mut(&message_id)
                    && report.answered(Some(asked), result)
                    && hide
                {
                    self.drop_newsfeed_ad(message_id);
                }
            }
            (
                NewsfeedPurpose::ToggleHiddenFromChatLists { chat_id, is_hidden },
                EnvelopePayload::Groups(GroupsPayload::JoinChatResult(result)),
            ) => {
                self.newsfeed
                    .outcomes
                    .push_back(NewsfeedOutcome::HiddenToggled {
                        chat_id,
                        is_hidden,
                        result,
                    });
            }
            (NewsfeedPurpose::SetSources, EnvelopePayload::Ok) => {
                // `updateNewsfeedSettings` came before this `ok`, or the
                // sources are the ones held; the feed waited for both.
                self.newsfeed
                    .outcomes
                    .push_back(NewsfeedOutcome::SourcesChanged);
            }
            (NewsfeedPurpose::SetChatHidden { chat_id, is_hidden }, EnvelopePayload::Ok) => {
                let newsfeed = &mut self.newsfeed;
                newsfeed.hidden_channels.note.settled(asked);
                if is_hidden {
                    newsfeed.hidden_chats.insert(chat_id);
                    // The list is asked again when it opens.
                    newsfeed.hidden_channels.list.outdate();
                } else {
                    newsfeed.hidden_chats.remove(&chat_id);
                    newsfeed.hidden_channels.shown_again(chat_id);
                    newsfeed
                        .outcomes
                        .push_back(NewsfeedOutcome::ChatShown { chat_id });
                }
            }
            (
                NewsfeedPurpose::TranslatePosts,
                EnvelopePayload::Newsfeed(NewsfeedPayload::TranslatedTexts(texts)),
            ) => self.newsfeed.translations.answered(asked, texts),
            (
                NewsfeedPurpose::GetHiddenChats { page },
                EnvelopePayload::Newsfeed(NewsfeedPayload::HiddenChats(answer)),
            ) => {
                self.newsfeed.hidden_channels.answered(page, asked, answer);
            }
            (
                NewsfeedPurpose::Read
                | NewsfeedPurpose::SetRecommendedTab
                | NewsfeedPurpose::SetExpandedView
                | NewsfeedPurpose::SetTranslation
                | NewsfeedPurpose::SetMessageInterest { .. }
                | NewsfeedPurpose::SendEvent
                | NewsfeedPurpose::ViewSponsored { .. }
                | NewsfeedPurpose::ClickSponsored { .. }
                | NewsfeedPurpose::SendViewMetrics,
                EnvelopePayload::Ok,
            ) => {}
            (_, EnvelopePayload::Error(err)) => {
                self.apply_newsfeed_error(&err, Some(pending), Some(asked), seq);
            }
            (_, _) => {
                // An answer of a kind the request does not give: what waits
                // for it must not wait for good.
                self.diagnostics.record(Diagnostic {
                    category: "reducer",
                    type_name: None,
                    extra: Some(asked.0),
                    seq: Some(seq),
                    note: "newsfeed-answer-mismatch",
                });
                let err = TdError::from_code(LOST_REQUEST_ERROR_CODE);
                self.apply_newsfeed_error(&err, Some(pending), Some(asked), seq);
            }
        }
    }

    fn apply_feed_page(&mut self, page: FeedPage, asked: RequestId, messages: Vec<ParsedMessage>) {
        if !self.newsfeed.feed.page.waits_for(asked) {
            return;
        }
        for message in &messages {
            self.remember_message_files(&message.files);
        }
        let feed = &mut self.newsfeed.feed;
        let mut cursor = feed.cursor();
        let replace = matches!(page, FeedPage::Newest | FeedPage::FromRead);
        let added = feed.merge(replace, messages);
        let edge = if added == 0 {
            FeedEdge::End
        } else {
            FeedEdge::More
        };
        match page {
            FeedPage::Newest => {
                cursor = FeedCursor {
                    older: edge,
                    newer: FeedEdge::End,
                }
            }
            FeedPage::FromRead => {
                cursor = FeedCursor {
                    older: edge,
                    newer: edge,
                }
            }
            FeedPage::Older => cursor.older = edge,
            FeedPage::Newer => cursor.newer = edge,
        }
        feed.page.answered(Some(asked), cursor);
    }

    fn apply_recommended(&mut self, append: bool, asked: RequestId, list: NewsfeedRecommendations) {
        if !self.newsfeed.recommended.waits_for(asked) {
            return;
        }
        for item in &list.items {
            for message in item.messages() {
                self.remember_message_files(&message.files);
            }
        }
        let mut lists = if append {
            self.newsfeed
                .recommended
                .data_mut()
                .map(std::mem::take)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        lists.push(list);
        self.newsfeed.recommended.answered(Some(asked), lists);
    }

    fn apply_newsfeed_ads(
        &mut self,
        for_recommendations: bool,
        asked: RequestId,
        ads: NewsfeedSponsoredMessages,
    ) {
        let slot = self.newsfeed.sponsored_mut(for_recommendations);
        if *slot != (NewsfeedSponsored::Loading { request: asked }) {
            return;
        }
        *slot = if ads.messages.is_empty() {
            NewsfeedSponsored::Exhausted
        } else {
            NewsfeedSponsored::Ready(NewsfeedAds {
                messages: ads.messages,
                messages_before_first: ads.messages_before_first,
                messages_between: ads.messages_between,
            })
        };
        self.remember_files(&ads.files);
    }

    /// A reported or hidden ad leaves both feeds.
    fn drop_newsfeed_ad(&mut self, message_id: i64) {
        for for_recommendations in [false, true] {
            if let NewsfeedSponsored::Ready(ads) = self.newsfeed.sponsored_mut(for_recommendations)
            {
                ads.messages.retain(|ad| ad.message_id != message_id);
            }
        }
    }
}
