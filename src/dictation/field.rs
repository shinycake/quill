//! Dictated words in a message field.
//!
//! [`FieldWords`] knows which bytes of the field each recognized word is.
//! The recognition changes its mind about words already written, and the
//! person goes on typing, deleting and clicking in the same field. Two rules
//! settle every meeting of the two:
//!
//! - what a hand touched is the person's: no correction, not even the last
//!   one over the whole speech, changes it or brings it back;
//! - after a hand moved the caret or changed the text, the words heard so far
//!   stay where they are and the next ones go to the caret.
//!
//! It holds no field. The owner tells it what the field holds and what the
//! person changed, and applies the [`Writing`] it gets back.
#![deny(clippy::indexing_slicing)]

use super::words::Word;
use std::ops::Range;

/// What to change in the field: the replacements in order, each in the text
/// the ones before it left.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Writing {
    pub edits: Vec<(Range<usize>, String)>,
    /// The text and the selection afterwards.
    pub text: String,
    pub selection: Range<usize>,
    /// The words that may still change.
    pub unsettled: Vec<Range<usize>>,
}

/// A recognized word in the field, with the space before it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    word: Word,
    place: usize,
    at: Range<usize>,
    hand: Hand,
}

/// Whether the person changed a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hand {
    Untouched,
    Touched,
}

/// A spot words were written to without a break.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    /// A space belongs before its first word.
    space: bool,
    /// It stands inside a sentence of the person's.
    mid_sentence: bool,
    /// That sentence goes on after it.
    goes_on: bool,
}

/// Where the next new words go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// To the caret, or over the selection, as it is then.
    Caret,
    /// After the last word.
    Follow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldWords {
    /// The language of the words, by its base code.
    language: String,
    items: Vec<Item>,
    places: Vec<Place>,
    next: Next,
    /// What the person typed since the first word, for what belongs to the
    /// dictation though no word of it is there.
    typed: Vec<Range<usize>>,
}

impl Default for FieldWords {
    fn default() -> Self {
        Self {
            language: String::new(),
            items: Vec::new(),
            places: Vec::new(),
            next: Next::Caret,
            typed: Vec::new(),
        }
    }
}

/// A change of the field's text: `old` bytes at `at` became `new` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Change {
    at: usize,
    old: usize,
    new: usize,
}

impl Change {
    fn old_end(self) -> usize {
        self.at + self.old
    }

    /// What `old` became when the caret ended at `caret`: the text before and
    /// after the change is the same.
    fn between(old: &str, new: &str, caret: usize) -> Option<Self> {
        if old == new {
            return None;
        }
        let caret = caret.min(new.len());
        // Equal letters side by side leave it open which one was typed; the
        // caret stands right after it.
        let tail = new
            .get(caret..)
            .filter(|tail| old.ends_with(tail))
            .map_or_else(|| common_suffix(old, new), str::len);
        let (old_end, new_end) = (old.len() - tail, new.len() - tail);
        let head = common_prefix(
            old.get(..old_end).unwrap_or_default(),
            new.get(..new_end).unwrap_or_default(),
        );
        Some(Self {
            at: head,
            old: old_end - head,
            new: new_end - head,
        })
    }

    /// Where an offset of the text before stands now. One inside the change
    /// lands at its end.
    fn moved(self, offset: usize) -> usize {
        if offset <= self.at {
            offset
        } else if offset >= self.old_end() {
            offset - self.old + self.new
        } else {
            self.at + self.new
        }
    }
}

/// A piece of a field's text kept in sight while the person goes on typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Followed {
    pub at: Range<usize>,
    /// The change was inside it.
    pub touched: bool,
}

