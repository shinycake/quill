//! A link preview's site name, title and description take five lines
//! together, as Telegram Desktop's `linesMax`, and a selection still
//! copies what is cut. On the reaction chips demo.

use super::reaction_chip_tests::{bounds, frames, only, open, settle};
use crate::ui::app::QuillApp;
use crate::ui::selectable_text::selected_message_text;
use gpui_kit::{
    Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use quill::ids::{ChatId, FileId, MessageId};
use quill::telegram::envelope::{
    LinkPreview, LinkPreviewKind, MessageContent, PhotoContent, PhotoSizeView, TextContent,
};

const CHAT: ChatId = ChatId(11);
const ID: MessageId = MessageId(9_603);
const SITE: &str = "link-preview-text-9603-0";
const TITLE: &str = "link-preview-text-9603-1";
const BODY: &str = "link-preview-text-9603-2";

fn tags() -> String {
    let lines: Vec<String> = (1..=60).map(|i| format!("#tag{i}")).collect();
    lines.join("\n")
}

fn paragraph() -> String {
    "a long description of a video that goes on ".repeat(60)
}

fn preview(title: &str, description: &str, large: bool) -> MessageContent {
    let mut text = TextContent::plain("watch this");
    text.link_preview = Some(LinkPreview {
        url: "https://example.org/a".into(),
        display_url: "example.org/a".into(),
        site_name: "Example".into(),
        title: title.into(),
        description: description.into(),
        show_large_media: large,
        has_large_media: true,
        show_media_above_description: false,
        show_above_text: false,
        instant_view_version: 0,
        photo: Some(PhotoContent {
            has_stickers: false,
            caption: String::new(),
            caption_entities: Vec::new(),
            show_caption_above_media: false,
            sizes: vec![PhotoSizeView {
                type_name: "x".into(),
                width: 640,
                height: 640,
                file_id: FileId(1),
            }],
            is_secret: false,
            has_spoiler: false,
            minithumbnail: None,
        }),
        kind: LinkPreviewKind::Plain,
        view_button: None,
    });
    MessageContent::Text(text)
}

fn show(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, content: MessageContent) {
    only(app, vcx, &[ID.0]);
    app.update(vcx, |app, cx| {
        let message = app
            .demo_session
            .as_mut()
            .and_then(|session| session.histories.get_mut(&CHAT.0))
            .and_then(|history| history.messages.get_mut(&ID.0))
            .expect("the demo message");
        message.content = content;
        cx.notify();
    });
    settle(app, vcx);
}

/// The lines the title and the description are drawn on. The site name is
/// one line of the description's size; the title's lines are 14 to its 12.
fn lines(vcx: &mut VisualTestContext) -> (usize, usize) {
    let small = bounds(vcx, SITE).expect(SITE).size.height;
    let title = bounds(vcx, TITLE).expect(TITLE).size.height;
    let body = bounds(vcx, BODY).expect(BODY).size.height;
    (
        (title / (small * (14. / 12.))).round() as usize,
        (body / small).round() as usize,
    )
}

fn drag(vcx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) -> Option<String> {
    let none = Modifiers::none();
    vcx.simulate_mouse_move(from, None, none);
    vcx.simulate_mouse_down(from, MouseButton::Left, none);
    vcx.simulate_mouse_move(to, MouseButton::Left, none);
    vcx.simulate_mouse_up(to, MouseButton::Left, none);
    frames(vcx);
    vcx.update(selected_message_text).map(|(_, text)| text)
}

fn start_of(vcx: &mut VisualTestContext, name: &'static str) -> Point<Pixels> {
    let b = bounds(vcx, name).expect(name);
    point(b.left() + px(0.5), b.top() + px(4.))
}

#[gpui_kit::test]
fn a_cards_text_takes_five_lines(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    // Right-to-left text is wrapped by the bidirectional layout.
    let hebrew = "תיאור ארוך של סרטון שממשיך וממשיך ".repeat(60);
    for description in [tags(), paragraph(), hebrew] {
        for large in [true, false] {
            show(&app, &mut vcx, preview("A title", &description, large));
            assert_eq!(lines(&mut vcx), (1, 3), "large: {large}");
        }
    }
}

#[gpui_kit::test]
fn a_two_line_title_leaves_two_lines(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let title = "a title long enough to wrap onto more than one line ".repeat(4);
    for large in [true, false] {
        show(&app, &mut vcx, preview(&title, &tags(), large));
        assert_eq!(lines(&mut vcx), (2, 2), "large: {large}");
    }
}

#[gpui_kit::test]
fn a_short_description_is_not_cut(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    show(&app, &mut vcx, preview("A title", "one\ntwo", false));
    assert_eq!(lines(&mut vcx), (1, 2));
    let from = start_of(&mut vcx, BODY);
    let end = bounds(&mut vcx, BODY).expect(BODY);
    let to = point(end.right() + px(20.), end.bottom() - px(4.));
    assert_eq!(drag(&mut vcx, from, to).as_deref(), Some("one\ntwo"));
}

#[gpui_kit::test]
fn a_selection_past_the_cut_copies_the_whole_description(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    for large in [true, false] {
        show(&app, &mut vcx, preview("A title", &tags(), large));
        let body = bounds(&mut vcx, BODY).expect(BODY);
        // Within what is shown: only that.
        let line = body.size.height / 3.;
        let from = point(body.left() + px(0.5), body.top() + line / 2.);
        let to = point(body.right(), body.top() + line * 1.5);
        assert_eq!(drag(&mut vcx, from, to).as_deref(), Some("#tag1\n#tag2"));
        // From the message's text to below the card: all of it.
        let text = start_of(&mut vcx, "msg-par-9603-0-0");
        let below = point(body.right(), body.bottom() + px(6.));
        assert_eq!(
            drag(&mut vcx, text, below),
            Some(format!("watch this\nExample\nA title\n{}", tags())),
            "large: {large}"
        );
    }
}
