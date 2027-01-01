//! Screenshot demos: an article with every media block Quill shows, alone
//! and inside a quote, a list and a collapsible block, as a message and as
//! an Instant View page (injected, no live Telegram).
//! `QUILL_DEMO_ARTICLE` picks the files' state: `local` (default), `remote`
//! (nothing downloaded: placeholders and download discs) or `loading`.
//! `QUILL_DEMO_ARTICLE_OWN=1` makes the message the account's own.
//! `QUILL_DEMO_ARTICLE_AT` scrolls the message, which rests at its end, to
//! its `start` or to its collage and slideshow (`groups`).

use super::*;
use crate::ui::demo::{demo_file_json, demo_media_allowlist};
use crate::ui::screenshot_demo::{DemoSpec, register_demos};
use quill::telegram::client::copy_and_parse;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

register_demos![
    DemoSpec::chats(
        "ready-article-media",
        "screenshot demo — an article with every media block (injected)"
    )
    .setup(QuillApp::demo_article_media),
    DemoSpec::chats(
        "ready-iv-article-media",
        "screenshot demo — an Instant View page with every media block (injected)"
    )
    .setup(QuillApp::demo_page_media),
];

pub(in crate::ui) const CHAT: ChatId = ChatId(61);
pub(in crate::ui) const ARTICLE: MessageId = MessageId(6101);
pub(in crate::ui) const PAGE_URL: &str = "https://example.com/alpine-weekend";
/// The first file of the demo's blocks; each block below names its own.
pub(in crate::ui) const FILES: i32 = 61_000;

/// What the demo's files are to the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Files {
    Local,
    Remote,
    /// On their way, `done` bytes of them here.
    Part {
        done: i64,
    },
}

/// Where the message demo is scrolled to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Scrolled {
    Start,
    Groups,
}

impl Scrolled {
    fn chosen() -> Option<Self> {
        match std::env::var("QUILL_DEMO_ARTICLE_AT").as_deref() {
            Ok("start") => Some(Self::Start),
            Ok("groups") => Some(Self::Groups),
            _ => None,
        }
    }
}

impl Files {
    fn chosen() -> Self {
        match std::env::var("QUILL_DEMO_ARTICLE").as_deref() {
            Ok("remote") => Self::Remote,
            Ok("loading") => Self::Part { done: 10 },
            _ => Self::Local,
        }
    }

    /// File `id` (from [`FILES`] on), the fixture `name` when it is local.
    pub(in crate::ui) fn json(self, id: i32, name: &str) -> Value {
        let path = demo_media_allowlist().join(name);
        let local = self == Self::Local;
        let path = match local {
            true => path.to_string_lossy().into_owned(),
            false => String::new(),
        };
        let json = demo_file_json(FILES + id, &path, local);
        let mut file: Value = serde_json::from_str(&json).unwrap_or_default();
        if let Self::Part { done } = self
            && let Some(local) = file.get_mut("local").and_then(Value::as_object_mut)
        {
            local.insert("is_downloading_active".into(), json!(true));
            local.insert("downloaded_size".into(), json!(done));
        }
        file
    }

    pub(in crate::ui) fn photo(self, id: i32, name: &str, size: (i32, i32), words: &str) -> Value {
        json!({"@type": "pageBlockPhoto", "url": "", "has_spoiler": false,
            "caption": caption(words, ""),
            "photo": {"@type": "photo", "has_stickers": false, "minithumbnail": null, "sizes": [
                {"@type": "photoSize", "type": "x", "photo": self.json(id, name),
                 "width": size.0, "height": size.1, "progressive_sizes": []}]}})
    }

