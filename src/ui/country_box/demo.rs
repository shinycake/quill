//! Screenshot demos: the country box over the checkout and the poll.
//! `QUILL_DEMO_COUNTRY` is `closed` (the field row only) or `open`.

use super::CountryHost;
use crate::ui::app::QuillApp;
use crate::ui::screenshot_demo::{DemoSpec, register_demos};
use gpui_kit::*;
use quill::telegram::envelope::{
    InvoiceForm, LabeledPrice, OrderInfoData, PaymentFormData, PaymentFormRegular,
    PaymentFormTypeData, PaymentProviderKind,
};

register_demos![
    DemoSpec::chat_list("ready-country-poll").setup(QuillApp::demo_country_poll),
    DemoSpec::chat_list("ready-country-payment").setup(QuillApp::demo_country_payment),
];

fn open_requested() -> bool {
    std::env::var("QUILL_DEMO_COUNTRY").is_ok_and(|mode| mode == "open")
}

/// Open the demo channel as its owner, so the composer and poll show.
pub(super) fn open_demo_channel(session: &mut quill::state::Session) {
    if let Some(chat) = session.chats.get_mut(&13) {
        chat.assume_member_status(Some(
            quill::telegram::envelope::ChannelMemberStatus::Creator,
        ));
    }
    session.open_chat(quill::ids::ChatId(13));
}

pub(super) fn shipping_form() -> PaymentFormData {
    PaymentFormData {
        id: 1,
        form_type: PaymentFormTypeData::Regular(Box::new(PaymentFormRegular {
            invoice: InvoiceForm {
                currency: "USD".into(),
                price_parts: vec![LabeledPrice {
                    label: "Mug".into(),
                    amount: 1200,
                }],
                max_tip_amount: 0,
                suggested_tip_amounts: Vec::new(),
                recurring_terms_url: String::new(),
                terms_url: String::new(),
                is_test: false,
                need_name: true,
                need_phone_number: false,
                need_email_address: false,
                need_shipping_address: true,
                is_flexible: false,
            },
            provider: PaymentProviderKind::Stripe {
                publishable_key: "pk_test_demo".into(),
                need_country: false,
                need_postal_code: false,
                need_cardholder_name: false,
            },
            additional_options: Vec::new(),
            saved_order_info: OrderInfoData::default(),
            saved_credentials: Vec::new(),
            can_save_credentials: false,
            need_password: false,
        })),
        seller_bot_user_id: 0,
        product_title: "Ceramic mug".into(),
        product_description: "Dishwasher safe.".into(),
    }
}

impl QuillApp {
    fn demo_country_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.clients.demo.as_deref_mut() {
            open_demo_channel(session);
        }
        // The box is the chat's: let the view take the channel first, or
        // the next frame's chat change drops it.
        self.sync_chat_ui(cx);
        self.open_poll_dialog(window, cx);
        if let Some(dialog) = self.chat_ui.poll_dialog.as_mut() {
            dialog.set_limit_by_country(true);
            dialog.set_country_codes(vec!["US".into(), "GB".into()]);
        }
        if open_requested() {
            self.open_country_box(CountryHost::Poll, window, cx);
        }
    }

    fn demo_country_payment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.clients.demo.as_deref_mut() {
            session.payments.checkout = quill::state::CheckoutForm::ready(
                shipping_form(),
                quill::state::PaymentRequest {
                    invoice: quill::payment_invoice::InputInvoice::Name("demo".into()),
                },
            );
        }
        self.open_payment_dialog(window, cx);
        if let Some(dialog) = self.payments.dialog.as_mut() {
            dialog.country_iso = "DE".into();
        }
        if open_requested() {
            self.open_country_box(CountryHost::Payment, window, cx);
        }
    }
}
