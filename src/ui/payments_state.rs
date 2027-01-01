//! Payments and the gift marketplace.
#![deny(clippy::indexing_slicing)]

use super::*;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;
use quill::lang::{keys, tr};

/// What the send-gift box and the resale buy step ask beside the message.
/// One value, replaced whole when a box or step begins, so no choice of an
/// earlier recipient or listing carries over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SendGiftInputs {
    /// "Hide my name and message".
    pub(super) hide_name: bool,
    /// "Also pay for the upgrade".
    pub(super) pay_upgrade: bool,
    /// Pay a Premium gift with Stars instead of money.
    pub(super) by_stars: bool,
}

pub(crate) struct PaymentUi {
    /// Slice P1: the payment checkout dialog's text inputs. The dialog
    /// renders from the session's `payment_form`; this holds the live
    /// text fields.
    pub(super) dialog: Option<PaymentDialog>,
    /// "Buy a collectible by name": closed, or open for the chat it buys
    /// for (`super::marketplace_box`).
    pub(super) marketplace: super::marketplace_box::MarketplaceBox,
    pub(super) marketplace_name_input: Entity<TextareaState>,
    pub(super) marketplace_comment_input: Entity<TextareaState>,
    /// Resale price of a collectible in the gift view (`gift_manage_ui`).
    pub(super) gift_price_input: Entity<InputState>,
    /// Name of a new or renamed gift collection.
    pub(super) gift_collection_input: Entity<InputState>,
    /// The comment sent with a gift (`gift_send_ui`).
    pub(super) gift_message_input: Entity<TextareaState>,
    /// The choices beside that comment; replaced whole when a send or buy
    /// step begins (`reset_gift_inputs`).
    pub(super) gift_inputs: SendGiftInputs,
    /// The search field of the lists you pick from: contacts to gift
    /// Stars, members to award, countries (`stars_gift_ui`,
    /// `giveaway_pick_ui`).
    pub(super) pick_search: Entity<InputState>,
    /// "Gift Premium or Stars", the gift recipient list, is open
    /// (`gift_recipients_ui`).
    pub(super) gift_recipients_open: bool,
    /// Its search field.
    pub(super) gift_recipient_search: Entity<InputState>,
    /// The scroll region of the giveaway dialog, which pages the members
    /// list near its end (`scroll_load`).
    pub(super) pick_scroll: ScrollHandle,
    /// The same for the subscriptions dialog.
    pub(super) subs_scroll: ScrollHandle,
    /// The same for the Stars, received-gifts and Gram dialogs
    /// (`premium_ui/paging.rs`).
    pub(super) stars_scroll: ScrollHandle,
    pub(super) gifts_scroll: ScrollHandle,
    pub(super) grams_scroll: ScrollHandle,
    /// The list length each paged dialog last asked at on its own, so a
    /// page that never arrives cannot start a request loop.
    pub(super) subs_asked: super::scroll_load::Asked,
    pub(super) stars_asked: super::scroll_load::Asked,
    pub(super) gifts_asked: super::scroll_load::Asked,
    pub(super) grams_asked: super::scroll_load::Asked,
    /// The 2-step verification password of "Send via Blockchain"
    /// (`gift_transfer_ui`); emptied when it is sent and when the box
    /// closes.
    pub(super) gift_export_password: super::fragment_password::PasswordField,
    /// The 2-step verification password of the Gram withdrawal
    /// (`premium_ui::grams_withdraw`); emptied when it is sent and when the
    /// box closes.
    /// A Premium limit toast claimed by the window it shows in (the one
    /// last pressed when it appeared). It lives with the account on
    /// screen, so a switch drops it.
    pub(super) limit_toast: Option<(
        quill::premium_limits::PremiumLimitKind,
        super::chat_window::WindowKey,
    )>,
    pub(super) grams_withdraw_password: super::fragment_password::PasswordField,
    /// The transfer picker's people for the current search
    /// (`gift_transfer_view`).
    pub(super) transfer_people:
        std::cell::RefCell<Option<super::gift_transfer_view::CandidateCache>>,
    /// Where card tokenization is sent instead of the provider (tests).
    pub(super) card_transport:
        Option<std::sync::Arc<dyn quill::payment_card::transport::Transport>>,
}

