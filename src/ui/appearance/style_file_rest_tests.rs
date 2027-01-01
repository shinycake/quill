//! A bot's buttons, a channel's posts, a low title bar, the pills, the menu
//! and the chat list's marks, as a style file has them: on both bases, wide
//! and narrow, in Standard and Compact.

use super::message_tests::{open, send, set};
use super::tests::{Named, bounds, chat_row, follow, frames, open_demo};
use super::time_and_gradient_tests::to_the_end;
use crate::quill_assets::QuillAssets;
use crate::ui::app::QuillApp;
use crate::ui::appearance::own_appearance_prefs;
use crate::ui::menu_states::MessageMenuState;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::gpui::AssetSource;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    Bounds, ElementId, Entity, Pixels, TestAppContext, VisualTestContext, point, px, size,
};
use quill::density::Density;
use quill::ids::{ChatId, MessageId};
use quill::telegram::envelope::MessageSender;

const BASES: [&str; 2] = ["classic", "floating"];
const DENSITIES: [Density; 2] = [Density::Standard, Density::Compact];
const CHANNEL: i64 = 13;

/// One update from the server, applied as the app does.
fn update(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, json: &str) {
    app.act(vcx, |app, cx| {
        let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
        let session = app.clients.main_demo_mut().expect("a session");
        let seq = std::sync::atomic::AtomicU64::new(session.last_seq);
        let owned = quill::telegram::client::copy_and_parse(json, &seq, &sink);
        session.apply(owned.expect("the update is read"));
        cx.notify();
    });
    frames(vcx);
}

fn found(vcx: &mut VisualTestContext, id: impl Into<ElementId>) -> Option<Bounds<Pixels>> {
    let id = id.into();
    vcx.update(|window, _| window.try_find(id).map(|found| found.bounds()))
}

fn named(vcx: &mut VisualTestContext, name: String) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(name.leak())
}

fn in_row(vcx: &mut VisualTestContext, row: u64, id: &'static str) -> Option<Bounds<Pixels>> {
    vcx.update(|window, _| {
        let found = window.within(("row", row)).try_find(id);
        found.map(|found| found.bounds())
    })
}

fn wide(vcx: &mut VisualTestContext, width: f32) {
    vcx.simulate_resize(size(px(width), px(900.)));
    frames(vcx);
}

const TWO_BUTTONS: &str = r#"{"@type":"messageText","text":{"@type":"formattedText","text":"Pick","entities":[]}},"reply_markup":{"@type":"replyMarkupInlineKeyboard","rows":[[{"@type":"inlineKeyboardButton","text":"A much longer one","type":{"@type":"inlineKeyboardButtonTypeCallback","data":"YQ=="}},{"@type":"inlineKeyboardButton","text":"No","type":{"@type":"inlineKeyboardButtonTypeCallback","data":"Yg=="}}]]}"#;

#[gpui_kit::test]
fn a_bot_s_buttons_stand_below_the_bubble_and_share_the_row(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-buttons");
    let file = Named::new("buttons");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    send(&app, vcx, 4001, false, TWO_BUTTONS);
    for base in BASES {
        for density in DENSITIES {
            set(&app, vcx, density, 14);
            let what = format!("{base} {density:?}");
            let place = |vcx: &mut VisualTestContext| {
                to_the_end(&app, vcx);
                let button = |vcx: &mut VisualTestContext, at: u32| {
                    bounds(vcx, ElementId::from(format!("inline-btn-4001-0-{at}")))
                };
                (button(vcx, 0), button(vcx, 1))
            };
            file.write(&format!("base: {base};"));
            follow(&app, vcx, &file);
            let (long, short) = place(vcx);
            assert!(long.size.width > short.size.width, "{what}");
            assert_eq!(in_row(vcx, 4001, "time-place"), None, "a line of its own");

            file.write(&format!(
                "base: {base}; message.buttons.place: below; message.buttons.width: equal;"
            ));
            follow(&app, vcx, &file);
            let (long, short) = place(vcx);
            assert!(
                (long.size.width - short.size.width).abs() <= px(1.),
                "{what}"
            );
            // The time shares the text's line, and the text is over the buttons.
            let time = in_row(vcx, 4001, "time-place").expect("in the bubble");
            assert!(time.bottom() < long.top(), "{what}");
            assert!(
                short.right() >= time.right(),
                "as wide as the bubble: {what}"
            );
        }
    }
}

