//! A forum's later pages in the window (#1751): asked for as the list nears
//! its end, the reader's place, and the open topic brought into view.
use super::*;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{ScrollDelta, ScrollEvent, point, px};

const TOPICS: &str = "getForumTopics";

/// Ids `first..first + count`, newest first.
fn page_of(first: i32, count: i32) -> Vec<Value> {
    (first..first + count)
        .map(|id| {
            let mut topic = topic(id, &format!("Topic {id}"));
            topic["order"] = json!((10_000 - id).to_string());
            topic["unread_mention_count"] = json!(0);
            topic
        })
        .collect()
}

fn asks(forum: &mut Forum) -> Vec<Value> {
    forum
        .sent()
        .into_iter()
        .filter(|ask| ask["@type"] == TOPICS)
        .collect()
}

fn answer_last(forum: &mut Forum, topics: Vec<Value>, total: i32, next: i32) {
    let ask = asks(forum).pop().expect("an ask");
    forum.take(json!({"@type": "forumTopics", "@extra": ask["@extra"],
        "total_count": total, "topics": topics, "next_offset_date": next,
        "next_offset_message_id": next, "next_offset_forum_topic_id": next}));
    forum.serve();
}

/// The forum open with its first 40 topics of 80.
fn forum_of_80(cx: &mut TestAppContext) -> Forum {
    let mut forum = Forum::served_by(cx, true, Some(TOPICS));
    forum.open_forum();
    answer_last(&mut forum, page_of(100, 40), 80, 139);
    forum
}

fn wheel(forum: &mut Forum, dy: f32) {
    let area = forum.vcx.debug_bounds("forum-column").expect("the column");
    forum.vcx.simulate_event(ScrollEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        ..Default::default()
    });
    forum.serve();
    forum.serve();
}

fn offset(forum: &mut Forum) -> f32 {
    forum.app.read_with(&forum.vcx, |app, _| {
        f32::from(app.history.topic_list.handle.offset().y)
    })
}

fn shown(forum: &mut Forum, id: i32) -> bool {
    forum.vcx.update(|window, _| {
        window
            .try_find(("forum-topic-row", id as u64))
            .is_some_and(|row| row.visible())
    })
}

#[gpui_kit::test]
fn the_next_page_is_asked_for_only_as_the_list_nears_its_end(cx: &mut TestAppContext) {
    let mut forum = forum_of_80(cx);
    assert_eq!(
        asks(&mut forum).len(),
        1,
        "the top of a long list asks no more"
    );
    wheel(&mut forum, -100_000.);
    assert_eq!(asks(&mut forum).len(), 2);
    assert_eq!(asks(&mut forum)[1]["offset_forum_topic_id"], 139);
    wheel(&mut forum, -10.);
    assert_eq!(asks(&mut forum).len(), 2, "one page at a time");
    answer_last(&mut forum, page_of(140, 40), 80, 0);
    wheel(&mut forum, -100_000.);
    assert!(shown(&mut forum, 179), "the very last topic");
    assert_eq!(asks(&mut forum).len(), 2, "every topic is held");
}

#[gpui_kit::test]
fn a_short_page_asks_for_the_next_without_a_scroll(cx: &mut TestAppContext) {
    let mut forum = Forum::served_by(cx, true, Some(TOPICS));
    forum.open_forum();
    answer_last(&mut forum, page_of(100, 3), 6, 102);
    forum.serve();
    assert_eq!(asks(&mut forum).len(), 2);
}

#[gpui_kit::test]
fn a_refused_page_waits_for_its_retry(cx: &mut TestAppContext) {
    let mut forum = forum_of_80(cx);
    wheel(&mut forum, -100_000.);
    let ask = asks(&mut forum).pop().expect("the second page");
    forum.take(json!({"@type": "error", "@extra": ask["@extra"], "code": 500, "message": "no"}));
    forum.serve();
    wheel(&mut forum, -100_000.);
    assert_eq!(asks(&mut forum).len(), 2, "not asked again by itself");
    let retry = forum
        .vcx
        .debug_bounds("forum-topics-more-retry")
        .expect("a Retry button");
    forum
        .vcx
        .simulate_click(retry.center(), gpui_kit::Modifiers::none());
    forum.serve();
    assert_eq!(asks(&mut forum).len(), 3);
    assert_eq!(asks(&mut forum)[2]["offset_forum_topic_id"], 139);
}

