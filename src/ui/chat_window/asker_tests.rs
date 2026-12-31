//! Round 14 (area B): what opens, opens for the window that asked
//! (`dialog_hosts::Asker`).
//!
//! - The poll loop, the main window's own upkeep and the toast drain are
//!   asked by no window: a box there shows in the window of the last press,
//!   and a link from there has no chat window as its origin (findings 4, 5).
//! - A link answered for a chat window runs in that window's frame, so it
//!   does not wait for a minimized main window (finding 1); the share pick
//!   goes the same way (finding 9).
//! - An answer that follows up on a box, or on a chat's message, opens in
//!   that box's or that chat's window (finding 4).
//! - What is one window's shows in it only: the camera circle, the custom
//!   emoji card (findings 7, 9); a chat's own choices stay with it (11).
#![cfg(feature = "demo-capture")]

use super::tests::{Harness, OPEN, OTHER, new_app};
use crate::ui::links_state::ResolvedStep;
use crate::ui::recording_state::CaptureFor;
use crate::ui::shell::{DialogKind, QuillShell};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use quill::deep_link_types::{DeepLinkUi, SettingsTarget};

fn draw(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
}

fn draw_both(h: &Harness, chat_window: AnyWindowHandle, cx: &mut TestAppContext) {
    for _ in 0..2 {
        draw(h.main, cx);
        draw(chat_window, cx);
    }
}

fn chat_window_shell(h: &Harness, cx: &mut TestAppContext) -> Entity<QuillShell> {
    let view = h
        .app
        .read_with(cx, |app, _| app.windows.view_for(OTHER))
        .expect("the chat window's view");
    view.read_with(cx, |view, _| view.shell.clone())
}

fn shown(shell: &Entity<QuillShell>, cx: &mut TestAppContext) -> Option<DialogKind> {
    shell.read_with(cx, |shell, _| shell.open_dialog.kind())
}

/// The window whose state is in place asks; inside `as_asked_by` the
/// window the flow carried does; in the poll loop's pass nobody does.
#[gpui_kit::test]
fn the_asker_follows_the_flow_not_the_window_in_place(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, _| {
        app.set_window_scope(app.window_at(Some(OTHER)));
        assert_eq!(app.asking_window(), Some(app.window_at(Some(OTHER))));
        app.set_window_scope(app.window_at(None));
        assert_eq!(app.asking_window(), Some(app.window_at(None)));
        app.as_asked_by(app.window_at(Some(OTHER)), |app| {
            assert_eq!(app.asking_window(), Some(app.window_at(Some(OTHER))));
            app.unasked(|app| assert_eq!(app.asking_window(), None));
            assert_eq!(
                app.asking_window(),
                Some(app.window_at(Some(OTHER))),
                "put back"
            );
        });
        assert_eq!(app.asking_window(), Some(app.window_at(None)));
    });
}

/// Finding 5a: a link from the OS or a mini app, queued after the pointer
/// last crossed a chat window, is the main window's. One queued for an
/// answer carries the window its request named (5b).
#[gpui_kit::test]
fn a_queued_link_takes_the_asking_window_not_the_pointers(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, _| {
        app.note_window_pointer(app.window_at(Some(OTHER)));
        app.as_asked_by(app.window_at(None), |app| {
            app.queue_deep_link("https://t.me/os".into())
        });
        let queued = |app: &crate::ui::app::QuillApp| {
            app.pending_deep_link
                .as_ref()
                .map(|q| (q.link.clone(), q.window.and_then(|window| window.chat())))
        };
        assert_eq!(queued(app), Some(("https://t.me/os".to_string(), None)));
        // The poll loop runs with the main window in place; the answer
        // carries the chat window that pressed.
        app.set_window_scope(app.window_at(None));
        app.unasked(|app| {
            app.as_asked_by(app.window_at(Some(OTHER)), |app| {
                app.queue_deep_link("https://t.me/answer".into());
            });
        });
        assert_eq!(
            queued(app),
            Some(("https://t.me/answer".to_string(), Some(OTHER)))
        );
        // A click in the chat window, with its state in place.
        app.note_window_press(app.window_at(Some(OTHER)));
        app.queue_deep_link("https://t.me/click".into());
        assert_eq!(
            queued(app),
            Some(("https://t.me/click".to_string(), Some(OTHER)))
        );
    });
}