    pub(in crate::ui) fn video(self, id: i32, words: &str) -> Value {
        json!({"@type": "pageBlockVideo", "caption": caption(words, ""), "need_autoplay": false,
            "is_looped": false, "has_spoiler": false,
            "video": {"@type": "video", "duration": 12, "width": 640, "height": 360,
                "file_name": "ridge.mp4", "mime_type": "video/mp4", "has_stickers": false,
                "supports_streaming": true, "minithumbnail": null,
                "thumbnail": self.thumbnail(id + 1, "showcase/p2.jpg"),
                "video": self.json(id, "demo-clip-12s.mp4")}})
    }

    pub(in crate::ui) fn animation(self, id: i32, words: &str) -> Value {
        json!({"@type": "pageBlockAnimation", "caption": caption(words, ""), "need_autoplay": true,
            "has_spoiler": false,
            "animation": {"@type": "animation", "duration": 2, "width": 480, "height": 270,
                "file_name": "wind.mp4", "mime_type": "video/mp4", "has_stickers": false,
                "minithumbnail": null,
                "thumbnail": self.thumbnail(id + 1, "demo-gif-still-wide.jpg"),
                "animation": self.json(id, "demo-gif-loop-wide.mp4")}})
    }

    fn thumbnail(self, id: i32, name: &str) -> Value {
        json!({"@type": "thumbnail", "format": {"@type": "thumbnailFormatJpeg"}, "width": 320,
            "height": 180, "file": self.json(id, name)})
    }

    pub(in crate::ui) fn audio(self, id: i32, words: &str) -> Value {
        json!({"@type": "pageBlockAudio", "caption": caption(words, ""),
            "audio": {"@type": "audio", "duration": 214, "title": "Night Drive",
                "performer": "Ada Lovelace", "file_name": "night.mp3", "mime_type": "audio/mpeg",
                "album_cover_minithumbnail": null, "album_cover_thumbnail": null,
                "external_album_covers": [], "audio": self.json(id, "demo-voice.ogg")}})
    }

    pub(in crate::ui) fn voice(self, id: i32, words: &str) -> Value {
        let wave = quill::voice::waveform_base64(&[4, 16, 28, 12, 8, 20, 6, 18, 10, 24, 8, 14]);
        json!({"@type": "pageBlockVoiceNote", "caption": caption(words, ""),
            "voice_note": {"@type": "voiceNote", "duration": 12, "waveform": wave,
                "mime_type": "audio/ogg", "speech_recognition_result": null,
                "voice": self.json(id, "demo-voice.ogg")}})
    }

    pub(in crate::ui) fn document(self, id: i32, words: &str) -> Value {
        json!({"@type": "pageBlockDocument", "caption": caption(words, ""),
            "document": {"@type": "document", "file_name": "demo-notes.txt",
                "mime_type": "text/plain", "minithumbnail": null, "thumbnail": null,
                "document": self.json(id, "demo-notes.txt")}})
    }

