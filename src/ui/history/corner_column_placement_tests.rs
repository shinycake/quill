//! The reaction button and the corner buttons beside every kind of message,
//! in the drawn window: the button on the bubble's lower corner and never on
//! its time, its reactions or the other buttons
//! (docs/decisions/reaction-hover-button.md).

use super::super::clear_of_scrollbar;
use super::*;

const FILE: &str = r#"{"@type":"file","id":90,"size":10,"expected_size":10,"local":{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0},"remote":{"@type":"remoteFile","id":"r90","unique_id":"u90","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":10}}"#;
fn contents() -> Vec<(&'static str, String)> {
    let text = |text: &str| {
        format!(
            r#"{{"@type":"messageText","text":{{"@type":"formattedText","text":"{text}","entities":[]}}}}"#
        )
    };
    vec![
        ("short", text("ok")),
        (
            "photo with caption",
            photo("A caption long enough to wrap onto a second line under the picture, as they do"),
        ),
        ("video with caption", video("A caption under the clip")),
        ("long", text(LONG)),
        ("big emoji", text("👍")),
        (
            "sticker",
            format!(
                r#"{{"@type":"messageSticker","sticker":{{"@type":"sticker","id":"1","set_id":"0","width":512,"height":512,"emoji":"👍","format":{{"@type":"stickerFormatWebp"}},"full_type":{{"@type":"stickerFullTypeRegular","premium_animation":null}},"thumbnail":null,"sticker":{FILE}}},"is_premium":false}}"#
            ),
        ),
        (
            "round video",
            format!(
                r#"{{"@type":"messageVideoNote","video_note":{{"@type":"videoNote","duration":8,"waveform":"","length":240,"minithumbnail":null,"thumbnail":null,"speech_recognition_result":null,"video":{FILE}}},"is_viewed":true,"is_secret":false}}"#
            ),
        ),
        (
            "dice",
            r#"{"@type":"messageDice","initial_state":null,"final_state":null,"emoji":"🎲","value":3,"success_animation_frame_number":0}"#
                .to_string(),
        ),
        ("photo", photo("")),
        ("video", video("")),
    ]
}

