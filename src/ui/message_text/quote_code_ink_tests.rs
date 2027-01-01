//! A quote and a code block with a fill of their own, in the account's own
//! message, read in every appearance.
use super::drawn::{self, Drawn};
use super::{STANDOUT, over, ratio};
use crate::ui::app::QuillApp;
use crate::ui::chat_theme::{bg_canvas, bg_code};
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::{ActiveTheme as _, Root};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, Hsla, Rgba, TestAppContext, VisualTestContext, px, size};
use quill::density::Density;
use quill::glass::Material;
use quill::layout_style::LayoutStyle;
use quill::settings::{AutoNight, ThemeChoice};
use std::path::PathBuf;

/// WCAG AA.
const READS: f64 = 4.5;
const MESSAGE: i64 = 9902;

/// The account's own message: a plain code block, then a quote long enough
/// to collapse, with a link and inline code in it.
fn message() -> String {
    let code = "let x = 1;";
    let quote = "quoted https://a.example and code\nb\nc\nd\ne";
    let text = format!("{code}\n{quote}");
    let at = |needle: &str| {
        let start = text.find(needle).unwrap_or(0);
        (start, needle.len())
    };
    let entity = |(offset, length): (usize, usize), kind: &str| {
        format!(
            r#"{{"@type":"textEntity","offset":{offset},"length":{length},"type":{{"@type":"{kind}"}}}}"#
        )
    };
    let entities = [
        entity(at(code), "textEntityTypePre"),
        entity(at(quote), "textEntityTypeBlockQuote"),
        entity(at("https://a.example"), "textEntityTypeUrl"),
        entity(at(" and code"), "textEntityTypeBold"),
        entity((at(" and code").0 + 5, 4), "textEntityTypeCode"),
    ]
    .join(",");
    let text = serde_json::to_string(&text).unwrap_or_default();
    format!(
        r#"{{"@type":"updateNewMessage","message":{{"id":{MESSAGE},"chat_id":11,"is_outgoing":true,"date":1700000000,"content":{{"@type":"messageText","text":{{"@type":"formattedText","text":{text},"entities":[{entities}]}}}}}}}}"#
    )
}

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    let root = quill::scratch::process_dir("quill-quote-code-ink");
    let _ = std::fs::create_dir_all(&root);
    quill::settings::use_isolated_app_root(root);
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let demo = ScreenshotDemo::named("ready-chats");
    let handle = cx.open_window(size(px(1200.), px(900.)), move |window, cx| {
        let view = cx.new(|cx| QuillApp::new_with_demo(window, cx, None, Some(demo)));
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone();
    let Some(app) = app else {
        panic!("the window builder did not run");
    };
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    app.act(&mut vcx, |app, cx| {
        let sink: std::sync::Arc<dyn quill::diagnostics::DiagnosticSink> = app.demo_ui.sink.clone();
        let session = app.clients.main_demo_mut().expect("a demo session");
        app.demo_ui
            .seq
            .store(session.last_seq, std::sync::atomic::Ordering::SeqCst);
        let update = quill::telegram::client::copy_and_parse(&message(), &app.demo_ui.seq, &sink);
        session.apply(update.expect("parsed"));
        cx.notify();
    });
    (app, vcx)
}

/// A style file of `base` that draws code on the bubble itself.
fn on_bubble_style(base: &str) -> PathBuf {
    let dir = quill::scratch::process_dir("quill-quote-code-ink");
    let path = dir.join(format!("{base}.quill-style"));
    let text = format!("format: 1;\nname: \"{base}\";\nbase: {base};\nmessage.code.fill: none;\n");
    std::fs::write(&path, text).expect("a style file");
    path
}

#[derive(Clone, Copy, Debug)]
struct Appearance {
    dark: bool,
    layout: LayoutStyle,
    glass: bool,
    density: Density,
    wide: bool,
}

fn appearances() -> Vec<Appearance> {
    (0..32u8)
        .map(|bits| Appearance {
            dark: bits & 1 != 0,
            layout: match bits & 2 {
                0 => LayoutStyle::Classic,
                _ => LayoutStyle::Floating,
            },
            glass: bits & 4 != 0,
            density: match bits & 8 {
                0 => Density::Standard,
                _ => Density::Compact,
            },
            wide: bits & 16 != 0,
        })
        .collect()
}

fn draw(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, look: Appearance) -> Vec<Drawn> {
    vcx.simulate_resize(size(px(if look.wide { 1700. } else { 800. }), px(900.)));
    app.act_in(vcx, |app, _, cx| {
        app.appearance.theme = if look.dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        };
        app.appearance.auto_night = AutoNight::Off;
        app.appearance.layout = look.layout;
        app.appearance.material = if look.glass {
            Material::Glass
        } else {
            Material::Solid
        };
        app.appearance.density = look.density;
        app.appearance.adaptive_for_wide = look.wide;
        app.preferences.appearance_applied = None;
        app.apply_appearance(cx);
        cx.notify();
    });
    for _ in 0..2 {
        vcx.run_until_parked();
        vcx.update(|window, cx| window.render_frame(cx));
    }
    drawn::take();
    app.act(vcx, |_, cx| cx.notify());
    vcx.run_until_parked();
    vcx.update(|window, cx| window.render_frame(cx));
    drawn::take()
}

