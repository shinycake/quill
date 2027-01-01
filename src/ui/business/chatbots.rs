//! The Chatbots screen ("Chat Automation", tdesktop
//! `settings_chatbots.cpp`): find a bot by username, add it, choose the
//! chats it reaches and its rights, or remove it. Saved when the screen is
//! left. Rules and requests: `quill::business_bots`.

use super::{BotLink, BotNotice, ChatbotDraft, Leave, LookupDebounce, Recipients};
use crate::ui::app::QuillApp;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::business_bots::{
    BotRight, BotRights, ConnectedBot, RIGHT_GROUPS, merge_found_bots, parse_username_query,
};
use quill::business_settings::BusinessRecipients;
use quill::lang::{keys, tr, tr_with};
use std::time::Duration;

fn about() -> &'static str {
    tr(keys::CHAT_AUTOMATION_ABOUT)
}
fn add_about() -> &'static str {
    tr(keys::CHAT_AUTOMATION_ADD_ABOUT)
}

/// What the lookup shows under the username field: a view computed from
/// the session's lookup on each draw, stored nowhere.
enum FoundView {
    Nothing,
    Loading,
    Bots(Vec<i64>),
    Missing,
    Unsupported,
    /// A search was refused: its error line, with a Retry.
    Failed(String),
}

/// Take what TDLib reported into a draft that waits for it.
fn apply_server_bot(draft: &mut ChatbotDraft, server: Option<ConnectedBot>) {
    draft.bot = BotLink::Empty;
    draft.base = None;
    if let Some(bot) = server {
        draft.bot = BotLink::Connected(bot.bot_user_id);
        draft.recipients = bot.recipients.make_valid();
        draft.rights = bot.rights;
        draft.base = Some(ConnectedBot {
            bot_user_id: bot.bot_user_id,
            recipients: draft.recipients.clone(),
            rights: bot.rights,
        });
    }
}

