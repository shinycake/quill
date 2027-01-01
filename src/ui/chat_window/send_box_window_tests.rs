//! The send box belongs to the window whose chat holds the files: picked
//! in a chat's own window, it shows there and the main window shows none.
#![cfg(feature = "demo-capture")]

use super::tests::{OTHER, new_app};
use crate::ui::send_box_tests::fixture;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use quill::composer::{AttachmentKind, ComposerAttachment};

#[gpui_kit::test]
fn files_picked_in_a_chat_window_show_their_box_in_that_window_only(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    let view = h
        .app
        .peek(cx, |app, _| app.windows.view_for(OTHER))
        .expect("view");
    let window_shell = view.read_with(cx, |view, _| view.shell.clone());
    let app = h.app.clone();
    cx.update_window(chat_window, |_, window, cx| {
        app.act(cx, |app, cx| {
            app.in_window_of(window, cx, |app, _, cx| {
                let photo =
                    ComposerAttachment::pick(&fixture("demo-thumb.png"), AttachmentKind::Photo)
                        .expect("fixture");
                app.update_pending_attachments(|tray| tray.push(photo))
                    .expect("the window's chat");
                assert!(app.send_box_shown(), "the window's tray holds a file");
                cx.notify();
            });
        });
    })
    .unwrap();
    for window in [h.main, chat_window, h.main] {
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
    assert!(
        window_shell.read_with(cx, |shell, _| shell.dialog_open()),
        "the chat window shows the box"
    );
    assert!(
        !h.shell.read_with(cx, |shell, _| shell.dialog_open()),
        "the main window does not"
    );
    h.settle(cx);
    h.app.peek(cx, |app, _| {
        assert!(app.pending_attachments().is_empty());
        assert!(
            !app.send_box_shown(),
            "the main window's chat holds nothing"
        );
    });

    // Cancel in the window drops its files and closes its box.
    cx.update_window(chat_window, |_, window, cx| {
        app.act(cx, |app, cx| {
            app.in_window_of(window, cx, |app, window, cx| {
                app.cancel_send_box(window, cx)
            });
        });
    })
    .unwrap();
    cx.update_window(chat_window, |_, window, cx| window.render_frame(cx))
        .unwrap();
    assert!(!window_shell.read_with(cx, |shell, _| shell.dialog_open()));
}

#[gpui_kit::test]
fn a_drag_in_a_chat_window_reorders_that_windows_tray(cx: &mut TestAppContext) {
    let h = new_app(cx);
    let chat_window = h.open_in_new_window(OTHER, cx);
    let app = h.app.clone();
    let mut vcx = VisualTestContext::from_window(chat_window, cx);
    vcx.update(|window, cx| {
        window.activate_window();
        app.act(cx, |app, cx| {
            app.in_window_of(window, cx, |app, _, cx| {
                let photos = ["showcase/p1.jpg", "showcase/p2.jpg"].map(|name| {
                    ComposerAttachment::pick(&fixture(name), AttachmentKind::Photo)
                        .expect("fixture")
                });
                app.update_pending_attachments(|tray| *tray = photos.to_vec())
                    .expect("the window's chat");
                app.check_tray_videos(cx);
                cx.notify();
            });
        });
    });
    let frames = |vcx: &mut VisualTestContext| {
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|window, cx| window.render_frame(cx));
        }
    };
    frames(&mut vcx);
    let mut body = |selector| {
        let tile = vcx.debug_bounds(selector).expect("the tile is drawn");
        point(tile.center().x, tile.bottom() - tile.size.height / 4.)
    };
    let (from, to) = (body("send-card-tile-0"), body("send-card-tile-1"));
    vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for at in [from + point(px(8.), px(0.)), to] {
        vcx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        frames(&mut vcx);
    }
    assert!(vcx.debug_bounds("send-card-drop-1").is_some());
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    frames(&mut vcx);

    let order = vcx.update(|window, cx| {
        app.act(cx, |app, cx| {
            app.in_window_of(window, cx, |app, _, _| {
                app.pending_attachments()
                    .iter()
                    .map(|file| file.file_name.clone())
                    .collect::<Vec<_>>()
            })
        })
    });
    assert_eq!(order, Some(vec!["p2.jpg".into(), "p1.jpg".into()]));
    h.settle(&mut vcx);
    h.app.peek(&vcx, |app, _| {
        assert!(
            app.pending_attachments().is_empty(),
            "the main window's chat"
        );
    });
}
