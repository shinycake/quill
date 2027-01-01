use super::*;
use crate::ids::FileId;

pub(crate) fn file(id: i32) -> Value {
    json!({"@type": "file", "id": id, "size": 1000, "expected_size": 1000,
        "local": {"@type": "localFile", "path": "", "can_be_downloaded": true,
            "is_downloading_active": false, "is_downloading_completed": false,
            "downloaded_size": 0},
        "remote": {"@type": "remoteFile", "id": format!("r{id}"), "unique_id": format!("u{id}"),
            "is_uploading_active": false, "is_uploading_completed": true, "uploaded_size": 1000}})
}

fn words(text: &str) -> Value {
    json!({"@type": "richTextPlain", "text": text})
}

fn caption(text: &str, credit: &str) -> Value {
    json!({"@type": "pageBlockCaption", "text": words(text), "credit": words(credit)})
}

fn paragraph(text: &str) -> Value {
    json!({"@type": "pageBlockParagraph", "text": words(text)})
}

fn photo(id: i32, text: &str) -> Value {
    json!({"@type": "pageBlockPhoto", "caption": caption(text, ""), "url": "", "has_spoiler": false,
        "photo": {"@type": "photo", "has_stickers": false, "minithumbnail": null, "sizes": [
            {"@type": "photoSize", "type": "m", "photo": file(id), "width": 320, "height": 240,
             "progressive_sizes": []},
            {"@type": "photoSize", "type": "x", "photo": file(id + 1), "width": 1280, "height": 960,
             "progressive_sizes": []}]}})
}

fn video(id: i32, text: &str) -> Value {
    json!({"@type": "pageBlockVideo", "caption": caption(text, ""), "need_autoplay": true,
        "is_looped": true, "has_spoiler": true,
        "video": {"@type": "video", "duration": 9, "width": 640, "height": 360,
            "file_name": "clip.mp4", "mime_type": "video/mp4", "has_stickers": false,
            "supports_streaming": true, "minithumbnail": null, "thumbnail": null,
            "video": file(id)}})
}

fn animation(id: i32, text: &str) -> Value {
    json!({"@type": "pageBlockAnimation", "caption": caption(text, ""), "need_autoplay": true,
        "has_spoiler": false,
        "animation": {"@type": "animation", "duration": 3, "width": 320, "height": 200,
            "file_name": "loop.mp4", "mime_type": "video/mp4", "has_stickers": false,
            "minithumbnail": null, "thumbnail": null, "animation": file(id)}})
}

fn audio(id: i32, text: &str) -> Value {
    json!({"@type": "pageBlockAudio", "caption": caption(text, ""),
        "audio": {"@type": "audio", "duration": 200, "title": "Song", "performer": "Band",
            "file_name": "song.mp3", "mime_type": "audio/mpeg",
            "album_cover_minithumbnail": null, "album_cover_thumbnail": null,
            "external_album_covers": [], "audio": file(id)}})
}

fn voice(id: i32, text: &str) -> Value {
    json!({"@type": "pageBlockVoiceNote", "caption": caption(text, ""),
        "voice_note": {"@type": "voiceNote", "duration": 4, "waveform": "", "mime_type": "audio/ogg",
            "speech_recognition_result": null, "voice": file(id)}})
}

fn document(id: i32, text: &str) -> Value {
    json!({"@type": "pageBlockDocument", "caption": caption(text, ""),
        "document": {"@type": "document", "file_name": "plan.pdf", "mime_type": "application/pdf",
            "minithumbnail": null, "thumbnail": null, "document": file(id)}})
}

fn map(text: &str) -> Value {
    json!({"@type": "pageBlockMap", "caption": caption(text, ""), "zoom": 13, "width": 600,
        "height": 300, "location": {"@type": "location", "latitude": 45.5, "longitude": 7.25,
            "horizontal_accuracy": 0.0}})
}

fn group(kind: &str, blocks: Vec<Value>, text: &str) -> Value {
    json!({"@type": kind, "blocks": blocks, "caption": caption(text, "")})
}

/// Every media block but the groups, each with its own file (the map has
/// none).
fn every_single() -> Vec<Value> {
    vec![
        photo(10, "photo"),
        video(20, "video"),
        animation(30, "gif"),
        audio(40, "audio"),
        voice(50, "voice"),
        document(60, "file"),
        map("map"),
    ]
}

fn parsed(blocks: Vec<Value>) -> Vec<RichBlock> {
    parse_rich_message(&json!({"blocks": blocks, "is_full": true})).0
}