/// Where the bytes `at` of `old` are once the person made it `new`, ending
/// at `caret`.
pub fn follow(at: Range<usize>, old: &str, new: &str, caret: usize) -> Followed {
    let Some(change) = Change::between(old, new, caret) else {
        return Followed { at, touched: false };
    };
    let touched = change.at < at.end && change.old_end() > at.start;
    let inside = change.old == 0 && at.start < change.at && change.at < at.end;
    let start = if change.at <= at.start && change.old_end() <= at.start {
        at.start - change.old + change.new
    } else {
        at.start.min(change.at)
    };
    let end = if change.at >= at.end {
        at.end
    } else {
        change.moved(at.end)
    };
    Followed {
        at: start..end.max(start),
        touched: touched || inside,
    }
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.chars()
        .zip(b.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum()
}

fn common_suffix(a: &str, b: &str) -> usize {
    a.chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum()
}

impl FieldWords {
    /// Nothing recognized was written, or none of it is left.
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(|item| item.at.is_empty())
    }

    /// The person clicked or selected: the next words go there.
    pub fn caret_moved(&mut self) {
        self.next = Next::Caret;
    }

    /// The person changed the field from `old` to `new`, ending at `caret`.
    pub fn typed(&mut self, old: &str, new: &str, caret: usize) {
        let Some(change) = Change::between(old, new, caret) else {
            return;
        };
        let inserted = new
            .get(change.at..change.at + change.new)
            .unwrap_or_default();
        let joins_before = inserted.starts_with(char::is_alphanumeric);
        for item in &mut self.items {
            let Range { start, end } = item.at;
            if start == end {
                item.at = change.moved(start)..change.moved(start);
                continue;
            }
            // A letter right after a word is a change of that word.
            let extends = change.at == end && change.new > 0 && joins_before;
            let inside = change.at < end && change.old_end() > start
                || change.old == 0 && start < change.at && change.at < end;
            if !inside && !extends {
                // An insertion right at its start stands before it.
                let start = if change.at <= start && change.old_end() <= start {
                    start - change.old + change.new
                } else {
                    start
                };
                item.at = start..change.moved(end).max(start);
                if change.at >= end {
                    item.at = start..end;
                }
                continue;
            }
            item.hand = Hand::Touched;
            // Its part before the change, the new text if the change began in
            // it, and its part after the change.
            let owns = start < change.at || extends || (start == change.at && change.new > 0);
            let new_start = if start <= change.at {
                start
            } else {
                change.at + change.new
            };
            let new_end = if end > change.old_end() {
                end - change.old + change.new
            } else if owns {
                change.at + change.new
            } else {
                new_start
            };
            item.at = new_start..new_end.max(new_start);
        }
        for range in &mut self.typed {
            *range = change.moved(range.start)..change.moved(range.end);
        }
        self.typed.retain(|range| !range.is_empty());
        if change.new > 0 && !self.items.is_empty() {
            self.typed.push(change.at..change.at + change.new);
        }
        self.next = Next::Caret;
    }

    /// The bytes that are this dictation's: from the first to the last word
    /// of the last unbroken stretch, with what the person changed or typed in
    /// it. The space before the first word is not.
    pub fn region(&self, text: &str) -> Option<Range<usize>> {
        let mut parts: Vec<Range<usize>> = self
            .items
            .iter()
            .filter(|item| !item.at.is_empty())
            .map(|item| item.at.clone())
            .collect();
        let last = parts.last()?.clone();
        parts.extend(self.typed.iter().cloned());
        parts.sort_by_key(|part| (part.start, part.end));
        let mut joined: Vec<Range<usize>> = Vec::new();
        for part in parts {
            match joined.last_mut().filter(|before| {
                part.start <= before.end
                    || text
                        .get(before.end..part.start)
                        .is_some_and(|gap| gap.chars().all(char::is_whitespace))
            }) {
                Some(before) => before.end = before.end.max(part.end),
                None => joined.push(part),
            }
        }
        let whole = joined
            .into_iter()
            .find(|part| part.start <= last.start && last.end <= part.end)?;
        // Only from word to word.
        let words = || {
            self.items
                .iter()
                .filter(|item| !item.at.is_empty())
                .filter(|item| whole.start <= item.at.start && item.at.end <= whole.end)
        };
        let start = words().map(|item| item.at.start).min()?;
        let end = words().map(|item| item.at.end).max()?;
        let inner = text.get(start..end)?;
        let start = start + (inner.len() - inner.trim_start().len());
        let end = end - (inner.len() - inner.trim_end().len());
        (start < end).then_some(start..end)
    }

    /// The bytes of `region` became `len` bytes by a rewrite: it is one piece
    /// from here on, which no recognition touches.
    pub fn rewritten(&mut self, region: Range<usize>, len: usize) {
        let change = Change {
            at: region.start,
            old: region.len(),
            new: len,
        };
        let place = self.items.last().map_or(0, |item| item.place);
        self.items
            .retain(|item| item.at.end <= region.start || item.at.start >= region.end);
        for item in &mut self.items {
            item.at = change.moved(item.at.start)..change.moved(item.at.end);
            item.hand = Hand::Touched;
        }
        self.typed.clear();
        self.items.push(Item {
            word: Word::new("", false),
            place,
            at: region.start..region.start + len,
            hand: Hand::Touched,
        });
        self.next = Next::Caret;
    }

    pub fn set_language(&mut self, base: &str) {
        if self.language != base {
            self.language = base.to_owned();
        }
    }

    /// The speech so far recognized again, in another language: these are no
    /// new words, so those there is no place for yet follow the last one and
    /// not the caret.
    pub fn hear_again(
        &mut self,
        words: &[Word],
        settled: usize,
        text: &str,
        selection: Range<usize>,
    ) -> Writing {
        let next = self.next;
        if !self.items.is_empty() {
            self.next = Next::Follow;
        }
        let writing = self.hear(words, settled, text, selection);
        if next == Next::Caret && !self.items.is_empty() {
            self.next = next;
        }
        writing
    }

    /// The words recognized so far, of which the first `settled` are final.
    /// `text` and `selection` are the field's now.
    pub fn hear(
        &mut self,
        words: &[Word],
        settled: usize,
        text: &str,
        selection: Range<usize>,
    ) -> Writing {
        let mut pen = Pen {
            text: text.to_owned(),
            edits: Vec::new(),
            selection: clip(text, selection),
        };
        let old = std::mem::take(&mut self.items);
        let mut items: Vec<Item> = Vec::with_capacity(words.len());
        let mut rest = old;
        let mut new = words.iter().cloned();
        let mut fresh: Vec<Word> = Vec::new();
        for step in align(&rest, words) {
            match step {
                Step::Same => {
                    let mut item = rest.remove(0);
                    if let Some(word) = new.next() {
                        item.word = word;
                    }
                    items.push(item);
                }
                Step::Gone => {
                    let item = rest.remove(0);
                    if item.hand == Hand::Untouched {
                        pen.replace(item.at.clone(), "", &mut items, &mut rest, &mut self.typed);
                    }
                }
                Step::New if rest.is_empty() => fresh.extend(new.next()),
                Step::New => {
                    let Some(word) = new.next() else { continue };
                    // Between two words: after the one before it, unless the
                    // person deleted it.
                    let near = items.last().or(rest.first());
                    let Some(near) = near.filter(|item| !item.at.is_empty()) else {
                        continue;
                    };
                    let (place, at) = match items.last() {
                        Some(before) => (before.place, before.at.end),
                        None => (near.place, near.at.start),
                    };
                    items.push(Item {
                        word,
                        place,
                        at: at..at,
                        hand: Hand::Untouched,
                    });
                }
            }
        }
        self.items = items;
        self.rewrite(&mut pen);
        if !fresh.is_empty() {
            self.add(fresh, &mut pen);
        }
        let unsettled = self
            .items
            .iter()
            .skip(settled)
            .filter(|item| item.hand == Hand::Untouched && !item.at.is_empty())
            .map(|item| item.at.clone())
            .collect();
        Writing {
            edits: pen.edits,
            text: pen.text,
            selection: pen.selection,
            unsettled,
        }
    }

    /// Bring every untouched word to what it reads now.
    fn rewrite(&mut self, pen: &mut Pen) {
        let mut done: Vec<Item> = Vec::with_capacity(self.items.len());
        let mut rest = std::mem::take(&mut self.items);
        while !rest.is_empty() {
            let mut item = rest.remove(0);
            if item.hand == Hand::Untouched {
                let last = rest.iter().all(|next| next.place != item.place);
                let first = done.iter().all(|before| before.place != item.place);
                let before = pen.text.get(..item.at.start).unwrap_or_default();
                let wanted = self.reading(&item.word, item.place, first, last, before);
                if pen.text.get(item.at.clone()) != Some(wanted.as_str()) {
                    pen.replace(
                        item.at.clone(),
                        &wanted,
                        &mut done,
                        &mut rest,
                        &mut self.typed,
                    );
                    item.at = item.at.start..item.at.start + wanted.len();
                }
            }
            done.push(item);
        }
        self.items = done;
    }

    /// Write `fresh` words, the newest ones.
    fn add(&mut self, fresh: Vec<Word>, pen: &mut Pen) {
        let follows = match self.next {
            Next::Follow => self.items.last().filter(|item| !item.at.is_empty()),
            Next::Caret => None,
        };
        let (range, place, new_place) = match follows {
            Some(last) => (last.at.end..last.at.end, last.place, false),
            None => {
                let range = pen.selection.clone();
                let before = pen.text.get(..range.start).unwrap_or_default();
                let after = pen.text.get(range.end..).unwrap_or_default();
                self.places.push(Place {
                    space: true,
                    mid_sentence: inside_sentence(before),
                    goes_on: goes_on(after),
                });
                (range, self.places.len() - 1, true)
            }
        };
        let before = pen.text.get(..range.start).unwrap_or_default().to_owned();
        let count = fresh.len();
        let mut written = String::new();
        let mut items: Vec<Item> = Vec::with_capacity(count);
        for (ix, word) in fresh.into_iter().enumerate() {
            let so_far = format!("{before}{written}");
            let text = self.reading(&word, place, new_place && ix == 0, ix + 1 == count, &so_far);
            let start = range.start + written.len();
            written.push_str(&text);
            items.push(Item {
                word,
                place,
                at: start..start + text.len(),
                hand: Hand::Untouched,
            });
        }
        let end = range.start + written.len();
        // The word before no longer ends its place: a full stop that was held
        // back comes back with the next correction of the whole.
        let after = pen.text.get(range.end..).unwrap_or_default();
        let gap = new_place
            && written
                .chars()
                .next_back()
                .zip(after.chars().next())
                .is_some_and(|(left, right)| space_between(left, right, ""));
        if gap {
            written.push(' ');
        }
        let follow_caret = new_place || pen.selection == range;
        let mut none = Vec::new();
        pen.replace(range, &written, &mut self.items, &mut none, &mut self.typed);
        if follow_caret {
            pen.selection = end..end;
        }
        self.items.append(&mut items);
        self.next = Next::Follow;
        // The one before the new words may read otherwise now.
        self.rewrite(pen);
    }

    /// How a word reads where it stands, with the space before it.
    fn reading(&self, word: &Word, place: usize, first: bool, last: bool, before: &str) -> String {
        let here = self.places.get(place);
        let mut text = word.text.clone();
        if first && here.is_some_and(|place| place.mid_sentence) {
            text = quiet_start(text, &self.language);
        }
        if last && here.is_some_and(|place| place.goes_on) {
            text = open_end(text);
        }
        let space = match (before.chars().next_back(), text.chars().next()) {
            (Some(left), Some(right)) if first => {
                here.is_some_and(|place| place.space) && space_between(left, right, before)
            }
            (Some(left), Some(_)) => !word.join && !left.is_whitespace(),
            _ => false,
        };
        if space { format!(" {text}") } else { text }
    }
}

