//! The reaction button and the corner buttons beside every kind of message,
//! in the drawn window: never on the bubble, its time or each other
//! (docs/decisions/reaction-hover-button.md).

use super::super::clear_of_scrollbar;
use super::*;
use quill::corner_buttons::{GAP, SIZE};

const FILE: &str = r#"{"@type":"file","id":90,"size":10,"expected_size":10,"local":{"@type":"localFile","path":"","can_be_downloaded":true,"can_be_deleted":false,"is_downloading_active":false,"is_downloading_completed":false,"download_offset":0,"downloaded_prefix_size":0,"downloaded_size":0},"remote":{"@type":"remoteFile","id":"r90","unique_id":"u90","is_uploading_active":false,"is_uploading_completed":true,"uploaded_size":10}}"#;
const NO_CAPTION: &str = r#"{"@type":"formattedText","text":"","entities":[]}"#;
/// The button's width, its gap from the bubble and the edge it keeps clear:
/// what a gutter holds beside the corner buttons.
const NEEDS: f32 = 4. + 36. + GAP + SIZE + 2.;

fn contents() -> Vec<(&'static str, String)> {
    let text = |text: &str| {
        format!(
            r#"{{"@type":"messageText","text":{{"@type":"formattedText","text":"{text}","entities":[]}}}}"#
        )
    };
    vec![
        ("short", text("ok")),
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
        (
            "photo",
            format!(
                r#"{{"@type":"messagePhoto","photo":{{"@type":"photo","has_stickers":false,"sizes":[{{"@type":"photoSize","type":"m","photo":{FILE},"width":320,"height":200,"progressive_sizes":[]}}]}},"caption":{NO_CAPTION},"has_spoiler":false,"is_secret":false}}"#
            ),
        ),
        (
            "video",
            format!(
                r#"{{"@type":"messageVideo","video":{{"@type":"video","duration":7,"width":240,"height":160,"file_name":"clip.mp4","mime_type":"video/mp4","has_stickers":false,"supports_streaming":true,"minithumbnail":null,"thumbnail":null,"video":{FILE}}},"alternative_videos":[],"storyboards":[],"cover":null,"start_timestamp":0,"caption":{NO_CAPTION},"show_caption_above_media":false,"has_spoiler":false,"is_secret":false}}"#
            ),
        ),
    ]
}

fn send_all(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Vec<(i64, String)> {
    let mut sent = Vec::new();
    app.update(vcx, |app, cx| {
        let mut id = 5_000;
        for (kind, content) in contents() {
            for ours in [false, true] {
                id += 1;
                apply(
                    app,
                    &format!(
                        r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":11,"is_outgoing":{ours},"date":1790700000,"content":{content}}}}}"#
                    ),
                );
                sent.push((id, format!("{kind}, ours {ours}")));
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
        }
        cx.notify();
    });
    frames(vcx);
    sent
}

/// Every message in one look. How many had the reaction button, and how many
/// had no gutter for it.
fn check_messages(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    sent: &[(i64, String)],
    look: &str,
) -> (usize, usize) {
    let (mut shown, mut hidden, mut seen) = (0, 0, 0);
    for (id, at) in rows(app, vcx) {
        let Some((_, kind)) = sent.iter().find(|(sent, _)| *sent == id) else {
            continue;
        };
        seen += 1;
        point_at(vcx, at);
        let here = format!("{look}: {kind}");
        let bubble = vcx.update(|_, _| {
            crate::ui::vanish::painted_now(ChatMessage::new(A, MessageId(id)))
                .and_then(|painted| painted.1)
        });
        let bubble = bubble.expect("a bubble");
        let safe = vcx.update(|_, cx| {
            let view = app.read(cx).history.viewport.get().expect("a history");
            clear_of_scrollbar(view.readable, view.full, cx)
        });
        let corners = buttons(vcx, id);
        for button in &corners {
            assert!(
                !button.intersects(&bubble),
                "{here}: {button:?} on {bubble:?}"
            );
        }
        let gutter = f32::from((safe.right() - bubble.right()).max(bubble.left() - safe.left()));
        let Some(collapsed) = vcx.debug_bounds("hover-reaction") else {
            assert!(gutter < NEEDS, "{here}: no button with {gutter} free");
            hidden += 1;
            continue;
        };
        shown += 1;
        let check = |vcx: &mut VisualTestContext, reaction: Bounds<Pixels>| {
            assert!(
                !reaction.intersects(&bubble),
                "{here}: {reaction:?} on {bubble:?}"
            );
            assert!(
                reaction.right() <= safe.right() && reaction.left() >= safe.left(),
                "{here}: {reaction:?} out of {safe:?}"
            );
            for button in &corners {
                assert!(
                    !reaction.intersects(button),
                    "{here}: {reaction:?} {button:?}"
                );
            }
            for time in ["message-footer-time", "media-time"] {
                if let Some(time) = vcx.debug_bounds(time) {
                    let beside = time.right() <= bubble.left() || time.left() >= bubble.right();
                    let own = !beside && time.intersects(&bubble);
                    assert!(!own || !reaction.intersects(&time), "{here}: on {time:?}");
                }
            }
        };
        check(vcx, collapsed);
        // Open its column.
        point_at(vcx, collapsed.center());
        for ms in [25, 300] {
            vcx.executor().advance_clock(Duration::from_millis(ms));
            frames(vcx);
        }
        let open = vcx.debug_bounds("hover-reaction").expect("still there");
        assert!(open.size.height > collapsed.size.height, "{here}: {open:?}");
        check(vcx, open);
        // Off the message, so the next one starts closed.
        point_at(vcx, point(px(2.), px(2.)));
    }
    assert_eq!(seen, sent.len(), "{look}: every message was checked");
    (shown, hidden)
}

fn check_placement(
    cx: &mut TestAppContext,
    layout: LayoutStyle,
    width: f32,
    folders: FolderTabsView,
) {
    let _prefs = own_appearance_prefs(&format!("quill-placement-{layout:?}-{width}"));
    let (app, mut vcx) = open_sized(cx, width, 5_000.);
    let vcx = &mut vcx;
    select(&app, vcx, A);
    let sent = send_all(&app, vcx);
    let mut shown = 0;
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
            shown += check_messages(&app, vcx, &sent, &look).0;
        }
    }
    assert!(shown > sent.len(), "the button shows beside most: {shown}");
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
