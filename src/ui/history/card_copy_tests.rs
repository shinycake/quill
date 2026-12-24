//! Selecting across a message's own text and what hangs under it: a link
//! preview card and a fact check. On the reaction chips demo.

use super::reaction_chip_tests::{bounds, frames, only, open, settle};
use crate::ui::app::QuillApp;
use crate::ui::selectable_text::selected_message_text;
use gpui_kit::{
    Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use quill::ids::{ChatId, FileId, MessageId};
use quill::platform::os_launch_attempts;
use quill::telegram::envelope::{
    DocumentContent, FactCheck, LinkPreview, LinkPreviewKind, MessageContent, TextContent,
};

const CHAT: ChatId = ChatId(11);
const ID: MessageId = MessageId(9_603);

fn show(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, content: MessageContent, check: &str) {
    only(app, vcx, &[ID.0]);
    app.update(vcx, |app, cx| {
        let message = app
            .demo_session
            .as_mut()
            .and_then(|session| session.histories.get_mut(&CHAT.0))
            .and_then(|history| history.messages.get_mut(&ID.0))
            .expect("the demo message");
        message.content = content;
        message.extras.fact_check = (!check.is_empty()).then(|| FactCheck::plain(check, "US"));
        cx.notify();
    });
    settle(app, vcx);
}

/// A drag from `from` to `to`, then what a copy would take.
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

fn end_of(vcx: &mut VisualTestContext, name: &'static str) -> Point<Pixels> {
    let b = bounds(vcx, name).expect(name);
    point(b.right() - px(0.5), b.bottom() - px(4.))
}

fn preview(above: bool) -> MessageContent {
    let mut text = TextContent::plain("read this");
    text.link_preview = Some(LinkPreview {
        url: "https://example.org/a".into(),
        display_url: "example.org/a".into(),
        site_name: "Example".into(),
        title: "A title".into(),
        description: "Words about it".into(),
        show_large_media: false,
        has_large_media: false,
        show_media_above_description: false,
        show_above_text: above,
        instant_view_version: 0,
        photo: None,
        kind: LinkPreviewKind::Plain,
        view_button: None,
    });
    MessageContent::Text(text)
}

#[gpui_kit::test]
fn a_caption_and_its_fact_check_are_copied_together(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    let document = MessageContent::Document(DocumentContent {
        file_name: "a.pdf".into(),
        mime_type: "application/pdf".into(),
        caption: "the caption".into(),
        caption_entities: Vec::new(),
        file_id: FileId(1),
        thumbnail: None,
        minithumbnail: None,
        size: 1,
    });
    show(&app, &mut vcx, document, "checked");
    // Within the caption alone: the unselected fact check must not clear it.
    let from = start_of(&mut vcx, "msg-par-9603-1-0");
    let to = end_of(&mut vcx, "msg-par-9603-1-0");
    assert_eq!(drag(&mut vcx, from, to).as_deref(), Some("the caption"));
    let to = end_of(&mut vcx, "fact-check-text-9603");
    assert_eq!(
        drag(&mut vcx, from, to).as_deref(),
        Some("the caption\nchecked")
    );
}

#[gpui_kit::test]
fn a_link_preview_card_is_selected_with_the_text_in_reading_order(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    show(&app, &mut vcx, preview(false), "");
    let title = start_of(&mut vcx, "link-preview-text-9603-1");
    let end = end_of(&mut vcx, "link-preview-text-9603-2");
    assert_eq!(
        drag(&mut vcx, title, end).as_deref(),
        Some("A title\nWords about it")
    );
    let text = start_of(&mut vcx, "msg-par-9603-0-0");
    let copied = drag(&mut vcx, text, end);
    assert_eq!(
        copied.as_deref(),
        Some("read this\nExample\nA title\nWords about it")
    );

    show(&app, &mut vcx, preview(true), "");
    let site = start_of(&mut vcx, "link-preview-text-9603-0");
    let end = end_of(&mut vcx, "msg-par-9603-0-0");
    assert_eq!(
        drag(&mut vcx, site, end).as_deref(),
        Some("Example\nA title\nWords about it\nread this")
    );
}

#[gpui_kit::test]
fn a_click_on_a_card_opens_its_link_and_a_drag_does_not(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx);
    show(&app, &mut vcx, preview(false), "");
    let before = os_launch_attempts();
    let from = start_of(&mut vcx, "link-preview-text-9603-2");
    let to = end_of(&mut vcx, "link-preview-text-9603-2");
    assert_eq!(drag(&mut vcx, from, to).as_deref(), Some("Words about it"));
    assert_eq!(os_launch_attempts(), before, "a drag opened the link");
    vcx.simulate_click(from, Modifiers::none());
    frames(&mut vcx);
    assert_eq!(os_launch_attempts(), before + 1, "a click did not");
}