/// The field's text while a [`Writing`] is made.
struct Pen {
    text: String,
    edits: Vec<(Range<usize>, String)>,
    selection: Range<usize>,
}

impl Pen {
    /// Replace `range`, and move everything that stands after it.
    fn replace(
        &mut self,
        range: Range<usize>,
        with: &str,
        before: &mut [Item],
        after: &mut [Item],
        typed: &mut [Range<usize>],
    ) {
        if range.is_empty() && with.is_empty() || self.text.get(range.clone()).is_none() {
            return;
        }
        self.text.replace_range(range.clone(), with);
        let change = Change {
            at: range.start,
            old: range.len(),
            new: with.len(),
        };
        for item in before.iter_mut().chain(after) {
            // A deleted word stays where it was; what stands there moves.
            let here = item.at.is_empty() && item.at.start == range.start;
            if item.at.start >= range.end && !here {
                item.at =
                    item.at.start - change.old + change.new..item.at.end - change.old + change.new;
            }
        }
        for one in typed.iter_mut() {
            *one = change.moved(one.start)..change.moved(one.end);
        }
        self.selection = change.moved(self.selection.start)..change.moved(self.selection.end);
        self.edits.push((range, with.to_owned()));
    }
}

fn clip(text: &str, range: Range<usize>) -> Range<usize> {
    let floor = |at: usize| {
        (0..=at.min(text.len()))
            .rev()
            .find(|at| text.is_char_boundary(*at))
            .unwrap_or(0)
    };
    let start = floor(range.start);
    start..floor(range.end).max(start)
}