/// Sweep r3-08 (15-005): TDLib's text for a link belongs to the window the
/// link was clicked in, so a second link's text never replaces the first's.
#[gpui_kit::test]
fn two_windows_keep_their_own_deep_link_text(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.show_deep_link_info("first".into(), app.window_at(Some(OTHER)), cx);
        app.show_deep_link_info("second".into(), app.window_at(None), cx);
        let in_chat_window = app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.message_ui.deep_link_info.clone()
        });
        assert_eq!(in_chat_window, Some(Some("first".to_string())));
        assert_eq!(app.message_ui.deep_link_info.as_deref(), Some("second"));
    });
}

/// Findings 4 and 5: a box opened where no window asked (the poll loop's
/// pass, with the main window in place) shows in the window of the last
/// press, not in the main window.
#[gpui_kit::test]
fn a_box_no_window_asked_for_shows_where_the_user_pressed(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, _| {
        app.note_window_press(app.window_at(Some(OTHER)));
        app.set_window_scope(app.window_at(None));
        app.unasked(|app| {
            app.links.bot_alert = Some("TDLib's text".into());
            app.open_box(DialogKind::BotAlert);
        });
    });
    draw_both(&h, chat_window, cx);
    assert_eq!(shown(&h.shell, cx), None);
    let in_chat_window = chat_window_shell(&h, cx);
    assert_eq!(shown(&in_chat_window, cx), Some(DialogKind::BotAlert));
}

/// Finding 1: a typed link clicked in a chat window runs in that window's
/// own frame. The main window, minimized here, never draws.
#[gpui_kit::test]
fn a_link_clicked_in_a_chat_window_does_not_wait_for_the_main_window(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.hold_resolved_link(
            ResolvedStep::Ui(DeepLinkUi::ConferenceCall {
                link: "https://t.me/call/abc".into(),
            }),
            app.window_at(Some(OTHER)),
            cx,
        );
        assert_eq!(app.resolved_link_frame(), app.window_at(Some(OTHER)));
    });
    for _ in 0..2 {
        draw(chat_window, cx);
    }
    let in_chat_window = chat_window_shell(&h, cx);
    assert_eq!(shown(&in_chat_window, cx), Some(DialogKind::ConferenceLink));
    h.app.read_with(cx, |app, _| {
        assert!(app.links.resolved.is_none(), "it ran once");
    });
}

/// Finding 1: the main window's frame does not run a link that belongs
/// to a chat window, and what opens in the main window (a settings page, a
/// chat with no window of its own) waits for the main frame.
#[gpui_kit::test]
fn a_resolved_link_runs_in_the_frame_it_belongs_to(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.hold_resolved_link(
            ResolvedStep::Ui(DeepLinkUi::ConferenceCall {
                link: "https://t.me/call/abc".into(),
            }),
            app.window_at(Some(OTHER)),
            cx,
        );
    });
    draw(h.main, cx);
    h.app.update(cx, |app, cx| {
        assert!(
            app.links.resolved.is_some(),
            "the main frame leaves the chat window's link"
        );
        app.hold_resolved_link(
            ResolvedStep::Ui(DeepLinkUi::Settings(SettingsTarget::Language)),
            app.window_at(Some(OTHER)),
            cx,
        );
        assert_eq!(
            app.resolved_link_frame(),
            app.window_at(None),
            "a settings page is the main window's"
        );
        app.hold_resolved_link(
            ResolvedStep::Ui(DeepLinkUi::Settings(SettingsTarget::QrCode)),
            app.window_at(Some(OTHER)),
            cx,
        );
        assert_eq!(
            app.resolved_link_frame(),
            app.window_at(Some(OTHER)),
            "a box shows where it was clicked"
        );
        app.hold_resolved_link(
            ResolvedStep::Open(crate::ui::links_state::PendingOpen::user(
                OPEN,
                quill::state::DeepLinkAction::ShareDraft { text: "hi".into() },
            )),
            app.window_at(Some(OTHER)),
            cx,
        );
        assert_eq!(
            app.resolved_link_frame(),
            app.window_at(None),
            "a chat with no window of its own opens in the main window"
        );
        app.hold_resolved_link(
            ResolvedStep::Open(crate::ui::links_state::PendingOpen::user(
                OTHER,
                quill::state::DeepLinkAction::ShareDraft { text: "hi".into() },
            )),
            app.window_at(Some(OTHER)),
            cx,
        );
        assert_eq!(
            app.resolved_link_frame(),
            app.window_at(Some(OTHER)),
            "a windowed chat goes there"
        );
        app.links.resolved = None;
    });
}

