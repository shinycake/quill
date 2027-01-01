//! Rich text: TDLib `RichText` / `PageBlock` JSON into `RichBlock`s.
use super::*;

fn field_str(value: &Value, field: &str) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn block_type(value: &Value) -> &str {
    value.get("@type").and_then(Value::as_str).unwrap_or("")
}

/// Plain text of a `pageBlockCaption` node (`pageBlockPhoto`,
/// `pageBlockVideo`, `pageBlockDocument` share this shape).
fn block_caption(value: &Value) -> String {
    rich_text_to_parts(
        value
            .get("caption")
            .and_then(|c| c.get("text"))
            .unwrap_or(&Value::Null),
    )
    .0
}

/// A media block's caption, then its credit on a line of its own (tdesktop
/// `ParseCaption`).
pub(super) fn caption_and_credit(value: &Value) -> (String, Vec<TextEntity>) {
    let mut lines = JoinedLines::default();
    for field in ["text", "credit"] {
        let node = value.get("caption").and_then(|c| c.get(field));
        let (text, entities, _) = rich_text_to_parts(node.unwrap_or(&Value::Null));
        if !text.is_empty() {
            lines.push(&text, entities);
        }
    }
    (lines.text, lines.entities)
}

#[derive(Default)]
struct RichWalk {
    text: String,
    /// (start, end, kind) in bytes of the final text.
    entities: Vec<(usize, usize, TextEntityKind)>,
    buttons: Vec<InlineKeyboardButton>,
}

impl RichWalk {
    fn push(&mut self, s: &str) {
        self.text.push_str(s);
    }

    /// Walk `inner`, then wrap the appended range in `kind`.
    fn styled(&mut self, value: &Value, field: &str, kind: TextEntityKind) {
        let start = self.text.len();
        walk_rich_text(value.get(field).unwrap_or(&Value::Null), self);
        let end = self.text.len();
        if end > start {
            self.entities.push((start, end, kind));
        }
    }
}

/// Flatten one `RichText` node: plain text plus inline buttons
/// (`richTextButton`). Unknown nodes contribute nothing — never a crash.
fn walk_rich_text(value: &Value, w: &mut RichWalk) {
    match block_type(value) {
        "richTextPlain" => w.push(&field_str(value, "text")),
        "richTexts" => {
            if let Some(texts) = value.get("texts").and_then(Value::as_array) {
                for text in texts {
                    walk_rich_text(text, w);
                }
            }
        }
        "richTextBold" => w.styled(value, "text", TextEntityKind::Bold),
        "richTextItalic" => w.styled(value, "text", TextEntityKind::Italic),
        "richTextUnderline" => w.styled(value, "text", TextEntityKind::Underline),
        "richTextStrikethrough" => w.styled(value, "text", TextEntityKind::Strikethrough),
        "richTextSpoiler" => w.styled(value, "text", TextEntityKind::Spoiler),
        "richTextFixed" => w.styled(value, "text", TextEntityKind::Code),
        "richTextSubscript" | "richTextSuperscript" | "richTextMarked" => {
            walk_rich_text(value.get("text").unwrap_or(&Value::Null), w);
        }
        "richTextUrl" => {
            let url = field_str(value, "url");
            let start = w.text.len();
            walk_rich_text(value.get("text").unwrap_or(&Value::Null), w);
            let label = w.text.get(start..).unwrap_or_default();
            let kind = if url == label {
                TextEntityKind::Url
            } else {
                TextEntityKind::TextUrl { url }
            };
            let end = w.text.len();
            if end > start {
                w.entities.push((start, end, kind));
            }
        }
        "richTextEmailAddress"
        | "richTextPhoneNumber"
        | "richTextMention"
        | "richTextHashtag"
        | "richTextCashtag"
        | "richTextBankCardNumber"
        | "richTextBotCommand"
        | "richTextMentionName" => {
            walk_rich_text(value.get("text").unwrap_or(&Value::Null), w);
        }
        // A TON address in an Instant View page: highlighted and copyable
        // like the message entity (`crate::ton_wallet`).
        "richTextTonAddress" => w.styled(value, "text", TextEntityKind::TonAddress),
        "richTextCustomEmoji" => w.push(&field_str(value, "alternative_text")),
        "richTextIcon" => {}
        "richTextMathematicalExpression" => w.push(&field_str(value, "expression")),
        "richTextButton" => {
            if let Some(button) = value.get("button") {
                let mut label_walk = RichWalk::default();
                walk_rich_text(button.get("text").unwrap_or(&Value::Null), &mut label_walk);
                w.push(&label_walk.text);
                w.buttons.push(parse_inline_button(button));
            }
        }
        "richTextDiff" | "richTextReference" => {
            walk_rich_text(value.get("text").unwrap_or(&Value::Null), w);
        }
        "richTextReferenceLink" | "richTextAnchorLink" => {
            let url = field_str(value, "url");
            w.styled(value, "text", TextEntityKind::TextUrl { url });
        }
        // `richTextAnchor` is an invisible marker — contributes nothing.
        "richTextAnchor" => {}
        "richTextDateTime" => {
            walk_rich_text(value.get("text").unwrap_or(&Value::Null), w);
        }
        _ => {}
    }
}