/// Without bubbles a name stands over its text also with the buttons below it.
#[gpui_kit::test]
fn a_name_without_a_bubble_lines_up_with_what_is_under_it(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-plain-name");
    let file = Named::new("plain-name");
    let (app, mut vcx) = open_demo(cx, "ready-channels-admin", 900.);
    let vcx = &mut vcx;
    update(
        &app,
        vcx,
        &format!(
            r#"{{"@type":"updateDeleteMessages","chat_id":{CHANNEL},"message_ids":[{}],"is_permanent":true,"from_cache":false}}"#,
            app.peek(vcx, |app, _| {
                let ids = app.history.rows.iter().filter_map(|row| row.first_id());
                ids.map(|id| id.0.to_string()).collect::<Vec<_>>().join(",")
            })
        ),
    );
    update(
        &app,
        vcx,
        &format!(
            r#"{{"@type":"updateNewMessage","message":{{"id":811,"chat_id":{CHANNEL},"sender_id":{{"@type":"messageSenderChat","chat_id":{CHANNEL}}},"is_outgoing":false,"is_channel_post":true,"date":1790700000,"content":{TWO_BUTTONS}}}}}"#
        ),
    );
    app.act(vcx, |app, cx| {
        app.set_appearance(cx, |appearance| appearance.bubbles = false);
    });
    for base in BASES {
        for place in ["in_bubble", "below"] {
            file.write(&format!(
                "base: {base}; channel_post.name: shown; message.buttons.place: {place};"
            ));
            follow(&app, vcx, &file);
            to_the_end(&app, vcx);
            let name = in_row(vcx, 811, "sender").expect("a name");
            let button = in_row(vcx, 811, "inline-btn-811-0-0").expect("a button");
            assert_eq!(name.left(), button.left(), "{base} {place}");
            assert!(name.bottom() < button.top(), "{base} {place}");
        }
    }
}

const KEYBOARD: &str = r#"{"@type":"updateNewMessage","message":{"id":901,"chat_id":21,"is_outgoing":false,"reply_markup":{"@type":"replyMarkupShowKeyboard","rows":[[{"@type":"keyboardButton","text":"Yes","type":{"@type":"keyboardButtonTypeText"}}]],"is_persistent":false,"resize_keyboard":true,"one_time":false,"is_personal":false,"force_reply":false,"input_field_placeholder":""},"content":{"@type":"messageText","text":{"@type":"formattedText","text":"Choose","entities":[]}}}}"#;

#[gpui_kit::test]
fn a_bot_s_keyboard_stands_over_or_below_the_field(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-keyboard");
    let file = Named::new("keyboard");
    let (app, mut vcx) = open_demo(cx, "ready-bot-keyboard", 900.);
    let vcx = &mut vcx;
    update(&app, vcx, KEYBOARD);
    for base in BASES {
        for width in [1100., 380.] {
            for (word, below) in [("above_field", false), ("below_field", true)] {
                wide(vcx, 1100.);
                file.write(&format!("base: {base}; bot_keyboard.place: {word};"));
                follow(&app, vcx, &file);
                wide(vcx, width);
                let keyboard = found(vcx, "kbd-btn-901-0-0").expect("the keyboard");
                let field = bounds(vcx, "composer-input-row");
                let what = format!("{base} {width} {word}");
                assert_eq!(keyboard.top() >= field.bottom(), below, "{what}");
                assert_eq!(keyboard.bottom() <= field.top(), !below, "{what}");
            }
        }
    }
}

#[gpui_kit::test]
fn your_posts_look_like_the_others_and_stay_yours(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-posts");
    let file = Named::new("posts");
    let (app, mut vcx) = open_demo(cx, "ready-channels-admin", 900.);
    let vcx = &mut vcx;
    for (id, ours) in [(801, false), (802, true), (803, true)] {
        update(
            &app,
            vcx,
            &format!(
                r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":{CHANNEL},"sender_id":{{"@type":"messageSenderChat","chat_id":{CHANNEL}}},"is_outgoing":{ours},"is_channel_post":true,"date":1790700000,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":"A post","entities":[]}}}}}}}}"#
            ),
        );
    }
    let time = |vcx: &mut VisualTestContext, id| in_row(vcx, id, "time-place").expect("a time");
    let row = |app: &Entity<QuillApp>, vcx: &mut VisualTestContext, id: i64| {
        app.peek(vcx, |app, _| {
            let mut rows = app.history.rows.iter();
            let row = rows.find(|row| row.message(MessageId(id)).is_some());
            let row = row.expect("a row");
            let chrome = row.chrome();
            let mine = row.message(MessageId(id)).expect("it").is_outgoing;
            let name = chrome.sender.as_ref().map(|sender| sender.name.clone());
            (chrome.outgoing, mine, name, row.spot().sender_changed)
        })
    };
    for base in BASES {
        for density in DENSITIES {
            set(&app, vcx, density, 14);
            file.write(&format!("base: {base};"));
            follow(&app, vcx, &file);
            to_the_end(&app, vcx);
            assert!(time(vcx, 802).left() > time(vcx, 801).right(), "{base}");
            assert_eq!(row(&app, vcx, 802), (true, true, None, true));

            file.write(&format!(
                "base: {base}; channel_post.own: incoming; channel_post.name: shown;"
            ));
            follow(&app, vcx, &file);
            to_the_end(&app, vcx);
            // One run at one side, yours all the same.
            assert_eq!(row(&app, vcx, 802), (false, true, None, false), "{base}");
            assert_eq!(time(vcx, 802).left(), time(vcx, 801).left(), "{base}");
            let first = app.peek(vcx, |app, _| {
                let first = app.history.rows.first().expect("a row");
                first.chrome().sender.as_ref().map(|it| it.name.clone())
            });
            assert_eq!(first.as_deref(), Some("Demo channel"), "{base}");
        }
    }
}