fn caption(text: &str) -> String {
    format!(r#"{{"@type":"formattedText","text":"{text}","entities":[]}}"#)
}

fn photo(under: &str) -> String {
    let under = caption(under);
    format!(
        r#"{{"@type":"messagePhoto","photo":{{"@type":"photo","has_stickers":false,"sizes":[{{"@type":"photoSize","type":"m","photo":{FILE},"width":320,"height":200,"progressive_sizes":[]}}]}},"caption":{under},"has_spoiler":false,"is_secret":false}}"#
    )
}

fn video(under: &str) -> String {
    let under = caption(under);
    format!(
        r#"{{"@type":"messageVideo","video":{{"@type":"video","duration":7,"width":240,"height":160,"file_name":"clip.mp4","mime_type":"video/mp4","has_stickers":false,"supports_streaming":true,"minithumbnail":null,"thumbnail":null,"video":{FILE}}},"alternative_videos":[],"storyboards":[],"cover":null,"start_timestamp":0,"caption":{under},"show_caption_above_media":false,"has_spoiler":false,"is_secret":false}}"#
    )
}

/// One message to check: its row, the id its bubble is painted under.
struct Sent {
    row: i64,
    bubble: i64,
    kind: String,
}

/// Send one of `contents()`, or the album of two pictures, newest at the
/// bottom: the time found by name is then its own.
fn send(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    id: i64,
    (kind, content): (&str, Option<&str>),
    ours: bool,
) -> Sent {
    let album = content.is_none();
    let parts = match content {
        Some(content) => vec![content.to_string()],
        None => vec![photo(""), photo("An album with a caption")],
    };
    app.update(vcx, |app, cx| {
        for (ix, content) in parts.iter().enumerate() {
            let id = id + ix as i64;
            let group = if album {
                format!(r#""media_album_id":"{}","#, 70_000 + id - ix as i64)
            } else {
                String::new()
            };
            // Views, "edited" and a reaction make the widest time line.
            let extra = if kind == "edited, seen, reacted" {
                r#""edit_date":1790700100,"interaction_info":{"@type":"messageInteractionInfo","view_count":1,"forward_count":0,"reply_info":null,"reactions":{"@type":"messageReactions","reactions":[{"@type":"messageReaction","type":{"@type":"reactionTypeEmoji","emoji":"👍"},"total_count":2,"is_chosen":false,"used_sender_id":null,"recent_sender_ids":[]}],"are_tags":false,"paid_reactors":[],"can_get_added_reactions":false}},"#
            } else {
                ""
            };
            apply(
                app,
                &format!(
                    r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":11,"is_outgoing":{ours},"date":1790700000,{group}{extra}"content":{content}}}}}"#
                ),
            );
            // Several reactions, so the button has a column to open.
            if let Some(session) = app.demo_session.as_mut() {
                session.stickers.default_reaction =
                    Some(quill::state::ReactionChoice::Emoji("👍".into()));
                crate::ui::demos::reaction_fixtures::seed_reaction_options(
                    session,
                    A,
                    MessageId(id),
                );
            }
        }
        cx.notify();
    });
    frames(vcx);
    Sent {
        row: id,
        bubble: if album { 70_000 + id } else { id },
        kind: format!("{kind}, ours {ours}"),
    }
}

/// Whether the round-ended `button` comes over `other`.
fn over(button: Bounds<Pixels>, other: Bounds<Pixels>) -> bool {
    let radius = button.size.width.min(button.size.height) / 2.;
    let core = button.dilate(-radius);
    let x = f32::from((other.left() - core.right()).max(core.left() - other.right())).max(0.);
    let y = f32::from((other.top() - core.bottom()).max(core.top() - other.bottom())).max(0.);
    x.hypot(y) < f32::from(radius)
}

/// The full 36x32 button around the smaller one a distant pointer sees.
fn full(drawn: Bounds<Pixels>) -> Bounds<Pixels> {
    let center = drawn.center();
    Bounds::new(
        point(center.x - px(18.), center.y - px(16.)),
        size(px(36.), px(32.)),
    )
}

/// What one message did to the button.
#[derive(Default)]
struct Tally {
    shown: usize,
    hidden: Vec<String>,
    /// Kind, side and how far the button moved from the old place.
    moved: Vec<String>,
    /// The open column over the time or a reaction chip.
    column: Vec<String>,
    /// The old geometry would have covered the time.
    old_covered: Vec<String>,
}

fn check_message(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    sent: &Sent,
    look: &str,
    tally: &mut Tally,
) {
    let here = format!("{look}: {}", sent.kind);
    let (_, at) = rows(app, vcx)
        .into_iter()
        .find(|(id, _)| *id == sent.row)
        .unwrap_or_else(|| panic!("{here}: not in sight"));
    point_at(vcx, at);
    let bubble = vcx.update(|_, _| {
        crate::ui::vanish::painted_now(ChatMessage::new(A, MessageId(sent.bubble)))
            .and_then(|painted| painted.1)
    });
    let bubble = bubble.unwrap_or_else(|| panic!("{here}: no bubble"));
    let safe = vcx.update(|_, cx| {
        let view = app.read(cx).history.viewport.get().expect("a history");
        clear_of_scrollbar(view.readable, view.full, cx)
    });
    // Its own time: the newest drawn under each name, on or by its bubble.
    let times: Vec<Bounds<Pixels>> = [
        "message-footer-time",
        "message-footer-time-inked",
        "media-time",
    ]
    .into_iter()
    .filter_map(|name| vcx.debug_bounds(name))
    .filter(|time| time.bottom() > bubble.top() && time.top() < bubble.bottom() + px(30.))
    .collect();
    assert!(!times.is_empty(), "{here}: no time drawn by {bubble:?}");
    let chips = vcx.debug_bounds(format!("reaction-chip-{}-0", sent.row).leak());
    let informative: Vec<Bounds<Pixels>> = times.iter().copied().chain(chips).collect();
    let corners = buttons(vcx, sent.row);
    // Where it stood before it first moved (832785ff5^).
    let ours = sent.kind.ends_with("true");
    let right =
        quill::chat_wide::has_right_layout(ours, vcx.update(|_, cx| app.read(cx).chat_wide()));
    let center = point(
        if right {
            bubble.left() - px(7.)
        } else {
            bubble.right() + px(7.)
        }
        .min(safe.right() - px(22.))
        .max(safe.left() + px(22.)),
        bubble.bottom() - px(9.),
    );
    let old = full(Bounds::new(center, size(px(0.), px(0.))));
    if times.iter().any(|time| over(old, *time)) {
        tally.old_covered.push(here.clone());
    }
    let Some(drawn) = vcx.debug_bounds("hover-reaction") else {
        let noted = vcx.update(|window, _| {
            crate::ui::keep_clear::within(old, window.window_handle().window_id())
        });
        assert!(
            noted.iter().any(|b| over(old, *b)),
            "{here}: no button, nothing there"
        );
        tally.hidden.push(here.clone());
        return;
    };
    tally.shown += 1;
    let base = full(drawn);
    let check = |reaction: Bounds<Pixels>| {
        assert!(
            reaction.right() <= safe.right() && reaction.left() >= safe.left(),
            "{here}: {reaction:?} out of {safe:?}"
        );
        for button in &corners {
            assert!(
                !over(reaction, *button),
                "{here}: {reaction:?} on {button:?}"
            );
        }
    };
    check(base);
    for other in &informative {
        assert!(!over(base, *other), "{here}: {base:?} on {other:?}");
    }
    let (dx, dy) = (
        f32::from(base.center().x - center.x),
        f32::from(base.center().y - center.y),
    );
    if dx.abs() > 0.6 || dy.abs() > 0.6 {
        let noted = vcx.update(|window, _| {
            crate::ui::keep_clear::within(old, window.window_handle().window_id())
        });
        assert!(
            noted.iter().any(|b| over(old, *b)),
            "{here}: moved by {dx}, {dy} off nothing"
        );
        tally.moved.push(format!("{here}: {dx:.0}, {dy:.0}"));
    }
    // Open its column.
    point_at(vcx, drawn.center());
    for ms in [25, 300] {
        vcx.executor().advance_clock(Duration::from_millis(ms));
        frames(vcx);
    }
    let open = vcx.debug_bounds("hover-reaction").expect("still there");
    assert!(open.size.height > drawn.size.height, "{here}: {open:?}");
    check(open);
    if informative.iter().any(|other| over(open, *other)) {
        tally.column.push(here.clone());
    }
    // Off the message, so the next one starts closed.
    point_at(vcx, point(px(2.), px(2.)));
}

fn check_placement(
    cx: &mut TestAppContext,
    layout: LayoutStyle,
    width: f32,
    folders: FolderTabsView,
) {
    let _prefs = own_appearance_prefs(&format!("quill-placement-{layout:?}-{width}"));
    let (app, mut vcx) = open_sized(cx, width, 1600.);
    let vcx = &mut vcx;
    select(&app, vcx, A);
    let mut kinds: Vec<(&str, Option<String>)> =
        contents().into_iter().map(|(k, c)| (k, Some(c))).collect();
    kinds.push(("edited, seen, reacted", Some(contents().remove(0).1)));
    kinds.push(("album with caption", None));
    let mut tally = Tally::default();
    let mut id = 5_000;
    for (density, material, theme) in [
        (Density::Standard, Material::Solid, ThemeChoice::Light),
        (Density::Compact, Material::Glass, ThemeChoice::Dark),
    ] {
        for bubbles in [true, false] {
            set(&app, vcx, |prefs| {
                prefs.layout = layout;
                prefs.density = density;
                prefs.material = material;
                prefs.theme = theme;
                prefs.folder_tabs_view = folders;
                prefs.bubbles = bubbles;
            });
            let look = format!(
                "{width}, {layout:?}, {density:?}, {material:?}, {theme:?}, bubbles {bubbles}"
            );
            for (kind, content) in &kinds {
                for ours in [false, true] {
                    id += 10;
                    let sent = send(&app, vcx, id, (kind, content.as_deref()), ours);
                    check_message(&app, vcx, &sent, &look, &mut tally);
                }
            }
        }
    }
    eprintln!(
        "shown {} hidden:\n{}\nmoved:\n{}\ncolumn over:\n{}\nold covered the time:\n{}",
        tally.shown,
        tally.hidden.join("\n"),
        tally.moved.join("\n"),
        tally.column.join("\n"),
        tally.old_covered.join("\n"),
    );
    assert!(
        tally.column.is_empty(),
        "the open column covers: {:?}",
        tally.column
    );
    assert!(
        tally.shown > 4 * tally.hidden.len(),
        "the button shows beside most"
    );
    assert!(
        tally
            .old_covered
            .iter()
            .any(|line| line.ends_with("sticker, ours false")),
        "the old place covered the time of an incoming sticker"
    );
}

#[gpui_kit::test]
fn nothing_covers_a_message_in_a_narrow_chat(cx: &mut TestAppContext) {
    check_placement(cx, LayoutStyle::Classic, 380., FolderTabsView::Top);
}

#[gpui_kit::test]
fn nothing_covers_a_message_in_a_medium_window(cx: &mut TestAppContext) {
    check_placement(cx, LayoutStyle::Floating, 760., FolderTabsView::Left);
}

#[gpui_kit::test]
fn nothing_covers_a_message_in_a_wide_window(cx: &mut TestAppContext) {
    check_placement(cx, LayoutStyle::Classic, 1500., FolderTabsView::Left);
}