/// Flatten a `RichText` tree to (plain text, entities, inline buttons).
/// Entity offsets are bytes of the plain text.
pub fn rich_text_to_parts(value: &Value) -> (String, Vec<TextEntity>, Vec<InlineKeyboardButton>) {
    let mut w = RichWalk::default();
    walk_rich_text(value, &mut w);
    let entities = w
        .entities
        .into_iter()
        .map(|(utf8_start, utf8_end, kind)| TextEntity {
            utf8_start,
            utf8_end,
            kind,
        })
        .collect();
    (w.text, entities, w.buttons)
}

/// Parse an `inlineButton` (schema 1.8.67, line 4030 — anniversary in-message
/// buttons). Its `text` is a `RichText`, unlike `inlineKeyboardButton`'s
/// plain string, so the label is flattened first and the shared
/// style/type parser is reused.
pub(crate) fn parse_inline_button(value: &Value) -> InlineKeyboardButton {
    let mut button = parse_inline_keyboard_button(value);
    let (label, _, _) = rich_text_to_parts(value.get("text").unwrap_or(&Value::Null));
    if !label.is_empty() {
        button.text = label;
    }
    button
}

fn paragraph(value: &Value) -> RichBlock {
    let (text, entities, buttons) = rich_text_to_parts(value.get("text").unwrap_or(&Value::Null));
    RichBlock::Paragraph {
        text,
        entities,
        buttons,
    }
}

fn heading(level: u8, value: &Value, field: &str) -> RichBlock {
    let (text, entities, _) = rich_text_to_parts(value.get(field).unwrap_or(&Value::Null));
    RichBlock::Heading {
        level,
        text,
        entities,
    }
}

/// Text joined by lines, with entity offsets moved to where each part lands.
#[derive(Default)]
struct JoinedLines {
    text: String,
    entities: Vec<TextEntity>,
    /// How many lines were pushed; a line follows a newline unless it is
    /// the first.
    lines: usize,
    /// Media after the text so far (`part` 0).
    media: Vec<PlacedMedia>,
}

impl JoinedLines {
    /// Adds a line and returns where it starts.
    fn push(&mut self, text: &str, entities: Vec<TextEntity>) -> usize {
        if self.lines > 0 {
            self.text.push('\n');
        }
        self.lines += 1;
        let shift = self.text.len();
        self.text.push_str(text);
        self.entities
            .extend(entities.into_iter().map(|entity| TextEntity {
                utf8_start: entity.utf8_start + shift,
                utf8_end: entity.utf8_end + shift,
                ..entity
            }));
        shift
    }

    /// `media` at byte `at` of this text.
    fn place(&mut self, at: usize, media: ArticleMedia) {
        self.media.push(PlacedMedia { part: 0, at, media });
    }