/// The checkout, the receipt and the payments hub's boxes (Stars, Premium,
/// gifts, Grams, the money page) keep their open flags in the session,
/// which goes to the background with the account: each closes through its
/// own closer, as a close does, so none is open when the account comes
/// back and what a close tells TDLib (the money page's hint) still goes
/// through the old client.
impl crate::ui::on_screen::Farewell for PaymentUi {
    fn farewell(
        app: &mut QuillApp,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<QuillApp>,
    ) {
        app.close_payment_dialog(cx);
        app.close_payment_receipt(cx);
        app.close_subscriptions(cx);
        app.close_stars(cx);
        app.close_premium(cx);
        app.drop_promo_request();
        app.drop_premium_auto_start();
        app.cancel_grams_withdraw(window, cx);
        app.close_grams(cx);
        app.dismiss_premium_limit();
        app.close_stars_gift_dialog(cx);
        app.close_send_gift_dialog(cx);
        app.close_gift_transfer(window, cx);
        app.close_gift_value(cx);
        app.close_gift_code_box(cx);
        app.close_money(cx);
        app.close_collectible_info(cx);
        app.close_gifts(cx);
        app.dismiss_wallet_notice(cx);
    }
}

impl PaymentUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<QuillApp>) -> Self {
        let pick_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(keys::Q_MONEY_SEARCH))
                .submit_on_enter(false)
        });
        cx.subscribe_in(&pick_search, window, |_, _, event: &InputEvent, _, cx| {
            // The pickers read the query when they draw.
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let gift_recipient_search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(keys::GIFT_RECIPIENT_SEARCH))
                .submit_on_enter(false)
        });
        cx.subscribe_in(
            &gift_recipient_search,
            window,
            |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        )
        .detach();
        let gift_export_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(keys::Q_MONEY_ENTER_CURRENT_PASSWORD))
                .masked(true)
                .submit_on_enter(false)
        });
        // Enter submits the password box, like its Submit button.
        cx.subscribe_in(
            &gift_export_password,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.in_window_of(window, cx, |this, window, cx| {
                        this.submit_gift_export_password(window, cx);
                    });
                }
            },
        )
        .detach();
        let grams_withdraw_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(keys::Q_MONEY_ENTER_CURRENT_PASSWORD))
                .masked(true)
                .submit_on_enter(false)
        });
        cx.subscribe_in(
            &grams_withdraw_password,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.in_window_of(window, cx, |this, window, cx| {
                        this.submit_grams_withdraw_password(window, cx);
                    });
                }
            },
        )
        .detach();
        Self {
            dialog: None,
            marketplace: Default::default(),
            marketplace_name_input: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(tr(keys::Q_MONEY_COLLECTIBLE_GIFT_NAME_E_G))
            }),
            marketplace_comment_input: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(tr(keys::Q_MONEY_PERSONAL_COMMENT))
                    .submit_on_enter(false)
            }),
            gift_price_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(tr(keys::Q_MONEY_PRICE_IN_STARS))
                    .submit_on_enter(false)
            }),
            gift_collection_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(tr(keys::Q_MONEY_COLLECTION_NAME))
                    .submit_on_enter(false)
            }),
            gift_message_input: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(tr(keys::Q_MONEY_ADD_A_MESSAGE_OPTIONAL))
                    .submit_on_enter(false)
            }),
            gift_inputs: SendGiftInputs::default(),
            pick_search,
            gift_recipients_open: false,
            gift_recipient_search,
            pick_scroll: ScrollHandle::new(),
            subs_scroll: ScrollHandle::new(),
            stars_scroll: ScrollHandle::new(),
            gifts_scroll: ScrollHandle::new(),
            grams_scroll: ScrollHandle::new(),
            subs_asked: Default::default(),
            stars_asked: Default::default(),
            gifts_asked: Default::default(),
            grams_asked: Default::default(),
            gift_export_password: super::fragment_password::PasswordField::new(
                gift_export_password,
            ),
            limit_toast: None,
            grams_withdraw_password: super::fragment_password::PasswordField::new(
                grams_withdraw_password,
            ),
            transfer_people: std::cell::RefCell::new(None),
            card_transport: None,
        }
    }
}
