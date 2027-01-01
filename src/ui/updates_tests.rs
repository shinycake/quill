//! The update timer and "Updated to Quill X".
use crate::ui::app::QuillApp;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::updater::{DownloadOrigin, DownloadProgress, ReleaseInfo, UpdateState};

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(800.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("the app view");
    (app, VisualTestContext::from_window(handle.into(), cx))
}

fn release() -> ReleaseInfo {
    ReleaseInfo {
        version: "999.0.0".into(),
        notes: "Notes".into(),
        url: String::new(),
        asset: None,
    }
}

/// Neither the 4-hour timer nor the Check button may replace "Updated to
/// Quill X": the changelog is acknowledged by the user, not by a check.
#[gpui_kit::test]
fn a_check_leaves_the_updated_notice_for_the_user(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::Installed(release(), Default::default());
        app.check_for_updates(cx);
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::Installed(..)
        ));
    });
}

/// The 4-hour timer must not replace a failed install: the button owns it.
#[gpui_kit::test]
fn the_timer_leaves_a_failed_install_for_the_button(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::InstallFailed(release(), "no");
        app.recheck_for_updates(cx);
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::InstallFailed(..)
        ));
    });
}

/// A known update, held or not, is not replaced by the timer's check: it
/// would lose the offer when the check fails offline.
#[gpui_kit::test]
fn the_timer_leaves_a_known_update_alone(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::Available(release());
        app.recheck_for_updates(cx);
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::Available(..)
        ));
        app.preferences.update_state = UpdateState::Staged(release(), Default::default());
        app.recheck_for_updates(cx);
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::Staged(..)
        ));
    });
}

/// A quit that never ends the process must not leave "Installing" for good.
#[gpui_kit::test]
fn a_quit_that_never_lands_ends_in_install_failed(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::Installing(release(), Default::default());
        app.restart_did_not_land(cx);
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::InstallFailed(..)
        ));
    });
}

/// Sweep r4-12 round 4: a release whose download fails for good (a bad
/// checksum) is not stuck: on the 4-hour timer a fresh check runs and finds
/// the release that fixes it.
#[gpui_kit::test]
fn the_timer_finds_a_newer_release_after_a_failed_download(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let (app, mut vcx) = new_app(cx);
    let newer = ReleaseInfo {
        version: "999.1.0".into(),
        ..release()
    };
    quill::updater::force_latest_release(Some(newer));
    quill::update_install::force_self_update_available(Some(Err(
        quill::update_install::Unavailable::PackageManager,
    )));
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::DownloadFailed(release(), "checksum");
        app.start_update_checks(cx);
        assert!(
            matches!(
                app.preferences.update_state,
                UpdateState::DownloadFailed(..)
            ),
            "no check until the timer fires"
        );
    });
    vcx.run_until_parked();
    vcx.executor().advance_clock(super::RECHECK_EVERY);
    vcx.run_until_parked();
    app.update(&mut vcx, |app, _| {
        assert!(
            matches!(&app.preferences.update_state, UpdateState::Available(r) if r.version == "999.1.0"),
            "the timer's check found the newer release"
        );
    });
}

/// A recheck that fails offline keeps the failed download's release on offer.
#[gpui_kit::test]
fn a_failed_recheck_keeps_the_release_of_a_failed_download(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let (app, mut vcx) = new_app(cx);
    quill::updater::force_latest_release(None);
    quill::updater::force_check_failure(Some("offline"));
    quill::update_install::force_self_update_available(Some(Err(
        quill::update_install::Unavailable::PackageManager,
    )));
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::DownloadFailed(release(), "checksum");
        app.start_update_checks(cx);
    });
    vcx.run_until_parked();
    vcx.executor().advance_clock(super::RECHECK_EVERY);
    vcx.run_until_parked();
    app.update(&mut vcx, |app, _| {
        assert!(
            matches!(&app.preferences.update_state, UpdateState::DownloadFailed(r, _) if r.version == release().version),
            "the kept release stays"
        );
    });
}

