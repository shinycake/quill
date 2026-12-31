//! Per-window state that work outside a window's own frame reaches: the
//! loop over every window, each composer's spelling, and the history's
//! middle-click autoscroll in a chat window.
#![cfg(feature = "demo-capture")]

use crate::ui::app::QuillApp;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, Focusable, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, point, px, size,
};
use quill::ids::ChatId;
use std::time::Duration;

/// The demo's open chat and the chat shown in its own window.
const OPEN: ChatId = ChatId(11);
const OTHER: ChatId = ChatId(12);

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, AnyWindowHandle, AnyWindowHandle) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        let focus = view.focus_handle(cx);
        window.focus(&focus, cx);
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the app view");
    let main: AnyWindowHandle = handle.into();
    cx.run_until_parked();
    cx.update_window(main, |_, window, cx| {
        app.update(cx, |app, cx| app.open_chat_in_new_window(OTHER, window, cx));
    })
    .expect("the main window");
    cx.run_until_parked();
    let chat_window = cx
        .windows()
        .into_iter()
        .find(|handle| handle.window_id() != main.window_id())
        .expect("the chat window opened");
    cx.update_window(chat_window, |_, window, cx| window.render_frame(cx))
        .expect("the chat window");
    cx.run_until_parked();
    (app, main, chat_window)
}

#[gpui_kit::test]
fn every_window_runs_with_its_own_state_in_place(cx: &mut TestAppContext) {
    let (app, _, _) = new_app(cx);
    let seen = app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        let mut seen = Vec::new();
        app.in_every_window(cx, |app, _| seen.push(app.chat_ui.chat()));
        assert_eq!(
            app.windows.in_place.chat(),
            None,
            "the main window's state is back"
        );
        seen
    });
    assert_eq!(seen, vec![Some(OPEN), Some(OTHER)]);
}

fn type_in(
    app: &Entity<QuillApp>,
    window: AnyWindowHandle,
    scope: Option<ChatId>,
    text: &'static str,
    cx: &mut TestAppContext,
) {
    cx.update_window(window, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.in_window_scope(app.window_at(scope), cx, |app, cx| {
                let composer = app.composer.clone();
                composer.update(cx, |input, cx| input.set_value(text, window, cx));
                app.sync_spellcheck(text, cx);
            })
        })
    })
    .expect("the window");
}

fn underlined(app: &Entity<QuillApp>, scope: Option<ChatId>, cx: &mut TestAppContext) -> String {
    app.update(cx, |app, cx| {
        app.in_window_scope(app.window_at(scope), cx, |app, _| {
            let spelling = &app.composer_ui.spelling;
            if spelling.underlines.found.is_empty() {
                String::new()
            } else {
                spelling.underlines.text.clone()
            }
        })
    })
    .expect("the window is open")
}

/// Each composer keeps its own underlines: typing in a chat window leaves
/// the main window's, and the check's late result lands in the composer
/// it was made for.
#[gpui_kit::test]
fn each_windows_composer_keeps_its_own_spelling(cx: &mut TestAppContext) {
    let (app, main, chat_window) = new_app(cx);
    app.update(cx, |app, _| {
        app.chat_prefs.spellcheck_enabled = true;
        app.spell.checker = std::sync::Arc::new(quill::spellcheck::SpellChecker::wordlist());
    });
    type_in(&app, main, None, "qzxvb", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(underlined(&app, None, cx), "qzxvb");

    type_in(&app, chat_window, Some(OTHER), "vbqzx", cx);
    app.update(cx, |app, _| app.set_window_scope(app.window_at(None)));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        underlined(&app, None, cx),
        "qzxvb",
        "the main window's underlines stay"
    );
    assert_eq!(
        underlined(&app, Some(OTHER), cx),
        "vbqzx",
        "the chat window's check landed in its own composer"
    );
}

/// Turning Check spelling on checks the drafts already typed, in every
/// window, not only on the next edit.
#[gpui_kit::test]
fn turning_spell_check_on_checks_every_windows_draft(cx: &mut TestAppContext) {
    let (app, main, chat_window) = new_app(cx);
    app.update(cx, |app, _| {
        app.chat_prefs.spellcheck_enabled = false;
        app.spell.checker = std::sync::Arc::new(quill::spellcheck::SpellChecker::wordlist());
    });
    type_in(&app, main, None, "qzxvb", cx);
    type_in(&app, chat_window, Some(OTHER), "vbqzx", cx);
    app.update(cx, |app, _| app.set_window_scope(app.window_at(None)));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(underlined(&app, None, cx), "");
    app.update(cx, |app, cx| {
        app.chat_prefs.spellcheck_enabled = true;
        app.sync_spellcheck_everywhere(cx);
        app.set_window_scope(app.window_at(None));
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(underlined(&app, None, cx), "qzxvb");
    assert_eq!(underlined(&app, Some(OTHER), cx), "vbqzx");
}

fn autoscrolling(app: &Entity<QuillApp>, cx: &mut TestAppContext) -> bool {
    app.update(cx, |app, cx| {
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.autoscroll_active()
        })
    })
    .expect("the chat window is open")
}

