//! Recent actions on a demo `QuillApp` with the `ready-event-log` fixture:
//! the rows run oldest first with one day label per day, and the Filter box
//! keeps its choices until Save and drops them on Cancel.
#![cfg(feature = "demo-capture")]

use crate::ui::admin_state::{EventLogAutoload, EventLogPoll};
use crate::ui::app::QuillApp;
use crate::ui::dialogs::group_admin_settings::GroupSettingsView;
use crate::ui::event_log_rows::LogBody;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use quill::event_log_filter::FilterCategory;
use quill::ids::ChatId;
use quill::state::ChatEventLogFetch;

const CHANNEL: ChatId = ChatId(13);

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named("ready-event-log");
    let handle = cx.open_window(size(px(1100.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        let focus = view.focus_handle(cx);
        window.focus(&focus, cx);
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app: Entity<QuillApp> = slot.borrow().clone().expect("app view");
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.update(|window, cx| {
        for _ in 0..2 {
            window.render_frame(cx);
        }
    });
    vcx.run_until_parked();
    (app, vcx)
}

#[gpui_kit::test]
fn rows_run_oldest_first_with_the_message_each_action_concerns(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, _| {
        let page = match app
            .main_session()
            .and_then(|session| session.groups.event_log_fetch(CHANNEL.0))
        {
            Some(ChatEventLogFetch::Loaded(page)) => page.clone(),
            other => panic!("log not loaded: {other:?}"),
        };
        let chronological: Vec<_> = page.events.iter().rev().cloned().collect();
        let entries = app.event_log_entries(&chronological);
        assert_eq!(entries.len(), chronological.len());
        assert!(entries.windows(2).all(|pair| pair[0].id < pair[1].id));
        assert!(entries[0].day.is_some(), "the first row opens its day");
        let labels = entries.iter().filter(|entry| entry.day.is_some()).count();
        assert!(labels >= 1 && labels < entries.len());
        assert!(entries.iter().any(|entry| matches!(
            &entry.body,
            LogBody::Edited { original, new } if original == "Draft" && !new.is_empty()
        )));
        assert!(
            entries
                .iter()
                .all(|entry| entry.line.starts_with(&entry.actor))
        );
    });
}

#[gpui_kit::test]
fn the_filter_box_applies_on_save_and_drops_on_cancel(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        app.open_group_settings_view(CHANNEL, GroupSettingsView::RecentActions, cx);
        app.open_event_log_filter(CHANNEL, cx);
        let view = app.admin.group_settings_dialog.as_ref().map(|d| &d.view);
        assert!(matches!(
            view,
            Some(GroupSettingsView::RecentActionsFilter(_))
        ));
        let open = app.event_log_filter_box().expect("filter box");
        assert!(open.draft().all_actions() && open.draft().can_save());

        // Nothing ticked cannot be saved; one category can.
        app.edit_event_log_filter(cx, |draft, _| draft.set_all_actions(false));
        let open = app.event_log_filter_box().expect("filter box");
        assert!(!open.draft().can_save());
        app.edit_event_log_filter(cx, |draft, _| {
            draft.toggle_category(FilterCategory::Edited, true);
        });
        let open = app.event_log_filter_box().expect("filter box");
        assert!(open.draft().can_save());

        // Cancel: back on the list, the choices dropped.
        app.close_event_log_filter(cx);
        assert!(app.event_log_filter_box().is_none());
        let view = app.admin.group_settings_dialog.as_ref().map(|d| &d.view);
        assert_eq!(view, Some(&GroupSettingsView::RecentActions));
        app.open_event_log_filter(CHANNEL, cx);
        let open = app.event_log_filter_box().expect("filter box");
        assert!(open.draft().all_actions());
    });
}

/// Another admin's invite links, opened from the Group Settings box's
/// Invite Links, close with the box: it reopens on the group's own links.
#[gpui_kit::test]
fn another_admins_links_close_with_the_group_settings_box(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        app.open_group_settings_view(CHANNEL, GroupSettingsView::InviteLinks, cx);
        let Some(session) = app.main_session_mut() else {
            panic!("the demo session");
        };
        session.groups.invite_pages.set_admin_links(
            CHANNEL.0,
            quill::state::AdminLinksState {
                creator_user_id: 77,
                active: quill::state::InviteLinkFetch::Loading(quill::ids::RequestId(1)),
                revoked: quill::state::InviteLinkFetch::Loading(quill::ids::RequestId(2)),
            },
        );
        app.close_group_settings_dialog(cx);
        let open = app
            .main_session()
            .is_some_and(|s| s.groups.invite_pages.admin_links(CHANNEL.0).is_some());
        assert!(!open, "the admin's page went with the box");
    });
}

/// The box moved to another chat (a chat window's Edit, then Manage) takes
/// the first chat's pages with it, so reopening the first chat's Invite
/// Links shows its own links, and "Delete all revoked" has no admin.
#[gpui_kit::test]
fn the_box_for_another_chat_replaces_the_invite_pages(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let other = ChatId(CHANNEL.0 + 1);
    app.act_in(&mut vcx, |app, _, cx| {
        app.open_group_settings_view(CHANNEL, GroupSettingsView::InviteLinks, cx);
        let Some(session) = app.main_session_mut() else {
            panic!("the demo session");
        };
        session.groups.revoked_invite_links.insert(
            CHANNEL.0,
            quill::state::InviteLinkFetch::Loading(quill::ids::RequestId(3)),
        );
        session.groups.invite_pages.set_admin_links(
            CHANNEL.0,
            quill::state::AdminLinksState {
                creator_user_id: 77,
                active: quill::state::InviteLinkFetch::Loading(quill::ids::RequestId(1)),
                revoked: quill::state::InviteLinkFetch::Loading(quill::ids::RequestId(2)),
            },
        );
        // The same chat again keeps its pages.
        app.open_group_settings_view(CHANNEL, GroupSettingsView::InviteLinks, cx);
        assert!(
            app.main_session().is_some_and(|s| s
                .groups
                .invite_pages
                .admin_links(CHANNEL.0)
                .is_some())
        );
        app.open_group_settings_view(other, GroupSettingsView::Boosts, cx);
        app.close_group_settings_dialog(cx);
        app.open_group_settings_view(CHANNEL, GroupSettingsView::InviteLinks, cx);
        let pages = app.main_session().map(|s| s.groups.invite_pages.chat());
        assert_eq!(pages, Some(None), "no page of either chat is left");
        assert!(
            !app.revoked_links_open(CHANNEL),
            "the revoked list is closed in a new box"
        );
    });
}

