//! Which language is spoken: when to ask the language model, and when its
//! answer is sure enough to follow (the table in tinyasr's INTEGRATION.md,
//! which Telegram Desktop's `speech_routing.cpp` uses too).
#![deny(clippy::indexing_slicing)]

use super::SAMPLE_RATE;
use std::collections::BTreeMap;

/// Speech heard (ms) at which the language is asked again: later answers
/// are better and may correct an earlier one.
const STEPS: [usize; 5] = [1_000, 2_000, 5_000, 10_000, 20_000];
/// Once a language was followed, another one must be at least this sure.
const SWITCH_AT: f32 = 0.8;
/// At the end of the speech the best guess is taken from here up.
const FINAL_AT: f32 = 0.4;
/// Less speech than this (ms) says nothing, even at the end.
const FINAL_MIN: usize = 500;

/// The language a code belongs to, as the models name it: `uz-Cyrl` is `uz`,
/// and a system's `nb-NO` is `no`.
pub fn base_of(code: &str) -> String {
    let mut parts = code.split(['-', '_']);
    let first = parts.next().unwrap_or(code).to_ascii_lowercase();
    match first.as_str() {
        "nb" | "nn" => "no",
        "iw" => "he",
        "in" => "id",
        "ckb" | "kmr" => "ku",
        "prs" => "fa",
        "zh" if parts
            .next()
            .is_some_and(|part| part.eq_ignore_ascii_case("yue")) =>
        {
            "yue"
        }
        "cmn" => "zh",
        first => first,
    }
    .to_owned()
}

/// The variant a keyboard or the system asks for with `tag`, where its
/// language has more than one. An Arabic region is no choice of a dialect.
fn variant_of(tag: &str) -> Option<&'static str> {
    let tag = tag.split(['.', '@']).next()?.to_ascii_lowercase();
    let mut parts = tag.split(['-', '_']);
    let first = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    let has = |names: &[&str]| rest.iter().any(|part| names.contains(part));
    Some(match first {
        "nn" => "no-Nynorsk",
        "nb" => "no-Bokmål",
        "no" if has(&["nynorsk", "nyn"]) => "no-Nynorsk",
        "no" => "no-Bokmål",
        "zh" | "cmn" if has(&["hant", "tw", "hk", "mo"]) && !has(&["hans"]) => "zh-Hant",
        "zh" | "cmn" => "zh-Hans",
        "sr" if has(&["latn", "latin"]) => "sr-Latn",
        "sr" => "sr",
        "uz" if has(&["cyrl"]) => "uz-Cyrl",
        "uz" => "uz-Latn",
        "ckb" => "ku-Sorani",
        "ku" if has(&["arab", "iq", "ir"]) => "ku-Sorani",
        "ku" | "kmr" => "ku-Kurmanji",
        _ => return None,
    })
}

/// By language, the variant to start with: that of the first of `tags` (the
/// keyboards', then the system's) which says one.
pub fn variants_of(tags: impl IntoIterator<Item = String>) -> BTreeMap<String, String> {
    let mut variants = BTreeMap::new();
    for tag in tags {
        if let Some(code) = variant_of(&tag) {
            variants
                .entry(base_of(&tag))
                .or_insert_with(|| code.to_owned());
        }
    }
    variants
}

/// An answer of the language model.
#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    pub base: String,
    pub probability: f32,
}

/// When the language is asked next, and what its answers did so far.
#[derive(Debug, Clone, Default)]
pub struct Detector {
    /// How many of [`STEPS`] were answered.
    answered: usize,
    /// Samples the speech cannot reach the next step before.
    not_before: usize,
    confirmed: Option<String>,
}

fn millis(samples: usize) -> usize {
    samples / (SAMPLE_RATE as usize / 1_000)
}

fn samples(millis: usize) -> usize {
    millis * (SAMPLE_RATE as usize / 1_000)
}

impl Detector {
    /// Whether `heard` samples may hold enough speech for the next step.
    /// Only then is the audio searched for speech.
    pub fn may_be_due(&self, heard: usize) -> bool {
        STEPS
            .get(self.answered)
            .is_some_and(|step| heard >= samples(*step).max(self.not_before))
    }

