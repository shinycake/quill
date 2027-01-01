//! Selected text shows on every bubble, and reads.
use super::super::paragraph::paragraph_text;
use super::{READABLE, STANDOUT, SURFACE, drawn, over, ratio, selection};
use crate::ui::app::QuillApp;
use crate::ui::bubble_theme::OutgoingFill;
use crate::ui::chat_theme::{
    accent, accent_info, bg_canvas, bg_code, fill_muted, text_bright, text_primary,
};
use crate::ui::message_text::bubble_ink;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, Hsla, Rgba, TestAppContext, VisualTestContext, px, size};
use quill::app_theme::{BuiltinTheme, ThemeId};
use quill::settings::{AutoNight, ThemeChoice};
use quill::style::CodeFill;
use quill::text::{TextEntity, TextEntityKind, styled_runs};

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    let root = quill::scratch::process_dir("quill-selection-ink");
    let _ = std::fs::create_dir_all(&root);
    quill::settings::use_isolated_app_root(root);
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named("ready-chats");
    let handle = cx.open_window(size(px(1200.), px(740.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone();
    let Some(app) = app else {
        panic!("the window builder did not run");
    };
    let vcx = VisualTestContext::from_window(handle.into(), cx);
    (app, vcx)
}

/// `color` over each fill of the surface built now is seen, and the text on
/// it reads.
fn assert_shows(color: Hsla, what: &str) {
    let surface = SURFACE.with(std::cell::Cell::get).expect("in a bubble");
    let text = Rgba::from(surface.text);
    for fill in surface.fills() {
        let lit = over(*fill, Rgba::from(color));
        let seen = ratio(lit, *fill);
        assert!(seen >= STANDOUT, "{what}: stands out {seen:.2} on {fill:?}");
        let read = ratio(text, lit);
        let floor = READABLE.min(ratio(text, *fill));
        assert!(
            read >= floor,
            "{what}: text reads {read:.2}, under {floor:.2}"
        );
    }
}

/// The bubble's text, a card with its own fill, one tinted from the bubble,
/// and a code block.
fn check_bubble(what: &str) {
    assert_shows(selection(), what);
    for (name, fill, text) in [
        ("card", bg_canvas(), text_primary()),
        ("code", bg_code(), text_bright()),
    ] {
        let _on = super::on_fill(fill.into(), text.into());
        assert_shows(selection(), &format!("{what}, {name}"));
    }
    let bubble_text = SURFACE
        .with(std::cell::Cell::get)
        .expect("in a bubble")
        .text;
    let _on = super::on_fill(bubble_text.opacity(0.08), bubble_text);
    assert_shows(selection(), &format!("{what}, tinted card"));
}

/// In an outgoing bubble a link reads on the bubble and on the selection
/// over it, and a code chip can be told from the bubble, its text read, and a
/// selection across it seen. Received messages keep their link color and chip.
fn check_links_and_chips(what: &str, outgoing: bool) {
    let link = super::link();
    let chip = super::code_chip();
    if !outgoing {
        assert_eq!(link.color, Hsla::from(accent_info()), "{what}");
        assert!(!link.underline, "{what}");
        assert_eq!(chip, Hsla::from(fill_muted()), "{what}");
        return;
    }
    let surface = SURFACE.with(std::cell::Cell::get).expect("in a bubble");
    let text = Rgba::from(surface.text);
    for fill in surface.fills() {
        let lit = over(*fill, Rgba::from(selection()));
        let ink = over(*fill, Rgba::from(link.color));
        for (under, state) in [(*fill, "unselected"), (lit, "selected")] {
            let read = ratio(ink, under);
            assert!(
                read >= 4.5,
                "{what}: a {state} link reads {read:.2} on {fill:?}"
            );
        }
        let chipped = over(*fill, Rgba::from(chip));
        let distinct = ratio(chipped, *fill);
        assert!(
            distinct >= 1.12,
            "{what}: the chip stands out {distinct:.2}"
        );
        let read = ratio(text, chipped);
        let floor = READABLE.min(ratio(text, *fill));
        assert!(read >= floor, "{what}: text on the chip reads {read:.2}");
        let across = ratio(over(chipped, Rgba::from(selection())), chipped);
        assert!(
            across >= 1.3,
            "{what}: selection across the chip {across:.2}"
        );
    }
    // A quote's and a code block's own ink reads on its fill, and so does a
    // link there.
    for (name, fill) in [("quote", bg_canvas()), ("code", bg_code())] {
        let ink = super::ink_on(fill.into());
        let read = ratio(over(fill, ink.into()), fill);
        assert!(read >= 4.5, "{what}, {name}: its ink reads {read:.2}");
        let _on = super::on_fill(fill.into(), ink);
        let link = ratio(over(fill, super::link().color.into()), fill);
        assert!(link >= 4.5, "{what}, {name}: a link reads {link:.2}");
    }
    // A link in a quote or a card keeps the usual color where that reads.
    for (name, fill, text) in [
        ("card", bg_canvas(), text_primary()),
        ("quote", bg_canvas(), text_bright()),
    ] {
        let _on = super::on_fill(fill.into(), text.into());
        let usual = over(fill, accent_info());
        let lit = over(fill, Rgba::from(selection()));
        if ratio(usual, fill).min(ratio(usual, lit)) >= 4.5 {
            assert_eq!(
                super::link().color,
                Hsla::from(accent_info()),
                "{what}, {name}"
            );
        }
    }
}

/// Link text and inline code in an outgoing message carry the bubble's ink:
/// in both the dark theme and the light one, and no chip where the style
/// draws code on the bubble.
#[gpui_kit::test]
fn a_messages_link_and_code_take_the_bubbles_ink(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let text = "see https://a.example and code";
    let entities = [
        TextEntity {
            utf8_start: 4,
            utf8_end: 21,
            kind: TextEntityKind::Url,
        },
        TextEntity {
            utf8_start: 26,
            utf8_end: 30,
            kind: TextEntityKind::Code,
        },
    ];
    let runs = styled_runs(text, &entities);
    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        app.act_in(vcx, |app, _, cx| {
            app.appearance.theme = theme;
            app.appearance.auto_night = AutoNight::Off;
            app.preferences.appearance_applied = None;
            app.apply_appearance(cx);
            let look = app.bubble_look(cx);
            for filled in [true, false] {
                let mut look = look;
                if !filled {
                    look.sizes.code_fill = CodeFill::None;
                }
                let _bubble = bubble_ink::enter(&look, true, cx);
                let shaped = paragraph_text(
                    &runs,
                    0,
                    (11, 1),
                    false,
                    &Default::default(),
                    &Default::default(),
                    &Default::default(),
                );
                let style_of = |word: &str| {
                    shaped
                        .highlights
                        .iter()
                        .find(|(range, _)| shaped.text.get(range.clone()) == Some(word))
                        .map(|(_, style)| *style)
                };
                let link = style_of("https://a.example").expect("the link's style");
                let outgoing = look.outgoing_fill();
                let ink = over(outgoing, Rgba::from(link.color.expect("a color")));
                assert!(ratio(ink, outgoing) >= 4.5, "{theme:?}");
                assert!(link.underline.is_some(), "{theme:?}");
                let chip = style_of("code").and_then(|style| style.background_color);
                assert_eq!(chip, filled.then(super::code_chip), "{theme:?}");
            }
        });
    }
}

/// Away from white text is black, and from black text white, so the tint
/// makes the text easier to read.
#[test]
fn a_tint_goes_away_from_the_text() {
    let blue: Rgba = gpui_kit::rgb(0x0969da);
    let pale: Rgba = gpui_kit::rgb(0xeaffdc);
    assert!(!super::away_is_white(&[blue], gpui_kit::white().into()));
    assert!(super::away_is_white(&[pale], gpui_kit::black().into()));
}

/// Every built-in theme with each of its accents, and high contrast: both
/// directions. Received messages of the themes as they come keep the usual
/// tint.
#[gpui_kit::test]
fn selected_text_shows_on_every_theme_accent_and_direction(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let themes = BuiltinTheme::ALL
        .into_iter()
        .flat_map(|theme| {
            std::iter::once(None)
                .chain(theme.accent_choices().iter().copied().map(Some))
                .map(move |accent| (theme, accent, false))
        })
        .chain([(BuiltinTheme::QuillDark, None, true)]);
    let chat_themes = [
        OutgoingFill::from_colors(&[0xffffff], false),
        OutgoingFill::from_colors(&[0x000000], true),
        OutgoingFill::from_colors(&[0x808080], true),
        OutgoingFill::from_colors(&[0xeaffdc], false),
        OutgoingFill::from_colors(&[0xf5e050, 0xf0a030], false),
        OutgoingFill::from_colors(&[0x1b2a6b, 0x6a2c91, 0x0f766e, 0x14532d], true),
    ];
    for (theme, chosen, high_contrast) in themes {
        app.act_in(vcx, |app, _, cx| {
            let id = ThemeId::Builtin(theme);
            app.appearance.auto_night = AutoNight::Off;
            app.appearance.theme = match (high_contrast, theme.is_dark()) {
                (true, _) => ThemeChoice::HighContrast,
                (false, true) => ThemeChoice::Dark,
                (false, false) => ThemeChoice::Light,
            };
            if theme.is_dark() {
                app.appearance.night_theme = id;
            } else {
                app.appearance.day_theme = id;
            }
            app.appearance.accent_rgb = chosen.filter(|_| theme.is_quill()).unwrap_or(0);
            app.appearance.theme_accents.clear();
            if let Some(chosen) = chosen.filter(|_| !theme.is_quill()) {
                app.appearance
                    .theme_accents
                    .insert(theme.id().into(), chosen);
            }
            app.preferences.appearance_applied = None;
            app.apply_appearance(cx);
            let look = app.bubble_look(cx);
            let chat = app.chat_look(app.open_chat_id().map(|c| c.0), cx);
            let palette = app.history_palette(&chat, cx);
            let what = format!("{theme:?} {chosen:?} hc {high_contrast}");
            for outgoing in [false, true] {
                crate::ui::chat_palette::with_palette(palette, outgoing, || {
                    let _bubble = bubble_ink::enter(&look, outgoing, cx);
                    check_bubble(&format!("{what} outgoing {outgoing}"));
                    check_links_and_chips(&format!("{what} outgoing {outgoing}"), outgoing);
                    if !outgoing && chosen.is_none() && !high_contrast {
                        let usual = Rgba {
                            a: 0.35,
                            ..accent()
                        };
                        assert_eq!(selection(), Hsla::from(usual), "{what}");
                    }
                });
            }
            for fill in chat_themes {
                let mut look = look;
                look.out_fill = Some(fill);
                let _bubble = bubble_ink::enter(&look, true, cx);
                assert_shows(selection(), &format!("{what}, fill {:?}", fill.colors()));
            }
        });
    }
}

/// Updates applied to the demo's session, in the dark theme, and what each
/// selectable text of the frame drawn after them would be selected in.
fn drawn_after(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
    updates: &[String],
) -> Vec<(String, Hsla)> {
    app.act_in(vcx, |app, _, cx| {
        app.appearance.theme = ThemeChoice::Dark;
        app.appearance.auto_night = AutoNight::Off;
        app.preferences.appearance_applied = None;
        app.apply_appearance(cx);
        let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
        let session = app.clients.main_demo_mut().expect("a demo session");
        app.demo_ui
            .seq
            .store(session.last_seq, std::sync::atomic::Ordering::SeqCst);
        for json in updates {
            let update = quill::telegram::client::copy_and_parse(json, &app.demo_ui.seq, &sink);
            session.apply(update.expect("parsed"));
        }
        cx.notify();
    });
    vcx.run_until_parked();
    drawn::take();
    app.act(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    vcx.update(|window, cx| window.render_frame(cx));
    drawn::take()
        .into_iter()
        .map(|drawn| (drawn.id, drawn.selection))
        .collect()
}

fn assert_seen(colors: &[(String, Hsla)], piece: &str, under: Rgba) {
    let color = colors
        .iter()
        .find(|(id, _)| id.contains(piece))
        .map(|(_, color)| Rgba::from(*color));
    let color = color.unwrap_or_else(|| panic!("{piece} was not drawn: {colors:?}"));
    let seen = ratio(over(under, color), under);
    assert!(seen >= STANDOUT, "{piece}: {seen:.2}");
}

fn outgoing_fill(app: &Entity<QuillApp>, vcx: &mut VisualTestContext) -> Rgba {
    app.act(vcx, |app, cx| app.bubble_look(cx).outgoing_fill())
}

/// Message text, a code block, a quote and a link's preview card in an
/// outgoing bubble are each selected in a color seen on what they stand on.
#[gpui_kit::test]
fn text_code_and_cards_take_the_rule(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let message = r#"{"@type":"updateNewMessage","message":{"id":9901,"chat_id":11,"is_outgoing":true,"date":1700000000,"content":{"@type":"messageText","text":{"@type":"formattedText","text":"Plain words\nlet x = 1;\nquoted words","entities":[{"@type":"textEntity","offset":12,"length":10,"type":{"@type":"textEntityTypePre"}},{"@type":"textEntity","offset":23,"length":12,"type":{"@type":"textEntityTypeBlockQuote"}}]},"link_preview":{"@type":"linkPreview","url":"https://example.com","display_url":"example.com","site_name":"Example","title":"A title","description":{"@type":"formattedText","text":"A description","entities":[]},"author":"","type":{"@type":"linkPreviewTypeArticle"},"has_large_media":false,"show_large_media":false,"show_media_above_description":false,"skip_confirmation":true,"show_above_text":false,"instant_view_version":0}}}}"#;
    let colors = drawn_after(&app, vcx, &[message.to_string()]);
    let outgoing = outgoing_fill(&app, vcx);
    assert_seen(&colors, "msg-par-9901-0-0", outgoing);
    assert_seen(&colors, "msg-pre-11-9901", bg_code());
    assert_seen(&colors, "link-preview-text-9901", bg_canvas());
    // The quote's run is the fourth: words, code, a line break, quote.
    assert_seen(&colors, "msg-par-9901-0-3", bg_canvas());
}

/// The captions of the account's own album of files stand in an outgoing
/// bubble like any other text.
#[gpui_kit::test]
fn an_outgoing_file_albums_caption_takes_the_rule(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let file = |id: i32, caption: &str| {
        let document = crate::ui::demo::demo_file_json(id, "", false);
        format!(
            r#"{{"@type":"updateNewMessage","message":{{"id":{id},"chat_id":11,"is_outgoing":true,"date":1790640000,"media_album_id":"9300","content":{{"@type":"messageDocument","document":{{"@type":"document","file_name":"{id}.pdf","mime_type":"application/pdf","minithumbnail":null,"thumbnail":null,"document":{document}}},"caption":{{"@type":"formattedText","text":"{caption}","entities":[]}}}}}}}}"#
        )
    };
    let colors = drawn_after(&app, vcx, &[file(9301, ""), file(9302, "Both for Monday")]);
    let outgoing = outgoing_fill(&app, vcx);
    assert_seen(&colors, "msg-par-9302", outgoing);
}