/// Finding 9: a share pick in a chat window opens as a link clicked
/// there: its frame runs it when the picked chat has a window.
#[gpui_kit::test]
fn a_share_pick_is_the_windows_that_picked(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.note_window_press(app.window_at(Some(OTHER)));
        app.share.link_text = Some("https://example.com".into());
        app.choose_share_chat(OTHER, cx);
        assert_eq!(
            app.links.resolved.as_ref().map(|link| link.window),
            Some(app.window_at(OTHER))
        );
        assert_eq!(app.resolved_link_frame(), app.window_at(Some(OTHER)));
        app.links.resolved = None;
    });
}

/// Finding 4: the folder limit box opens where the box whose request hit
/// the limit is, not in the main window the poll runs in.
#[gpui_kit::test]
fn the_folder_limit_box_follows_the_box_that_hit_it(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        let other = app.window_at(OTHER);
        app.windows.open_box_in(
            DialogKind::FolderEditor,
            other,
            crate::ui::chat_window::AskWaits::Demo,
        );
        app.note_window_press(app.window_at(None));
        app.set_window_scope(app.window_at(None));
        if let Some(session) = app.demo_session.as_mut() {
            session
                .chat_list
                .folder_limit_hits
                .push_back((quill::folder_limits::FolderLimitKind::Folders, None));
        }
        app.unasked(|app| assert!(app.drain_folder_limit(cx)));
    });
    draw_both(&h, chat_window, cx);
    assert_eq!(shown(&h.shell, cx), None);
    let in_chat_window = chat_window_shell(&h, cx);
    assert_eq!(shown(&in_chat_window, cx), Some(DialogKind::FolderLimit));
}

/// Finding 4: the "No ads" preview a refused Hide asks for opens in the
/// window showing the ad's chat, from that window's own frame.
#[gpui_kit::test]
fn the_no_ads_preview_opens_in_the_window_of_the_ad(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, _| {
        app.set_window_scope(app.window_at(None));
        if let Some(session) = app.demo_session.as_mut() {
            session.payments.hub.promo_request = Some(quill::premium_hub::PromoRequest {
                feature: quill::premium_hub::PremiumFeature::DisabledAds.into(),
                chat_id: OTHER,
            });
        }
    });
    draw(h.main, cx);
    h.app.read_with(cx, |app, _| {
        assert!(
            app.session()
                .is_some_and(|s| s.payments.hub.promo_request.is_some()),
            "the main frame leaves it for the ad's window"
        );
    });
    for _ in 0..2 {
        draw(chat_window, cx);
    }
    let in_chat_window = chat_window_shell(&h, cx);
    assert_eq!(
        shown(&in_chat_window, cx),
        Some(DialogKind::PremiumFeatures)
    );
    assert_eq!(shown(&h.shell, cx), None);
}

/// Finding 7: the camera circle shows in the window recording, not over
/// the other windows' chats.
#[gpui_kit::test]
fn the_camera_circle_shows_in_the_recording_window_only(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(Some(OTHER)));
        let start = app.recording.next_start_id();
        app.begin_capture_start(start, true, CaptureFor::Message, gpui_kit::Task::ready(()));
        assert!(app.round_record_overlay(cx).is_some(), "its own window");
        app.set_window_scope(app.window_at(None));
        assert!(
            app.round_record_overlay(cx).is_none(),
            "not the main window"
        );
    });
}

/// Finding 9: the custom emoji card shows in the window of the tap.
#[gpui_kit::test]
fn the_custom_emoji_card_shows_where_the_emoji_was_tapped(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(Some(OTHER)));
        app.note_custom_emoji_tap(77, quill::ids::RequestId(1));
        if let Some(session) = app.demo_session.as_mut() {
            session.accept_custom_emoji_preview(quill::ids::RequestId(1), 77, 5, "Pack".into());
        }
        assert!(app.custom_emoji_card(cx).is_some(), "the window of the tap");
        app.set_window_scope(app.window_at(None));
        assert!(app.custom_emoji_card(cx).is_none(), "not the main window");
    });
}

