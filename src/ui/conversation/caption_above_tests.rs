//! A caption above its picture (`show_caption_above_media`) keeps the inset
//! a caption below has: off the bubble's edges and off the picture. Measured
//! in the drawn window for everything that carries the flag, in every look.
use super::*;
use crate::ui::appearance::own_appearance_prefs;
use gpui_kit::component::ThemeMode;
use gpui_kit::{Bounds, ElementId, Pixels};
use quill::density::Density;
use quill::glass::Material;
use quill::layout_style::LayoutStyle;

const ALBUM: u64 = 77;
/// The line around a bubble.
const LINE: f32 = 1.;

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Above,
    Below,
    /// No caption at all.
    Bare,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Photo,
    Video,
    Animation,
    Widget,
    /// Paid media once bought: one picture is an ordinary photo or video.
    PaidPhoto,
    PaidVideo,
}

const KINDS: [Kind; 6] = [
    Kind::Photo,
    Kind::Video,
    Kind::Animation,
    Kind::Widget,
    Kind::PaidPhoto,
    Kind::PaidVideo,
];

fn file(id: u64) -> String {
    crate::ui::demo::demo_file_json(5000 + id as i32, "", false)
}

fn photo(id: u64) -> String {
    let file = file(id);
    format!(
        r#"{{"@type":"photo","has_stickers":false,"minithumbnail":null,"sizes":[{{"@type":"photoSize","type":"m","photo":{file},"width":240,"height":120,"progressive_sizes":[]}}]}}"#
    )
}

fn video(id: u64) -> String {
    let file = file(id);
    format!(
        r#"{{"@type":"video","duration":3,"width":240,"height":120,"file_name":"v.mp4","mime_type":"video/mp4","has_stickers":false,"supports_streaming":true,"minithumbnail":null,"thumbnail":null,"video":{file}}}"#
    )
}

fn caption(text: &str, place: Place) -> String {
    let text = if place == Place::Bare { "" } else { text };
    let above = place == Place::Above;
    format!(
        r#""caption":{{"@type":"formattedText","text":"{text}","entities":[]}},"show_caption_above_media":{above}"#
    )
}

fn content(kind: Kind, id: u64, text: &str, place: Place) -> String {
    let caption = caption(text, place);
    let flags = r#""has_spoiler":false,"is_secret":false"#;
    match kind {
        Kind::Photo => format!(
            r#"{{"@type":"messagePhoto","photo":{},{caption},{flags}}}"#,
            photo(id)
        ),
        Kind::Video => format!(
            r#"{{"@type":"messageVideo","video":{},"alternative_videos":[],"storyboards":[],"cover":null,"start_timestamp":0,{caption},{flags}}}"#,
            video(id)
        ),
        Kind::Animation => format!(
            r#"{{"@type":"messageAnimation","animation":{{"@type":"animation","duration":1,"width":240,"height":120,"file_name":"a.mp4","mime_type":"video/mp4","has_stickers":false,"minithumbnail":null,"thumbnail":null,"animation":{}}},{caption},{flags}}}"#,
            file(id)
        ),
        Kind::Widget => format!(
            r#"{{"@type":"messageWidget","width":240,"height":100,"html":"<p>hi</p>","public_data":"","chat_data":"",{caption}}}"#
        ),
        Kind::PaidPhoto => paid(&[bought_photo(id)], text, place),
        Kind::PaidVideo => paid(
            &[format!(
                r#"{{"@type":"paidMediaVideo","video":{},"cover":null,"start_timestamp":0}}"#,
                video(id)
            )],
            text,
            place,
        ),
    }
}

fn bought_photo(id: u64) -> String {
    format!(
        r#"{{"@type":"paidMediaPhoto","photo":{},"video":null}}"#,
        photo(id)
    )
}

fn paid(media: &[String], text: &str, place: Place) -> String {
    format!(
        r#"{{"@type":"messagePaidMedia","star_count":5,"media":[{}],{}}}"#,
        media.join(","),
        caption(text, place)
    )
}

/// Who sent it: the user of this id, or this account.
type From = Option<u64>;