/// How the old words become the new ones, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// An old word is this new one, maybe changed.
    Same,
    Gone,
    New,
}

/// A table this big is a speech rewritten from end to end: its words are
/// paired off by their order.
const TABLE: usize = 400_000;

fn align(old: &[Item], new: &[Word]) -> Vec<Step> {
    let key = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let old: Vec<String> = old.iter().map(|item| key(&item.word.text)).collect();
    let new: Vec<String> = new.iter().map(|word| key(&word.text)).collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let old = old.get(head..).unwrap_or_default();
    let new = new.get(head..).unwrap_or_default();
    let mut steps = vec![Step::Same; head];
    let (rows, columns) = (old.len(), new.len());
    let mut hunk = (0, 0);
    let pair = |steps: &mut Vec<Step>, hunk: &mut (usize, usize)| {
        let both = hunk.0.min(hunk.1);
        steps.extend(std::iter::repeat_n(Step::Same, both));
        steps.extend(std::iter::repeat_n(Step::Gone, hunk.0 - both));
        steps.extend(std::iter::repeat_n(Step::New, hunk.1 - both));
        *hunk = (0, 0);
    };
    if rows == 0 || columns == 0 || rows.saturating_mul(columns) > TABLE {
        hunk = (rows, columns);
        pair(&mut steps, &mut hunk);
        return steps;
    }
    // `longest[r][c]`: the most words in common from there on.
    let width = columns + 1;
    let mut longest = vec![0u32; (rows + 1) * width];
    let at = |table: &[u32], row: usize, column: usize| {
        table.get(row * width + column).copied().unwrap_or(0)
    };
    for (row, a) in old.iter().enumerate().rev() {
        for (column, b) in new.iter().enumerate().rev() {
            let best = if a == b {
                at(&longest, row + 1, column + 1) + 1
            } else {
                at(&longest, row + 1, column).max(at(&longest, row, column + 1))
            };
            if let Some(cell) = longest.get_mut(row * width + column) {
                *cell = best;
            }
        }
    }
    let (mut row, mut column) = (0, 0);
    while let (Some(a), Some(b)) = (old.get(row), new.get(column)) {
        if a == b {
            pair(&mut steps, &mut hunk);
            steps.push(Step::Same);
            row += 1;
            column += 1;
        } else if at(&longest, row + 1, column) >= at(&longest, row, column + 1) {
            hunk.0 += 1;
            row += 1;
        } else {
            hunk.1 += 1;
            column += 1;
        }
    }
    hunk.0 += rows - row;
    hunk.1 += columns - column;
    pair(&mut steps, &mut hunk);
    steps
}