#[gpui_kit::test]
fn without_the_note_the_choice_of_sender_stays(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-posting-as");
    let file = Named::new("posting-as");
    let (app, mut vcx) = open_demo(cx, "ready-channels-admin", 900.);
    let vcx = &mut vcx;
    app.act(vcx, |app, _| {
        let session = app.clients.main_demo_mut().expect("a session");
        let channel = MessageSender::Chat { chat_id: CHANNEL };
        let chosen = &mut session.chats_state.chat_message_sender;
        chosen.insert(CHANNEL, channel);
    });
    for base in BASES {
        for (word, note) in [("shown", true), ("hidden", false)] {
            file.write(&format!("base: {base}; channel_bar.posting_as: {word};"));
            follow(&app, vcx, &file);
            assert_eq!(found(vcx, "channel-leave").is_some(), note, "{base} {word}");
            assert!(found(vcx, "composer-send-as").is_some(), "{base} {word}");
        }
    }
}

#[gpui_kit::test]
fn a_star_without_stars_can_stand_alone(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-star");
    let file = Named::new("star");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    for (id, stars) in [(4101, 0), (4102, 7)] {
        let post = format!(
            r#"{{"@type":"messageText","text":{{"@type":"formattedText","text":"A post","entities":[]}}}},"interaction_info":{{"@type":"messageInteractionInfo","view_count":0,"forward_count":0,"reactions":{{"@type":"messageReactions","reactions":[{{"@type":"messageReaction","type":{{"@type":"reactionTypePaid"}},"total_count":{stars},"is_chosen":false,"recent_sender_ids":[]}}],"are_tags":false,"can_get_added_reactions":false}}}}"#
        );
        send(&app, vcx, id, false, &post);
    }
    let mut widths = |body: String| {
        file.write(&body);
        follow(&app, vcx, &file);
        to_the_end(&app, vcx);
        [4101, 4102].map(|id| {
            let chip = named(vcx, format!("paid-reaction-chip-{id}"));
            chip.expect("a star").size.width
        })
    };
    for base in BASES {
        let [none, seven] = widths(format!("base: {base};"));
        let [alone, still] = widths(format!("base: {base}; reaction.star.zero: hidden;"));
        assert!(alone < none, "{base}");
        assert_eq!(still, seven, "a count stays: {base}");
    }
}

#[gpui_kit::test]
fn a_low_title_bar_holds_its_buttons(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-low-bar");
    let file = Named::new("low-bar");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    for base in BASES {
        for density in DENSITIES {
            for width in [1100., 380.] {
                set(&app, vcx, density, 14);
                file.write(&format!(
                    "base: {base}; title_bar.height: 24; title_bar.buttons: fit;"
                ));
                follow(&app, vcx, &file);
                wide(vcx, width);
                let what = format!("{base} {density:?} {width}");
                let bar = bounds(vcx, "title-bar");
                assert_eq!(bar.size.height, px(24.), "{what}");
                let button = bounds(vcx, "search");
                assert!(button.top() >= bar.top(), "{what} {button:?}");
                assert!(button.bottom() <= bar.bottom(), "{what} {button:?}");
                // Nothing smaller than Quill's smallest button to hit.
                assert!(button.size.height >= px(20.), "{what} {button:?}");
                assert_eq!(button.size.width, button.size.height, "{what}");
            }
        }
    }
}