    /// Every block, with the nested ones at the end.
    pub(in crate::ui) fn blocks(self) -> Vec<Value> {
        let wide = "showcase/p1.jpg";
        let square = "demo-video-avatar-still.jpg";
        let mut hidden = self.photo(30, wide, (1100, 739), "Click to reveal");
        if let Some(hidden) = hidden.as_object_mut() {
            hidden.insert("has_spoiler".into(), json!(true));
        }
        let mut credited = self.photo(1, wide, (1100, 739), "");
        if let Some(credited) = credited.as_object_mut() {
            credited.insert(
                "caption".into(),
                caption("The ridge at sunrise", "Photo: Ada Lovelace"),
            );
        }
        vec![
            json!({"@type": "pageBlockSectionHeading", "size": 1, "text": plain("Alpine weekend")}),
            json!({"@type": "pageBlockCover", "cover": credited}),
            paragraph("Two days above the tree line, in pictures and sound."),
            self.video(3, "The way up"),
            self.animation(5, "Wind at the pass"),
            group(
                "pageBlockCollage",
                vec![
                    self.photo(10, wide, (1100, 739), ""),
                    self.photo(11, square, (640, 640), ""),
                    self.video(12, ""),
                ],
                "A collage",
            ),
            group(
                "pageBlockSlideshow",
                vec![
                    self.photo(15, wide, (1100, 739), ""),
                    self.photo(16, square, (640, 640), ""),
                    self.photo(17, "demo-thumb.png", (240, 160), ""),
                ],
                "A slideshow",
            ),
            hidden,
            self.audio(20, "The song of the trip"),
            self.voice(21, "A voice note from the hut"),
            self.document(22, "The packing list"),
            map("Where we slept"),
            json!({"@type": "pageBlockBlockQuote", "credit": plain(""), "blocks": [
                paragraph("A quote before its picture"),
                self.photo(40, wide, (1100, 739), "Quoted"),
                paragraph("and after it"),
            ]}),
            json!({"@type": "pageBlockExpandableBlockQuote", "credit": plain(""), "blocks": [
                paragraph("An expandable quote"),
                self.audio(41, ""),
            ]}),
            json!({"@type": "pageBlockList", "items": [
                {"@type": "pageBlockListItem", "label": "1.", "has_checkbox": false,
                 "is_checked": false, "value": 1, "type": "1",
                 "blocks": [paragraph("A list item"), self.photo(42, wide, (1100, 739), "Listed")]},
                {"@type": "pageBlockListItem", "label": "2.", "has_checkbox": false,
                 "is_checked": false, "value": 2, "type": "1",
                 "blocks": [paragraph("with a file"), self.document(43, "")]},
            ]}),
            json!({"@type": "pageBlockDetails", "is_open": true, "header": plain("Details"),
                "blocks": [paragraph("A clip inside"), self.video(44, "Detailed")]}),
            // TDLib may leave the media out: the words still show.
            json!({"@type": "pageBlockAnimation", "animation": null, "need_autoplay": false,
                "has_spoiler": false, "caption": caption("A GIF that is gone", "")}),
        ]
    }
}

pub(in crate::ui) fn plain(text: &str) -> Value {
    json!({"@type": "richTextPlain", "text": text})
}

pub(in crate::ui) fn caption(text: &str, credit: &str) -> Value {
    json!({"@type": "pageBlockCaption", "text": plain(text), "credit": plain(credit)})
}

pub(in crate::ui) fn paragraph(text: &str) -> Value {
    json!({"@type": "pageBlockParagraph", "text": plain(text)})
}

pub(in crate::ui) fn group(kind: &str, blocks: Vec<Value>, words: &str) -> Value {
    json!({"@type": kind, "blocks": blocks, "caption": caption(words, "")})
}

pub(in crate::ui) fn map(words: &str) -> Value {
    json!({"@type": "pageBlockMap", "zoom": 13, "width": 600, "height": 300,
        "caption": caption(words, ""),
        "location": {"@type": "location", "latitude": 45.9237, "longitude": 6.8694,
            "horizontal_accuracy": 0.0}})
}

/// A `richMessage` of `blocks`.
pub(in crate::ui) fn rich_message(blocks: &[Value], is_full: bool) -> Value {
    json!({"@type": "richMessage", "blocks": blocks, "is_rtl": false, "is_full": is_full})
}

impl QuillApp {
    pub(in crate::ui) fn demo_article_apply(&mut self, update: &Value) {
        let Some(session) = self.demo_session.as_mut() else {
            return;
        };
        self.demo_ui
            .seq
            .fetch_max(session.last_seq, Ordering::SeqCst);
        let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> =
            self.demo_ui.sink.clone();
        if let Some(owned) = copy_and_parse(&update.to_string(), &self.demo_ui.seq, &sink) {
            session.apply(owned);
        }
    }