/// Scripts that put no space between words.
fn spaceless(c: char) -> bool {
    matches!(u32::from(c),
        0x0E00..=0x0EFF // Thai, Lao
        | 0x1000..=0x109F // Burmese
        | 0x1780..=0x17FF // Khmer
        | 0x3000..=0x30FF // CJK punctuation, kana
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF // Han
        | 0xFF00..=0xFFEF // full-width forms
        | 0x20000..=0x3FFFF)
}

/// Whether a space belongs between `left` and `right`, where `before` is the
/// text up to and with `left`.
fn space_between(left: char, right: char, before: &str) -> bool {
    if left.is_whitespace() || right.is_whitespace() || spaceless(left) || spaceless(right) {
        return false;
    }
    let opens = match left {
        '(' | '[' | '{' | '«' | '“' | '„' | '‘' | '‚' | '¿' | '¡' | '/' | '@' | '#' | '-' | '—'
        | '–' => true,
        // A straight quote opens where a word could not end before it.
        '"' | '\'' => before
            .chars()
            .rev()
            .nth(1)
            .is_none_or(|c| c.is_whitespace() || c == '('),
        _ => false,
    };
    let closes = matches!(
        right,
        '.' | ','
            | '!'
            | '?'
            | ':'
            | ';'
            | ')'
            | ']'
            | '}'
            | '»'
            | '”'
            | '’'
            | '…'
            | '%'
            | '،'
            | '؟'
            | '؛'
    );
    !opens && !closes
}

/// The caret stands in the middle of a sentence after `before`.
fn inside_sentence(before: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or_default();
    line.trim_end()
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || matches!(c, ',' | ';'))
}

/// A sentence goes on in `after`: with a small letter, or a mark that never
/// starts one.
fn goes_on(after: &str) -> bool {
    let line = after.split('\n').next().unwrap_or_default();
    line.trim_start()
        .chars()
        .next()
        .is_some_and(|c| c.is_lowercase() || matches!(c, ',' | ';' | '.' | '!' | '?'))
}