impl QuillApp {
    pub(super) fn new_chatbot_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ChatbotDraft {
        let username = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr(keys::CHATBOTS_PLACEHOLDER))
        });
        // tdesktop debounces the lookup by 400 ms.
        let typing = cx.subscribe_in(
            &username,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = input.read(cx).value().to_string();
                let input = input.clone();
                let timer = this.spawn_screen_in(window, cx, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(400))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if input.read(cx).value() != text.as_str() {
                            return;
                        }
                        if let Some(live) = this.window_client_mut() {
                            let _ = live.driver.lookup_business_bot(&text);
                        }
                        if let Some(bot) = this.business_mut().and_then(|d| d.screen.chatbot_mut())
                        {
                            bot.debounce = LookupDebounce::Idle;
                        }
                        cx.notify();
                    });
                });
                // The newest keystroke owns the timer; the old one is dropped.
                if let Some(bot) = this.business_mut().and_then(|d| d.screen.chatbot_mut()) {
                    bot.debounce = LookupDebounce::Waiting { _timer: timer };
                }
                cx.notify();
            },
        );
        if let Some(live) = self.window_client_mut() {
            let _ = live.driver.ensure_connected_bot();
            let _ = live.driver.lookup_business_bot("");
        }
        let mut draft = ChatbotDraft {
            base: None,
            username,
            _typing: typing,
            debounce: LookupDebounce::Idle,
            bot: BotLink::Unreported,
            recipients: BusinessRecipients::everyone(),
            rights: BotRights::default(),
            notice: BotNotice::None,
        };
        self.fill_chatbot_draft(&mut draft);
        draft
    }

    fn server_bot(&self) -> Option<Option<ConnectedBot>> {
        self.window_session()
            .and_then(|s| s.settings.business_extra.connected_bot.data().cloned())
    }

    /// Why the connected bot did not load, while its request is failed.
    pub(super) fn business_bot_error(&self) -> Option<String> {
        self.window_session().and_then(|s| {
            s.settings
                .business_extra
                .connected_bot
                .error()
                .map(str::to_string)
        })
    }

    /// Take the connected bot into the draft once TDLib reported it.
    fn fill_chatbot_draft(&self, draft: &mut ChatbotDraft) {
        let Some(server) = self.reported_bot() else {
            return;
        };
        apply_server_bot(draft, server);
    }

    /// What TDLib reported for the connected bot (`Some(None)`: none), or
    /// `None` while it has not.
    fn reported_bot(&self) -> Option<Option<ConnectedBot>> {
        self.server_bot()
            .or_else(|| self.window_client().is_none().then_some(None))
    }

    /// Frame upkeep of the open Chatbots screen: while its draft waits for
    /// the connected bot it is filled from the fetch the moment that
    /// answers (a pure function of the fetch, so an answer that comes late,
    /// or after a save, still lands). A fetch that is idle is asked for
    /// once; a failed one shows its Retry and is asked only by it.
    pub(super) fn business_bot_upkeep(&mut self, cx: &mut Context<Self>) {
        let waiting = self
            .business_mut()
            .and_then(|d| d.screen.chatbot_mut())
            .is_some_and(|draft| !draft.bot.is_loaded());
        if !waiting {
            return;
        }
        if let Some(live) = self.window_client_mut() {
            let _ = live.driver.ensure_connected_bot();
        }
        let Some(server) = self.reported_bot() else {
            return;
        };
        if let Some(draft) = self.business_mut().and_then(|d| d.screen.chatbot_mut()) {
            apply_server_bot(draft, server);
            cx.notify();
        }
    }

    fn business_bot_usable(&self, user_id: i64) -> bool {
        self.window_session()
            .and_then(|s| s.users.get(&user_id))
            .is_some_and(|u| u.is_bot && u.can_connect_to_business)
    }

    fn business_bot_name(&self, user_id: i64) -> (String, String) {
        self.window_session()
            .and_then(|s| s.users.get(&user_id))
            .map_or_else(
                || {
                    (
                        tr_with(keys::Q_MEDIA_BOT_3, &[("user_id", &user_id.to_string())]),
                        String::new(),
                    )
                },
                |u| (u.display_name(), u.username.clone()),
            )
    }

    fn business_found_bots(
        &self,
        username: &Entity<gpui_kit::component::input::InputState>,
        cx: &App,
    ) -> FoundView {
        let Some(lookup) = self
            .window_session()
            .map(|s| &s.settings.business_extra.lookup)
        else {
            return FoundView::Nothing;
        };
        let text = username.read(cx).value().to_string();
        let Some(query) = parse_username_query(&text) else {
            return FoundView::Nothing;
        };
        if lookup.query.is_empty() {
            return FoundView::Nothing;
        }
        // Typing on while the lookup is debounced: the results on hand are
        // for the previous text.
        if lookup.query != query {
            return FoundView::Loading;
        }
        if !lookup.done() {
            return FoundView::Loading;
        }
        let exact = lookup.exact.data().copied().flatten();
        let bots = merge_found_bots(exact, lookup.mine.items(), lookup.global.items(), |id| {
            self.business_bot_usable(id)
        });
        if !bots.is_empty() {
            return FoundView::Bots(bots);
        }
        if let Some(error) = lookup.error() {
            return FoundView::Failed(error.to_string());
        }
        let exact_bot = exact
            .and_then(|id| self.window_session()?.users.get(&id))
            .is_some_and(|u| u.is_bot);
        if exact_bot {
            FoundView::Unsupported
        } else {
            FoundView::Missing
        }
    }

    pub(super) fn add_business_bot(&mut self, user_id: i64, cx: &mut Context<Self>) {
        let (name, _) = self.business_bot_name(user_id);
        if let Some(bot) = self.business_mut().and_then(|d| d.screen.chatbot_mut()) {
            bot.bot = BotLink::Connected(user_id);
            if bot.notice == BotNotice::ConfirmLeave {
                bot.notice = BotNotice::None;
            }
        }
        self.business_note(
            tr_with(keys::CHATBOTS_ADDED_SUCCESS, &[("bot", &name.to_string())]),
            cx,
        );
    }

    fn remove_business_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(bot) = self.business_mut().and_then(|d| d.screen.chatbot_mut()) {
            bot.bot = BotLink::Empty;
            bot.recipients = BusinessRecipients::everyone();
            bot.rights = BotRights::default();
            let input = bot.username.clone();
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        if let Some(live) = self.window_client_mut() {
            let _ = live.driver.lookup_business_bot("");
        }
        cx.notify();
    }

    pub(super) fn set_business_bot_right(
        &mut self,
        right: BotRight,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let committed = self
            .dialogs
            .business_dialog
            .as_ref()
            .and_then(|d| d.screen.chatbot())
            .and_then(|b| b.bot.connected());
        let name = committed.map(|id| self.business_bot_name(id).0);
        if let Some(bot) = self.business_mut().and_then(|d| d.screen.chatbot_mut()) {
            let was = bot.rights;
            bot.rights.set(right, on);
            let warning = BotRights::warning(&was, &bot.rights).map(|text| {
                text.replace(
                    "{bot}",
                    name.as_deref().unwrap_or(tr(keys::Q_MEDIA_THIS_BOT)),
                )
            });
            match warning {
                Some(text) => bot.notice = BotNotice::Warning(text),
                None if matches!(bot.notice, BotNotice::Warning(_)) => {
                    bot.notice = BotNotice::None;
                }
                None => {}
            }
        }
        cx.notify();
    }

    fn business_bot_row(&self, user_id: i64, can_add: bool, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let (name, username) = self.business_bot_name(user_id);
        div()
            .flex()
            .items_center()
            .gap_2()
            .py_1()
            .child(self.business_avatar(user_id, &name))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_sm().truncate().child(name.clone()))
                    .when(!username.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(format!("@{username}")),
                        )
                    }),
            )
            .when(can_add, |this| {
                this.child(
                    Button::new(("business-bot-add", user_id as u64))
                        .label(tr(keys::CHATBOTS_ADD))
                        .primary()
                        .small()
                        .accessibility_label(tr_with(
                            keys::Q_MEDIA_ADD_3,
                            &[("name", &name.to_string())],
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.add_business_bot(user_id, cx);
                        })),
                )
            })
    }

    fn business_bot_rights(&self, rights: BotRights, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let mut block = div().flex().flex_col().gap_1().child(
            div()
                .text_sm()
                .font_semibold()
                .child(tr(keys::CHATBOTS_PERMISSIONS_TITLE)),
        );
        for (group, (title, list)) in RIGHT_GROUPS.iter().enumerate() {
            if let Some(title) = title {
                block = block.child(
                    div()
                        .pt_1()
                        .text_xs()
                        .font_semibold()
                        .text_color(muted)
                        .child(*title),
                );
            }
            // "Read Messages" is always granted (tdesktop disables it).
            if group == 0 {
                block = block.child(
                    Checkbox::new("business-bot-right-read")
                        .checked(true)
                        .disabled(true)
                        .label(tr(keys::CHATBOTS_READ))
                        .tooltip(tr(keys::RIGHTS_PERMISSION_CANT_EDIT)),
                );
            }
            for (index, (right, label)) in list.iter().enumerate() {
                let right = *right;
                block = block.child(
                    Checkbox::new(("business-bot-right", (group * 16 + index) as u64))
                        .checked(rights.has(right))
                        .label(*label)
                        .on_click(cx.listener(move |this, &on: &bool, _, cx| {
                            this.set_business_bot_right(right, on, cx);
                        })),
                );
            }
        }
        block
    }

    pub(super) fn business_chatbots_body(&mut self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let Some((username, committed, rights, loaded, notice)) = self
            .dialogs
            .business_dialog
            .as_ref()
            .and_then(|d| d.screen.chatbot())
            .map(|b| {
                (
                    b.username.clone(),
                    b.bot.connected(),
                    b.rights,
                    b.bot.is_loaded(),
                    b.notice.clone(),
                )
            })
        else {
            return div();
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_sm().text_color(muted).child(about()));
        if !loaded {
            return match self.business_bot_error() {
                // The request failed: say so, with a Retry, instead of
                // "Loading…" with nothing on its way.
                Some(error) => body.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(error))
                        .child(
                            Button::new("business-bot-retry")
                                .label(tr(keys::Q_CHAT_RETRY))
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(live) = this.window_client_mut() {
                                        let _ = live.driver.retry_connected_bot();
                                    }
                                    cx.notify();
                                })),
                        ),
                ),
                None => body.child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(tr(keys::Q_MEDIA_LOADING)),
                ),
            };
        }
        if let BotNotice::Warning(warning) = notice.clone() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().warning)
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr(keys::CHATBOTS_WARNING_TITLE)),
                    )
                    .child(div().text_sm().child(warning))
                    .child(
                        div().flex().justify_end().child(
                            Button::new("business-bot-warning-ok")
                                .label(tr(keys::BOX_OK))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(bot) =
                                        this.business_mut().and_then(|d| d.screen.chatbot_mut())
                                    {
                                        bot.notice = BotNotice::None;
                                    }
                                    cx.notify();
                                })),
                        ),
                    ),
            );
        }
        if notice == BotNotice::ConfirmLeave {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(tr(keys::CHATBOTS_LEAVE_WITHOUT_ADDED_TITLE)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .child(tr(keys::CHATBOTS_LEAVE_WITHOUT_ADDED_TEXT)),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("business-bot-stay")
                                    .label(tr(keys::CANCEL))
                                    .ghost()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(bot) =
                                            this.business_mut().and_then(|d| d.screen.chatbot_mut())
                                        {
                                            bot.notice = BotNotice::None;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("business-bot-leave")
                                    .label(tr(keys::BOX_LEAVE))
                                    .primary()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        // Clearing the field drops the found bots,
                                        // so leaving no longer asks.
                                        if let Some(bot) =
                                            this.business_mut().and_then(|d| d.screen.chatbot_mut())
                                        {
                                            let input = bot.username.clone();
                                            input.update(cx, |input, cx| {
                                                input.set_value("", window, cx)
                                            });
                                        }
                                        this.business_back(window, cx);
                                    })),
                            ),
                    ),
            );
        }
        let found = self.business_found_bots(&username, cx);
        match committed {
            Some(bot) => body = body.child(self.business_bot_row(bot, false, cx)),
            None => {
                body = body.child(Input::new(&username).aria_label(tr(keys::Q_MEDIA_BOT_USERNAME)));
                match &found {
                    FoundView::Loading => {
                        body = body.child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .child(tr(keys::Q_MEDIA_SEARCHING)),
                        );
                    }
                    FoundView::Bots(bots) => {
                        for bot in bots {
                            body = body.child(self.business_bot_row(*bot, true, cx));
                        }
                    }
                    FoundView::Missing => {
                        body = body.child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .text_center()
                                .child(tr(keys::CHATBOTS_NOT_FOUND)),
                        );
                    }
                    FoundView::Unsupported => {
                        body = body.child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .text_center()
                                .child(tr(keys::CHATBOTS_NOT_SUPPORTED)),
                        );
                    }
                    FoundView::Failed(error) => {
                        let input = username.clone();
                        body = body.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_start()
                                .gap_2()
                                .child(div().text_sm().text_color(muted).child(error.clone()))
                                .child(
                                    Button::new("business-bot-lookup-retry")
                                        .label(tr(keys::Q_CHAT_RETRY))
                                        .small()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let text = input.read(cx).value().to_string();
                                            if let Some(live) = this.window_client_mut() {
                                                let _ = live.driver.lookup_business_bot(&text);
                                            }
                                            cx.notify();
                                        })),
                                ),
                        );
                    }
                    FoundView::Nothing => {}
                }
            }
        }
        body = body
            .child(div().text_xs().text_color(muted).child(add_about()))
            .child(self.business_recipients_section(Recipients::Bot, cx));
        // Rights show for the added bot, or the first one found.
        let shown = committed.or(match &found {
            FoundView::Bots(bots) => bots.first().copied(),
            _ => None,
        });
        if shown.is_some() {
            body = body.child(self.business_bot_rights(rights, cx));
        }
        if committed.is_some() {
            body = body.child(
                crate::ui::pressable::action_row(
                    "business-bot-remove",
                    None,
                    tr(keys::CHATBOTS_REMOVE_BOT),
                    true,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.remove_business_bot(window, cx);
                })),
            );
        }
        body
    }

    /// Save of the chatbot screen (when it is left). Found but not added
    /// bots ask first (tdesktop's "No Bot Added").
    pub(super) fn save_business_chatbot(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Leave {
        let Some(draft) = self.business_mut().and_then(|d| d.screen.take_chatbot()) else {
            return Leave::Go(None);
        };
        let found = matches!(
            self.business_found_bots(&draft.username, cx),
            FoundView::Bots(_)
        );
        let ask =
            draft.bot.connected().is_none() && found && draft.notice != BotNotice::ConfirmLeave;
        let wanted = draft.bot.connected().map(|bot_user_id| ConnectedBot {
            bot_user_id,
            recipients: draft.recipients.clone(),
            rights: draft.rights,
        });
        let loaded = draft.bot.is_loaded();
        let base = draft.base.clone();
        if let Some(d) = self.business_mut() {
            d.screen.put_chatbot(draft);
        }
        if ask {
            if let Some(bot) = self.business_mut().and_then(|d| d.screen.chatbot_mut()) {
                bot.notice = BotNotice::ConfirmLeave;
            }
            cx.notify();
            return Leave::Stay;
        }
        // Untouched means unchanged from what the draft was built from:
        // the server's bot now may be this very save's, still on its way.
        if !loaded || wanted == base {
            return Leave::Go(None);
        }
        let previous = self.server_bot().flatten().map(|b| b.bot_user_id);
        self.business_send(tr(keys::Q_MEDIA_CHATBOT_SETTINGS), |driver| {
            driver.save_connected_bot(wanted.as_ref(), previous).is_ok()
        })
    }
}