/// Recent actions of another group shows that group's own query, not the
/// text typed in the previous one's box, however the page was reached.
#[gpui_kit::test]
fn the_search_box_follows_the_chat_whose_log_is_open(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let other = ChatId(CHANNEL.0 + 1);
    app.act_in(&mut vcx, |app, window, cx| {
        let shown = |app: &QuillApp, cx: &gpui_kit::App| {
            app.admin
                .event_log_page
                .as_ref()
                .and_then(|page| page.search.as_ref())
                .map(|search| search.input.read(cx).value().to_string())
        };
        app.ensure_event_log_search(CHANNEL, window, cx);
        app.open_group_settings_view(CHANNEL, GroupSettingsView::RecentActions, cx);
        app.event_log_search_upkeep(window, cx);
        // "foo" is typed in this group's box.
        if let Some(search) = app
            .admin
            .event_log_page
            .as_ref()
            .and_then(|page| page.search.as_ref())
        {
            search
                .input
                .update(cx, |state, cx| state.set_value("foo", window, cx));
        }
        if let Some(session) = app.main_session_mut() {
            session
                .groups
                .event_logs
                .entry(CHANNEL.0)
                .or_default()
                .query = "foo".to_string();
        }
        assert_eq!(shown(app, cx).as_deref(), Some("foo"));
        // Another group's box (Manage > Recent actions): its own, empty query.
        app.close_group_settings_dialog(cx);
        app.open_group_settings_view(other, GroupSettingsView::RecentActions, cx);
        app.event_log_search_upkeep(window, cx);
        assert_eq!(shown(app, cx).as_deref(), Some(""));
        // Back to the first: its stored query comes back.
        app.close_group_settings_dialog(cx);
        app.open_group_settings_view(CHANNEL, GroupSettingsView::RecentActions, cx);
        app.event_log_search_upkeep(window, cx);
        assert_eq!(shown(app, cx).as_deref(), Some("foo"));
    });
}

/// The "load older events" mark is per chat and goes when the list starts
/// over, so a page of the same length asks again.
#[gpui_kit::test]
fn the_older_events_mark_is_cleared_when_the_list_starts_over(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act(&mut vcx, |app, _| {
        app.event_log_page_for(CHANNEL)
            .autoload
            .set(EventLogAutoload::AskedAt { len: 3 });
        app.event_log_reset_list();
        let mark = app.admin.event_log_page.as_ref().map(|p| p.autoload.get());
        assert_eq!(mark, Some(EventLogAutoload::Unasked));
    });
}

/// A second chat's page replaces the first's with its timers, instead of
/// leaving the first one's mark to answer for it.
#[gpui_kit::test]
fn a_second_chats_page_replaces_the_first(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act(&mut vcx, |app, _| {
        app.event_log_page_for(CHANNEL)
            .autoload
            .set(EventLogAutoload::AskedAt { len: 3 });
        let other = ChatId(CHANNEL.0 + 1);
        let page = app.event_log_page_for(other);
        assert_eq!(
            (page.chat, page.autoload.get()),
            (other, EventLogAutoload::Unasked)
        );
    });
}

/// The recent-actions poll stops while the app is in the background: the
/// timer's tick ends it, and the page has no poll until a window wakes.
#[gpui_kit::test]
fn the_poll_stops_while_the_window_is_inactive(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        app.open_group_settings_view(CHANNEL, GroupSettingsView::RecentActions, cx);
        app.event_log_page_for(CHANNEL).poll = crate::ui::admin_state::EventLogPoll::Running {
            _task: cx.spawn(async |_, _| {}),
        };
        let running = |app: &QuillApp| {
            app.admin.event_log_page.as_ref().is_some_and(|p| {
                matches!(p.poll, crate::ui::admin_state::EventLogPoll::Running { .. })
            })
        };
        app.frame.window_active.set(true);
        assert!(app.event_log_poll_tick(CHANNEL, cx), "active: keeps going");
        assert!(running(app));
        app.frame.window_active.set(false);
        assert!(!app.event_log_poll_tick(CHANNEL, cx), "inactive: stops");
        // The loop ends by itself and says so: the page holds no poll.
        app.event_log_poll_ended(CHANNEL);
        assert!(!running(app));
    });
}

/// The tick that finds the page closed ends the poll: the page no longer
/// reads as running with a finished task.
#[gpui_kit::test]
fn a_poll_tick_on_a_closed_page_stops_the_poll(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.act_in(&mut vcx, |app, _, cx| {
        app.open_group_settings_view(CHANNEL, GroupSettingsView::RecentActions, cx);
        app.event_log_page_for(CHANNEL).poll = EventLogPoll::Running {
            _task: cx.spawn(async |_, _| {}),
        };
        app.admin.group_settings_dialog = None;
        assert!(!app.event_log_poll_tick(CHANNEL, cx));
        assert!(
            app.admin
                .event_log_page
                .as_ref()
                .is_some_and(|p| !p.poll.is_running())
        );
    });
}
