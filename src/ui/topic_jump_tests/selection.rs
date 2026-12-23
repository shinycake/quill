//! Selecting and copying message text with the pointer (issue 1689), in the
//! real window over a forum topic.
use super::*;
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, point};

const MSG: i64 = 5_000;

fn formatted(id: i64, outgoing: bool, text: &str, entities: &[(&str, &str)]) -> Value {
    let entities: Vec<Value> = entities
        .iter()
        .map(|(part, kind)| {
            let at = text.find(part).expect("part in text");
            let offset = text.get(..at).unwrap_or_default().encode_utf16().count();
            json!({"@type": "textEntity", "offset": offset,
                "length": part.encode_utf16().count(), "type": {"@type": kind}})
        })
        .collect();
    let mut message = message(id);
    message["is_outgoing"] = json!(outgoing);
    message["topic_id"] = json!({"@type": "messageTopicForum", "forum_topic_id": TALK});
    message["content"] = json!({"@type": "messageText",
        "text": {"@type": "formattedText", "text": text, "entities": entities}});
    message
}

fn open_talk(cx: &mut TestAppContext, messages: Vec<Value>) -> Forum {
    let mut forum = Forum::new(cx);
    forum.vcx.update(|_, cx| cx.set_reduce_motion(true));
    forum.open_forum();
    forum.open_topic(TALK);
    for message in messages {
        forum.take(json!({"@type": "updateNewMessage", "message": message}));
    }
    forum.serve();
    // The history settles at its end on the next redraw.
    forum
        .vcx
        .simulate_mouse_move(point(px(700.), px(300.)), None, Modifiers::none());
    forum.serve();
    forum
}

impl Forum {
    /// The box of the element drawn under `id`.
    fn boxed(&mut self, id: String) -> gpui_kit::Bounds<Pixels> {
        self.serve();
        let id: &'static str = id.leak();
        self.vcx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("`{id}` is not on screen"))
    }

    /// The box of paragraph `run` of message `id`.
    fn paragraph(&mut self, id: i64, run: usize) -> gpui_kit::Bounds<Pixels> {
        self.boxed(format!("msg-par-{id}-0-{run}"))
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let none = Modifiers::none();
        self.vcx.simulate_mouse_move(from, None, none);
        self.vcx.simulate_mouse_down(from, MouseButton::Left, none);
        self.vcx.simulate_mouse_move(to, MouseButton::Left, none);
        self.vcx.simulate_mouse_up(to, MouseButton::Left, none);
        self.serve();
    }

    /// Ctrl+C, and what reached the clipboard.
    fn copied(&mut self) -> Option<String> {
        self.vcx
            .update(|_, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("-".into())));
        self.vcx.simulate_keystrokes("ctrl-c");
        self.vcx
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
            .filter(|text| text != "-")
    }
}

fn start_of(bounds: gpui_kit::Bounds<Pixels>) -> Point<Pixels> {
    point(bounds.left() + px(1.), bounds.top() + px(6.))
}

fn end_of(bounds: gpui_kit::Bounds<Pixels>) -> Point<Pixels> {
    point(bounds.right() - px(1.), bounds.bottom() - px(6.))
}

const CODE: &str = "let a = 1;\nlet b = 2;";
const TEXT: &str = "intro line\nsecond line here\nlet a = 1;\nlet b = 2;\nafter the code";

fn code_message(id: i64, outgoing: bool) -> Value {
    let mut message = formatted(id, outgoing, TEXT, &[(CODE, "textEntityTypePre")]);
    message["content"]["text"]["entities"][0]["type"] =
        json!({"@type": "textEntityTypePreCode", "language": "rust"});
    message
}

impl Forum {
    fn pre(&mut self, id: i64) -> gpui_kit::Bounds<Pixels> {
        self.boxed(format!("msg-pre-{}-{id}-0-1", FORUM.0))
    }

    fn click_at(&mut self, at: Point<Pixels>) {
        self.vcx.simulate_click(at, Modifiers::none());
        self.serve();
    }

    fn selected_messages(&mut self) -> Vec<i64> {
        self.app.read_with(&self.vcx, |app, _| {
            app.forward_draft()
                .map(|draft| draft.message_ids.iter().map(|id| id.0).collect())
                .unwrap_or_default()
        })
    }
}

/// The code of the block: under the language line, clear of the copy button.
fn code_ends(pre: gpui_kit::Bounds<Pixels>) -> (Point<Pixels>, Point<Pixels>) {
    (
        point(pre.left() + px(9.), pre.bottom() - px(33.)),
        point(pre.right() - px(30.), pre.bottom() - px(8.)),
    )
}

#[gpui_kit::test]
fn a_drag_in_a_code_block_selects_the_code(cx: &mut TestAppContext) {
    for outgoing in [false, true] {
        let mut forum = open_talk(cx, vec![code_message(MSG, outgoing)]);
        let (from, to) = code_ends(forum.pre(MSG));
        forum.drag(from, to);
        assert_eq!(forum.copied().as_deref(), Some(CODE), "own: {outgoing}");
    }
}

#[gpui_kit::test]
fn a_drag_from_the_text_into_a_code_block_takes_both(cx: &mut TestAppContext) {
    let mut forum = open_talk(cx, vec![code_message(MSG, false)]);
    let first = forum.paragraph(MSG, 0);
    let last = forum.paragraph(MSG, 2);
    forum.drag(start_of(first), end_of(last));
    let copied = forum.copied().expect("copied");
    let lines: Vec<&str> = copied.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(lines, TEXT.lines().collect::<Vec<_>>());
}

