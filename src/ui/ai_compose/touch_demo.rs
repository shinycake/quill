//! Screenshot demos of AI on the text in the message field: the button over
//! a short message, its menu, a rewrite with "Restore Original", the hint,
//! and what "Hide AI tools" leaves.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use crate::ui::screenshot_demo::{DemoSpec, register_demos};
use gpui_kit::*;
use quill::ai_compose::{TextCompositionStyle, TouchUp, prefs};
use quill::settings_catalog::Page;

const DRAFT: &str = "hey can we move the call to tmrw";
const FORMAL: &str = "Hello, would it be possible to move our call to tomorrow?";

fn style(name: &str, title: &str) -> TextCompositionStyle {
    TextCompositionStyle {
        name: name.into(),
        custom_emoji_id: 0,
        title: title.into(),
        is_custom: false,
        is_creator: false,
        install_count: 0,
        prompt: String::new(),
        creator_user_id: 0,
        english_example: None,
    }
}

fn draft(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    prefs::set_persistence(false);
    prefs::set_tools(true);
    prefs::update(|prefs| prefs.tooltip_hidden = true);
    if let Some(session) = app.main_demo_mut() {
        session.messages.ai_compose.styles.set_server(vec![
            style("formal", "Formal"),
            style("friendly", "Friendly"),
            style("short", "Short"),
        ]);
    }
    app.set_composer_markup(DRAFT, window, cx);
    app.composer.update(cx, |input, cx| {
        input.set_selected_range(DRAFT.len()..DRAFT.len(), cx);
        input.focus(window, cx);
    });
}

fn rewritten(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    draft(app, window, cx);
    app.touch_up(TouchUp::Style("formal".into()), window, cx);
    app.demo_touch_answer(FORMAL, window, cx);
}

fn hint(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    draft(app, window, cx);
    prefs::update(|prefs| prefs.tooltip_hidden = false);
}

fn hidden(app: &mut QuillApp, window: &mut Window, cx: &mut Context<QuillApp>) {
    draft(app, window, cx);
    app.hide_ai_tools(cx);
}

fn settings(app: &mut QuillApp, _: &mut Window, cx: &mut Context<QuillApp>) {
    prefs::set_persistence(false);
    app.open_settings_at(Page::Chats, "chats.ai_tools", cx);
}

register_demos! {
    DemoSpec::chats("ready-ai-button", "screenshot demo — the AI button over a short message")
        .setup(draft),
    DemoSpec::chats("ready-ai-rewritten", "screenshot demo — a message rewritten in place")
        .setup(rewritten),
    DemoSpec::chats("ready-ai-hint", "screenshot demo — the AI button's one-time hint")
        .setup(hint),
    DemoSpec::chats("ready-ai-tools-hidden", "screenshot demo — AI tools just hidden")
        .setup(hidden),
    DemoSpec::chats("ready-settings-ai-tools", "screenshot demo — settings, AI tools")
        .setup(settings),
}
