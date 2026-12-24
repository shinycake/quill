//! Markdown typed into an edit (tdesktop `HistoryWidget::prepareTextForEditMsg`,
//! `getTextWithAppliedMarkdown`): markers added to the message are read as in
//! a new one, markers that were already in it stay text.
//!
//! The field's own formatting is kept as it is. Its text is parsed with an
//! escape before every marker character that was there before (or sits in
//! code), and the field's ranges move to where their characters landed.

use super::FormattedText;
use super::formatted::parsed_kind;
use super::markup_boundary::ESCAPE;
use super::markup_parser::parse_format_markup_mapped;
use crate::text::{TextEntity, TextEntityKind};
use std::ops::Range;

/// The characters a marker starts with.
const MARKERS: [char; 7] = ['*', '_', '~', '|', '`', '[', '>'];

/// Above this many pairs of tokens the changed middle counts as new.
const DIFF_CELLS: usize = 4_000_000;

/// `field` (what the composer holds) with the markdown typed since
/// `original` (the message being edited) applied.
pub fn apply_typed_markdown(original: &FormattedText, field: &FormattedText) -> FormattedText {
    let original = original.canonical();
    if original == *field || !field.text.contains(MARKERS) {
        return field.clone();
    }
    let kept = kept_ranges(&original.text, &field.text);
    let literal: Vec<Range<usize>> = field
        .entities
        .iter()
        .filter(|entity| {
            matches!(
                entity.kind,
                TextEntityKind::Code
                    | TextEntityKind::Pre
                    | TextEntityKind::PreCode { .. }
                    | TextEntityKind::CustomEmoji { .. }
            )
        })
        .map(|entity| entity.utf8_start..entity.utf8_end)
        .chain(kept)
        .collect();
    let mut markup = String::with_capacity(field.text.len());
    // Where each escape went, as an offset into the field's text.
    let mut escapes = Vec::new();
    for (at, ch) in field.text.char_indices() {
        if MARKERS.contains(&ch) && literal.iter().any(|range| range.contains(&at)) {
            markup.push(ESCAPE);
            escapes.push(at);
        }
        markup.push(ch);
    }
    let (text, parsed, sources) = parse_format_markup_mapped(&markup);
    let moved = |at: usize| {
        let in_markup = at + escapes.partition_point(|&escape| escape < at) * ESCAPE.len_utf8();
        let next = sources.partition_point(|&(_, source)| source < in_markup);
        sources.get(next).map_or(text.len(), |&(out, _)| out)
    };
    let entities = field
        .entities
        .iter()
        .map(|entity| TextEntity {
            utf8_start: moved(entity.utf8_start),
            utf8_end: moved(entity.utf8_end),
            kind: entity.kind.clone(),
        })
        .chain(parsed.into_iter().filter_map(|entity| {
            let range = entity.bytes.clone();
            Some(TextEntity {
                utf8_start: range.start,
                utf8_end: range.end,
                kind: parsed_kind(entity)?,
            })
        }))
        .filter(|entity| entity.utf8_start < entity.utf8_end)
        .collect();
    FormattedText::new(text, entities).canonical()
}

/// Words, and each other character on its own, with where they start.
fn tokens(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut word = None;
    for (at, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(start) = word.take() {
                out.extend(text.get(start..at).map(|token| (start, token)));
            }
            out.extend(text.get(at..at + ch.len_utf8()).map(|token| (at, token)));
        } else if word.is_none() {
            word = Some(at);
        }
    }
    if let Some(start) = word {
        out.extend(text.get(start..).map(|token| (start, token)));
    }
    out
}

/// The byte ranges of `new` that came from `old`: a diff over words, and
/// within a changed stretch the old text found inside the new one, or the
/// ends the two share.
fn kept_ranges(old: &str, new: &str) -> Vec<Range<usize>> {
    let (before, after) = (tokens(old), tokens(new));
    let mut kept = Vec::new();
    // Where the stretch not yet matched starts, in bytes.
    let (mut old_from, mut new_from) = (0, 0);
    let ends = [(old.len(), new.len(), 0)];
    for &(old_at, new_at, len) in common_tokens(&before, &after).iter().chain(&ends) {
        let removed = old.get(old_from..old_at).unwrap_or_default();
        let added = new.get(new_from..new_at).unwrap_or_default();
        kept.extend(kept_in_change(removed, added).map(|r| r.start + new_from..r.end + new_from));
        if len > 0 {
            kept.push(new_at..new_at + len);
        }
        (old_from, new_from) = (old_at + len, new_at + len);
    }
    kept
}

/// What of `removed` is still inside `added`.
fn kept_in_change(removed: &str, added: &str) -> impl Iterator<Item = Range<usize>> {
    let ranges = if removed.is_empty() || added.is_empty() {
        [None, None]
    } else if let Some(at) = added.find(removed) {
        [Some(at..at + removed.len()), None]
    } else {
        let shared = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
            a.zip(b)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len_utf8())
                .sum::<usize>()
        };
        let head = shared(&mut removed.chars(), &mut added.chars());
        let tail = shared(&mut removed.chars().rev(), &mut added.chars().rev())
            .min(removed.len() - head)
            .min(added.len() - head);
        [Some(0..head), Some(added.len() - tail..added.len())]
    };
    ranges.into_iter().flatten()
}