#[gpui_kit::test]
fn a_click_on_the_language_of_a_code_block_copies_it(cx: &mut TestAppContext) {
    let mut forum = open_talk(cx, vec![code_message(MSG, false)]);
    let pre = forum.pre(MSG);
    forum
        .vcx
        .update(|_, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("-".into())));
    forum.click_at(point(pre.left() + px(14.), pre.top() + px(10.)));
    let copied = forum
        .vcx
        .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(CODE));
}

fn two_messages(cx: &mut TestAppContext, outgoing: bool) -> Forum {
    open_talk(
        cx,
        vec![
            formatted(MSG, outgoing, "the first message", &[]),
            formatted(MSG + 1, outgoing, "the second message", &[]),
        ],
    )
}

#[gpui_kit::test]
fn a_text_drag_into_the_next_message_selects_both_messages(cx: &mut TestAppContext) {
    for outgoing in [false, true] {
        let mut forum = two_messages(cx, outgoing);
        let first = forum.paragraph(MSG, 0);
        let second = forum.paragraph(MSG + 1, 0);
        // A real pointer crosses its own message on the way out.
        let none = Modifiers::none();
        let from = start_of(first);
        forum.vcx.simulate_mouse_move(from, None, none);
        forum.vcx.simulate_mouse_down(from, MouseButton::Left, none);
        for to in [end_of(first), end_of(second)] {
            forum.vcx.simulate_mouse_move(to, MouseButton::Left, none);
            forum.serve();
        }
        forum
            .vcx
            .simulate_mouse_up(end_of(second), MouseButton::Left, none);
        forum.serve();
        assert_eq!(forum.selected_messages(), [MSG, MSG + 1], "own: {outgoing}");
    }
}

#[gpui_kit::test]
fn a_text_drag_that_comes_back_to_its_message_keeps_the_text(cx: &mut TestAppContext) {
    let mut forum = two_messages(cx, false);
    let first = forum.paragraph(MSG, 0);
    let second = forum.paragraph(MSG + 1, 0);
    let none = Modifiers::none();
    let from = start_of(first);
    forum.vcx.simulate_mouse_move(from, None, none);
    forum.vcx.simulate_mouse_down(from, MouseButton::Left, none);
    for to in [end_of(first), end_of(second), end_of(first)] {
        forum.vcx.simulate_mouse_move(to, MouseButton::Left, none);
        forum.serve();
    }
    forum
        .vcx
        .simulate_mouse_up(end_of(first), MouseButton::Left, none);
    forum.serve();
    assert_eq!(forum.selected_messages(), Vec::<i64>::new());
    assert_eq!(forum.copied().as_deref(), Some("the first message"));
}

#[gpui_kit::test]
fn a_chat_window_selects_code_and_across_messages(cx: &mut TestAppContext) {
    // The forum read as one list: a chat window shows it.
    let mut forum = Forum::viewed(cx, false);
    forum.vcx.update(|_, cx| cx.set_reduce_motion(true));
    forum.open_forum();
    for message in [
        code_message(MSG, false),
        formatted(MSG + 1, false, "the second message", &[]),
    ] {
        forum.take(json!({"@type": "updateNewMessage", "message": message}));
    }
    forum.serve();
    let main = forum.vcx.update(|window, _| window.window_handle());
    forum.update(|app, window, cx| app.open_chat_in_new_window(FORUM, window, cx));
    let other = forum
        .vcx
        .windows()
        .into_iter()
        .find(|window| window.window_id() != main.window_id())
        .expect("the chat window");
    forum.vcx = VisualTestContext::from_window(other, &forum.vcx);
    forum.vcx.update(|window, _| window.activate_window());
    forum.serve();
    forum
        .vcx
        .simulate_mouse_move(point(px(200.), px(100.)), None, Modifiers::none());
    forum.serve();
    let (from, to) = code_ends(forum.pre(MSG));
    forum.drag(from, to);
    assert_eq!(forum.copied().as_deref(), Some(CODE));
    // Off the code, to drop that selection, then across the two messages.
    let code_paragraph = forum.paragraph(MSG, 0);
    forum.click_at(start_of(code_paragraph));
    let second = forum.paragraph(MSG + 1, 0);
    let none = Modifiers::none();
    let from = start_of(code_paragraph);
    forum.vcx.simulate_mouse_down(from, MouseButton::Left, none);
    for to in [end_of(code_paragraph), end_of(second)] {
        forum.vcx.simulate_mouse_move(to, MouseButton::Left, none);
        forum.serve();
    }
    forum
        .vcx
        .simulate_mouse_up(end_of(second), MouseButton::Left, none);
    forum.serve();
    let copied = forum.copied().expect("the messages");
    assert!(
        copied.contains("let a = 1;") && copied.contains("the second message"),
        "{copied}"
    );
}

/// What works already stays: a line, a quote, a link and inline code.
#[gpui_kit::test]
fn a_drag_selects_formatted_text_and_a_click_on_inline_code_copies(cx: &mut TestAppContext) {
    let text = "see example.org and `x = 1` now";
    let mut forum = open_talk(
        cx,
        vec![
            formatted(
                MSG,
                false,
                text,
                &[
                    ("example.org", "textEntityTypeUrl"),
                    ("`x = 1`", "textEntityTypeCode"),
                ],
            ),
            formatted(
                MSG + 1,
                true,
                "quoted words",
                &[("quoted words", "textEntityTypeBlockQuote")],
            ),
        ],
    );
    let line = forum.paragraph(MSG, 0);
    forum.drag(start_of(line), end_of(line));
    assert_eq!(forum.copied().as_deref(), Some(text));
    let quote = forum.paragraph(MSG + 1, 0);
    forum.drag(start_of(quote), end_of(quote));
    assert_eq!(forum.copied().as_deref(), Some("quoted words"));
}