fn message(id: u64, from: From, content: &str, more: &str) -> String {
    let outgoing = from.is_none();
    let sender = from.map_or(String::new(), |user| {
        format!(r#""sender_id":{{"@type":"messageSenderUser","user_id":{user}}},"#)
    });
    format!(
        r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":31,{sender}"is_outgoing":{outgoing},"date":1790631900,"content":{content}{more}}}}}"#
    )
}

fn show(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, updates: &[String]) {
    open_group(app, vcx);
    let updates: Vec<&str> = updates.iter().map(String::as_str).collect();
    apply(app, vcx, &updates);
    resize(app, vcx, 1100.);
}

/// A window of this width, tall enough for every row.
fn resize(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, width: f32) {
    vcx.simulate_resize(size(px(width), px(9000.)));
    frames(vcx);
    app.update(vcx, |app, cx| app.jump_to_latest_messages(cx));
    frames(vcx);
}

fn part(vcx: &mut VisualTestContext, row: u64, id: impl Into<ElementId>) -> Bounds<Pixels> {
    try_part(vcx, row, id).expect("the part is drawn")
}

fn try_part(
    vcx: &mut VisualTestContext,
    row: u64,
    id: impl Into<ElementId>,
) -> Option<Bounds<Pixels>> {
    let id = id.into();
    vcx.update(|window, _| {
        let row = window.within(("row", row));
        row.try_find(id).map(|part| part.bounds())
    })
}

/// The box of the caption of message `id`.
fn caption_of(vcx: &mut VisualTestContext, row: u64, id: u64) -> Option<Bounds<Pixels>> {
    try_part(vcx, row, ("msg-rich-text", id * 2 + 1))
}

/// The inside of the bubble of `row`: its line left out.
fn inside(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, row: u64) -> (Pixels, Pixels) {
    let around = vcx.update(|window, _| window.find(("row", row)).bounds());
    let padding = app.update(vcx, |app, cx| app.bubble_look(cx).sizes.row_padding);
    let edge = px(padding + LINE);
    (around.top() + edge, around.bottom() - edge)
}

/// What a caption keeps from the bubble's sides and from what is above and
/// below it: left, right, top, bottom.
fn insets(caption: Bounds<Pixels>, media: Bounds<Pixels>, top: Pixels, bottom: Pixels) -> [f32; 4] {
    [
        caption.left() - media.left(),
        media.right() - caption.right(),
        caption.top() - top,
        bottom - caption.bottom(),
    ]
    .map(f32::from)
}

/// The insets of the caption above the picture of a single message: from
/// the sender's name where the bubble has one.
fn above(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, id: u64, named: bool) -> [f32; 4] {
    let media = part(vcx, id, ("bubble-extra", id));
    let caption = caption_of(vcx, id, id).expect("a caption");
    let name = try_part(vcx, id, "sender");
    assert_eq!(name.is_some(), named, "{id}: the sender's name");
    let top = name.map_or_else(|| inside(app, vcx, id).0, |name| name.bottom());
    insets(caption, media, top, media.top())
}

/// One look of the app; the window's width goes with it.
fn wear(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    (layout, material, density, mode): (LayoutStyle, Material, Density, ThemeMode),
) {
    vcx.update(|window, cx| {
        crate::ui::chat_theme::set_theme_mode(mode, Some(window), cx);
        app.update(cx, |app, cx| {
            app.set_appearance(cx, |appearance| {
                appearance.layout = layout;
                appearance.material = material;
                appearance.density = density;
            });
        });
    });
    frames(vcx);
}

/// Runs `check` in every look: both layouts, with and without glass, both
/// densities, both themes, in a wide window and in one of a single column.
fn in_every_look(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    mut check: impl FnMut(&mut VisualTestContext, &str),
) {
    for width in [1100., 460.] {
        resize(app, vcx, width);
        let one_column = width < 600.;
        let drawn = app.update(vcx, |app, _| app.slices.window.width.get());
        assert_eq!(drawn, px(width), "one column: {one_column}");
        for layout in [LayoutStyle::Classic, LayoutStyle::Floating] {
            for material in [Material::Solid, Material::Glass] {
                for density in [Density::Standard, Density::Compact] {
                    for mode in [ThemeMode::Light, ThemeMode::Dark] {
                        wear(app, vcx, (layout, material, density, mode));
                        let look = format!("{width} {layout:?} {material:?} {density:?} {mode:?}");
                        check(vcx, &look);
                    }
                }
            }
        }
    }
}

#[gpui_kit::test]
fn a_caption_above_keeps_off_the_bubble_and_the_picture_in_every_look(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-caption-above-single");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let mut updates = Vec::new();
    let mut rows = Vec::new();
    for (nth, kind) in (0..).zip(KINDS) {
        let user = 21 + nth % 2;
        // The first message of a run names its sender, the second does not.
        for (from, named) in [(Some(user), true), (Some(user), false), (None, false)] {
            let id = 300 + rows.len() as u64;
            let content = content(kind, id, "Over the picture", Place::Above);
            updates.push(message(id, from, &content, ""));
            rows.push((id, kind, named));
        }
    }
    show(&app, vcx, &updates);
    in_every_look(&app, vcx, |vcx, look| {
        for &(id, kind, named) in &rows {
            let found = above(&app, vcx, id, named);
            assert_eq!(found, [8., 8., 4., 4.], "{look}: {kind:?} named {named}");
        }
    });
}

#[gpui_kit::test]
fn a_caption_below_and_a_bare_picture_stay_as_they_were(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-caption-below-single");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let mut updates = Vec::new();
    let mut rows = Vec::new();
    for kind in KINDS {
        for from in [Some(21), None] {
            for place in [Place::Below, Place::Bare] {
                let id = 300 + rows.len() as u64;
                let content = content(kind, id, "Under the picture", place);
                updates.push(message(id, from, &content, ""));
                rows.push((id, kind, place));
            }
        }
    }
    show(&app, vcx, &updates);
    in_every_look(&app, vcx, |vcx, look| {
        for &(id, kind, place) in &rows {
            let extra = part(vcx, id, ("bubble-extra", id));
            let caption = caption_of(vcx, id, id);
            let Some(caption) = caption else {
                assert!(place == Place::Bare, "{look}: {kind:?} has its caption");
                continue;
            };
            assert!(place == Place::Below, "{look}: {kind:?} has no caption");
            let [left, right, over, under] = insets(caption, extra, extra.top(), extra.bottom());
            assert_eq!([left, right, under], [8., 8., 4.], "{look}: {kind:?}");
            assert!(over > 100., "{look}: {kind:?} is over its caption: {over}");
        }
    });
}

/// The album's two photos, the second with the caption.
fn album(
    ids: [u64; 2],
    album: u64,
    from: From,
    text: &str,
    place: Place,
    more: &str,
) -> [String; 2] {
    let more = format!(r#","media_album_id":"{album}"{more}"#);
    let [first, second] = ids;
    [
        message(
            first,
            from,
            &content(Kind::Photo, first, "", Place::Bare),
            &more,
        ),
        message(
            second,
            from,
            &content(Kind::Video, second, text, place),
            &more,
        ),
    ]
}

fn mosaic(vcx: &mut VisualTestContext, album: u64) -> Bounds<Pixels> {
    let id: &'static str = format!("album-mosaic-{album}").leak();
    vcx.debug_bounds(id).expect("the album's pictures")
}

#[gpui_kit::test]
fn an_album_has_its_caption_above_with_the_same_insets(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-caption-above-album");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let mut updates = Vec::new();
    let mut rows = Vec::new();
    for place in [Place::Above, Place::Below] {
        for (from, named) in [(Some(21), true), (Some(21), false), (None, false)] {
            let nth = rows.len() as u64;
            let (first, group) = (300 + 2 * nth, ALBUM + nth);
            updates.extend(album([first, first + 1], group, from, "Two", place, ""));
            rows.push((group, first + 1, place, named));
        }
    }
    show(&app, vcx, &updates);
    in_every_look(&app, vcx, |vcx, look| {
        for &(row, id, place, named) in &rows {
            let pictures = mosaic(vcx, row);
            let caption = caption_of(vcx, row, id).expect("a caption");
            let (top, bottom) = inside(&app, vcx, row);
            if place == Place::Below {
                let found = insets(caption, pictures, pictures.bottom(), bottom);
                assert_eq!(found[..3], [8., 8., 8.], "{look}: below");
                continue;
            }
            let name = try_part(vcx, row, "sender");
            assert_eq!(name.is_some(), named, "{look}: the sender's name");
            let top = name.map_or(top, |name| name.bottom());
            let found = insets(caption, pictures, top, pictures.top());
            assert_eq!(found, [8., 8., 4., 4.], "{look}: named {named}");
            // The pictures end the bubble, with the time on them.
            assert_eq!(pictures.bottom(), bottom, "{look}: named {named}");
        }
    });
}

/// The time under an album's caption is as far from the right edge as the
/// time of a single photo with a caption, on both sides of the chat.
#[gpui_kit::test]
fn an_album_s_time_stands_off_the_edge_as_a_photo_s(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-caption-album-time");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let mut updates = Vec::new();
    for (nth, from) in (0..).zip([Some(21), None]) {
        let photo = content(Kind::Photo, 300 + nth, "One", Place::Below);
        updates.push(message(300 + nth, from, &photo, ""));
        let ids = [310 + 2 * nth, 311 + 2 * nth];
        updates.extend(album(ids, ALBUM + nth, from, "Two", Place::Below, ""));
    }
    show(&app, vcx, &updates);
    in_every_look(&app, vcx, |vcx, look| {
        for nth in 0..2 {
            // From the bubble's edge: a wide mosaic may reach past it a little.
            let edge = |id: u64| {
                let at = quill::ids::ChatMessage::new(
                    quill::ids::ChatId(31),
                    quill::ids::MessageId(id as i64),
                );
                let painted = crate::ui::vanish::painted(at).expect("painted");
                painted.1.expect("a bubble").right()
            };
            let its = part(vcx, 300 + nth, "time-place");
            let id: &'static str = format!("album-time-{}", ALBUM + nth).leak();
            let time = vcx.debug_bounds(id).expect("the album's time");
            let off = edge(ALBUM + nth) - time.right();
            assert_eq!(off, edge(300 + nth) - its.right(), "{look}: {nth}");
            assert!(off >= px(4.), "{look}: {nth}");
        }
    });
}

#[gpui_kit::test]
fn paid_cards_have_their_caption_above(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-caption-above-paid");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let locked = r#"{"@type":"paidMediaPreview","width":240,"height":120,"duration":0,"minithumbnail":null}"#;
    let mut updates = Vec::new();
    let mut rows = Vec::new();
    for place in [Place::Above, Place::Below] {
        for from in [Some(21), None] {
            for bought in [false, true] {
                let id = 300 + rows.len() as u64;
                let media = match bought {
                    true => vec![bought_photo(id), bought_photo(id + 100)],
                    false => vec![locked.to_string()],
                };
                updates.push(message(id, from, &paid(&media, "Paid", place), ""));
                rows.push((id, bought, place));
            }
        }
    }
    show(&app, vcx, &updates);
    in_every_look(&app, vcx, |vcx, look| {
        for &(id, bought, place) in &rows {
            let pictures = match bought {
                true => part(vcx, id, ("paid-album", id)),
                false => part(vcx, id, ("paid-media", id * 64)),
            };
            let caption = part(vcx, id, ("paid-caption", id));
            let gap = match place {
                Place::Below => caption.top() - pictures.bottom(),
                _ => pictures.top() - caption.bottom(),
            };
            assert_eq!(gap, px(4.), "{look}: bought {bought}");
            // The bubble pads its card on every side.
            let (top, _) = inside(&app, vcx, id);
            assert!(caption.top() - top >= px(4.), "{look}: bought {bought}");
            assert_eq!(caption.left(), pictures.left(), "{look}: bought {bought}");
        }
    });
}

const REPLY: &str = r#","reply_to":{"@type":"messageReplyToMessage","chat_id":31,"message_id":201,"quote":null,"checklist_task_id":0,"poll_option_id":""}"#;
const FORWARD: &str = r#","forward_info":{"@type":"messageForwardInfo","origin":{"@type":"messageOriginUser","sender_user_id":22},"date":1790631000,"source":null,"public_service_announcement_type":""}"#;
const REACTION: &str = r#","interaction_info":{"@type":"messageInteractionInfo","view_count":0,"forward_count":0,"reactions":{"@type":"messageReactions","reactions":[{"@type":"messageReaction","type":{"@type":"reactionTypeEmoji","emoji":"👍"},"total_count":1,"is_chosen":false,"recent_sender_ids":[]}],"are_tags":false,"can_get_added_reactions":true}}"#;
const VIEWS: &str =
    r#","interaction_info":{"@type":"messageInteractionInfo","view_count":1234,"forward_count":0}"#;

/// Under a reply or forward header the picture is inside the bubble's
/// padding, and so is the caption. Reactions, views and right-to-left text
/// change nothing above the picture.
#[gpui_kit::test]
fn what_else_the_bubble_has_leaves_the_caption_its_inset(cx: &mut TestAppContext) {
    let _prefs = own_appearance_prefs("quill-caption-above-around");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let cases = [
        ("a reaction", "Look", REACTION, 8.),
        ("views", "Look", VIEWS, 8.),
        ("Hebrew", "שלום לכולם", "", 8.),
        ("a reply", "Look", REPLY, 0.),
        ("a forward", "Look", FORWARD, 0.),
    ];
    let mut updates = Vec::new();
    let mut rows = Vec::new();
    for (what, text, more, side) in cases {
        for from in [Some(21), None] {
            let id = 300 + rows.len() as u64;
            let content = content(Kind::Photo, id, text, Place::Above);
            updates.push(message(id, from, &content, more));
            rows.push((id, what, side));
        }
    }
    show(&app, vcx, &updates);
    for &(id, what, side) in &rows {
        let media = part(vcx, id, ("bubble-extra", id));
        let caption = caption_of(vcx, id, id).expect("a caption");
        let found = insets(caption, media, px(0.), media.top());
        assert_eq!([found[0], found[1]], [side, side], "{what}");
        let gap = if side > 0. { 4. } else { 0. };
        assert_eq!(found[3], gap, "{what}");
    }
}

/// A style file's side padding is the caption's too, on both sides of the
/// picture, and an album filling the bubble under a header has it as well.
#[gpui_kit::test]
fn a_style_file_sets_the_inset_above_as_below(cx: &mut TestAppContext) {
    use crate::ui::appearance::test_window::{Named, follow};
    let _prefs = own_appearance_prefs("quill-caption-above-style");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let words = "A caption wider than its picture";
    let mut updates: Vec<String> = [(300, Place::Above), (301, Place::Below)]
        .map(|(id, place)| message(id, None, &content(Kind::Photo, id, words, place), ""))
        .into();
    updates.extend(album([302, 303], ALBUM, None, "Two", Place::Above, REPLY));
    show(&app, vcx, &updates);
    let file = Named::new("caption-above");
    for base in ["classic", "floating"] {
        for side in [11, 13, 18, 24] {
            file.write(&format!(
                "base: {base}; bubble.side_padding: {side}; message.album.edge: to_edge;"
            ));
            follow(&app, vcx, &file);
            frames(vcx);
            let beside = app.update(vcx, |app, cx| app.bubble_look(cx).sizes.beside_picture());
            let what = format!("{base}, {side}");
            assert_eq!(
                above(&app, vcx, 300, false),
                [beside, beside, 4., 4.],
                "{what}"
            );
            let [over, under] = [300, 301].map(|id| caption_of(vcx, id, id).expect("a caption"));
            // The picture is as wide for either, and neither caption wraps.
            assert_eq!(over.size.height, under.size.height, "{what}");
            let pictures = mosaic(vcx, ALBUM);
            let two = caption_of(vcx, ALBUM, 303).expect("a caption");
            let found = insets(two, pictures, px(0.), pictures.top());
            assert_eq!(
                [found[0], found[1], found[3]],
                [beside, beside, 4.],
                "{what}"
            );
        }
    }
}

/// With the time in the corner and media to the edges under a reply, a caption
/// above keeps its inset and leaves the time to the pictures.
#[gpui_kit::test]
fn a_caption_above_leaves_the_corner_time_to_the_pictures(cx: &mut TestAppContext) {
    use crate::ui::appearance::test_window::{Named, follow};
    let _prefs = own_appearance_prefs("quill-caption-above-corner");
    let (app, mut vcx) = new_app(cx, "ready-chats");
    let vcx = &mut vcx;
    let mut updates = vec![message(
        300,
        None,
        &content(Kind::Photo, 300, "One", Place::Above),
        REPLY,
    )];
    updates.extend(album([302, 303], ALBUM, None, "Two", Place::Above, REPLY));
    updates.extend(album(
        [304, 305],
        ALBUM + 1,
        None,
        "Two",
        Place::Below,
        REPLY,
    ));
    show(&app, vcx, &updates);
    let file = Named::new("caption-above-corner");
    for base in ["classic", "floating"] {
        file.write(&format!(
            "base: {base}; message.time.place: in_corner; message.media.edge: to_edge;
            message.album.edge: to_edge;"
        ));
        follow(&app, vcx, &file);
        frames(vcx);
        let photo = vcx.debug_bounds("photo-300").expect("the photo");
        for (row, id, pictures) in [(300, 300, photo), (ALBUM, 303, mosaic(vcx, ALBUM))] {
            let caption = caption_of(vcx, row, id).expect("a caption");
            let found = insets(caption, pictures, px(0.), pictures.top());
            assert_eq!(
                [found[0], found[1], found[3]],
                [8., 8., 4.],
                "{base}: {row}"
            );
            // No line of the time under the pictures, nor one in the caption.
            assert_eq!(pictures.bottom(), inside(&app, vcx, row).1, "{base}: {row}");
            assert!(try_part(vcx, row, "time-place").is_none(), "{base}: {row}");
        }
        // Below, the caption takes the time on its last line.
        let caption = caption_of(vcx, ALBUM + 1, 305).expect("a caption");
        let time = part(vcx, ALBUM + 1, "time-place");
        assert!(
            caption.contains(&time.center()),
            "{base}: {time:?} {caption:?}"
        );
    }
}