/// 09-019: tapping the emoji again while its card shows starts the timer
/// over; the first tap's timer does not close the card early.
#[gpui_kit::test]
fn tapping_the_same_custom_emoji_again_restarts_the_card_timer(cx: &mut TestAppContext) {
    let h = new_app(cx);
    h.app.update(cx, |app, cx| {
        app.note_custom_emoji_tap(77, quill::ids::RequestId(1));
        if let Some(session) = app.demo_session.as_mut() {
            session.accept_custom_emoji_preview(quill::ids::RequestId(1), 77, 5, "Pack".into());
        }
        assert!(app.custom_emoji_card(cx).is_some());
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(5));
    cx.run_until_parked();
    h.app.update(cx, |app, cx| {
        app.tap_custom_emoji(77, cx);
        assert!(app.custom_emoji_card(cx).is_some(), "shown again");
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    h.app.update(cx, |app, cx| {
        assert!(
            app.custom_emoji_card(cx).is_some(),
            "the first tap's timer ended, the second's has not"
        );
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(5));
    cx.run_until_parked();
    h.app.update(cx, |app, cx| {
        assert!(app.custom_emoji_card(cx).is_none(), "its own timer ended");
    });
}

/// 09-019: another request's answer does not show the card, and a refused
/// lookup ends the tap instead of leaving it waiting.
#[gpui_kit::test]
fn a_custom_emoji_card_waits_for_its_own_request_and_a_refusal_ends_it(cx: &mut TestAppContext) {
    use quill::ids::RequestId;
    let h = new_app(cx);
    h.app.update(cx, |app, cx| {
        app.note_custom_emoji_tap(77, RequestId(2));
        if let Some(session) = app.demo_session.as_mut() {
            session.accept_custom_emoji_preview(RequestId(1), 77, 5, "Other".into());
        }
        assert!(app.custom_emoji_card(cx).is_none(), "another request's");
        if let Some(session) = app.demo_session.as_mut() {
            session.accept_custom_emoji_preview(RequestId(2), 77, 5, "Pack".into());
        }
        assert!(app.custom_emoji_card(cx).is_some(), "its own answer");
        app.note_custom_emoji_tap(78, RequestId(3));
        if let Some(session) = app.demo_session.as_mut() {
            session.accept_custom_emoji_preview(RequestId(3), 78, 5, String::new());
        }
        assert!(app.custom_emoji_card(cx).is_none(), "no title: no card");
        assert!(
            matches!(
                app.message_ui.custom_emoji,
                crate::ui::custom_emoji_card::CustomEmojiCard::Hidden
            ),
            "the tap is over, not waiting"
        );
    });
}

/// Finding 11: an auto-delete picker open in a chat window stays when the
/// main window enters another chat; leaving its own chat closes it.
#[gpui_kit::test]
fn the_auto_delete_picker_closes_with_its_own_chat_only(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.note_window_press(app.window_at(Some(OTHER)));
        app.open_ttl_picker(OTHER, cx);
        app.note_window_press(app.window_at(None));
        app.enter_chat_ui(crate::ui::chat_window::tests::CHANNEL, cx);
        assert_eq!(
            app.notify.ttl_picker(),
            Some(OTHER),
            "another window's chat change"
        );
        app.set_window_scope(app.window_at(Some(OTHER)));
        app.close_ttl_picker_of_left_chat(None);
        assert_eq!(app.notify.ttl_picker(), None, "its own chat left");
    });
}

/// Finding 11: a send being prepared holds its chat in every window, so
/// a chat moved into a window meanwhile can't send the same files again.
#[gpui_kit::test]
fn a_send_being_prepared_holds_its_chat_in_every_window(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(Some(OTHER)));
        let slot = app.send_slot().expect("the chat window's slot");
        let job = app.composer_sends.prep.begin(slot.clone());
        assert!(app.tray_preparing());
        app.set_window_scope(app.window_at(None));
        let main_slot = app.send_slot().expect("the main window's slot");
        let main_job = app.composer_sends.prep.begin(main_slot);
        assert_ne!(job, main_job, "one numbering for every window");
        // Its window closed: the job ends in the app's state, and only it.
        app.set_window_scope(app.window_at(None));
        assert_eq!(app.composer_sends.prep.finish(job.unwrap()), Some(slot));
        assert!(
            app.tray_preparing(),
            "the main window's send still prepares"
        );
        let _ = cx;
    });
}

/// Finding 11: the "group media" choice is the tray's, per chat.
#[gpui_kit::test]
fn the_group_media_choice_stays_with_its_chat(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, _| {
        app.set_window_scope(app.window_at(None));
        let default = app.composer_group_media_effective();
        app.set_composer_group_media(Some(!default));
        assert_eq!(app.composer_group_media_effective(), !default);
        app.set_window_scope(app.window_at(Some(OTHER)));
        assert_eq!(
            app.composer_group_media_effective(),
            default,
            "another chat"
        );
        app.set_window_scope(app.window_at(None));
        assert_eq!(
            app.composer_group_media_effective(),
            !default,
            "kept for its chat"
        );
    });
}