/// A release this copy could download: `release()` with a valid asset.
fn installable_release() -> ReleaseInfo {
    use quill::updater::{RELEASES_URL, ReleaseAsset, update_asset_name};
    ReleaseInfo {
        url: format!("{RELEASES_URL}/tag/v999.0.0"),
        asset: Some(ReleaseAsset {
            url: format!("{RELEASES_URL}/download/v999.0.0/{}", update_asset_name()),
            size: 100,
            sha256: "a".repeat(64),
        }),
        ..release()
    }
}

/// An app on an install that can replace itself, where every check finds
/// `installable_release()` and every download fails at once.
fn updatable_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    quill::update_install::force_self_update_available(Some(Ok(())));
    quill::updater::force_latest_release(Some(installable_release()));
    new_app(cx)
}

/// With "Update automatically" off neither the launch nor the timer checks;
/// the button does, and its find waits for a click to download.
#[gpui_kit::test]
fn with_automatic_updates_off_only_the_buttons_act(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let (app, mut vcx) = updatable_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.set_auto_update(false, cx);
        app.start_update_checks(cx);
        assert!(app.preferences.update_recheck.is_none());
        app.recheck_for_updates(cx);
        assert_eq!(app.preferences.update_state, UpdateState::Idle);
    });
    vcx.executor().advance_clock(super::RECHECK_EVERY);
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, window, cx| {
        assert_eq!(app.preferences.update_state, UpdateState::Idle);
        app.press_update_control(window, cx);
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::Checking(_)
        ));
    });
    vcx.run_until_parked();
    app.update_in(&mut vcx, |app, window, cx| {
        assert_eq!(
            app.preferences.update_state,
            UpdateState::Available(installable_release()),
            "found, not downloaded"
        );
        app.press_update_control(window, cx);
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::Downloading(_, _, DownloadOrigin::Clicked, _)
        ));
    });
    vcx.run_until_parked();
}

/// Off stops the timer and a download Quill started, which goes back to
/// available; on again downloads it and rechecks.
#[gpui_kit::test]
fn turning_automatic_updates_off_stops_them_and_on_resumes(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let (app, mut vcx) = updatable_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::Available(installable_release());
        app.start_update_checks(cx);
        assert!(app.preferences.update_recheck.is_some());
        app.auto_download_update(cx);
        app.set_auto_update(false, cx);
        assert!(app.preferences.update_recheck.is_none());
    });
    vcx.run_until_parked();
    app.update(&mut vcx, |app, cx| {
        assert_eq!(
            app.preferences.update_state,
            UpdateState::Available(installable_release()),
            "stopped, not failed, and not started again"
        );
        app.set_auto_update(true, cx);
        assert!(app.preferences.update_recheck.is_some());
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::Downloading(_, _, DownloadOrigin::Automatic, _)
        ));
        app.preferences.update_state = UpdateState::UpToDate;
        app.set_auto_update(false, cx);
        app.set_auto_update(true, cx);
        assert!(
            matches!(app.preferences.update_state, UpdateState::Checking(_)),
            "an idle updater checks at once"
        );
    });
    vcx.run_until_parked();
}

/// Off, then on before the download noticed the hold: it starts again.
#[gpui_kit::test]
fn a_quick_off_and_on_does_not_lose_the_download(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let (app, mut vcx) = updatable_app(cx);
    app.update(&mut vcx, |app, cx| {
        let progress = DownloadProgress::default();
        app.preferences.update_state = UpdateState::Downloading(
            installable_release(),
            progress.clone(),
            DownloadOrigin::Automatic,
            Default::default(),
        );
        app.set_auto_update(false, cx);
        app.set_auto_update(true, cx);
        app.finish_update_download(installable_release(), &progress, Err("held"), cx);
        let UpdateState::Downloading(_, again, ..) = &app.preferences.update_state else {
            panic!("{:?}", app.preferences.update_state);
        };
        assert!(!again.is_held());
    });
    vcx.run_until_parked();
}

/// The switch leaves what is the user's: their own download, an update
/// ready to restart into, and the "Updated to Quill X" banner.
#[gpui_kit::test]
fn the_switch_leaves_the_users_own_steps_alone(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let (app, mut vcx) = updatable_app(cx);
    app.update(&mut vcx, |app, cx| {
        let clicked = DownloadProgress::default();
        for state in [
            UpdateState::Downloading(
                installable_release(),
                clicked.clone(),
                DownloadOrigin::Clicked,
                Default::default(),
            ),
            UpdateState::Staged(installable_release(), "plan.json".into()),
            UpdateState::Installed(installable_release(), Default::default()),
        ] {
            app.preferences.update_state = state.clone();
            app.set_auto_update(false, cx);
            assert_eq!(app.preferences.update_state, state);
            app.set_auto_update(true, cx);
            assert_eq!(app.preferences.update_state, state);
        }
        assert!(!clicked.is_held());
    });
}

