//! Where an article's media stands among its words: after the line it
//! follows, inside its quote, list item or collapsible block, its caption
//! under it.

use super::super::message_text::revealed::Revealed;
use super::super::message_text::{
    RichPart, details_rows, details_words, list_rows, rich_part_line,
};
use super::*;
use gpui_kit::component::*;
use quill::rich::Segment;
use quill::text::TextEntity;
use std::cell::Cell;

/// The texts of one block, for the reveal keys of their runs: a block cut
/// by its media has more of them than it has parts.
struct Texts<'a> {
    pieces: &'a Cell<u64>,
    block: usize,
    drawn: usize,
}

/// Parts of a block are numbered below this (`RichPart::part`), its cut
/// texts and captions from here on.
const CUT_PARTS: usize = 1 << 12;

impl<'a> Texts<'a> {
    fn next(&mut self) -> RichPart<'a> {
        let part = CUT_PARTS + self.drawn;
        self.drawn += 1;
        RichPart {
            pieces: self.pieces,
            block: self.block,
            part,
        }
    }
}

/// How the words of a block are drawn.
struct Words<'a> {
    msg_key: (i64, u64),
    revealed: &'a Revealed,
    font: Pixels,
}

impl Words<'_> {
    fn line(
        &self,
        part: RichPart<'_>,
        text: &str,
        entities: &[TextEntity],
        cx: &mut Context<QuillApp>,
    ) -> AnyElement {
        rich_part_line(
            part,
            text,
            entities,
            self.msg_key,
            self.revealed,
            self.font,
            cx,
        )
    }

    /// `media` as it was drawn, over its caption.
    fn captioned(
        &self,
        texts: &mut Texts<'_>,
        media: &ArticleMedia,
        drawn: Option<AnyElement>,
        cx: &mut Context<QuillApp>,
    ) -> AnyElement {
        let caption = (!media.caption.is_empty()).then(|| {
            let small = Words {
                font: self.font * (12.0 / 14.0),
                ..*self
            };
            let line = small.line(texts.next(), &media.caption, &media.caption_entities, cx);
            div().opacity(0.8).child(line)
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .children(drawn.filter(|_| media.show != ArticleShow::Missing))
            .children(caption)
            .into_any_element()
    }

    /// Text `part` of `block` with its media between its lines.
    fn column(
        &self,
        texts: &mut Texts<'_>,
        block: &MediaBlock,
        part: usize,
        (text, entities): (&str, &[TextEntity]),
        art: &mut ArticleArt,
        cx: &mut Context<QuillApp>,
    ) -> AnyElement {
        let mut column = div().flex().flex_col().gap_1().min_w_0();
        for segment in block.segments(part, text, entities) {
            column = column.child(match segment {
                Segment::Text { text, entities } => {
                    let line = self.line(texts.next(), &text, &entities, cx);
                    match block.text {
                        RichBlock::Collapsible { .. } => details_words(line, cx),
                        _ => line,
                    }
                }
                Segment::Media(media) => self.captioned(texts, media, art.pop_front(), cx),
            });
        }
        column.into_any_element()
    }
}

/// Block `index` of an article, which holds media: `art` gives the next of
/// it as the block comes to each.
#[allow(clippy::too_many_arguments)]
pub(in crate::ui) fn media_block_element(
    pieces: &Cell<u64>,
    index: usize,
    block: &MediaBlock,
    art: &mut ArticleArt,
    msg_key: (i64, u64),
    revealed: &Revealed,
    font: Pixels,
    cx: &mut Context<QuillApp>,
) -> AnyElement {
    let row_id = msg_key.1;
    let mut texts = Texts {
        pieces,
        block: index,
        drawn: 0,
    };
    let words = Words {
        msg_key,
        revealed,
        font,
    };
    match &block.text {
        // Only a quote is a paragraph with media in it.
        RichBlock::Paragraph { text, entities, .. } => div()
            .id(format!("rich-quote-{row_id}-{index}"))
            .test_support()
            .pl(px((QUOTE_INSET - 2) as f32))
            .border_l_2()
            .border_color(cx.theme().muted_foreground.opacity(0.5))
            .child(words.column(&mut texts, block, 0, (text, entities), art, cx))
            .into_any_element(),
        RichBlock::List { ordered, items } => list_rows(
            row_id,
            index,
            *ordered,
            items,
            font,
            cx,
            |item_index, item, cx| {
                let text = (item.text.as_str(), item.entities.as_slice());
                words.column(&mut texts, block, item_index, text, art, cx)
            },
        ),
        RichBlock::Collapsible {
            header,
            header_entities,
            body,
            body_entities,
            ..
        } => {
            let header = words.line(texts.next(), header, header_entities, cx);
            let body = words.column(&mut texts, block, 1, (body, body_entities), art, cx);
            details_rows(row_id, index, font, header, body)
        }
        RichBlock::Heading { .. }
        | RichBlock::Document { .. }
        | RichBlock::Photo { .. }
        | RichBlock::Video { .. }
        | RichBlock::Table { .. }
        | RichBlock::ButtonRow { .. }
        | RichBlock::Divider
        | RichBlock::WithMedia(_)
        | RichBlock::Empty
        | RichBlock::Unsupported { .. } => {
            let mut column = div()
                .id(format!("rich-media-{row_id}-{index}"))
                .test_support()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0();
            for placed in &block.placed {
                let drawn = art.pop_front();
                column = column.child(words.captioned(&mut texts, &placed.media, drawn, cx));
            }
            column.into_any_element()
        }
    }
}