/// A chat window draws the autoscroll anchor, and a left press ends the
/// mode there, as in the main window.
#[gpui_kit::test]
fn a_chat_window_marks_autoscroll_and_a_click_ends_it(cx: &mut TestAppContext) {
    let (app, _, chat_window) = new_app(cx);
    cx.update_window(chat_window, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
                app.autoscroll_press(point(px(200.), px(300.)), window, cx);
            })
        })
    })
    .expect("the chat window");
    assert!(autoscrolling(&app, cx));
    let center = cx
        .update_window(chat_window, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("autoscroll-mark").is_some(),
                "the mark shows"
            );
            let size = window.viewport_size();
            point(size.width / 2., size.height / 2.)
        })
        .expect("the chat window");

    let mut vcx = VisualTestContext::from_window(chat_window, cx);
    vcx.simulate_mouse_down(center, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_up(center, MouseButton::Left, Modifiers::default());
    vcx.run_until_parked();
    assert!(!autoscrolling(&app, cx), "the click ended it");
}

/// Each window's topic strip keeps its own scroll and reveal: one
/// window's reveal of its selected tab is not the other's.
#[gpui_kit::test]
fn each_window_reveals_its_own_topic_tab(cx: &mut TestAppContext) {
    let (app, _, _) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        let key = crate::ui::folder_tabs_fit::RevealKey {
            selected: 3,
            tab_count: 5,
            strip_width: 400,
        };
        app.chat_ui.tabs_revealed.set(Some(key));
        let theirs = app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.chat_ui.tabs_revealed.get()
        });
        assert_eq!(theirs, Some(None), "the chat window has revealed nothing");
        assert_eq!(app.chat_ui.tabs_revealed.get(), Some(key));
    });
}

/// New Topic in a chat window while the main window manages another
/// forum's topics: the editor is for the chat window's forum.
#[gpui_kit::test]
fn a_topic_editor_is_for_the_forum_it_was_asked_for(cx: &mut TestAppContext) {
    let (app, main, chat_window) = new_app(cx);
    cx.update_window(main, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.set_window_scope(app.window_at(None));
            app.open_forum_manage_dialog(OPEN, window, cx);
        });
    })
    .expect("the main window");
    cx.update_window(chat_window, |_, window, cx| {
        app.update(cx, |app, cx| {
            app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
                app.open_forum_topic_editor(OTHER, None, window, cx);
            });
        });
    })
    .expect("the chat window");
    let chat = app.read_with(cx, |app, _| {
        app.admin.forum_manage_dialog.as_ref().map(|d| d.chat_id)
    });
    assert_eq!(chat, Some(OTHER));
}

/// The session holds one viewed sticker set: its box closes in every
/// window when it closes (a "Delete for Everyone" confirmed by the poll,
/// which runs as the main window), so no window keeps an empty box.
#[gpui_kit::test]
fn the_sticker_set_box_closes_in_the_window_that_showed_it(cx: &mut TestAppContext) {
    let (app, _, _) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.sticker_box.host = crate::ui::sticker_set_box::state::SetBoxHost::In(
                app.window_at(app.windows.in_place.chat()),
            );
        });
        app.close_sticker_set_dialog(cx);
        let open = app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.sticker_set_open()
        });
        assert_eq!(open, Some(false));
    });
}

/// The report dialog shows in the one window that started the session's
/// report flow and ends with the flow; a sticker set box of that window is
/// not replaced by it and is still there after the report ends.
#[gpui_kit::test]
fn the_report_box_follows_the_session_flow_and_leaves_the_sticker_box(cx: &mut TestAppContext) {
    let (app, _, _) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
            app.sticker_box.host = crate::ui::sticker_set_box::state::SetBoxHost::In(
                app.window_at(app.windows.in_place.chat()),
            );
            app.open_message_report(OTHER, Vec::new(), cx);
        });
        let shown_in = |app: &mut QuillApp, cx: &mut gpui_kit::Context<QuillApp>, w| {
            app.in_window_scope(app.window_at(w), cx, |app, _| {
                let flow = app
                    .session()
                    .is_some_and(|s| s.messages.message_report.is_some());
                flow && app.windows.dialog_may_show_in(
                    crate::ui::shell::DialogKind::MessageReport,
                    app.window_at(app.windows.in_place.chat()),
                )
            })
        };
        assert_eq!(shown_in(app, cx, Some(OTHER)), Some(true));
        assert_eq!(
            shown_in(app, cx, None),
            Some(false),
            "not in the main window"
        );
        let sticker = app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.sticker_set_open()
        });
        assert_eq!(
            sticker,
            Some(true),
            "the report did not replace the sticker box"
        );
        // Reported from the main window next: the flow moves there.
        app.open_message_report(OTHER, Vec::new(), cx);
        assert_eq!(shown_in(app, cx, Some(OTHER)), Some(false));
        assert_eq!(shown_in(app, cx, None), Some(true));
        if let Some(session) = app.session_mut() {
            session.clear_message_report();
        }
        assert_eq!(shown_in(app, cx, None), Some(false), "the flow ended");
        let sticker = app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.sticker_set_open()
        });
        assert_eq!(sticker, Some(true), "the sticker box is back after Report");
    });
}