    /// `speech` of the `heard` samples is speech: whether to ask now.
    pub fn is_due(&mut self, heard: usize, speech: usize) -> bool {
        let Some(step) = STEPS.get(self.answered) else {
            return false;
        };
        if millis(speech) >= *step {
            return true;
        }
        self.not_before = heard + samples(*step).saturating_sub(speech);
        false
    }

    /// The answer after `speech` samples of speech: the language to follow,
    /// if it is sure enough.
    pub fn answered(&mut self, speech: usize, guess: Option<Guess>) -> Option<String> {
        let heard = millis(speech);
        self.answered = STEPS.iter().filter(|step| **step <= heard).count();
        let guess = guess?;
        let sure = match heard {
            0..1_000 => return None,
            1_000..2_000 => 0.85,
            2_000..5_000 => 0.75,
            _ => 0.6,
        };
        let sure = match &self.confirmed {
            Some(base) if *base != guess.base => SWITCH_AT.max(sure),
            _ => sure,
        };
        if guess.probability < sure {
            return None;
        }
        self.confirmed = Some(guess.base.clone());
        Some(guess.base)
    }

    /// A sure answer came before the speech ended: no last question.
    pub fn is_confirmed(&self) -> bool {
        self.confirmed.is_some()
    }

    /// Whether `speech` samples are enough for a last question.
    pub fn final_due(speech: usize) -> bool {
        millis(speech) >= FINAL_MIN
    }

    /// The last answer: the language to follow, and whether it was sure
    /// enough to start the next dictation with.
    pub fn settled(&mut self, guess: Option<Guess>) -> Option<(String, bool)> {
        let guess = guess.filter(|guess| guess.probability >= FINAL_AT)?;
        let sure = guess.probability >= 0.6;
        if sure {
            self.confirmed = Some(guess.base.clone());
        }
        Some((guess.base, sure))
    }

    /// A new stretch of the same recording: asked again from its start, but
    /// what was confirmed stays confirmed.
    pub fn restart(&mut self) {
        self.answered = 0;
        self.not_before = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guess(base: &str, probability: f32) -> Option<Guess> {
        Some(Guess {
            base: base.into(),
            probability,
        })
    }

    #[test]
    fn short_speech_must_be_surer() {
        let mut detector = Detector::default();
        assert_eq!(detector.answered(samples(1_000), guess("it", 0.8)), None);
        assert_eq!(
            detector.answered(samples(2_000), guess("it", 0.8)),
            Some("it".into())
        );
        // A later answer corrects it only when it is surer still.
        assert_eq!(detector.answered(samples(5_000), guess("es", 0.7)), None);
        assert_eq!(
            detector.answered(samples(10_000), guess("es", 0.9)),
            Some("es".into())
        );
    }

    #[test]
    fn the_language_is_asked_at_each_step_and_not_after_the_last() {
        let mut detector = Detector::default();
        assert!(!detector.may_be_due(samples(900)));
        assert!(detector.may_be_due(samples(1_000)));
        // Half of it was silence: nothing to ask before the rest is heard.
        assert!(!detector.is_due(samples(1_000), samples(400)));
        assert!(!detector.may_be_due(samples(1_500)));
        assert!(detector.may_be_due(samples(1_600)));
        assert!(detector.is_due(samples(1_600), samples(1_000)));
        detector.answered(samples(1_000), None);
        assert!(!detector.may_be_due(samples(1_900)));
        detector.answered(samples(20_000), None);
        assert!(!detector.may_be_due(samples(100_000)));
    }

    #[test]
    fn the_last_answer_takes_a_fair_guess_but_remembers_only_a_sure_one() {
        let mut detector = Detector::default();
        assert_eq!(detector.settled(guess("it", 0.3)), None);
        assert_eq!(
            detector.settled(guess("it", 0.5)),
            Some(("it".into(), false))
        );
        assert!(!detector.is_confirmed());
        assert_eq!(
            detector.settled(guess("it", 0.7)),
            Some(("it".into(), true))
        );
        assert!(detector.is_confirmed());
        assert!(!Detector::final_due(samples(400)));
    }

    #[test]
    fn a_code_names_its_language() {
        assert_eq!(base_of("uz-Cyrl"), "uz");
        assert_eq!(base_of("sr_latn"), "sr");
        assert_eq!(base_of("EN"), "en");
    }
}