    fn push_block(&mut self, block: RichBlock) {
        let (block, placed) = match block {
            RichBlock::WithMedia(block) => (block.text, block.placed),
            block => (block, Vec::new()),
        };
        match block {
            RichBlock::Paragraph { text, entities, .. }
            | RichBlock::Heading { text, entities, .. } => {
                let start = self.push(&text, entities);
                for placed in placed {
                    self.place(start + placed.at, placed.media);
                }
            }
            RichBlock::Collapsible {
                header,
                header_entities,
                ..
            } => {
                self.push(&header, header_entities);
                // Of a collapsible block inside another only the header's
                // text shows; the media of its body follows that.
                for placed in placed {
                    self.place(self.text.len(), placed.media);
                }
            }
            RichBlock::List { items, .. } => {
                let mut lines = JoinedLines::default();
                let mut placed = placed.into_iter().peekable();
                for (index, item) in items.into_iter().enumerate() {
                    let start = lines.push(&item.text, item.entities);
                    while let Some(placed) = placed.next_if(|placed| placed.part == index) {
                        lines.place(start + placed.at, placed.media);
                    }
                }
                let start = self.push(&lines.text, lines.entities);
                for placed in lines.media {
                    self.place(start + placed.at, placed.media);
                }
            }
            // Left without its media by TDLib: its caption still shows.
            RichBlock::Photo { caption, .. }
            | RichBlock::Video { caption, .. }
            | RichBlock::Document { caption, .. }
                if placed.is_empty() && !caption.is_empty() =>
            {
                self.place(
                    self.text.len(),
                    ArticleMedia {
                        show: ArticleShow::Missing,
                        caption,
                        caption_entities: Vec::new(),
                    },
                );
            }
            RichBlock::Photo { .. }
            | RichBlock::Video { .. }
            | RichBlock::Document { .. }
            | RichBlock::Table { .. }
            | RichBlock::ButtonRow { .. }
            | RichBlock::Divider
            | RichBlock::WithMedia(_)
            | RichBlock::Empty
            | RichBlock::Unsupported { .. } => {
                for placed in placed {
                    self.place(self.text.len(), placed.media);
                }
            }
        }
    }
}

/// `text`, with `placed` beside it when there is any.
fn with_media(text: RichBlock, placed: Vec<PlacedMedia>) -> RichBlock {
    match placed.is_empty() {
        true => text,
        false => RichBlock::WithMedia(Box::new(MediaBlock { text, placed })),
    }
}

fn join_blocks(blocks: &Value) -> JoinedLines {
    let mut lines = JoinedLines::default();
    for block in blocks.as_array().into_iter().flatten() {
        lines.push_block(parse_page_block(block));
    }
    lines
}

/// The part of `entities` inside `range`, relative to its start.
pub(super) fn entities_within(
    entities: &[TextEntity],
    range: std::ops::Range<usize>,
) -> Vec<TextEntity> {
    entities
        .iter()
        .filter_map(|entity| {
            let start = entity.utf8_start.max(range.start);
            let end = entity.utf8_end.min(range.end);
            (start < end).then(|| TextEntity {
                utf8_start: start - range.start,
                utf8_end: end - range.start,
                kind: entity.kind.clone(),
            })
        })
        .collect()
}

/// Every line of `lines` behind the quote mark, its entities moved along.
fn quoted(lines: JoinedLines) -> RichBlock {
    const MARK: &str = "❝ ";
    let mut out = JoinedLines::default();
    let mut start = 0;
    for line in lines.text.split('\n') {
        let end = start + line.len();
        let mut entities = entities_within(&lines.entities, start..end);
        for entity in &mut entities {
            entity.utf8_start += MARK.len();
            entity.utf8_end += MARK.len();
        }
        out.push(&format!("{MARK}{line}"), entities);
        start = end + 1;
    }
    // Every line up to the media's moved it by one mark. Media that opens a
    // line (a list's item, a nested quote) goes before that line's mark.
    let placed = lines
        .media
        .into_iter()
        .map(|placed| PlacedMedia {
            at: lines.text.get(..placed.at).map_or(0, |before| {
                let opens = before.is_empty() || before.ends_with('\n');
                let marks = before.split('\n').count() - usize::from(opens);
                placed.at + MARK.len() * marks
            }),
            ..placed
        })
        .collect();
    with_media(
        RichBlock::Paragraph {
            text: out.text,
            entities: out.entities,
            buttons: Vec::new(),
        },
        placed,
    )
}

/// An expandable quote: its first line is the header, the rest the body.
/// `pageBlockExpandableBlockQuote`: since TDLib 1.8.71 it holds `blocks`
/// like `pageBlockBlockQuote`; its first line stays the header.
fn expandable_quote(value: &Value) -> RichBlock {
    let JoinedLines {
        text,
        entities,
        media,
        ..
    } = join_blocks(value.get("blocks").unwrap_or(&Value::Null));
    let (header, body, body_at) = match text.split_once('\n') {
        Some((header, body)) => (header, body, header.len() + 1),
        None => (text.as_str(), "", text.len()),
    };
    let header_entities = entities_within(&entities, 0..header.len());
    let body_entities = entities_within(&entities, body_at..text.len());
    // Media around the header opens the body.
    let placed = media
        .into_iter()
        .map(|placed| PlacedMedia {
            part: 1,
            at: placed.at.saturating_sub(body_at),
            ..placed
        })
        .collect();
    with_media(
        RichBlock::Collapsible {
            header: if header.is_empty() { "Quote" } else { header }.to_string(),
            header_entities,
            body: body.to_string(),
            body_entities,
            open: false,
        },
        placed,
    )
}