/// A video picked for a set in a chat window, still downloading when that
/// window closes, is dropped: its editor never pops up in the main window.
#[gpui_kit::test]
fn a_set_video_pick_goes_with_its_window(cx: &mut TestAppContext) {
    use crate::ui::sticker_set_box::state::{PendingVideo, PickExisting, PickedFile};
    let (app, main, chat_window) = new_app(cx);
    app.update(cx, |app, _| {
        app.sticker_box.editing = crate::ui::sticker_set_box::state::SetEditing::Waiting(
            crate::ui::sticker_set_box::state::PickWait::Downloaded {
                pending: PendingVideo {
                    pick: PickExisting {
                        set_id: 78,
                        kind: quill::sticker_set_box::SetKind::Stickers,
                        adapt: false,
                    },
                    file_id: quill::ids::FileId(9_001),
                    file: PickedFile::Video,
                    emoji: None,
                    window: app.window_at(Some(OTHER)),
                },
                path: String::new(),
            },
        );
    });
    cx.update_window(chat_window, |_, window, _| window.remove_window())
        .expect("the chat window");
    cx.run_until_parked();
    cx.update_window(main, |_, window, cx| window.render_frame(cx))
        .expect("the main window");
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        assert!(app.sticker_box.editing.downloaded().is_none());
        assert!(app.composer_ui.send_box.video_editor.is_none());
    });
}

/// The masks box opened from a chat window's photo editor keeps its edits
/// where its close finds them: the session has one manager, and its close
/// (a switch, the window closing) runs as the main window.
#[gpui_kit::test]
fn the_masks_boxs_edits_are_the_screens(cx: &mut TestAppContext) {
    let (app, _, _) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.settings.sticker_manager.masks.set_removed(7, true);
        });
        assert!(app.settings.sticker_manager.masks.is_removed(7));
    });
}

/// A Send Location box opened in a chat window closes with that window,
/// instead of coming back in the main window for a chat it does not show.
#[gpui_kit::test]
fn a_location_picker_closes_with_its_window(cx: &mut TestAppContext) {
    let (app, _, chat_window) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
            app.open_location_picker(cx)
        });
        assert!(app.location_picker_open(), "the picker opened");
    });
    cx.update_window(chat_window, |_, window, _| window.remove_window())
        .expect("the chat window");
    cx.run_until_parked();
    assert!(!app.read_with(cx, |app, _| app.location_picker_open()));
}

/// Round 17 C finding 5: Send Location opened in the main window while a
/// chat window shows the picker moves it to the main window, for the main
/// window's chat; closing the chat window then leaves it open.
#[gpui_kit::test]
fn a_location_picker_opened_again_moves_to_the_window_that_asked(cx: &mut TestAppContext) {
    use crate::ui::shell::DialogKind;
    let (app, _, chat_window) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
            app.open_location_picker(cx)
        });
        assert_eq!(
            app.windows.window_of_box(DialogKind::LocationPicker),
            app.window_at(Some(OTHER))
        );
        app.open_location_picker(cx);
        assert_eq!(
            app.windows.window_of_box(DialogKind::LocationPicker),
            app.window_at(None)
        );
    });
    cx.update_window(chat_window, |_, window, _| window.remove_window())
        .expect("the chat window");
    cx.run_until_parked();
    assert!(
        app.read_with(cx, |app, _| app.location_picker_open()),
        "the main window's picker stays"
    );
}

/// Round 17 C finding 6: a call pressed in a chat window that fails to
/// start says so in that window, not as a scrim over the main window.
#[gpui_kit::test]
fn a_call_that_fails_to_start_reports_in_the_window_that_pressed_call(cx: &mut TestAppContext) {
    let (app, _, _) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
            app.dial_user(5, false, cx)
        });
        if let Some(session) = app.demo_session.as_mut() {
            session.calls.error = Some("Could not start the call".into());
        }
        assert_eq!(app.call_card_window(), app.window_at(Some(OTHER)));
        assert!(app.call_overlay(cx).is_none(), "not over the main window");
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, cx| {
            assert!(app.call_overlay(cx).is_some(), "in the chat window");
        });
    });
}

/// Round 15 C finding 10: a clip that failed in a chat window's viewer
/// says so there only; the main window's viewer keeps its own line.
#[gpui_kit::test]
fn a_clip_error_stays_in_its_windows_viewer(cx: &mut TestAppContext) {
    let (app, _, _) = new_app(cx);
    app.update(cx, |app, cx| {
        app.set_window_scope(app.window_at(None));
        app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.viewer.clip.fail("This video can't be played".into());
        });
        assert!(
            app.viewer.clip.error().is_none(),
            "the main viewer has none"
        );
        let theirs = app.in_window_scope(app.window_at(Some(OTHER)), cx, |app, _| {
            app.viewer.clip.error().cloned()
        });
        assert_eq!(
            theirs.flatten().as_deref(),
            Some("This video can't be played")
        );
    });
}
