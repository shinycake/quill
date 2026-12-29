//! Automatic translation of recommended posts (`translateNewsfeedMessages`),
//! by the account's rules: one batch at a time, each post asked once per set
//! of rules, as tdesktop's `NewsTranslator` does.
use crate::ids::RequestId;
use crate::telegram::envelope::{NewsfeedTranslatedText, NewsfeedTranslationRules};
use crate::telegram::requests::NEWSFEED_TRANSLATE_MAX;
use crate::text::{TextEntity, TextEntityKind};
use crate::translate::{detect_language, normalize_code};
use std::collections::HashMap;

/// The most characters one request takes, markup counted (`schema/td_api.tl`,
/// `translateNewsfeedMessages`).
const TRANSLATE_CHARS_MAX: usize = 32_000;
/// What one entity adds, at most (tdesktop `NewsTranslator`, `Length`).
const ENTITY_MARKUP: usize = 62;

/// A post is a message of a channel.
pub type PostKey = (i64, i64);

/// The text of a post that may be translated.
#[derive(Debug, Clone, Copy)]
pub struct PostText<'a> {
    pub key: PostKey,
    pub text: &'a str,
    pub entities: &'a [TextEntity],
}

impl PostText<'_> {
    /// Its share of [`TRANSLATE_CHARS_MAX`], never less than the server counts.
    fn length(&self) -> usize {
        let links = self.entities.iter().map(|entity| match &entity.kind {
            TextEntityKind::TextUrl { url } => url.len(),
            _ => 0,
        });
        self.text
            .encode_utf16()
            .count()
            .saturating_add(self.entities.len().saturating_mul(ENTITY_MARKUP))
            .saturating_add(links.sum())
    }
}

/// How the translation of a post ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ended {
    /// The post shows as it is: a language left alone, no words, or nothing
    /// came back.
    Original,
    /// The request was refused or lost: asked again when the Newsfeed reopens.
    Failed,
    Translated {
        text: NewsfeedTranslatedText,
        from: Option<&'static str>,
    },
}

/// A post asked: the text that was sent, so an edited post is not shown with
/// the translation of its old text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    key: PostKey,
    source: String,
    from: Option<&'static str>,
}

/// The one `translateNewsfeedMessages` out at a time.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Batch {
    #[default]
    Idle,
    Asking {
        request: RequestId,
        /// In the order sent: the answer pairs up by position.
        posts: Vec<Asked>,
    },
}

/// What a post shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostTranslation<'a> {
    Original,
    Translating,
    Translated {
        text: &'a NewsfeedTranslatedText,
        from: Option<&'static str>,
    },
}

/// The posts translated under one set of rules.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsfeedTranslations {
    rules: NewsfeedTranslationRules,
    batch: Batch,
    ended: HashMap<PostKey, (String, Ended)>,
}

/// Whether `rules` ask to translate `text`, and the language it is in.
/// Text in a language Quill cannot name is translated, as in tdesktop.
fn wants_translation(rules: &NewsfeedTranslationRules, text: &str) -> Option<Option<&'static str>> {
    if !text.chars().any(char::is_alphabetic) {
        return None;
    }
    let from = detect_language(text);
    let left_alone = from.is_some_and(|from| {
        std::iter::once(&rules.language_code)
            .chain(&rules.do_not_translate)
            .any(|code| normalize_code(code) == Some(from))
    });
    (!left_alone).then_some(from)
}

