//! The subscribe button follows the app config (needs the `demo-capture`
//! feature for gpui-kit's test support).
use crate::ui::app::QuillApp;
use crate::ui::keybindings::bind_keys;
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};
use quill::premium_hub::promo::PromoPage;
use quill::premium_hub::purchase::PremiumPurchase;

fn new_app(cx: &mut TestAppContext) -> (Entity<QuillApp>, VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(bind_keys);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1100.), px(800.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(
                window,
                cx,
                None,
                Some(ScreenshotDemo::named("ready-privacy")),
            )
        });
        let shell = cx.new(|_| QuillShell::new(view.clone()));
        *slot_in.borrow_mut() = Some(view);
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("app view");
    let vcx = VisualTestContext::from_window(handle.into(), cx);
    (app, vcx)
}

fn open_premium(app: &Entity<QuillApp>, vcx: &mut VisualTestContext, purchase: PremiumPurchase) {
    app.act_in(vcx, |app, _, cx| {
        let session = app.clients.main_demo_mut().expect("demo session");
        session
            .payments
            .hub
            .open_premium_box(PromoPage::default(), "");
        session.payments.hub.purchase = purchase;
        cx.notify();
    });
    vcx.run_until_parked();
}

fn hub_state(
    app: &Entity<QuillApp>,
    vcx: &mut VisualTestContext,
) -> (bool, Option<(String, String)>) {
    app.peek(vcx, |app, _| {
        let hub = &app.main_session().expect("session").payments.hub;
        (
            hub.premium_open(),
            hub.auto_start
                .as_ref()
                .map(|a| (a.username.clone(), a.start_ref.clone())),
        )
    })
}

#[gpui_kit::test]
fn the_bot_from_the_app_config_closes_the_dialog_and_queues_no_start_without_a_driver(
    cx: &mut TestAppContext,
) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    open_premium(
        &app,
        vcx,
        PremiumPurchase {
            bot_username: "PremiumBot".into(),
            invoice_slug: "slug".into(),
        },
    );
    app.act_in(vcx, |app, window, cx| {
        let session = app.clients.main_demo_mut().expect("demo session");
        session.payments.hub.set_promo_page(PromoPage::Limits);
        app.start_premium_payment(window, cx);
    });
    vcx.run_until_parked();
    // No driver in a demo: nothing was asked, so no `/start` is queued.
    assert_eq!(hub_state(&app, vcx), (false, None));
}

#[gpui_kit::test]
fn without_a_bot_or_slug_nothing_opens_and_the_dialog_stays(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    open_premium(&app, vcx, PremiumPurchase::default());
    app.act_in(vcx, |app, window, cx| app.start_premium_payment(window, cx));
    vcx.run_until_parked();
    assert_eq!(hub_state(&app, vcx), (true, None));
}

#[gpui_kit::test]
fn the_invoice_slug_is_used_when_no_bot_is_named(cx: &mut TestAppContext) {
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    open_premium(
        &app,
        vcx,
        PremiumPurchase {
            bot_username: String::new(),
            invoice_slug: "slug".into(),
        },
    );
    app.act_in(vcx, |app, window, cx| app.start_premium_payment(window, cx));
    vcx.run_until_parked();
    // No bot start is armed; the payment form opens instead.
    assert_eq!(hub_state(&app, vcx), (false, None));
}

/// The account leaves the screen before the Premium bot's chat opened: its
/// session stays in the background, so the queued `/start` is dropped, or
/// it would go out unasked on a later visit to the bot.
#[gpui_kit::test]
fn the_queued_start_does_not_outlive_the_screen(cx: &mut TestAppContext) {
    use crate::ui::on_screen::Farewell;
    let (app, mut vcx) = new_app(cx);
    let vcx = &mut vcx;
    open_premium(
        &app,
        vcx,
        PremiumPurchase {
            bot_username: "PremiumBot".into(),
            invoice_slug: String::new(),
        },
    );
    // A demo sends no resolve, so the start a live resolve would queue is
    // set here, tied to a request.
    app.act_in(vcx, |app, _, _| {
        if let Some(hub) = app.hub_mut() {
            hub.auto_start = Some(quill::premium_hub::PremiumAutoStart {
                username: "premiumbot".into(),
                start_ref: "double_limits".into(),
                request: quill::ids::RequestId(1),
            });
        }
    });
    assert!(hub_state(&app, vcx).1.is_some());
    app.act_in(vcx, |app, window, cx| {
        crate::ui::payments_state::PaymentUi::farewell(app, window, cx)
    });
    assert_eq!(hub_state(&app, vcx).1, None);
}