/// Finding 11: a chat window's GIF tab shows the results of its own
/// field, not the main window's search.
#[gpui_kit::test]
fn the_gif_tab_follows_its_windows_field(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        if let Some(session) = app.demo_session.as_mut() {
            session.stickers.gifs.search_begun("cats".into());
        }
        app.set_window_scope(app.window_at(Some(OTHER)));
        app.follow_gif_field(cx);
        assert!(
            app.session()
                .is_some_and(|s| !s.stickers.gifs.search_mode()),
            "an empty field shows the saved GIFs"
        );
    });
}

/// Round 15 (area B, finding 8): a footer emoji empties the field but
/// stays the window's section, so entering the GIF tab again keeps it.
/// And two windows with the tab open each show their own section: the
/// window pressed last asks for its own again, and the other shows its
/// own kept from before, without asking.
#[gpui_kit::test]
fn each_window_keeps_its_own_gif_section(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::GifSection;
    use crate::ui::media_panel::PanelTab;
    const EMOJI: &str = "\u{1F602}";
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        let searching = |app: &crate::ui::app::QuillApp| {
            app.session().and_then(|s| {
                let gifs = &s.stickers.gifs;
                gifs.search_mode().then(|| gifs.search_query().to_string())
            })
        };
        app.choose_gif_section(GifSection::Emoji(EMOJI.into()), cx);
        app.follow_gif_field(cx);
        assert_eq!(
            searching(app).as_deref(),
            Some(EMOJI),
            "the emoji section stays"
        );
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        // The chat window opens its GIF tab; the main window's stays open.
        app.note_window_press(app.window_at(Some(OTHER)));
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        app.gif_tab_upkeep(cx);
        assert_eq!(
            searching(app),
            None,
            "the chat window's tab shows its saved GIFs"
        );
        app.set_window_scope(app.window_at(None));
        let kept = app.session().is_some_and(|s| {
            matches!(
                app.gif_shown(&s.stickers.gifs),
                crate::ui::gifs_ui::GifShown::Found(_)
            )
        });
        assert!(kept, "the main window shows its emoji section's GIFs");
        app.gif_tab_upkeep(cx);
        assert_eq!(searching(app), None, "and leaves the chat window's list");
        // A press back in the main window asks for its emoji again.
        app.note_window_press(app.window_at(None));
        app.gif_tab_upkeep(cx);
        assert_eq!(searching(app).as_deref(), Some(EMOJI));
    });
}

/// Round 15 follow-up: a window whose GIF section was never answered
/// asks for it on its first frame with the tab open, without a press, and
/// only once; the window in use then takes the list back for paging and
/// the other keeps showing its answer.
#[gpui_kit::test]
fn a_gif_tab_shows_its_section_without_a_press(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::{GifShown, GifTab, GifWanted};
    use crate::ui::media_panel::PanelTab;
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        let searching = |app: &crate::ui::app::QuillApp| {
            app.session().and_then(|s| {
                let gifs = &s.stickers.gifs;
                gifs.search_mode().then(|| gifs.search_query().to_string())
            })
        };
        let shown_found = |app: &crate::ui::app::QuillApp| {
            app.session()
                .is_some_and(|s| matches!(app.gif_shown(&s.stickers.gifs), GifShown::Found(_)))
        };
        // The main window searched "dogs" and is in use.
        app.note_window_press(app.window_at(None));
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        app.pickers.gif_tab = GifTab::Wants(GifWanted::Search("dogs".into()));
        app.gif_tab_upkeep(cx);
        assert_eq!(searching(app).as_deref(), Some("dogs"));
        // The chat window's tab wants "cats", never answered.
        app.set_window_scope(app.window_at(Some(OTHER)));
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        app.pickers.gif_tab = GifTab::Wants(GifWanted::Search("cats".into()));
        app.gif_tab_upkeep(cx);
        assert_eq!(
            searching(app).as_deref(),
            Some("cats"),
            "it asks without a press"
        );
        // The main window in use takes the list back.
        app.set_window_scope(app.window_at(None));
        app.gif_tab_upkeep(cx);
        assert_eq!(searching(app).as_deref(), Some("dogs"));
        // The chat window shows its answer and does not ask again.
        app.set_window_scope(app.window_at(Some(OTHER)));
        assert!(shown_found(app), "the chat window shows its cats");
        app.gif_tab_upkeep(cx);
        assert_eq!(searching(app).as_deref(), Some("dogs"));
    });
}