fn list_item(item: &Value) -> (RichListItem, Vec<PlacedMedia>) {
    let lines = join_blocks(item.get("blocks").unwrap_or(&Value::Null));
    let parsed = RichListItem {
        label: field_str(item, "label"),
        text: lines.text,
        entities: lines.entities,
        checked: item
            .get("has_checkbox")
            .and_then(Value::as_bool)
            .filter(|has| *has)
            .map(|_| {
                item.get("is_checked")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            }),
    };
    (parsed, lines.media)
}

/// Parse one incoming `pageBlock*` object.
pub fn parse_page_block(value: &Value) -> RichBlock {
    let text = parse_text_block(value);
    let Some(media) = article::block_media(value) else {
        return text;
    };
    // With neither media nor words the block is as it was before.
    let empty = media
        .iter()
        .all(|media| media.show == ArticleShow::Missing && media.caption.is_empty());
    let shown = match &text {
        // These three show their own caption (and the file's name).
        RichBlock::Photo { .. } | RichBlock::Video { .. } | RichBlock::Document { .. } => {
            media.iter().any(|media| media.show != ArticleShow::Missing)
        }
        _ => !empty,
    };
    if !shown {
        return text;
    }
    let placed = media
        .into_iter()
        .map(|media| PlacedMedia {
            part: 0,
            at: 0,
            media,
        })
        .collect();
    with_media(text, placed)
}

