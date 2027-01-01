#![cfg(test)]
#![cfg(feature = "demo-capture")]
//! Where a chat lands when it is opened again, and scrolling back to its
//! newest message, through the real app, scroller and render loop.

use crate::ui::app::QuillApp;
use crate::ui::history::demo_chat::{A, frames, open, select};
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::{
    Entity, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, VisualTestContext, px,
};
use quill::ids::{ChatId, MessageId};
use quill::state::SavedScroll;

const B: ChatId = ChatId(12);

/// The top row's message and offset as the scroller reports them.
fn top(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Option<(MessageId, f32)> {
    app.act(vcx, |app, cx| {
        let (ix, offset) = app.history.scroller.read(cx).top_anchor()?;
        Some((app.history.rows.get(ix)?.first_id()?, offset))
    })
}

fn saved(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, chat: ChatId) -> Option<SavedScroll> {
    app.act(vcx, |app, _| {
        app.history.scroll_memory.get((chat.0, None, 0))
    })
}

/// A chat left mid-history opens at its first unread message next time,
/// with nothing remembered (`docs/decisions/sweep-scroll-restore.md`).
/// Demo chat A has one unread message, followed by the 120 added here.
#[gpui_kit::test]
fn a_chat_left_mid_history_reopens_at_its_unread_bar(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 120);
    let vcx = &mut vcx;
    select(&app, vcx, A);
    app.act(vcx, |app, cx| {
        app.history.scroller.update(cx, |state, cx| {
            state.scroll_to_offset(
                gpui_kit::ListOffset {
                    item_ix: 40,
                    offset_in_item: px(12.),
                },
                cx,
            )
        });
    });
    frames(vcx);
    let left = top(&app, vcx).expect("scrolled away from the tail");
    assert_eq!(saved(&app, vcx, A).map(|s| s.anchor), Some(left.0));
    select(&app, vcx, B);
    select(&app, vcx, A);
    assert_ne!(top(&app, vcx).map(|t| t.0), Some(left.0));
    let bar_top = vcx.debug_bounds("unread-bar").expect("bar painted").top();
    let viewport = app.act(vcx, |app, _| {
        app.history.viewport.get().map(|view| view.full)
    });
    let viewport = viewport.expect("history painted");
    assert!(
        (bar_top - viewport.top()).abs() < px(0.5),
        "bar at {bar_top:?}, view at {:?}",
        viewport.top()
    );
}

#[gpui_kit::test]
fn an_explicit_target_wins_over_the_saved_row(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 120);
    let vcx = &mut vcx;
    select(&app, vcx, A);
    app.act(vcx, |app, cx| {
        app.history.scroller.update(cx, |state, cx| {
            state.scroll_to_offset(
                gpui_kit::ListOffset {
                    item_ix: 40,
                    offset_in_item: px(12.),
                },
                cx,
            )
        });
    });
    frames(vcx);
    let left = top(&app, vcx).expect("scrolled away from the tail");
    select(&app, vcx, B);
    // "Go To Message" on a peeked chat: the message, not the saved row.
    let target = MessageId(2_100);
    app.act_in(vcx, |app, window, cx| {
        app.go_to_message_in(A, target, window, cx)
    });
    frames(vcx);
    assert_ne!(top(&app, vcx).map(|t| t.0), Some(left.0));
    let target_row = app.act(vcx, |app, _| {
        app.history.rows.iter().position(|row| row.contains(target))
    });
    let shown = app.act(vcx, |app, _| app.history.scroll_view_probe.get());
    assert!(
        target_row
            .is_some_and(|row| shown.is_some_and(|(first, last)| first <= row && row <= last)),
        "target row {target_row:?} not in {shown:?}"
    );
    assert_ne!(saved(&app, vcx, A).map(|s| s.anchor), Some(left.0));
}

fn swipe(
    vcx: &mut VisualTestContext,
    at: gpui_kit::Point<gpui_kit::Pixels>,
    dy: f32,
    moves: usize,
) {
    let mut send = |phase, dy| {
        vcx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(gpui_kit::point(px(0.), px(dy))),
            modifiers: Modifiers::default(),
            touch_phase: phase,
            source: gpui_kit::ScrollSource::Pointer,
        });
    };
    send(TouchPhase::Started, dy);
    for _ in 0..moves {
        send(TouchPhase::Moved, dy);
    }
    send(TouchPhase::Ended, 0.);
}

/// A trackpad swipe down to the newest message reaches the end, even
/// through the kit's scroll bounce: the list follows its tail again and the
/// jump-to-latest button goes away (`docs/decisions/gpui-kit-0-8-0.md`).
#[gpui_kit::test]
fn swiping_back_to_the_newest_message_resumes_following(cx: &mut TestAppContext) {
    let (app, mut vcx) = open(cx, 40);
    select(&app, &mut vcx, A);
    let at = app.peek(&vcx, |app, _| {
        app.history
            .viewport
            .get()
            .map(|view| view.full)
            .expect("history painted")
            .center()
    });
    swipe(&mut vcx, at, 300., 4);
    frames(&mut vcx);
    let scrolled_up = app.peek(&vcx, |app, cx| {
        app.history.scroller.read(cx).is_scrolled_up()
    });
    assert!(scrolled_up, "the swipe up left the newest message");

    swipe(&mut vcx, at, -300., 12);
    for _ in 0..30 {
        frames(&mut vcx);
    }
    let (scrolled_up, following) = app.peek(&vcx, |app, cx| {
        let scroller = app.history.scroller.read(cx);
        (scroller.is_scrolled_up(), scroller.is_following_tail())
    });
    assert!(
        !scrolled_up,
        "the jump-to-latest button must go away at the end"
    );
    assert!(following, "the list follows new messages again");
}