    /// A chat open on one article of `blocks`.
    pub(in crate::ui) fn demo_article_open(
        &mut self,
        blocks: &[Value],
        outgoing: bool,
        is_full: bool,
    ) {
        self.demo_article_apply(&json!({"@type": "updateNewChat", "chat": {"id": CHAT.0,
            "title": "Alpine Trails", "unread_count": 0,
            "type": {"@type": "chatTypePrivate", "user_id": CHAT.0}}}));
        self.demo_article_apply(
            &json!({"@type": "updateChatPosition", "chat_id": CHAT.0, "position": {
                "@type": "chatPosition", "list": {"@type": "chatListMain"}, "order": "90",
                "is_pinned": false}}),
        );
        self.demo_article_apply(&json!({"@type": "updateNewMessage", "message": {
            "id": ARTICLE.0, "chat_id": CHAT.0, "is_outgoing": outgoing, "date": 1_790_640_000,
            "content": {"@type": "messageRichMessage",
                "message": rich_message(blocks, is_full)}}}));
        if let Some(session) = self.demo_session.as_mut() {
            session.open_chat(CHAT);
        }
        self.demo_article_map();
    }

    /// The Instant View reader on a page of `blocks`.
    pub(in crate::ui) fn demo_page_open(&mut self, blocks: &[Value]) {
        let page = json!({"@type": "webPageInstantView", "blocks": blocks, "view_count": 0,
            "version": 2, "is_rtl": false, "is_full": true});
        // The answer's files, as TDLib's would reach the session.
        self.demo_article_apply(&page);
        let (blocks, is_full) = quill::rich::parse_rich_message(&page);
        if let Some(session) = self.demo_session.as_mut() {
            session.messages.instant_view = Some(quill::state::InstantViewPage {
                url: PAGE_URL.to_owned(),
                rich: quill::telegram::envelope::RichMessageContent {
                    blocks,
                    is_full,
                    quote_texts: Default::default(),
                },
            });
        }
        self.demo_article_map();
    }

    /// The map tile of the article's place, as `getMapThumbnailFile` gives.
    fn demo_article_map(&mut self) {
        const TILE: i32 = FILES + 99;
        let Some(session) = self.demo_session.as_mut() else {
            return;
        };
        for (key, _) in session.map_thumbs_to_request() {
            let extra = quill::ids::RequestId(u64::MAX);
            session.media.map_thumbs.expect(extra, key);
            session.media.map_thumbs.answered(extra, TILE);
        }
        let file = Files::Local.json(TILE - FILES, "demo-map-tile.png");
        self.demo_article_apply(&json!({"@type": "updateFile", "file": file}));
    }

    fn demo_article_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = std::env::var_os("QUILL_DEMO_ARTICLE_OWN").is_some();
        self.demo_article_open(&Files::chosen().blocks(), own, true);
        cx.notify();
        let Some(place) = Scrolled::chosen() else {
            return;
        };
        // The chat opens at its end in the first frame.
        let app = cx.entity().downgrade();
        // screen-scope: a one-account demo, scrolled once it is drawn.
        // window-scope: the demo's only window, the one it was set up in.
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |_, cx| {
                let _ = app.update(cx, |this, cx| this.demo_article_scroll(place, cx));
            });
        });
    }

    /// Bring the demo's article to `place`.
    pub(in crate::ui) fn demo_article_scroll(&mut self, place: Scrolled, cx: &mut Context<Self>) {
        let look = self.bubble_look(cx);
        let room = BubbleRoom::of(&look, false);
        // The pictures above the collage at the article's width, and about
        // what their captions, the heading and the gaps take.
        let above = room.padded() as f32 * (739. / 1100. + 2. * 9. / 16.) + 240.;
        let from_top = match place {
            Scrolled::Start => 0.,
            Scrolled::Groups => -above,
        };
        self.start_landing(
            crate::ui::conversation::landing::LandingGoal::At {
                message: ARTICLE,
                from_top,
            },
            cx,
        );
        self.notify_conversation(cx);
        cx.notify();
    }

    fn demo_page_media(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.demo_article_open(&[paragraph("Read it as a page.")], false, true);
        self.demo_page_open(&Files::chosen().blocks());
        cx.notify();
    }
}