/// [`parse_page_block`] before a media block's own media is added.
fn parse_text_block(value: &Value) -> RichBlock {
    match block_type(value) {
        "pageBlockTitle" => heading(1, value, "title"),
        "pageBlockSubtitle" => heading(2, value, "subtitle"),
        "pageBlockHeader" => heading(2, value, "header"),
        "pageBlockSubheader" => heading(3, value, "subheader"),
        "pageBlockKicker" => heading(3, value, "kicker"),
        "pageBlockSectionHeading" => {
            // Schema :4213 — size 1 is the largest, 6 the smallest; this is
            // what the editor's `inputPageBlockSectionHeading` round-trips to.
            let size = value.get("size").and_then(Value::as_i64).unwrap_or(2);
            heading(size.clamp(1, 3) as u8, value, "text")
        }
        "pageBlockParagraph" => paragraph(value),
        "pageBlockPreformatted" => {
            let (text, mut entities, buttons) =
                rich_text_to_parts(value.get("text").unwrap_or(&Value::Null));
            // tdesktop keeps the block's trimmed `language` for highlighting.
            let language = value
                .get("language")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            if !text.is_empty() {
                entities.push(TextEntity {
                    utf8_start: 0,
                    utf8_end: text.len(),
                    kind: if language.is_empty() {
                        TextEntityKind::Pre
                    } else {
                        TextEntityKind::PreCode {
                            language: language.to_owned(),
                        }
                    },
                });
            }
            RichBlock::Paragraph {
                text,
                entities,
                buttons,
            }
        }
        "pageBlockFooter" => {
            let (text, entities, buttons) =
                rich_text_to_parts(value.get("footer").unwrap_or(&Value::Null));
            RichBlock::Paragraph {
                text,
                entities,
                buttons,
            }
        }
        "pageBlockDivider" => RichBlock::Divider,
        "pageBlockAnchor" => RichBlock::Empty,
        "pageBlockList" => {
            let items = value.get("items").and_then(Value::as_array);
            let items = items.map(Vec::as_slice).unwrap_or_default();
            // Schema `pageBlockListItem`: `type` is empty for unordered lists.
            let ordered = items.iter().any(|item| !field_str(item, "type").is_empty());
            let (items, media): (Vec<_>, Vec<_>) = items.iter().map(list_item).unzip();
            let placed = media
                .into_iter()
                .enumerate()
                .flat_map(|(part, media)| {
                    media
                        .into_iter()
                        .map(move |placed| PlacedMedia { part, ..placed })
                })
                .collect();
            with_media(RichBlock::List { ordered, items }, placed)
        }
        "pageBlockBlockQuote" => quoted(join_blocks(value.get("blocks").unwrap_or(&Value::Null))),
        "pageBlockExpandableBlockQuote" => expandable_quote(value),
        "pageBlockPullQuote" => paragraph(value),
        "pageBlockDetails" => {
            let (header, header_entities, _) =
                rich_text_to_parts(value.get("header").unwrap_or(&Value::Null));
            let body = join_blocks(value.get("blocks").unwrap_or(&Value::Null));
            let placed = body
                .media
                .into_iter()
                .map(|placed| PlacedMedia { part: 1, ..placed })
                .collect();
            with_media(
                RichBlock::Collapsible {
                    header,
                    header_entities,
                    body: body.text,
                    body_entities: body.entities,
                    open: value
                        .get("is_open")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                },
                placed,
            )
        }
        // A cover is the block it wraps (tdesktop `AppendBlock`).
        "pageBlockCover" => parse_page_block(value.get("cover").unwrap_or(&Value::Null)),
        "pageBlockDocument" => {
            let document = value.get("document").unwrap_or(&Value::Null);
            RichBlock::Document {
                file_name: field_str(document, "file_name"),
                caption: block_caption(value),
                local_path: None,
            }
        }
        // Schema :4279 (`pageBlockPhoto`) and :4287 (`pageBlockVideo`).
        "pageBlockPhoto" => RichBlock::Photo {
            caption: block_caption(value),
            local_path: None,
        },
        "pageBlockVideo" => RichBlock::Video {
            caption: block_caption(value),
            local_path: None,
        },
        "pageBlockButtonRow" => {
            let buttons = value
                .get("buttons")
                .and_then(Value::as_array)
                .map(|buttons| buttons.iter().map(parse_inline_button).collect())
                .unwrap_or_default();
            RichBlock::ButtonRow { buttons }
        }
        "pageBlockTable" => {
            let rows = value
                .get("cells")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .map(|row| {
                            row.as_array()
                                .map(|cells| {
                                    cells
                                        .iter()
                                        .map(|cell| {
                                            rich_text_to_parts(
                                                cell.get("text").unwrap_or(&Value::Null),
                                            )
                                            .0
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .unwrap_or_default();
            RichBlock::Table { rows }
        }
        other => RichBlock::Unsupported {
            type_name: other.to_string(),
        },
    }
}

/// Parse an incoming `richMessage` object → (blocks, is_full).
/// Known simplification (DECISIONS.md): `is_rtl` is ignored — Hebrew/Arabic
/// rich messages render LTR.
pub fn parse_rich_message(value: &Value) -> (Vec<RichBlock>, bool) {
    let mut blocks: Vec<RichBlock> = value
        .get("blocks")
        .and_then(Value::as_array)
        .map(|blocks| blocks.iter().map(parse_page_block).collect())
        .unwrap_or_default();
    article::number_items(&mut blocks);
    let is_full = value
        .get("is_full")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    (blocks, is_full)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::string_slice, reason = "test code slices known-good literals")]
    use super::*;
    use serde_json::json;

    #[test]
    fn rich_text_flattens_styled_and_buttons() {
        let value = json!({
            "@type": "richTexts",
            "texts": [
                { "@type": "richTextPlain", "text": "Hello " },
                { "@type": "richTextBold", "text": { "@type": "richTextPlain", "text": "bold" } },
                { "@type": "richTextPlain", "text": " " },
                { "@type": "richTextButton", "button": {
                    "@type": "inlineButton",
                    "text": { "@type": "richTextPlain", "text": "Tap" },
                    "style": { "@type": "buttonStylePrimary" },
                    "type": { "@type": "inlineKeyboardButtonTypeCallback", "data": "AQID" },
                }},
            ],
        });
        let (text, entities, buttons) = rich_text_to_parts(&value);
        assert_eq!(text, "Hello bold Tap");
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].kind, TextEntityKind::Bold);
        assert_eq!(&text[entities[0].utf8_start..entities[0].utf8_end], "bold");
        assert_eq!(buttons.len(), 1);
        assert_eq!(buttons[0].text, "Tap");
        assert!(matches!(
            buttons[0].kind,
            crate::telegram::envelope::InlineKeyboardButtonType::Callback { .. }
        ));
    }

    #[test]
    fn preformatted_block_keeps_its_language() {
        let block = |language: &str| {
            parse_page_block(&json!({
                "@type": "pageBlockPreformatted",
                "text": { "@type": "richTextPlain", "text": "let x = 1;" },
                "language": language,
            }))
        };
        let kind = |block: RichBlock| match block {
            RichBlock::Paragraph { entities, .. } => entities.first().map(|e| e.kind.clone()),
            _ => None,
        };
        assert_eq!(
            kind(block(" rust ")),
            Some(TextEntityKind::PreCode {
                language: "rust".into()
            })
        );
        assert_eq!(kind(block("  ")), Some(TextEntityKind::Pre));
    }

    #[test]
    fn rich_text_url_entity_kinds() {
        let bare = json!({
            "@type": "richTextUrl",
            "text": { "@type": "richTextPlain", "text": "https://example.com" },
            "url": "https://example.com",
            "is_cached": false,
        });
        let (_, entities, _) = rich_text_to_parts(&bare);
        assert_eq!(
            entities,
            vec![TextEntity {
                utf8_start: 0,
                utf8_end: 19,
                kind: TextEntityKind::Url,
            }]
        );
        let labeled = json!({
            "@type": "richTextUrl",
            "text": { "@type": "richTextPlain", "text": "site" },
            "url": "https://example.com",
            "is_cached": false,
        });
        let (_, entities, _) = rich_text_to_parts(&labeled);
        assert_eq!(
            entities[0].kind,
            TextEntityKind::TextUrl {
                url: "https://example.com".into()
            }
        );
    }

    #[test]
    fn parse_page_block_kinds() {
        let heading = json!({ "@type": "pageBlockTitle", "title": { "@type": "richTextPlain", "text": "Hi" } });
        assert!(matches!(
            parse_page_block(&heading),
            RichBlock::Heading { level: 1, .. }
        ));
        let divider = json!({ "@type": "pageBlockDivider" });
        assert_eq!(parse_page_block(&divider), RichBlock::Divider);
        let anchor = json!({ "@type": "pageBlockAnchor", "name": "x" });
        assert_eq!(parse_page_block(&anchor), RichBlock::Empty);
        let unknown = json!({ "@type": "pageBlockSlideshow" });
        assert!(matches!(
            parse_page_block(&unknown),
            RichBlock::Unsupported { .. }
        ));
        let doc = json!({
            "@type": "pageBlockDocument",
            "document": { "@type": "document", "file_name": "notes.txt" },
            "caption": { "@type": "pageBlockCaption",
                "text": { "@type": "richTextPlain", "text": "cap" },
                "credit": { "@type": "richTextPlain", "text": "" } },
        });
        assert_eq!(
            parse_page_block(&doc),
            RichBlock::Document {
                file_name: "notes.txt".into(),
                caption: "cap".into(),
                local_path: None,
            }
        );
        let photo = json!({
            "@type": "pageBlockPhoto",
            "photo": { "@type": "photo", "id": 1 },
            "caption": { "@type": "pageBlockCaption",
                "text": { "@type": "richTextPlain", "text": "sunset" },
                "credit": { "@type": "richTextPlain", "text": "" } },
            "url": "",
            "has_spoiler": false,
        });
        assert_eq!(
            parse_page_block(&photo),
            RichBlock::Photo {
                caption: "sunset".into(),
                local_path: None,
            }
        );
        let video = json!({
            "@type": "pageBlockVideo",
            "video": { "@type": "video", "id": 2 },
            "caption": { "@type": "pageBlockCaption",
                "text": { "@type": "richTextPlain", "text": "clip" },
                "credit": { "@type": "richTextPlain", "text": "" } },
            "need_autoplay": false,
            "is_looped": false,
            "has_spoiler": false,
        });
        assert_eq!(
            parse_page_block(&video),
            RichBlock::Video {
                caption: "clip".into(),
                local_path: None,
            }
        );
    }

    #[test]
    fn parse_page_block_list_and_details() {
        let list = json!({
            "@type": "pageBlockList",
            "items": [
                { "@type": "pageBlockListItem", "label": "one", "blocks": [],
                   "has_checkbox": true, "is_checked": true, "value": 0, "type": "" },
                { "@type": "pageBlockListItem", "label": "two", "blocks": [],
                   "has_checkbox": false, "is_checked": false, "value": 0, "type": "" },
            ],
        });
        let RichBlock::List { items, .. } = parse_page_block(&list) else {
            panic!("expected list");
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].checked, Some(true));
        assert_eq!(items[1].checked, None);

        let details = json!({
            "@type": "pageBlockDetails",
            "header": { "@type": "richTextPlain", "text": "More" },
            "blocks": [{ "@type": "pageBlockParagraph",
                "text": { "@type": "richTextPlain", "text": "body" } }],
            "is_open": true,
        });
        assert_eq!(
            parse_page_block(&details),
            RichBlock::Collapsible {
                header: "More".into(),
                header_entities: Vec::new(),
                body: "body".into(),
                body_entities: Vec::new(),
                open: true,
            }
        );
    }
}