fn piece<'a>(drawn: &'a [Drawn], name: &str, what: &str) -> &'a Drawn {
    let found = drawn.iter().find(|piece| piece.id.contains(name));
    found.unwrap_or_else(|| panic!("{what}: {name} was not drawn: {drawn:?}"))
}

/// `ink` reads on `fill`, and a selection over it is seen with the ink still
/// readable.
fn assert_reads(piece: &Drawn, fill: Rgba, what: &str) {
    let ink = Rgba::from(piece.ink);
    let read = ratio(over(fill, ink), fill);
    assert!(read >= READS, "{what}: {} text reads {read:.2}", piece.id);
    let lit = over(fill, Rgba::from(piece.selection));
    let seen = ratio(lit, fill);
    assert!(seen >= STANDOUT, "{what}: {} selection {seen:.2}", piece.id);
    let read = ratio(over(lit, ink), lit);
    assert!(
        read >= READS,
        "{what}: {} selected text {read:.2}",
        piece.id
    );
}

#[gpui_kit::test]
fn an_outgoing_quote_and_code_block_read_in_every_appearance(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    let quote = format!("msg-par-{MESSAGE}-0-2");
    let code = format!("msg-pre-11-{MESSAGE}-0-0");
    let toggle = format!("msg-quote-toggle-{MESSAGE}");
    for on_bubble in [false, true] {
        for look in appearances() {
            if on_bubble {
                let base = match look.layout {
                    LayoutStyle::Classic => "classic",
                    LayoutStyle::Floating => "floating",
                };
                let path = on_bubble_style(base);
                app.act(vcx, |app, cx| app.follow_named_file(path, cx));
            }
            let what = format!("{look:?} code on bubble {on_bubble}");
            let drawn = draw(&app, vcx, look);
            let canvas = bg_canvas();
            let words = piece(&drawn, &quote, &what);
            assert_reads(words, canvas, &what);
            let link = ratio(over(canvas, Rgba::from(words.link)), canvas);
            assert!(link >= READS, "{what}: the quote's link reads {link:.2}");

            // The toggle: the color set on it, or the kit's own.
            let set = drawn.iter().find(|piece| piece.id.contains(&toggle));
            let kit: Hsla = app.act(vcx, |_, cx| cx.theme().foreground);
            let button = set.map_or(kit, |piece| piece.ink);
            let read = ratio(over(canvas, button.into()), canvas);
            assert!(read >= READS, "{what}: the toggle reads {read:.2}");

            let block = piece(&drawn, &code, &what);
            if on_bubble {
                let (fill, ink) = app.act(vcx, |app, cx| {
                    let look = app.bubble_look(cx);
                    (look.outgoing_fill(), look.outgoing_text())
                });
                assert_eq!(block.ink, ink, "{what}: the bubble's own ink");
                assert!(ratio(Rgba::from(block.ink), fill) >= READS, "{what}");
            } else {
                assert_reads(block, bg_code(), &what);
            }

            // Inline code in the quote: its chip is painted, and the text
            // on it reads.
            let chip = app.act(vcx, |app, cx| {
                let bubble = app.bubble_look(cx);
                let _bubble = crate::ui::message_text::bubble_ink::enter(&bubble, true, cx);
                let _quote = super::on_fill(canvas.into(), words.ink);
                super::code_chip()
            });
            if !on_bubble {
                let painted = vcx.update(|window, cx| {
                    window.render_frame(cx);
                    window.painted_quads()
                });
                let wanted = gpui_kit::Background::from(chip);
                assert!(
                    painted.iter().any(|quad| quad.background == wanted),
                    "{what}: no chip"
                );
                let chipped = over(canvas, chip.into());
                let read = ratio(over(chipped, words.ink.into()), chipped);
                assert!(read >= READS, "{what}: text on the chip {read:.2}");
            }
        }
    }
}