impl NewsfeedTranslations {
    /// What `post` shows under `rules`.
    pub(crate) fn of(
        &self,
        rules: &NewsfeedTranslationRules,
        key: PostKey,
        source: &str,
    ) -> PostTranslation<'_> {
        if !rules.is_on() || *rules != self.rules {
            return PostTranslation::Original;
        }
        if let Some((held, Ended::Translated { text, from })) = self.ended.get(&key)
            && held == source
        {
            return PostTranslation::Translated { text, from: *from };
        }
        match &self.batch {
            Batch::Asking { posts, .. }
                if posts
                    .iter()
                    .any(|asked| asked.key == key && asked.source == source) =>
            {
                PostTranslation::Translating
            }
            _ => PostTranslation::Original,
        }
    }

    /// The posts of `shown` to ask next under `rules`, in order; empty while
    /// a batch is out. New rules forget what the old ones gave, and the
    /// answer to a batch asked under them is dropped by its request.
    fn next(&mut self, rules: &NewsfeedTranslationRules, shown: &[PostText<'_>]) -> Vec<Asked> {
        if *rules != self.rules {
            *self = Self {
                rules: rules.clone(),
                ..Self::default()
            };
        }
        let mut next: Vec<Asked> = Vec::new();
        if !rules.is_on() || matches!(self.batch, Batch::Asking { .. }) {
            return next;
        }
        let mut room = TRANSLATE_CHARS_MAX;
        for post in shown {
            let known = self
                .ended
                .get(&post.key)
                .is_some_and(|(source, _)| source == post.text);
            if known || next.iter().any(|asked| asked.key == post.key) {
                continue;
            }
            let length = post.length();
            let Some(from) =
                wants_translation(rules, post.text).filter(|_| length <= TRANSLATE_CHARS_MAX)
            else {
                self.ended
                    .insert(post.key, (post.text.to_string(), Ended::Original));
                continue;
            };
            if next.len() == NEWSFEED_TRANSLATE_MAX || length > room {
                break;
            }
            room = room.saturating_sub(length);
            next.push(Asked {
                key: post.key,
                source: post.text.to_string(),
                from,
            });
        }
        next
    }

    /// Takes the next batch and hands its posts to `send`; `None` when there
    /// is nothing to ask. A request that never left counts as refused, so a
    /// redraw does not send it again.
    pub fn ask<E>(
        &mut self,
        rules: &NewsfeedTranslationRules,
        shown: &[PostText<'_>],
        send: impl FnOnce(&[PostKey]) -> Result<RequestId, E>,
    ) -> Result<Option<RequestId>, E> {
        let posts = self.next(rules, shown);
        if posts.is_empty() {
            return Ok(None);
        }
        let keys: Vec<PostKey> = posts.iter().map(|asked| asked.key).collect();
        match send(&keys) {
            Ok(request) => {
                self.batch = Batch::Asking { request, posts };
                Ok(Some(request))
            }
            Err(err) => {
                self.end_all(posts, Ended::Failed);
                Err(err)
            }
        }
    }

    fn end_all(&mut self, posts: Vec<Asked>, ended: Ended) {
        for asked in posts {
            self.ended.insert(asked.key, (asked.source, ended.clone()));
        }
    }

    /// The posts of `request`, when it is the batch out.
    fn take_batch(&mut self, request: RequestId) -> Option<Vec<Asked>> {
        match &mut self.batch {
            Batch::Asking {
                request: out,
                posts,
            } if *out == request => {
                let posts = std::mem::take(posts);
                self.batch = Batch::Idle;
                Some(posts)
            }
            _ => None,
        }
    }

    /// `formattedTexts` answered `request`: one text per post, an empty one
    /// for a post with nothing to show.
    pub fn answered(&mut self, request: RequestId, texts: Vec<NewsfeedTranslatedText>) {
        let Some(posts) = self.take_batch(request) else {
            return;
        };
        let texts = texts.into_iter().map(Some).chain(std::iter::repeat(None));
        for (asked, text) in posts.into_iter().zip(texts) {
            let ended = match text {
                None => Ended::Failed,
                Some(text) if text.text.is_empty() || text.text == asked.source => Ended::Original,
                Some(text) => Ended::Translated {
                    text,
                    from: asked.from,
                },
            };
            self.ended.insert(asked.key, (asked.source, ended));
        }
    }

    /// `request` was refused or lost: its posts show as they are.
    pub(crate) fn failed(&mut self, request: RequestId) {
        if let Some(posts) = self.take_batch(request) {
            self.end_all(posts, Ended::Failed);
        }
    }

    /// The Newsfeed opens again: what failed may be asked again.
    pub(crate) fn retry_failed(&mut self) {
        self.ended
            .retain(|_, (_, ended)| !matches!(ended, Ended::Failed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RU: &str = "Привет, это новости о погоде и дорогах в городе сегодня";
    const EN: &str = "The weather is good today and the roads are open for everyone";

    fn rules(to: &str, skip: &[&str]) -> NewsfeedTranslationRules {
        NewsfeedTranslationRules {
            language_code: to.into(),
            do_not_translate: skip.iter().map(|code| code.to_string()).collect(),
        }
    }

    fn post(id: i64, text: &str) -> PostText<'_> {
        PostText {
            key: (-1, id),
            text,
            entities: &[],
        }
    }

    fn text(text: &str) -> NewsfeedTranslatedText {
        NewsfeedTranslatedText {
            text: text.into(),
            entities: Vec::new(),
        }
    }

    fn ask(
        t: &mut NewsfeedTranslations,
        rules: &NewsfeedTranslationRules,
        shown: &[PostText<'_>],
        request: u64,
    ) -> Vec<PostKey> {
        let mut sent = Vec::new();
        let _ = t.ask(rules, shown, |keys| {
            sent = keys.to_vec();
            Ok::<_, ()>(RequestId(request))
        });
        sent
    }

    #[test]
    fn only_posts_in_other_languages_are_asked_once() {
        let mut t = NewsfeedTranslations::default();
        let to_en = rules("en", &[]);
        let shown = [post(1, EN), post(2, RU), post(3, "123 !!!")];
        assert!(ask(&mut t, &rules("", &[]), &shown, 1).is_empty(), "off");
        assert_eq!(ask(&mut t, &to_en, &shown, 2), [(-1, 2)]);
        assert_eq!(t.of(&to_en, (-1, 2), RU), PostTranslation::Translating);
        assert!(ask(&mut t, &to_en, &shown, 3).is_empty(), "one at a time");
        t.answered(RequestId(2), vec![text("Hello")]);
        assert_eq!(
            t.of(&to_en, (-1, 2), RU),
            PostTranslation::Translated {
                text: &text("Hello"),
                from: Some("ru")
            }
        );
        // The post was edited: its old translation is not shown for it.
        assert_eq!(t.of(&to_en, (-1, 2), "Пока"), PostTranslation::Original);
        assert!(ask(&mut t, &to_en, &shown, 4).is_empty(), "asked once");
        assert!(ask(&mut t, &rules("en", &["ru"]), &shown, 5).is_empty());
    }

    #[test]
    fn new_rules_drop_the_late_answer_of_the_old_ones() {
        let mut t = NewsfeedTranslations::default();
        let shown = [post(2, RU)];
        ask(&mut t, &rules("en", &[]), &shown, 1);
        let to_de = rules("de", &[]);
        assert_eq!(t.of(&to_de, (-1, 2), RU), PostTranslation::Original);
        assert_eq!(ask(&mut t, &to_de, &shown, 2), [(-1, 2)]);
        t.answered(RequestId(1), vec![text("Hello")]);
        assert_eq!(t.of(&to_de, (-1, 2), RU), PostTranslation::Translating);
        t.answered(RequestId(2), vec![text("Hallo")]);
        assert!(matches!(
            t.of(&to_de, (-1, 2), RU),
            PostTranslation::Translated { .. }
        ));
    }

    #[test]
    fn a_refusal_shows_the_original_and_waits_for_a_reopen() {
        let mut t = NewsfeedTranslations::default();
        let to_en = rules("en", &[]);
        let shown = [post(2, RU)];
        ask(&mut t, &to_en, &shown, 1);
        t.failed(RequestId(9));
        assert_eq!(t.of(&to_en, (-1, 2), RU), PostTranslation::Translating);
        t.failed(RequestId(1));
        assert_eq!(t.of(&to_en, (-1, 2), RU), PostTranslation::Original);
        assert!(ask(&mut t, &to_en, &shown, 2).is_empty(), "no retry loop");
        t.retry_failed();
        assert_eq!(ask(&mut t, &to_en, &shown, 3), [(-1, 2)]);
        // An empty text is a post with nothing to translate: not a failure.
        t.answered(RequestId(3), vec![text("")]);
        t.retry_failed();
        assert!(ask(&mut t, &to_en, &shown, 4).is_empty());
        // A request that never left is not sent again by the next redraw.
        let mut t = NewsfeedTranslations::default();
        assert_eq!(t.ask(&to_en, &shown, |_| Err(())), Err(()));
        assert!(ask(&mut t, &to_en, &shown, 5).is_empty());
    }

    #[test]
    fn a_batch_keeps_the_limits_of_the_method() {
        let mut t = NewsfeedTranslations::default();
        let to_en = rules("en", &[]);
        let many: Vec<_> = (0..25).map(|id| post(id, RU)).collect();
        assert_eq!(ask(&mut t, &to_en, &many, 1).len(), NEWSFEED_TRANSLATE_MAX);
        t.answered(RequestId(1), vec![text("Hi"); NEWSFEED_TRANSLATE_MAX]);
        assert_eq!(ask(&mut t, &to_en, &many, 2).len(), 5);

        let mut t = NewsfeedTranslations::default();
        let long = "слово ".repeat(3_000);
        let huge = "слово ".repeat(6_000);
        let shown = [post(1, &huge), post(2, &long), post(3, &long)];
        // Too long for any request, then one that fits, then no room left.
        assert_eq!(ask(&mut t, &to_en, &shown, 1), [(-1, 2)]);
    }
}