/// The switch in Settings > App Updates turns it off for the next start too, and
/// the Check button stays.
#[gpui_kit::test]
fn the_settings_switch_is_kept_and_the_check_button_stays(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-auto-update-switch");
    let (app, mut vcx) = updatable_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.open_settings_on(page("updates"), cx);
    });
    for on in [false, true] {
        vcx.update(|window, cx| {
            window.render_frame(cx);
            window.click("quill-auto-update", cx);
        });
        // A switch turned on checks; its find would replace the button.
        app.update(&mut vcx, |app, _| {
            assert_eq!(app.preferences.updates.auto_update, on);
            app.preferences.update_state = UpdateState::Idle;
            let saved = quill::settings::load_update_prefs(&QuillApp::appearance_paths());
            assert_eq!(saved.auto_update, on);
        });
        vcx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("quill-update-button").is_some());
        });
    }
}

/// The switch and the Check button both sit inside the window, apart from
/// each other, in every layout, material, density and width.
#[gpui_kit::test]
fn the_switch_and_the_button_fit_every_look(cx: &mut TestAppContext) {
    use quill::{density::Density, glass::Material, layout_style::LayoutStyle};
    let _forced = quill::update_install::force_answers();
    let _prefs = crate::ui::appearance::own_appearance_prefs("quill-auto-update-looks");
    let (app, mut vcx) = updatable_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.open_settings_on(page("updates"), cx);
    });
    for layout in [LayoutStyle::Classic, LayoutStyle::Floating] {
        for material in [Material::Solid, Material::Glass] {
            for density in [Density::Standard, Density::Compact] {
                for width in [420., 1100.] {
                    app.update(&mut vcx, |app, cx| {
                        app.set_appearance(cx, |a| {
                            a.layout = layout;
                            a.material = material;
                            a.density = density;
                        });
                    });
                    vcx.simulate_resize(size(px(width), px(1100.)));
                    vcx.run_until_parked();
                    vcx.update(|window, cx| {
                        window.render_frame(cx);
                        let toggle = window.find("quill-auto-update").bounds();
                        let button = window.find("quill-update-button").bounds();
                        let look = (layout, material, density, width);
                        for spot in [toggle, button] {
                            assert!(
                                spot.left() >= px(0.) && spot.right() <= px(width),
                                "{look:?}"
                            );
                            assert!(spot.size.width > px(0.), "{look:?}");
                        }
                        assert!(toggle.bottom() <= button.top(), "{look:?}");
                    });
                }
            }
        }
    }
}

/// Every test below opens pages by their stable ids.
fn page(id: &str) -> quill::settings_catalog::Page {
    quill::settings_catalog::Page::from_id(id).expect("the page")
}

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
}

fn shows(vcx: &mut VisualTestContext, id: &'static str) -> bool {
    vcx.update(|window, _| window.try_find(id).is_some())
}

fn bounds(vcx: &mut VisualTestContext, id: &'static str) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    vcx.update(|window, _| window.find(id).bounds())
}

/// Where the sidebar's item called `label` is, as a screen reader has it.
fn nav_item(vcx: &mut VisualTestContext, label: &str) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    vcx.update(|window, cx| {
        window.set_a11y_forced(true);
        window.draw(cx).clear(cx);
        let tree = window.a11y_tree_snapshot().expect("a11y tree");
        tree.nodes
            .iter()
            .filter(|node| node.label.as_deref() == Some(label))
            .find_map(|node| node.bounds)
            .unwrap_or_else(|| panic!("no sidebar item {label}"))
    })
}