/// The longest common run of tokens: `(old offset, new offset, length)`.
fn common_tokens(old: &[(usize, &str)], new: &[(usize, &str)]) -> Vec<(usize, usize, usize)> {
    let head = old.iter().zip(new).take_while(|(a, b)| a.1 == b.1).count();
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a.1 == b.1)
        .count()
        .min(old.len() - head)
        .min(new.len() - head);
    let pair = |a: &(usize, &str), b: &(usize, &str)| (a.0, b.0, a.1.len());
    let mut out: Vec<_> = old
        .iter()
        .zip(new)
        .take(head)
        .map(|(a, b)| pair(a, b))
        .collect();
    let old_mid = old.get(head..old.len() - tail).unwrap_or_default();
    let new_mid = new.get(head..new.len() - tail).unwrap_or_default();
    let width = new_mid.len() + 1;
    let cells = (old_mid.len() + 1).saturating_mul(width);
    if !old_mid.is_empty() && !new_mid.is_empty() && cells <= DIFF_CELLS {
        // `length[i][j]`: the common run of `old_mid[i..]` and `new_mid[j..]`.
        let mut length = vec![0u16; cells];
        let at =
            |length: &[u16], i: usize, j: usize| length.get(i * width + j).copied().unwrap_or(0);
        for (i, a) in old_mid.iter().enumerate().rev() {
            for (j, b) in new_mid.iter().enumerate().rev() {
                let value = if a.1 == b.1 {
                    at(&length, i + 1, j + 1).saturating_add(1)
                } else {
                    at(&length, i + 1, j).max(at(&length, i, j + 1))
                };
                if let Some(cell) = length.get_mut(i * width + j) {
                    *cell = value;
                }
            }
        }
        let (mut i, mut j) = (0, 0);
        while let (Some(a), Some(b)) = (old_mid.get(i), new_mid.get(j)) {
            if a.1 == b.1 {
                out.push(pair(a, b));
                (i, j) = (i + 1, j + 1);
            } else if at(&length, i + 1, j) >= at(&length, i, j + 1) {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend(
        old.iter()
            .skip(old.len() - tail)
            .zip(new.iter().skip(new.len() - tail))
            .map(|(a, b)| pair(a, b)),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use TextEntityKind as K;

    fn applied(original: &str, field: &str) -> (String, Vec<(String, K)>) {
        let original = FormattedText::new(original, Vec::new());
        let out = apply_typed_markdown(&original, &FormattedText::new(field, Vec::new()));
        let entities = out
            .entities
            .iter()
            .map(|e| {
                let part = out.text.get(e.utf8_start..e.utf8_end).unwrap_or_default();
                (part.to_string(), e.kind.clone())
            })
            .collect();
        (out.text, entities)
    }

    fn bold(part: &str) -> (String, K) {
        (part.to_string(), K::Bold)
    }

    #[test]
    fn markers_already_there_stay_and_added_ones_are_read() {
        assert_eq!(
            applied("**a**", "**a** **x**"),
            ("**a** x".into(), vec![bold("x")])
        );
        assert_eq!(
            applied("**a**", "**x** **a**"),
            ("x **a**".into(), vec![bold("x")])
        );
        assert_eq!(
            applied("one **a** two", "**one** **a** **two**"),
            ("one **a** two".into(), vec![bold("one"), bold("two")])
        );
        assert_eq!(
            applied("**a**", "**a**, more"),
            ("**a**, more".into(), vec![])
        );
        assert_eq!(
            applied("a b c", "a **b** c"),
            ("a b c".into(), vec![bold("b")])
        );
        assert_eq!(
            applied("say **a**", "say **a** and *b*"),
            ("say **a** and b".into(), vec![("b".into(), K::Italic)])
        );
    }

    #[test]
    fn wrapping_an_old_marker_reads_only_the_new_one() {
        assert_eq!(applied("2*3", "**2*3**"), ("2*3".into(), vec![bold("2*3")]));
    }

    #[test]
    fn field_formatting_moves_with_its_text() {
        let original = FormattedText::new(
            "a b",
            vec![TextEntity {
                utf8_start: 2,
                utf8_end: 3,
                kind: K::Italic,
            }],
        );
        let field = FormattedText::new(
            "**a** b",
            vec![TextEntity {
                utf8_start: 6,
                utf8_end: 7,
                kind: K::Italic,
            }],
        );
        let out = apply_typed_markdown(&original, &field);
        assert_eq!(out.text, "a b");
        let ranges: Vec<_> = out
            .entities
            .iter()
            .map(|e| (e.utf8_start..e.utf8_end, e.kind.clone()))
            .collect();
        assert_eq!(ranges, [(0..1, K::Bold), (2..3, K::Italic)]);
    }

    #[test]
    fn an_untouched_message_is_left_alone() {
        for text in ["**a**", "> q", "[x](https://e.com)", "```\nc\n```"] {
            assert_eq!(applied(text, text), (text.into(), vec![]));
        }
    }
}