/// Round 15 (area B, finding 4): work whose window is gone finds the
/// window that shows its target now: the main window for its chat, a
/// chat window for its own.
#[gpui_kit::test]
fn window_where_finds_the_window_showing_a_chat(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        let found = app.window_where(cx, |app| app.open_chat_id() == Some(OTHER));
        assert_eq!(found, Some((app.window_at(OTHER), chat_window)));
        let found = app.window_where(cx, |app| app.open_chat_id() == Some(OPEN));
        assert_eq!(found.map(|(scope, _)| scope), Some(app.window_at(None)));
        let found = app.window_where(cx, |app| app.open_chat_id() == Some(quill::ids::ChatId(-1)));
        assert_eq!(found, None);
        assert_eq!(
            app.windows.in_place.chat(),
            None,
            "the scope in place is put back"
        );
    });
}

/// A task started for the screen (`spawn_screen`) runs as the main window
/// but no window asked for it; one started for a window (`spawn_scoped`)
/// keeps the window it started in as its asker.
#[gpui_kit::test]
fn a_screen_task_asks_nobody_and_a_window_task_its_window(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    h.app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(Some(OTHER)));
        let screen = seen.clone();
        app.spawn_screen(cx, async move |this, cx| {
            let _ = this.update(cx, |this, _| {
                screen.borrow_mut().push(("screen", this.asking_window()));
            });
        })
        .detach();
        let scoped = seen.clone();
        app.spawn_scoped(cx, async move |this, cx| {
            let _ = this.update(cx, |this, _| {
                scoped.borrow_mut().push(("scoped", this.asking_window()));
            });
        })
        .detach();
        app.set_window_scope(app.window_at(None));
    });
    cx.run_until_parked();
    let other = h.app.read_with(cx, |app, _| app.window_at(OTHER));
    let mut seen = seen.borrow().clone();
    seen.sort();
    assert_eq!(seen, vec![("scoped", Some(other)), ("screen", None)]);
}

/// Area C's QR finding: Share in a QR box shown in a chat window opens
/// the chat chooser there, though the card renders off the UI thread and
/// lands as the main window.
#[gpui_kit::test]
fn a_qr_share_opens_the_chooser_in_the_window_that_pressed(cx: &mut TestAppContext) {
    // `ready-peer-qr`: the own QR box can share; Maya's chat is 502.
    let maya = quill::ids::ChatId(502);
    let h = super::tests::new_demo_app(cx, "ready-peer-qr");
    let chat_window = h.open_in_new_window(maya, cx);
    let app = h.app.clone();
    cx.update_window(chat_window, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.set_window_scope(app.window_at(Some(maya)));
            app.note_window_press(app.window_at(Some(maya)));
            app.open_own_qr_box(cx);
            app.qr_share(window, cx);
            app.set_window_scope(app.window_at(None));
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(250));
    cx.run_until_parked();
    h.app.update(cx, |app, _| {
        app.set_window_scope(app.window_at(None));
        assert_eq!(app.share.link_text, None, "not the main window's chooser");
        app.set_window_scope(app.window_at(Some(maya)));
        assert!(app.share.link_text.is_some(), "the chat window's chooser");
        app.set_window_scope(app.window_at(None));
    });
}

/// Round 17 (area B, finding 2): a menu-bar or Dock command runs as the
/// main window's, which it raises, even after a press in a chat window
/// left that window's state in place: Window > Add Contact shows its box
/// in main, not in the chat window now behind it.
#[gpui_kit::test]
fn a_menu_bar_command_runs_as_the_main_window(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, _| {
        app.note_window_press(app.window_at(Some(OTHER)))
    });
    let app = h.app.clone();
    cx.update_window(h.main, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.as_main_window_command(window, cx, |app, window, cx| {
                assert_eq!(app.asking_window(), Some(app.window_at(None)));
                app.open_new_contact_dialog(window, cx);
            });
            assert_eq!(
                app.asking_window(),
                Some(app.window_at(Some(OTHER))),
                "put back"
            );
        })
    })
    .unwrap();
    draw_both(&h, chat_window, cx);
    assert_eq!(shown(&h.shell, cx), Some(DialogKind::AddContact));
    assert_eq!(shown(&chat_window_shell(&h, cx), cx), None);
}