fn placed(block: &RichBlock) -> &[PlacedMedia] {
    match block {
        RichBlock::WithMedia(block) => &block.placed,
        other => panic!("no media in {other:?}"),
    }
}

/// The captions of the media in `block`, in order, with their text part.
fn captions(block: &RichBlock) -> Vec<(usize, &str)> {
    placed(block)
        .iter()
        .map(|placed| (placed.part, placed.media.caption.as_str()))
        .collect()
}

#[test]
fn every_block_keeps_its_media_and_caption() {
    let blocks = parsed(every_single());
    let kinds: Vec<_> = article_items(&blocks)
        .map(|item| match &item.content {
            MessageContent::Photo(photo) => ("photo", photo.open_file_id()),
            MessageContent::Video(video) => ("video", Some(video.file_id)),
            MessageContent::Animation(gif) => ("gif", Some(gif.file_id)),
            MessageContent::Audio(audio) => ("audio", Some(audio.file_id)),
            MessageContent::VoiceNote(note) => ("voice", Some(note.file_id)),
            MessageContent::Document(file) => ("file", Some(file.file_id)),
            MessageContent::Location(_) => ("map", None),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("photo", Some(FileId(11))),
            ("video", Some(FileId(20))),
            ("gif", Some(FileId(30))),
            ("audio", Some(FileId(40))),
            ("voice", Some(FileId(50))),
            ("file", Some(FileId(60))),
            ("map", None),
        ]
    );
    for (block, (kind, _)) in blocks.iter().zip(&kinds) {
        assert_eq!(captions(block), [(0, *kind)]);
    }
    let indices: Vec<_> = article_items(&blocks).map(|item| item.index).collect();
    assert_eq!(indices, [0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn a_block_keeps_its_flags_and_link() {
    let mut linked = photo(10, "");
    linked["url"] = json!("https://example.com/full");
    linked["has_spoiler"] = json!(true);
    let blocks = parsed(vec![video(20, ""), linked]);
    let items: Vec<_> = article_items(&blocks).collect();
    assert!(items[0].autoplay && items[0].looped);
    assert!(crate::media_spoiler::has_media_spoiler(&items[0].content));
    assert!(!items[1].autoplay && !items[1].looped);
    assert!(crate::media_spoiler::has_media_spoiler(&items[1].content));
    assert_eq!(items[1].url, "https://example.com/full");
}

#[test]
fn a_credit_follows_the_caption_on_its_own_line() {
    let mut block = photo(10, "");
    block["caption"] = json!({"@type": "pageBlockCaption", "text": words("A lake"),
        "credit": {"@type": "richTextBold", "text": words("Ada")}});
    let blocks = parsed(vec![block.clone()]);
    let media = &placed(&blocks[0])[0].media;
    assert_eq!(media.caption, "A lake\nAda");
    assert_eq!(media.caption_entities[0].utf8_start, 7);
    block["caption"]["text"] = words("");
    assert_eq!(placed(&parsed(vec![block])[0])[0].media.caption, "Ada");
}

#[test]
fn a_block_without_its_media_shows_its_caption() {
    for kind in [
        "Photo",
        "Video",
        "Animation",
        "Audio",
        "VoiceNote",
        "Document",
        "Map",
    ] {
        // The whole block, a null and an empty object, each with and
        // without words.
        for (field, value) in [
            ("x", json!(1)),
            ("media", Value::Null),
            ("media", json!({})),
        ] {
            let field = match (field, kind) {
                ("media", "VoiceNote") => "voice_note",
                ("media", "Map") => "other",
                ("media", _) => &kind.to_lowercase(),
                (other, _) => other,
            };
            let mut block = json!({"@type": format!("pageBlock{kind}"),
                "caption": caption("words", "")});
            block[field] = value;
            if kind == "Map" {
                // A place without coordinates is still a place to TDLib.
                let _ = parsed(vec![block]);
                continue;
            }
            let blocks = parsed(vec![block.clone()]);
            assert_eq!(article_items(&blocks).count(), 0, "{kind}");
            let shown = match &blocks[0] {
                RichBlock::WithMedia(block) => block.placed[0].media.caption.clone(),
                RichBlock::Photo { caption, .. }
                | RichBlock::Video { caption, .. }
                | RichBlock::Document { caption, .. } => caption.clone(),
                other => panic!("{kind}: {other:?}"),
            };
            assert_eq!(shown, "words", "{kind}");
            // Inside another block too, where it was dropped before.
            let quote = parsed(vec![
                json!({"@type": "pageBlockBlockQuote", "blocks": [block], "credit": null}),
            ]);
            assert_eq!(captions(&quote[0]), [(0, "words")], "{kind}");
        }
        let bare = parsed(vec![
            json!({"@type": format!("pageBlock{kind}"), "caption": null}),
        ]);
        assert_eq!(bare.len(), 1);
    }
}

#[test]
fn groups_hold_their_pictures_and_what_else_they_carry_follows() {
    let inside = vec![
        photo(10, "one"),
        video(20, "two"),
        animation(30, "three"),
        audio(40, "a"),
    ];
    for (kind, slideshow) in [("pageBlockCollage", false), ("pageBlockSlideshow", true)] {
        let blocks = parsed(vec![group(kind, inside.clone(), "all")]);
        let [group, rest] = placed(&blocks[0]) else {
            panic!("a group and the track after it");
        };
        match (&group.media.show, slideshow) {
            (ArticleShow::Collage(items), false) | (ArticleShow::Slideshow(items), true) => {
                assert_eq!(items.len(), 3);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&rest.media.show, ArticleShow::One(item)
            if matches!(item.content, MessageContent::Audio(_))));
        // The caption stands under the last of them.
        assert_eq!(captions(&blocks[0]), [(0, ""), (0, "all")]);
    }
    let empty = parsed(vec![group("pageBlockCollage", Vec::new(), "none")]);
    assert_eq!(captions(&empty[0]), [(0, "none")]);
    assert_eq!(article_items(&empty).count(), 0);
}

#[test]
fn a_long_collage_is_split_and_a_slideshow_is_not() {
    let many: Vec<_> = (0..23).map(|n| photo(100 + 2 * n, "")).collect();
    let blocks = parsed(vec![
        group("pageBlockCollage", many.clone(), "last"),
        group("pageBlockSlideshow", many, ""),
    ]);
    let sizes: Vec<_> = placed(&blocks[0])
        .iter()
        .map(|placed| placed.media.items().len())
        .collect();
    assert_eq!(sizes, [10, 10, 3]);
    assert_eq!(captions(&blocks[0]), [(0, ""), (0, ""), (0, "last")]);
    assert_eq!(placed(&blocks[1])[0].media.items().len(), 23);
    assert_eq!(
        article_items(&blocks).last().map(|item| item.index),
        Some(45)
    );
}

#[test]
fn a_cover_is_the_block_it_wraps() {
    let blocks = parsed(vec![
        json!({"@type": "pageBlockCover", "cover": photo(10, "cover")}),
    ]);
    assert_eq!(captions(&blocks[0]), [(0, "cover")]);
    let none = parsed(vec![json!({"@type": "pageBlockCover"})]);
    assert!(matches!(none[0], RichBlock::Unsupported { .. }));
}

/// The segments of text `part` of `block` as words, media as `[caption]`.
fn cut(block: &RichBlock, part: usize, text: &str, entities: &[TextEntity]) -> Vec<String> {
    let RichBlock::WithMedia(block) = block else {
        panic!("no media in {block:?}");
    };
    block
        .segments(part, text, entities)
        .into_iter()
        .map(|segment| match segment {
            Segment::Text { text, .. } => text,
            Segment::Media(media) => format!("[{}]", media.caption),
        })
        .collect()
}

#[test]
fn media_in_a_quote_stands_between_its_lines() {
    let inside = |blocks: Vec<Value>| {
        parsed(vec![
            json!({"@type": "pageBlockBlockQuote", "blocks": blocks, "credit": null}),
        ])
    };
    let blocks = inside(vec![
        paragraph("one"),
        photo(10, "p"),
        paragraph("two\nthree"),
        video(20, "v"),
    ]);
    let RichBlock::Paragraph { text, entities, .. } = blocks[0].text_block() else {
        panic!("a quote is a paragraph");
    };
    // The words are what they were before the media was read.
    assert_eq!(text, "❝ one\n❝ two\n❝ three");
    assert_eq!(
        cut(&blocks[0], 0, text, entities),
        ["❝ one", "[p]", "❝ two\n❝ three", "[v]"]
    );

    let blocks = inside(vec![photo(10, "p"), paragraph("one")]);
    assert_eq!(cut(&blocks[0], 0, "❝ one", &[]), ["[p]", "❝ one"]);
    // At the start of a later line: that line keeps its mark, after it.
    let list = |blocks: Vec<Value>| {
        json!({"@type": "pageBlockList", "items": [{"@type": "pageBlockListItem",
            "label": "•", "type": "", "blocks": blocks}]})
    };
    let later = vec![photo(10, "p"), paragraph("two")];
    let blocks = inside(vec![paragraph("one"), list(later)]);
    let RichBlock::Paragraph { text, entities, .. } = blocks[0].text_block() else {
        panic!("a quote is a paragraph");
    };
    assert_eq!(
        cut(&blocks[0], 0, text, entities),
        ["❝ one", "[p]", "❝ two"]
    );
    let details = json!({"@type": "pageBlockBlockQuote", "credit": null,
        "blocks": [photo(10, "p"), paragraph("two")]});
    let blocks = inside(vec![paragraph("one"), details, video(20, "v")]);
    let RichBlock::Paragraph { text, entities, .. } = blocks[0].text_block() else {
        panic!("a quote is a paragraph");
    };
    assert_eq!(
        cut(&blocks[0], 0, text, entities),
        ["❝ one", "[p]", "❝ ❝ two", "[v]"]
    );
    // No words at all: no lone quote mark either.
    let blocks = inside(vec![photo(10, "p"), map("m")]);
    assert_eq!(cut(&blocks[0], 0, "❝ ", &[]), ["[p]", "[m]"]);
}

#[test]
fn a_cut_keeps_the_styles_of_each_side() {
    let bold = json!({"@type": "pageBlockParagraph",
        "text": {"@type": "richTextBold", "text": words("bold")}});
    let blocks = parsed(vec![
        json!({"@type": "pageBlockDetails", "header": words("More"),
        "is_open": true, "blocks": [paragraph("plain"), photo(10, "p"), bold]}),
    ]);
    let (
        RichBlock::WithMedia(block),
        RichBlock::Collapsible {
            body,
            body_entities,
            ..
        },
    ) = (&blocks[0], blocks[0].text_block())
    else {
        panic!("details with media");
    };
    assert_eq!(body, "plain\nbold");
    let segments = block.segments(1, body, body_entities);
    let Some(Segment::Text { text, entities }) = segments.last() else {
        panic!("the words after the photo");
    };
    assert_eq!(
        (text.as_str(), entities[0].utf8_start, entities[0].utf8_end),
        ("bold", 0, 4)
    );
}

#[test]
fn media_in_a_list_stays_with_its_item() {
    let list = json!({"@type": "pageBlockList", "items": [
        {"@type": "pageBlockListItem", "label": "•", "type": "", "blocks": [paragraph("one")]},
        {"@type": "pageBlockListItem", "label": "•", "type": "",
         "blocks": [paragraph("two"), audio(40, "a")]},
        {"@type": "pageBlockListItem", "label": "•", "type": "", "blocks": [document(60, "f")]}]});
    let blocks = parsed(vec![list.clone()]);
    assert_eq!(captions(&blocks[0]), [(1, "a"), (2, "f")]);
    assert_eq!(cut(&blocks[0], 1, "two", &[]), ["two", "[a]"]);
    assert_eq!(cut(&blocks[0], 2, "", &[]), ["[f]"]);
    // The list inside details: still after the words of its own item.
    let blocks = parsed(vec![
        json!({"@type": "pageBlockDetails", "header": words("More"),
        "is_open": true, "blocks": [paragraph("zero"), list, paragraph("end")]}),
    ]);
    let RichBlock::Collapsible { body, .. } = blocks[0].text_block() else {
        panic!("details");
    };
    assert_eq!(body, "zero\none\ntwo\n\nend");
    assert_eq!(
        cut(&blocks[0], 1, body, &[]),
        ["zero\none\ntwo", "[a]", "[f]", "end"]
    );
}

#[test]
fn every_block_nests_in_quotes_lists_and_details() {
    let mut inside = every_single();
    inside.push(group(
        "pageBlockCollage",
        vec![photo(70, ""), video(80, "")],
        "collage",
    ));
    inside.push(group(
        "pageBlockSlideshow",
        vec![photo(90, ""), photo(92, "")],
        "slides",
    ));
    inside.push(json!({"@type": "pageBlockCover", "cover": photo(94, "cover")}));
    let wanted = [
        "photo", "video", "gif", "audio", "voice", "file", "map", "collage", "slides", "cover",
    ];
    let quote = json!({"@type": "pageBlockBlockQuote", "blocks": inside, "credit": null});
    let folded =
        json!({"@type": "pageBlockExpandableBlockQuote", "blocks": inside, "credit": null});
    let details = json!({"@type": "pageBlockDetails", "header": words("More"), "blocks": inside,
        "is_open": false});
    let list = json!({"@type": "pageBlockList", "items": [
        {"@type": "pageBlockListItem", "label": "", "type": "", "blocks": inside}]});
    let deep = json!({"@type": "pageBlockBlockQuote", "credit": null, "blocks": [
        {"@type": "pageBlockDetails", "header": words("More"), "is_open": true, "blocks": [list]}]});
    for outer in [quote, folded, details, list, deep] {
        let blocks = parsed(vec![outer.clone()]);
        let found: Vec<_> = captions(&blocks[0])
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert_eq!(found, wanted, "{}", outer["@type"]);
        assert_eq!(article_items(&blocks).count(), 12);
        // The files of all of them reach the session, both photo sizes too.
        let mut files: Vec<_> = rich_message_files(&json!({"blocks": [outer]}))
            .into_iter()
            .map(|file| file.id.0)
            .collect();
        files.sort_unstable();
        assert_eq!(
            files,
            [
                10, 11, 20, 30, 40, 50, 60, 70, 71, 80, 90, 91, 92, 93, 94, 95
            ]
        );
    }
}

#[test]
fn an_expandable_quote_keeps_its_first_line_as_the_header() {
    let blocks = parsed(vec![
        json!({"@type": "pageBlockExpandableBlockQuote", "credit": null,
        "blocks": [photo(10, "first"), paragraph("head"), photo(12, "second"), paragraph("tail"),
            photo(14, "third")]}),
    ]);
    let RichBlock::Collapsible { header, body, .. } = blocks[0].text_block() else {
        panic!("a collapsible quote");
    };
    assert_eq!((header.as_str(), body.as_str()), ("head", "tail"));
    assert_eq!(
        cut(&blocks[0], 1, body, &[]),
        ["[first]", "[second]", "tail", "[third]"]
    );
}

/// Copying, previews, drafts and the character count read the same words
/// whether or not TDLib sent the media.
#[test]
fn text_readers_see_the_block_without_its_media() {
    let with = every_single();
    let without: Vec<Value> = with
        .iter()
        .cloned()
        .map(|mut block| {
            for field in [
                "photo",
                "video",
                "animation",
                "audio",
                "voice_note",
                "location",
            ] {
                if let Some(media) = block.get_mut(field) {
                    *media = Value::Null;
                }
            }
            if let Some(file) = block.get_mut("document") {
                file["document"] = Value::Null;
            }
            block
        })
        .collect();
    let message = |blocks: &[Value]| {
        let value = json!({"@type": "messageRichMessage", "message": {"@type": "richMessage",
            "blocks": blocks, "is_rtl": false, "is_full": true}});
        match parse_content(Some(&value)).0 {
            MessageContent::RichMessage(rich) => rich,
            other => panic!("{other:?}"),
        }
    };
    let (with, without) = (message(&with), message(&without));
    assert_eq!(with.copy_text(), "photo\nvideo\nplan.pdf\nfile");
    assert_eq!(with.copy_text(), without.copy_text());
    assert_eq!(with.quote_texts, without.quote_texts);
    assert_eq!(
        rich_blocks_char_len(&with.blocks),
        rich_blocks_char_len(&without.blocks)
    );
    let previews = |rich: &crate::telegram::envelope::RichMessageContent| {
        rich.blocks
            .iter()
            .filter_map(|block| block.preview_text().map(str::to_string))
            .collect::<Vec<_>>()
    };
    assert_eq!(previews(&with), previews(&without));
    // A received draft is edited as text: none of its media is sent again.
    assert!(
        with.blocks
            .iter()
            .all(|block| input_page_block_json(block).is_none())
    );
}

#[test]
fn an_item_id_names_its_article_and_place() {
    let message = ArticleOwner::Message(MessageId(0x7fff_ffff << 20));
    let page = ArticleOwner::page("https://example.com/story");
    assert_ne!(page, ArticleOwner::page("https://example.com/other"));
    for owner in [message, page, ArticleOwner::Message(MessageId(5))] {
        for index in [0, 7, ARTICLE_ITEMS_MAX - 1] {
            let id = owner.item_id(index);
            assert!(id.0 > 0, "negative ids are saved tracks");
            assert_eq!(item_of_id(id), Some((owner, index)));
        }
    }
    assert_eq!(item_of_id(MessageId(0x7fff_ffff << 20)), None);
    assert_eq!(item_of_id(MessageId(-3)), None);
    assert_eq!(message_of_id(MessageId(5)), Some(MessageId(5)));
    assert_eq!(
        message_of_id(message.item_id(3)),
        Some(MessageId(0x7fff_ffff << 20))
    );
    assert_eq!(message_of_id(page.item_id(3)), None);
}
