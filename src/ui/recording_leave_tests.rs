//! A message being recorded is never lost by another action.
#![cfg(test)]
#![cfg(feature = "demo-capture")]

use super::task_rig_tests::*;
use crate::ui::app::QuillApp;
use crate::ui::media_panel::PanelTab;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext};

/// Another chat opened while a voice message records.
#[gpui_kit::test]
fn opening_another_chat_does_not_throw_a_recording_away(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.select_listed_chat(OTHER, window, cx)
    });
    frames(vcx);
    assert!(
        app.read_with(vcx, |app, _| app.recording_active()),
        "tdesktop asks before it discards a recording"
    );
}

/// The emoji button beside the recording.
#[gpui_kit::test]
fn the_emoji_button_does_not_throw_a_recording_away(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    app.update(vcx, |app, cx| app.toggle_media_panel(PanelTab::Emoji, cx));
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.recording_active()));
}

/// Discard carries out the move that was asked for; Keep drops it.
#[gpui_kit::test]
fn the_discard_answer_decides_the_chat_switch(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    let open = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        app.read_with(vcx, |app, _| app.open_chat_id())
    };
    let ask = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext| {
        record(app, vcx);
        app.update_in(vcx, |app, window, cx| {
            app.select_listed_chat(OTHER, window, cx)
        });
        frames(vcx);
    };
    ask(&app, vcx);
    assert_eq!(open(&app, vcx), Some(CHAT), "the chat waits for the answer");
    app.update(vcx, |app, cx| app.keep_recording(cx));
    frames(vcx);
    assert!(app.read_with(vcx, |app, _| app.recording_active()));
    app.update_in(vcx, |app, window, cx| {
        app.confirm_discard_recording(window, cx)
    });
    frames(vcx);
    assert_eq!(open(&app, vcx), Some(CHAT), "keeping dropped the switch");
    ask(&app, vcx);
    app.update_in(vcx, |app, window, cx| {
        app.confirm_discard_recording(window, cx)
    });
    frames(vcx);
    assert!(!app.read_with(vcx, |app, _| app.recording_active()));
    assert_eq!(open(&app, vcx), Some(OTHER));
}

/// The round button while recording: tdesktop's is Send then.
#[gpui_kit::test]
fn the_microphone_pressed_again_sends_the_recording(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    let before = voice_captions(&app, vcx).len();
    let at = vcx.update(|window, _| window.find("composer-send").bounds().center());
    vcx.simulate_click(at, Modifiers::default());
    frames(vcx);
    assert_eq!(voice_captions(&app, vcx).len(), before + 1);
}

/// A message edited while a voice message records.
#[gpui_kit::test]
fn an_edited_message_does_not_become_the_voice_messages_caption(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    let before = voice_captions(&app, vcx).len();
    edit_last(&app, vcx);
    app.update_in(vcx, |app, window, cx| app.send_recording(window, cx));
    frames(vcx);
    let captions = voice_captions(&app, vcx);
    assert_eq!(captions.len(), before + 1, "the voice message went");
    assert_eq!(
        captions.last().map(String::as_str),
        Some(""),
        "without the edited message's text"
    );
}

/// The limit reached while "Discard recording?" waits for its answer.
#[gpui_kit::test]
fn the_time_limit_does_not_send_what_the_user_is_discarding(cx: &mut TestAppContext) {
    let (app, mut vcx) = demo_app(cx);
    let vcx = &mut vcx;
    record(&app, vcx);
    let before = voice_captions(&app, vcx).len();
    app.update(vcx, |app, cx| {
        app.request_discard_recording(cx);
        app.send_recording_at_time_limit(cx);
    });
    frames(vcx);
    assert_eq!(voice_captions(&app, vcx).len(), before, "nothing was sent");
}