/// Sweep r2-27 (10-002): typed GIF search text waits for its pause in the
/// GIF tab's stage. Closing the panel drops the stage's timer, so nothing
/// searches behind the closed panel.
#[gpui_kit::test]
fn closing_the_panel_drops_the_gif_typing_pause(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::{GifTab, GifWanted};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;
    let h = new_app(cx);
    let fired = Rc::new(Cell::new(false));
    let wanted = GifWanted::Search("dogs".into());
    h.app.update(cx, |app, cx| {
        let flag = fired.clone();
        let pause = cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            flag.set(true);
        });
        app.pickers.gif_tab = GifTab::Typing {
            wanted: wanted.clone(),
            _pause: pause,
        };
        // The panel is closed: the next upkeep ends the typing.
        app.gif_tab_upkeep(cx);
        assert!(
            matches!(&app.pickers.gif_tab, GifTab::Wants(shown) if *shown == wanted),
            "the section stays, the pause is gone"
        );
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(!fired.get(), "the dropped pause never fires");
}

/// Sweep r3-08 (16-005): an ask that sent a request waits for that request
/// and settles to `Asked` when it ends, however it ended.
#[gpui_kit::test]
fn a_gif_ask_settles_when_its_own_request_ends(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::{AskRound, GifTab, GifWanted};
    use quill::state::RequestPurpose;
    let h = new_app(cx);
    h.app.update(cx, |app, cx| {
        let Some(request) = app
            .demo_session
            .as_mut()
            .map(|s| s.request(RequestPurpose::GetChatFolder, None))
        else {
            return;
        };
        let wanted = GifWanted::Search("dogs".into());
        app.pickers.gif_tab = GifTab::Asking {
            wanted: wanted.clone(),
            request,
            round: AskRound::First,
        };
        app.gif_tab_upkeep(cx);
        assert!(
            matches!(&app.pickers.gif_tab, GifTab::Asking { request: r, .. } if *r == request),
            "its request is still out"
        );
        if let Some(s) = app.demo_session.as_mut() {
            s.requests.take(request);
        }
        app.gif_tab_upkeep(cx);
        assert!(
            matches!(&app.pickers.gif_tab, GifTab::Asked { wanted: shown, round: AskRound::First } if *shown == wanted),
            "the request ended: the ask is settled"
        );
    });
}

/// Sweep r2-27 (10-002, 10-003): while typed text waits for its pause, the
/// upkeep does not ask for the section the tab still shows. That ask would
/// replace the stage and drop the timer, and the typed text would never
/// search. Both paths: the window in use and a window nobody pressed in.
#[gpui_kit::test]
fn typed_gif_text_keeps_its_pause_through_the_upkeep(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::{GifTab, GifWanted};
    use crate::ui::media_panel::PanelTab;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    for pressed_here in [true, false] {
        let fired = Rc::new(Cell::new(false));
        h.app.update(cx, |app, cx| {
            // The main window searched "dogs": the session's list is its.
            app.set_window_scope(app.window_at(None));
            app.note_window_press(app.window_at(None));
            app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
            app.pickers.media_panel.show(PanelTab::Gifs, None);
            app.pickers.gif_tab = GifTab::Wants(GifWanted::Search("dogs".into()));
            app.gif_tab_upkeep(cx);
            // The chat window shows "cat" (not in the list) and "cats" was
            // just typed there.
            app.set_window_scope(app.window_at(Some(OTHER)));
            if pressed_here {
                app.note_window_press(app.window_at(Some(OTHER)));
            }
            app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
            app.pickers.media_panel.show(PanelTab::Gifs, None);
            let flag = fired.clone();
            let pause = cx.spawn(async move |_, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                flag.set(true);
            });
            app.pickers.gif_tab = GifTab::Typing {
                wanted: GifWanted::Search("cat".into()),
                _pause: pause,
            };
            app.gif_tab_upkeep(cx);
            assert!(
                matches!(app.pickers.gif_tab, GifTab::Typing { .. }),
                "the typing stage and its timer stay (pressed here: {pressed_here})"
            );
            let searching = app.session().and_then(|s| {
                let gifs = &s.stickers.gifs;
                gifs.search_mode().then(|| gifs.search_query().to_string())
            });
            assert_eq!(searching.as_deref(), Some("dogs"), "nothing was asked");
            app.set_window_scope(app.window_at(None));
        });
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(fired.get(), "the pause ends and the typed text searches");
        h.app.update(cx, |app, _| {
            app.set_window_scope(app.window_at(Some(OTHER)));
            app.pickers.gif_tab = GifTab::default();
            app.set_window_scope(app.window_at(None));
        });
    }
}