/// The labels a screen reader hears for nodes of `role`.
fn heard(vcx: &mut VisualTestContext, role: gpui_kit::accesskit::Role) -> Vec<String> {
    vcx.update(|window, cx| {
        window.set_a11y_forced(true);
        window.draw(cx).clear(cx);
        let tree = window.a11y_tree_snapshot().expect("a11y tree");
        tree.nodes
            .into_iter()
            .filter(|node| node.role == role)
            .filter_map(|node| node.label.map(|label| label.to_string()))
            .collect()
    })
}

#[gpui_kit::test]
fn app_updates_is_a_page_of_its_own_above_about(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    quill::lang::isolate_thread();
    let (app, mut vcx) = updatable_app(cx);
    app.update(&mut vcx, |app, cx| {
        app.preferences.update_state = UpdateState::Available(installable_release());
        app.open_settings_on(quill::settings_catalog::Page::System, cx);
    });
    frames(&mut vcx);
    assert!(!shows(&mut vcx, "quill-auto-update"), "not on System");
    assert!(!shows(&mut vcx, "quill-update-button"), "not on System");
    let telegram = nav_item(&mut vcx, "Telegram");
    let updates = nav_item(&mut vcx, "App Updates");
    let about = nav_item(&mut vcx, "About Quill");
    assert!(telegram.bottom() <= updates.top() && updates.bottom() <= about.top());
    assert!(
        about.top() - updates.bottom() < updates.size.height,
        "directly above About"
    );

    vcx.simulate_click(updates.center(), Default::default());
    frames(&mut vcx);
    assert!(shows(&mut vcx, "quill-auto-update"));
    assert!(shows(&mut vcx, "quill-update-button"));
    assert!(vcx.debug_bounds("quill-release-notes").is_some());
    // The card's own heading went: the page's title is the heading now.
    let headings = heard(&mut vcx, gpui_kit::accesskit::Role::Heading);
    assert!(
        headings.contains(&"App Updates".to_string()),
        "{headings:?}"
    );
    assert!(
        !headings.contains(&"Quill updates".to_string()),
        "{headings:?}"
    );
    let groups = heard(&mut vcx, gpui_kit::accesskit::Role::Group);
    assert!(groups.contains(&"Quill updates".to_string()), "{groups:?}");
}

#[gpui_kit::test]
fn the_sidebar_and_the_page_fit_a_small_window_in_every_language(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    quill::lang::isolate_thread();
    let (app, mut vcx) = updatable_app(cx);
    vcx.simulate_resize(size(px(380.), px(480.)));
    app.update(&mut vcx, |app, _| {
        app.preferences.update_state = UpdateState::Available(installable_release());
    });
    for code in ["en", "it", "ru", "zh-hans", "zh-hant"] {
        crate::ui::every_look_tests::speak(code);
        app.update(&mut vcx, |app, cx| {
            app.close_settings();
            app.open_settings(None, cx);
            cx.notify();
        });
        frames(&mut vcx);
        let item = nav_item(&mut vcx, quill::lang::tr(page("updates").title()));
        assert!(
            item.left() >= px(0.) && item.right() <= px(380.),
            "{code}: {item:?}"
        );
        app.update(&mut vcx, |app, cx| {
            app.open_settings_on(page("updates"), cx);
        });
        frames(&mut vcx);
        for id in [
            "quill-auto-update",
            "quill-update-button",
            "open-quill-release",
        ] {
            let control = bounds(&mut vcx, id);
            assert!(
                control.left() >= px(0.) && control.right() <= px(380.),
                "{code} {id}: {control:?}"
            );
        }
        let notes = vcx.debug_bounds("quill-release-notes").expect("the notes");
        assert!(notes.right() <= px(380.), "{code}: {notes:?}");
    }
    crate::ui::every_look_tests::speak("en");
}

#[gpui_kit::test]
fn the_page_demo_shows_an_update_available(cx: &mut TestAppContext) {
    let _forced = quill::update_install::force_answers();
    let (app, mut vcx) = new_app(cx);
    app.update_in(&mut vcx, |app, window, cx| {
        ScreenshotDemo::named("ready-settings-app-updates").setup(app, window, cx);
    });
    frames(&mut vcx);
    app.read_with(&vcx, |app, _| {
        assert!(matches!(
            app.preferences.update_state,
            UpdateState::Available(_)
        ));
    });
    assert!(shows(&mut vcx, "quill-auto-update"));
    assert!(shows(&mut vcx, "quill-update-button"));
}