#[gpui_kit::test]
fn updates_and_opening_a_topic_keep_the_place(cx: &mut TestAppContext) {
    let mut forum = forum_of_80(cx);
    wheel(&mut forum, -600.);
    let place = offset(&mut forum);
    assert!(place < 0.);
    forum.take(json!({"@type": "updateForumTopicInfo", "info": page_of(105, 1)[0]["info"]}));
    forum.serve();
    assert_eq!(offset(&mut forum), place, "an update");
    let visible = (100..140)
        .filter(|id| shown(&mut forum, *id))
        .nth(3)
        .expect("a row in view");
    let row = forum
        .vcx
        .update(|window, _| window.find(("forum-topic-row", visible as u64)).bounds());
    forum
        .vcx
        .simulate_click(row.center(), gpui_kit::Modifiers::none());
    forum.serve();
    assert_eq!(offset(&mut forum), place, "a topic opened from the list");
}

#[gpui_kit::test]
fn a_topic_opened_out_of_view_is_scrolled_into_view(cx: &mut TestAppContext) {
    let mut forum = forum_of_80(cx);
    assert!(!shown(&mut forum, 130));
    forum.open_topic(130);
    forum.serve();
    assert!(shown(&mut forum, 130));
    // Once: the reader scrolls away and stays there.
    wheel(&mut forum, 100_000.);
    assert_eq!(offset(&mut forum), 0.);
}

#[gpui_kit::test]
fn another_group_starts_at_the_top(cx: &mut TestAppContext) {
    let mut forum = forum_of_80(cx);
    wheel(&mut forum, -600.);
    assert!(offset(&mut forum) < 0.);
    let other = ChatId(-1_000_099);
    forum.take(
        json!({"@type": "updateNewChat", "chat": {"id": other.0, "title": "Other",
        "type": {"@type": "chatTypeBasicGroup", "basic_group_id": 99}, "unread_count": 0}}),
    );
    forum.update(|app, window, cx| app.select_listed_chat(other, window, cx));
    forum.serve();
    forum.open_forum();
    forum.serve();
    assert_eq!(offset(&mut forum), 0.);
}

#[gpui_kit::test]
fn the_drop_chooser_asks_for_the_pages_it_has_room_for(cx: &mut TestAppContext) {
    let mut forum = Forum::served_by(cx, true, Some(TOPICS));
    forum.open_forum();
    answer_last(&mut forum, page_of(100, 2), 40, 101);
    let before = asks(&mut forum).len();
    forum.update(|app, window, cx| {
        app.open_drop_topic(
            FORUM,
            crate::ui::chat_list::drop_topic::DropPayload::Files {
                paths: vec!["a.txt".into()],
                kind: quill::drop_modes::DragState::Files,
            },
            window,
            cx,
        )
    });
    forum.serve();
    // The column's own ask is already out: the chooser sends no second one.
    assert_eq!(asks(&mut forum).len(), before);
    answer_last(&mut forum, page_of(102, 2), 40, 103);
    forum.serve();
    assert_eq!(asks(&mut forum).len(), before + 1);
}