/// Sweep r4-08 (16-008): a window whose ask ended, but whose answer the
/// session's one list no longer shows or keeps, asks again without a press.
#[gpui_kit::test]
fn an_asked_gif_tab_whose_answer_was_replaced_asks_again(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::{AskRound, GifTab, GifWanted};
    use crate::ui::media_panel::PanelTab;
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        let searching = |app: &crate::ui::app::QuillApp| {
            app.session().and_then(|s| {
                let gifs = &s.stickers.gifs;
                gifs.search_mode().then(|| gifs.search_query().to_string())
            })
        };
        // The main window searched "dogs" and is in use.
        app.note_window_press(app.window_at(None));
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        app.pickers.gif_tab = GifTab::Wants(GifWanted::Search("dogs".into()));
        app.gif_tab_upkeep(cx);
        assert_eq!(searching(app).as_deref(), Some("dogs"));
        // The chat window asked for "cats" earlier; its answer is gone.
        app.set_window_scope(app.window_at(Some(OTHER)));
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        app.pickers.gif_tab = GifTab::Asked {
            wanted: GifWanted::Search("cats".into()),
            round: AskRound::First,
        };
        app.gif_tab_upkeep(cx);
        assert_eq!(
            searching(app).as_deref(),
            Some("cats"),
            "it asks again without a press"
        );
    });
}

/// Sweep r4-08 fix round (16-008): a window asks again from upkeep once
/// (`First` -> `Again`); a spent ask waits for a press, so two windows whose
/// answers the list cannot both keep never trade it for ever.
#[gpui_kit::test]
fn a_spent_gif_ask_waits_for_a_press(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::{AskRound, GifTab, GifWanted};
    use crate::ui::media_panel::PanelTab;
    let h = new_app(cx);
    let _chat_window = h.open_in_new_window(OTHER, cx);
    h.app.update(cx, |app, cx| {
        let searching = |app: &crate::ui::app::QuillApp| {
            app.session().and_then(|s| {
                let gifs = &s.stickers.gifs;
                gifs.search_mode().then(|| gifs.search_query().to_string())
            })
        };
        app.note_window_press(app.window_at(None));
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        app.pickers.gif_tab = GifTab::Wants(GifWanted::Search("dogs".into()));
        app.gif_tab_upkeep(cx);
        assert_eq!(searching(app).as_deref(), Some("dogs"));
        app.set_window_scope(app.window_at(Some(OTHER)));
        app.set_media_panel_mode(crate::ui::media_panel::PanelMode::Compose);
        app.pickers.media_panel.show(PanelTab::Gifs, None);
        app.pickers.gif_tab = GifTab::Asked {
            wanted: GifWanted::Search("cats".into()),
            round: AskRound::Again,
        };
        for _ in 0..3 {
            app.gif_tab_upkeep(cx);
        }
        assert_eq!(
            searching(app).as_deref(),
            Some("dogs"),
            "a spent ask is not asked again without a press"
        );
    });
}

/// Sweep r4-08 round 3 (16-008): a section missing once its re-ask is spent
/// says the list could not be updated, not a blank tab.
#[gpui_kit::test]
fn a_spent_gif_ask_shows_a_line_not_a_blank_tab(cx: &mut TestAppContext) {
    use crate::ui::gifs_ui::{AskRound, GifShown, GifTab, GifWanted};
    let h = new_app(cx);
    h.app.update(cx, |app, _| {
        let Some(panel) = app.session().map(|s| s.stickers.gifs.clone()) else {
            return;
        };
        let wanted = GifWanted::Search("no such kept search".into());
        app.pickers.gif_tab = GifTab::Asked {
            wanted: wanted.clone(),
            round: AskRound::Again,
        };
        assert!(matches!(app.gif_shown(&panel), GifShown::Missing));
        assert_eq!(
            app.gif_status_text(&panel, GifShown::Missing),
            Some(quill::lang::tr(
                quill::lang::keys::Q_MISC_COULD_NOT_UPDATE_GIFS_TRY
            ))
        );
        app.pickers.gif_tab = GifTab::Asked {
            wanted,
            round: AskRound::First,
        };
        assert_eq!(app.gif_status_text(&panel, GifShown::Missing), None);
    });
}
