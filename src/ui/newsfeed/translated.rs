//! The text a For You post shows: translated by the account's rules
//! (`translateNewsfeedMessages`), with a line saying so and the way to the
//! original.
#![deny(clippy::indexing_slicing)]

use super::super::app::QuillApp;
use super::media::{post_body_source, post_body_with_entities};
use gpui_kit::component::button::*;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::lang::{keys, tr, tr_with};
use quill::state::{PostKey, PostText, PostTranslation};
use quill::telegram::envelope::{NewsfeedRecommendation, ParsedMessage};
use quill::text::TextEntity;
use quill::translate::language_native_name;

/// Whether a post's text is the translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BodyStage {
    Original,
    Translating,
    Translated {
        from: Option<&'static str>,
    },
    /// Translated, but the reader asked for the original.
    OriginalAsked,
}

/// What a card draws of a post's text.
pub(super) struct PostBody {
    pub text: String,
    pub entities: Vec<TextEntity>,
    pub stage: BodyStage,
    /// The message the text is from.
    key: PostKey,
}

impl QuillApp {
    pub(super) fn newsfeed_post_body(
        &self,
        messages: &[ParsedMessage],
        recommendation: Option<NewsfeedRecommendation>,
    ) -> PostBody {
        let source = post_body_source(messages).filter(|_| recommendation.is_some());
        let shown = source.and_then(|(message, text, _)| {
            let key = (message.chat_id.0, message.id.0);
            Some((
                key,
                self.main_session()?.newsfeed.post_translation(key, text),
            ))
        });
        let (stage, key) = match shown {
            None => (BodyStage::Original, (0, 0)),
            Some((key, PostTranslation::Original)) => (BodyStage::Original, key),
            Some((key, PostTranslation::Translating)) => (BodyStage::Translating, key),
            Some((key, PostTranslation::Translated { .. }))
                if self.newsfeed.original_posts.contains(&key) =>
            {
                (BodyStage::OriginalAsked, key)
            }
            Some((key, PostTranslation::Translated { text, from })) => {
                return PostBody {
                    text: text.text.clone(),
                    entities: text.entities.clone(),
                    stage: BodyStage::Translated { from },
                    key,
                };
            }
        };
        let (text, entities) = post_body_with_entities(messages);
        PostBody {
            text,
            entities,
            stage,
            key,
        }
    }

    /// The line under a post that is (being) translated.
    pub(super) fn newsfeed_translation_line(
        &self,
        body: &PostBody,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let key = body.key;
        let (text, button) = match body.stage {
            BodyStage::Original => return None,
            BodyStage::Translating => (Some(tr(keys::NEWS_TRANSLATING).to_string()), None),
            BodyStage::Translated { from } => (
                Some(from.map_or_else(
                    || tr(keys::NEWS_TRANSLATED).to_string(),
                    |from| {
                        let language = language_native_name(from);
                        tr_with(keys::NEWS_TRANSLATED_FROM, &[("language", &language)])
                    },
                )),
                Some(tr(keys::TRANSLATE_SHOW_ORIGINAL)),
            ),
            BodyStage::OriginalAsked => (None, Some(tr(keys::CONTEXT_TRANSLATE))),
        };
        // Posts of different channels can share a message id.
        let id = format!("{}-{}", key.0, key.1);
        let toggle = SharedString::from(format!("newsfeed-translation-toggle-{id}"));
        let id = SharedString::from(format!("newsfeed-translation-{id}"));
        Some(
            div()
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .test_support()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_2()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .children(text)
                .when_some(button, |line, label| {
                    line.child(Button::new(toggle).label(label).xsmall().ghost().on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_newsfeed_original(key, cx);
                        }),
                    ))
                })
                .into_any_element(),
        )
    }

    pub(super) fn toggle_newsfeed_original(&mut self, key: PostKey, cx: &mut Context<Self>) {
        self.record_newsfeed_activity();
        let originals = &mut self.newsfeed.original_posts;
        if !originals.remove(&key) {
            originals.insert(key);
        }
        cx.notify();
    }

    /// Asks for the translations the recommended posts drawn still need,
    /// in their order: one batch, the next when it is answered.
    pub(super) fn translate_newsfeed_posts(&mut self, shown: &[ParsedMessage]) {
        let Some(live) = self.main_client_mut() else {
            return;
        };
        if !live.driver.session.newsfeed.translation_rules().is_on() {
            return;
        }
        let mut posts: Vec<PostText<'_>> = Vec::new();
        let mut album = 0;
        for message in shown {
            // An album shows the first caption it has.
            if message.media_album_id != 0 && message.media_album_id == album {
                continue;
            }
            if let Some((_, text, entities)) = post_body_source(std::slice::from_ref(message)) {
                album = message.media_album_id;
                posts.push(PostText {
                    key: (message.chat_id.0, message.id.0),
                    text,
                    entities,
                });
            }
        }
        // One that cannot go out is not asked again until the Newsfeed
        // reopens: the posts show as they are.
        let _ = live.driver.translate_newsfeed_posts(&posts);
    }
}