#[gpui_kit::test]
fn a_pill_has_the_file_s_text_and_paddings(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-pills");
    let file = Named::new("pills");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    let notice = r#"{"@type":"messageScreenshotTaken"}"#;
    send(&app, vcx, 4201, false, notice);
    let mut height = |body: String| {
        file.write(&body);
        follow(&app, vcx, &file);
        to_the_end(&app, vcx);
        let row = named(vcx, "service-row-4201".into()).expect("the notice");
        f32::from(row.size.height)
    };
    for base in BASES {
        let usual = height(format!("base: {base};"));
        let named = height(format!(
            "base: {base}; service.text.size: 12; service.padding: 2 12 2 12;"
        ));
        assert_eq!(usual, named, "{base}");
        let padded = height(format!("base: {base}; service.padding: 3 12 4 12;"));
        assert!((padded - usual - 3.).abs() < 0.6, "{base} {padded} {usual}");
        let larger = height(format!("base: {base}; service.text.size: 16;"));
        assert!(larger > usual + 3., "{base} {larger} {usual}");
    }
}

#[gpui_kit::test]
fn a_band_over_the_date_reaches_both_edges(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-band");
    let file = Named::new("band");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    for base in BASES {
        for (word, high) in [("line", 1.), ("band", 6.)] {
            for side in [0., 4.] {
                file.write(&format!(
                    "base: {base}; menu.side_padding: {side}; menu.date.divider: {word};
                    menu.icon.color: muted; menu.delete.color: text;"
                ));
                follow(&app, vcx, &file);
                vcx.update(|window, cx| {
                    app.act(cx, |app, cx| {
                        let menu = MessageMenuState {
                            chat_id: ChatId(11),
                            message_id: MessageId(101),
                            position: point(px(500.), px(200.)),
                        };
                        app.open_message_menu(menu, window, cx);
                    });
                });
                frames(vcx);
                let order = u64::from(quill::message_menu::order::AUDIENCE - 1);
                let divider = bounds(vcx, ("menu-divider", order));
                let row = bounds(vcx, "menu-delete");
                let what = format!("{base} {word} {side}");
                assert_eq!(divider.size.height, px(high), "{what}");
                match word {
                    "band" => {
                        assert_eq!(divider.left(), row.left() - px(side), "{what}");
                        assert_eq!(divider.right(), row.right() + px(side), "{what}");
                    }
                    _ => assert!(divider.left() > row.left(), "{what}"),
                }
                app.act(vcx, |app, cx| {
                    app.close_message_menu();
                    cx.notify();
                });
                frames(vcx);
            }
        }
    }
}

#[gpui_kit::test]
fn an_arrow_says_that_the_last_message_was_forwarded(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-style-prefs-arrow");
    let file = Named::new("arrow");
    let (app, mut vcx) = open(cx, 900.);
    let vcx = &mut vcx;
    update(
        &app,
        vcx,
        r#"{"@type":"updateChatLastMessage","chat_id":12,"last_message":{"id":5,"chat_id":12,"is_outgoing":false,"date":1790700000,"forward_info":{"@type":"messageForwardInfo","origin":{"@type":"messageOriginHiddenUser","sender_name":"Eve"},"date":1},"content":{"@type":"messageText","text":{"@type":"formattedText","text":"Look","entities":[]}}},"positions":[{"@type":"chatPosition","list":{"@type":"chatListMain"},"order":"5000","is_pinned":false,"source":null}]}"#,
    );
    for base in BASES {
        for density in DENSITIES {
            set(&app, vcx, density, 14);
            for (word, shown) in [("hidden", false), ("shown", true)] {
                file.write(&format!("base: {base}; chat_row.forward.arrow: {word};"));
                follow(&app, vcx, &file);
                let arrow = named(vcx, "row-forward-12".into());
                assert_eq!(arrow.is_some(), shown, "{base} {density:?}");
                let row = bounds(vcx, chat_row(12));
                assert!(arrow.is_none_or(|arrow| row.contains(&arrow.center())));
                assert_eq!(named(vcx, "row-forward-11".into()), None);
            }
        }
    }
}

/// An outlined icon has a path the hook for filled ones leaves alone.
#[test]
fn an_outlined_icon_is_there_under_its_other_path() {
    let load = |path: &str| QuillAssets.load(path).expect("read").expect("there");
    for icon in ["users.svg", "megaphone.svg", "bot.svg", "bell-off.svg"] {
        let path = format!("{}{icon}", crate::quill_assets::OUTLINED);
        assert_eq!(load(&path), load(&format!("icons/{icon}")));
        assert_eq!(quill::filled_icons::path_for(&path), None);
    }
}