/// Words that are never names, in the languages that start a sentence with a
/// capital: the model's capital on one of these came from where it thought the
/// sentence began. Every other word keeps its capital, and so does every word
/// of a language that is not here. German nouns, "I" and "Sie" are left out on
/// purpose.
fn small_words(language: &str) -> &'static [&'static str] {
    match language {
        "en" => &[
            "the", "a", "an", "and", "but", "or", "so", "because", "if", "when", "then", "that",
            "this", "these", "those", "there", "here", "it", "he", "she", "we", "you", "they",
            "is", "are", "was", "were", "do", "does", "did", "can", "could", "would", "should",
            "not", "no", "yes", "to", "of", "in", "on", "at", "for", "from", "with", "about", "my",
            "your", "our", "their", "his", "her", "what", "why", "how", "where", "who", "which",
            "also", "just", "maybe", "please",
        ],
        "de" => &[
            "der", "die", "das", "und", "oder", "aber", "ich", "du", "er", "es", "wir", "ein",
            "eine", "nicht", "ist", "sind", "war", "wenn", "dann", "weil", "dass", "mit", "von",
            "für", "auf", "zu", "im", "am", "wie", "was", "wo", "warum", "auch", "noch", "nur",
        ],
        "fr" => &[
            "le", "la", "les", "un", "une", "et", "ou", "mais", "je", "tu", "il", "elle", "nous",
            "vous", "ils", "elles", "que", "qui", "ce", "cette", "est", "dans", "pour", "avec",
            "sur", "pas", "si", "donc", "parce", "comment", "pourquoi",
        ],
        "it" => &[
            "il", "lo", "la", "i", "gli", "le", "un", "uno", "una", "e", "o", "ma", "io", "tu",
            "lui", "noi", "voi", "che", "chi", "questo", "questa", "è", "sono", "non", "sì", "no",
            "per", "con", "su", "di", "da", "in", "come", "perché", "quando", "anche", "se",
        ],
        "es" => &[
            "el", "la", "los", "las", "un", "una", "y", "o", "pero", "yo", "tú", "él", "ella",
            "nosotros", "ellos", "que", "este", "esta", "esto", "es", "son", "no", "sí", "para",
            "con", "de", "en", "como", "cómo", "porque", "cuando", "también", "si",
        ],
        "pt" => &[
            "o", "a", "os", "as", "um", "uma", "e", "ou", "mas", "eu", "ele", "ela", "nós", "eles",
            "que", "quem", "este", "esta", "isso", "é", "são", "não", "sim", "para", "com", "de",
            "em", "como", "porque", "quando", "também", "se",
        ],
        "ru" => &[
            "и",
            "а",
            "но",
            "или",
            "я",
            "ты",
            "он",
            "она",
            "оно",
            "мы",
            "вы",
            "они",
            "это",
            "этот",
            "эта",
            "не",
            "да",
            "нет",
            "в",
            "на",
            "с",
            "по",
            "для",
            "от",
            "до",
            "что",
            "как",
            "когда",
            "где",
            "почему",
            "если",
            "потому",
            "тоже",
            "так",
            "там",
            "тут",
        ],
        "uk" => &[
            "і", "та", "але", "або", "я", "ти", "він", "вона", "ми", "ви", "вони", "це", "не",
            "ні", "так", "що", "як", "коли", "де", "чому", "якщо", "в", "на", "з", "для", "до",
        ],
        _ => &[],
    }
}

/// Without the capital a sentence starts with, where it can only be that.
fn quiet_start(text: String, language: &str) -> String {
    let word: String = text.chars().take_while(|c| c.is_alphabetic()).collect();
    let mut letters = text.chars();
    let Some(first) = letters.next().filter(|c| c.is_uppercase()) else {
        return text;
    };
    let small: String = first.to_lowercase().chain(letters.clone()).collect();
    let word_small: String = word.chars().flat_map(char::to_lowercase).collect();
    // All in capitals is an abbreviation, unless it is one letter.
    let shouted = word.chars().count() > 1 && word.chars().all(char::is_uppercase);
    if !shouted && small_words(language).contains(&word_small.as_str()) {
        small
    } else {
        text
    }
}

/// Without the full stop that ends a sentence, where it is surely no
/// abbreviation's.
fn open_end(text: String) -> String {
    let Some(word) = text.strip_suffix('.') else {
        return text;
    };
    let plain = word.chars().count() > 3 && word.chars().all(|c| c.is_lowercase() || c == '\'');
    if plain { word.to_owned() } else { text }
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;