/// Saved Messages by chat: its rows keep their height and scroll to the end.
#[gpui_kit::test]
fn saved_messages_by_chat_rows_keep_their_height(cx: &mut TestAppContext) {
    let me = ChatId(777);
    let mut forum = Forum::new(cx);
    forum.update(|app, _, _| {
        let session = &mut app.live.as_mut().expect("live").driver.session;
        session.my_user_id = Some(me.0);
        session.set_chat_view_as_topics(me.0, true);
    });
    forum.take(
        json!({"@type": "updateNewChat", "chat": {"id": me.0, "title": "Saved",
        "type": {"@type": "chatTypePrivate", "user_id": me.0}, "unread_count": 0}}),
    );
    for id in 1..=40 {
        forum.take(json!({"@type": "updateSavedMessagesTopic", "topic": {
            "@type": "savedMessagesTopic", "id": id,
            "type": {"@type": "savedMessagesTopicTypeSavedFromChat", "chat_id": 100 + id},
            "is_pinned": false, "order": (1000 - id).to_string()}}));
    }
    forum.update(|app, window, cx| app.select_listed_chat(me, window, cx));
    forum.serve();
    let scroll = forum
        .app
        .read_with(&forum.vcx, |app, _| app.dialogs.saved_scroll.clone());
    let area = scroll.bounds();
    forum.vcx.simulate_event(ScrollEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
        ..Default::default()
    });
    forum.serve();
    let mut last = scroll.bounds_for_item(39).expect("the last sublist");
    last.origin += scroll.offset();
    assert_eq!(last.size.height, px(64.));
    assert!(last.bottom() <= scroll.bounds().bottom() + px(1.));
}

/// Tabs scrolled to their end stay there when the next page arrives.
#[gpui_kit::test]
fn a_new_page_does_not_move_the_scrolled_tabs(cx: &mut TestAppContext) {
    let mut forum = Forum::served_by(cx, true, Some(TOPICS));
    forum.take(
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
        "id": 16, "is_forum": true, "has_forum_tabs": true}}),
    );
    forum.open_forum();
    answer_last(&mut forum, page_of(100, 40), 80, 139);
    // Top, then Left.
    for vertical in [false, true] {
        if vertical {
            forum.update(|app, _, cx| {
                let session = &mut app.live.as_mut().expect("live").driver.session;
                session.cycle_subsection_tabs_mode(FORUM);
                session.cycle_subsection_tabs_mode(FORUM);
                cx.notify();
            });
            forum.serve();
        }
        let scroll = forum.app.read_with(&forum.vcx, |app, _| {
            let tabs = &app.history.subsection_tabs;
            if vertical {
                tabs.column.clone()
            } else {
                tabs.strip.clone()
            }
        });
        let asked = asks(&mut forum).len();
        forum.vcx.simulate_event(ScrollEvent {
            position: scroll.bounds().center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
            ..Default::default()
        });
        forum.serve();
        forum.serve();
        let place = scroll.offset();
        assert!(
            place.x < px(0.) || place.y < px(0.),
            "vertical {vertical}: not scrolled"
        );
        if !vertical {
            assert_eq!(asks(&mut forum).len(), asked + 1, "the next page");
            answer_last(&mut forum, page_of(140, 20), 80, 159);
            forum.serve();
            assert_eq!(scroll.offset(), place, "the strip moved");
        } else {
            answer_last(&mut forum, page_of(160, 20), 80, 0);
            forum.serve();
            assert_eq!(scroll.offset(), place, "the column moved");
        }
    }
}

/// With tabs, a topic opened out of view is brought into view.
#[gpui_kit::test]
fn a_topic_opened_out_of_view_is_scrolled_to_in_the_tabs(cx: &mut TestAppContext) {
    let mut forum = Forum::served_by(cx, true, Some(TOPICS));
    forum.take(
        json!({"@type": "updateSupergroup", "supergroup": {"@type": "supergroup",
        "id": 16, "is_forum": true, "has_forum_tabs": true}}),
    );
    forum.open_forum();
    answer_last(&mut forum, page_of(100, 40), 40, 0);
    forum.open_topic(130);
    forum.serve();
    let scroll = forum.app.read_with(&forum.vcx, |app, _| {
        app.history.subsection_tabs.strip.clone()
    });
    // "All", then topic 100 first: topic 130 is child 31.
    let mut tab = scroll.bounds_for_item(31).expect("its tab");
    tab.origin += scroll.offset();
    assert!(tab.left() >= scroll.bounds().left() - px(1.));
    assert!(tab.right() <= scroll.bounds().right() + px(1.));
}
