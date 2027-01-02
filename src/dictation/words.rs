//! The words of a recognition, and the text they make.
#![deny(clippy::indexing_slicing)]

/// One recognized word with its punctuation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    /// Written without a space before it (Chinese characters, Khmer
    /// syllables, and the line breaks between paragraphs).
    pub join: bool,
}

impl Word {
    pub fn new(text: impl Into<String>, join: bool) -> Self {
        Self {
            text: text.into(),
            join,
        }
    }
}

/// What a recognition reports, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Final words, after all earlier ones.
    Commit(Vec<Word>),
    /// All words again, formatted with the whole speech in view.
    Replace(Vec<Word>),
    /// The words that may still change; they replace the last ones.
    Partial(Vec<Word>),
}

/// The words of one stretch of speech so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transcript {
    last: Vec<Word>,
    open: Vec<Word>,
    /// How many of `last`, from the first, no later report replaces.
    sealed: usize,
}

impl Transcript {
    pub fn apply(&mut self, heard: Heard) {
        match heard {
            Heard::Commit(words) => {
                self.last.extend(words);
                self.open.clear();
            }
            Heard::Replace(words) => {
                self.last.truncate(self.sealed);
                self.last.extend(words);
                self.open.clear();
            }
            Heard::Partial(words) => self.open = words,
        }
    }

    /// What is reported from now on comes from a new session, which knows
    /// none of the words so far: they are final.
    pub fn seal(&mut self) {
        self.sealed = self.last.len();
    }

    /// No word may still change.
    pub fn is_settled(&self) -> bool {
        self.open.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.last.is_empty() && self.open.is_empty()
    }

    /// All words in order.
    pub fn words(&self) -> Vec<Word> {
        self.last
            .iter()
            .chain(&self.open)
            .filter(|word| !word.text.is_empty())
            .cloned()
            .collect()
    }

    /// How many of [`Self::words`], from the first, are final.
    pub fn settled(&self) -> usize {
        self.last
            .iter()
            .filter(|word| !word.text.is_empty())
            .count()
    }

    pub fn text(&self) -> String {
        let mut text = String::new();
        self.append_to(&mut text);
        text
    }

    /// The words after `text`, with a space where one belongs.
    pub fn append_to(&self, text: &mut String) {
        for word in self.last.iter().chain(&self.open) {
            if !word.join && !text.is_empty() && !text.ends_with(char::is_whitespace) {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Word> {
        text.split(' ').map(|word| Word::new(word, false)).collect()
    }

    #[test]
    fn partial_words_are_replaced_and_committed_ones_stay() {
        let mut transcript = Transcript::default();
        transcript.apply(Heard::Partial(words("I scream")));
        assert_eq!(transcript.text(), "I scream");
        transcript.apply(Heard::Partial(words("Ice cream")));
        assert_eq!(transcript.text(), "Ice cream");
        transcript.apply(Heard::Commit(words("Ice cream.")));
        transcript.apply(Heard::Partial(words("Please")));
        assert_eq!(transcript.text(), "Ice cream. Please");
        transcript.apply(Heard::Partial(Vec::new()));
        assert_eq!(transcript.text(), "Ice cream.");
    }

    #[test]
    fn joined_words_and_paragraphs_get_no_space() {
        let mut transcript = Transcript::default();
        transcript.apply(Heard::Commit(vec![
            Word::new("你", false),
            Word::new("好", true),
            Word::new("\n\n", true),
            Word::new("Hi", false),
        ]));
        assert_eq!(transcript.text(), "你好\n\nHi");
    }

    #[test]
    fn the_final_formatting_replaces_everything() {
        let mut transcript = Transcript::default();
        transcript.apply(Heard::Commit(words("one two")));
        transcript.apply(Heard::Replace(words("One. Two.")));
        assert_eq!(transcript.text(), "One. Two.");
        let mut after = String::from("Before");
        transcript.append_to(&mut after);
        assert_eq!(after, "Before One. Two.");
    }
}
