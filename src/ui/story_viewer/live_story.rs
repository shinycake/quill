//! The live story in the story viewer: joining it when it shows and
//! leaving when the viewer moves on (tdesktop `Controller::show` /
//! `unfocusReply` → `GroupCall::leave`), closing the viewer when the
//! stream ends, and the composer's and Stars button's actions.
//!
//! The story plays in its own receive-only slot (`calls.story_stream`)
//! beside any 1:1 call or video chat you are in, as tdesktop keeps video
//! streams apart from the current call (`registerVideoStream`).
#![deny(clippy::indexing_slicing)]

use super::live_state::{
    AfterStars, LiveDelete, LiveJoin, LiveStarsBox, SendAction, StarsBoxMode, StarsFlow,
    send_action,
};
use super::*;
use crate::ui::media_panel::PanelTab;
use crate::ui::status_note::StatusNote;
use crate::ui::stories_state::PanelKind;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use quill::calls::engine::StreamState;
use quill::lang::trn_with;
use quill::live_story::{DEFAULT_STARS, QUICK_STARS, comment_text};
use quill::paid_reaction::{SLIDER_STEPS, amount_for_step, step_for_amount};
use quill::premium_hub::group_digits;
use quill::state::{Session, unix_ms_now};
use quill::telegram::envelope::StoryContentView;

/// The live story under the viewer: `(poster, story)` when the current
/// item is one.
pub(super) fn live_item(item: Option<&StoryViewerItem>) -> Option<(ChatId, i32)> {
    item.filter(|item| item.live_call().is_some())
        .map(|item| (item.chat_id, item.story_id))
}

impl QuillApp {
    /// The live story to be watching: the one the viewer shows, else the
    /// one in Picture-in-Picture.
    pub(super) fn live_story_target(&self) -> Option<(ChatId, i32)> {
        let shown = if self.stories.viewer.is_open() {
            live_item(self.stories.viewer.current())
        } else {
            None
        };
        shown.or_else(|| self.live_pip_story())
    }

    fn live_session_mut(&mut self) -> Option<&mut Session> {
        self.session_mut()
    }

    /// Joins the live story the viewer shows and leaves the one it moved
    /// away from; one playing in Picture-in-Picture stays while the viewer
    /// shows no other. Runs on open, on every step and close, on the tick
    /// and when a live PiP goes.
    pub(in crate::ui) fn sync_live_story(&mut self, cx: &mut Context<Self>) {
        let target = self.live_story_target();
        let watching = self.stories.live.watching();
        if watching.is_some() && watching != target {
            self.leave_live_story_view(cx);
        }
        self.stories.live.drop_stale_refusal(target);
        if let Some(target) = target
            && self.stories.live.join == LiveJoin::Idle
        {
            self.join_watched_live_story(target, cx);
        }
        self.check_live_join_lost(cx);
        self.check_story_ended_before_call(cx);
        self.check_live_story_ended(cx);
    }

    /// Until its call is seen, the stream's end does not come through it
    /// (`check_live_story_ended`): a story that is no longer live (it
    /// ended, or was deleted) closes the viewer as an ended stream does.
    fn check_story_ended_before_call(&mut self, cx: &mut Context<Self>) {
        let Some((chat_id, story_id)) = self
            .stories
            .live
            .watching()
            .filter(|_| !self.stories.live.seen_call())
        else {
            return;
        };
        let still_live = self.session().is_some_and(|session| {
            session
                .stories
                .stories
                .get(&(chat_id.0, story_id))
                .is_some_and(|story| matches!(story.content, StoryContentView::Live { .. }))
        });
        if !still_live {
            self.close_story_viewer(cx);
        }
    }

    fn join_watched_live_story(&mut self, target: (ChatId, i32), cx: &mut Context<Self>) {
        let (chat_id, story_id) = target;
        let Some(live) = self.clients.live.as_mut() else {
            self.stories.live.watch_offline(target);
            cx.notify();
            return;
        };
        match live.driver.join_live_story(chat_id, story_id) {
            Ok(request) => self.stories.live.start_watching(target, request),
            Err(err) => {
                // Not watching: the viewer shows its "Join live" button
                // instead of an opening spinner nothing will end.
                self.stories.live.refuse(target);
                self.set_note(crate::ui::calls::join_error_note(
                    err,
                    keys::Q_MEDIA_COULD_NOT_JOIN_THE_LIVE,
                ));
            }
        }
        cx.notify();
    }

    /// The join's `getGroupCall` is gone and no tracker came out of it (it
    /// failed, or the driver dropped the join): refused, so the viewer
    /// shows "Join live" instead of the opening spinner.
    fn check_live_join_lost(&mut self, cx: &mut Context<Self>) {
        let Some((target, request)) = self.stories.live.joining() else {
            return;
        };
        let Some(live) = self.clients.live.as_ref() else {
            return;
        };
        let session = &live.driver.session;
        if session.requests.get(request).is_some()
            || session.live_call().is_some()
            || session.calls.pending_live_story_join.is_some()
        {
            return;
        }
        self.stories.live.refuse(target);
        self.set_note(StatusNote::error(tr(keys::Q_MEDIA_COULD_NOT_JOIN_THE_LIVE)));
        cx.notify();
    }

    /// tdesktop closes the viewer when the stream's call finishes or fails.
    fn check_live_story_ended(&mut self, cx: &mut Context<Self>) {
        if self.stories.live.watching().is_none() {
            return;
        }
        let Some(session) = self.session() else {
            return;
        };
        if session.stories.live.is_none() {
            return;
        }
        match session.live_call() {
            Some(call) if call.media.stream_state() == StreamState::Ended => {
                self.close_story_viewer(cx);
            }
            Some(_) => self.stories.live.mark_call_seen(),
            None if self.stories.live.seen_call() => self.close_story_viewer(cx),
            None => {}
        }
    }

    /// Leaves the live story (pending Stars are dropped) and frees its
    /// picture.
    pub(super) fn leave_live_story_view(&mut self, cx: &mut Context<Self>) {
        if self.stories.live.watching().is_none() {
            return;
        }
        self.stories.live.join = LiveJoin::Idle;
        if let Some(live) = self.clients.live.as_mut() {
            let _ = live.driver.leave_live_story();
        } else if let Some(session) = self.clients.demo.as_deref_mut() {
            session.end_live_story();
        }
        // The player's images leave every window's atlas with it.
        if let Some(player) = self.stories.live.player.take() {
            player.release_live(cx);
        }
        // The emoji panel the comment field opened goes with it.
        if self.stories.viewer_ui().reply_open() {
            self.end_story_reply(cx);
        }
        self.stories.live.reset();
    }

    /// Per tick: commit Stars whose Undo time is over and pick up new Star
    /// effects.
    pub(super) fn live_story_tick(&mut self, cx: &mut Context<Self>) {
        self.sync_live_story(cx);
        if self.stories.live.watching().is_none() {
            return;
        }
        if let Some(live) = self.clients.live.as_mut() {
            live.driver.live_story_reaction_tick(unix_ms_now());
        }
        let now = self.stories.live.now();
        let effects = self
            .live_session_mut()
            .and_then(|s| s.stories.live.as_mut())
            .map(|live| std::mem::take(&mut live.effects))
            .unwrap_or_default();
        for effect in effects {
            self.stories.live.fly(effect.sender, effect.stars, now);
        }
        self.stories.live.prune_flying(now);
        // A new comment scrolls the list to it while the list is at its
        // newest; scrolled up, it stays put.
        let newest = self
            .session()
            .and_then(|s| s.calls.story_stream.as_ref())
            .and_then(|call| call.messages.last())
            .map(|message| message.message_id);
        if newest != self.stories.live.last_comment {
            let first = self.stories.live.last_comment.is_none();
            self.stories.live.last_comment = newest;
            if first || scrolled_to_bottom(&self.stories.live.scroll) {
                self.stories.live.scroll.scroll_to_bottom();
            }
        }
        self.ensure_live_custom_emoji_downloads();
    }

    /// The comments toggle.
    pub(super) fn toggle_live_comments(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self
            .live_session_mut()
            .and_then(|s| s.stories.live.as_mut())
        {
            live.comments.toggle();
        }
        cx.notify();
    }

    /// The pinned strip shows the comments again.
    pub(super) fn show_live_comments(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self
            .live_session_mut()
            .and_then(|s| s.stories.live.as_mut())
        {
            live.comments.show_from_pinned();
        }
        cx.notify();
    }

    /// Whether this is your own live story (tdesktop `canManage`).
    pub(super) fn live_story_admin(&self) -> bool {
        self.session()
            .and_then(|s| s.live_call())
            .is_some_and(|call| call.can_be_managed)
    }

    /// The send button (or Enter): send the comment, or open the Stars
    /// box when it needs more Stars (tdesktop `Reply::send`).
    pub(super) fn send_live_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let markup = self.live_comment_markup(cx);
        let text = comment_text(&markup).0;
        let Some(session) = self.session() else {
            return;
        };
        let price = session
            .live_call()
            .map_or(0, |call| call.paid_message_star_count);
        let admin = self.live_story_admin();
        let levels = session.live_levels();
        let chosen = self.stories.live.chosen_stars;
        match send_action(&levels, &text, chosen, price, admin) {
            SendAction::EditPrice => {
                self.open_live_stars_box(StarsBoxMode::Comment, 0, AfterStars::Nothing, cx);
            }
            SendAction::NeedsStars(required) => {
                self.open_live_stars_box(
                    StarsBoxMode::Comment,
                    required,
                    AfterStars::SendComment,
                    cx,
                );
            }
            SendAction::Send => {
                if text.trim().is_empty() {
                    return;
                }
                let stars = if admin { 0 } else { chosen };
                if self.session().is_some_and(|s| s.live_needs_top_up(stars)) {
                    let _ = self.live_top_up(stars, cx);
                    return;
                }
                let sent = match self.clients.live.as_mut() {
                    Some(live) => live.driver.send_live_story_comment(&markup, stars).is_ok(),
                    None => {
                        self.set_note(StatusNote::silent(tr(
                            keys::Q_MEDIA_DEMO_LIVE_STORIES_JOIN_WITH,
                        )));
                        false
                    }
                };
                if sent {
                    self.live_comment_sent(window, cx);
                } else {
                    self.surface_live_note();
                }
            }
        }
        cx.notify();
    }

    /// The comment went out: the field empties and the price goes back to a
    /// plain comment's (tdesktop does the same). Nothing is left for a
    /// top-up to reopen on.
    pub(super) fn live_comment_sent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stories.live.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.stories.live.chosen_stars = 0;
        // box-host: forgetting the flow opens nothing
        self.stories.live.stars = StarsFlow::Idle;
    }

    /// The driver's last refusal, in the status line.
    fn surface_live_note(&mut self) {
        if let Some(note) = self
            .session()
            .and_then(|s| s.stories.live.as_ref())
            .and_then(|live| live.note.clone())
        {
            self.set_note(StatusNote::info(note));
        }
    }

    /// A left click on the Stars button: one Star with the Undo toast; on
    /// your own live story it opens the box (tdesktop `Reply::paidReact`).
    pub(super) fn tap_live_stars(&mut self, cx: &mut Context<Self>) {
        if self.live_story_admin() {
            self.open_live_stars_box(StarsBoxMode::Admin, 0, AfterStars::Nothing, cx);
            return;
        }
        self.add_live_stars(QUICK_STARS, cx);
    }

    fn add_live_stars(&mut self, stars: i64, cx: &mut Context<Self>) {
        let now = unix_ms_now();
        if self.session().is_some_and(|s| s.live_needs_top_up(stars)) {
            let _ = self.live_top_up(stars, cx);
            return;
        }
        if let Some(live) = self.clients.live.as_mut() {
            if live.driver.add_live_story_reaction(stars, now).is_err() {
                self.surface_live_note();
            }
        } else if let Some(live) = self
            .clients
            .demo
            .as_deref_mut()
            .and_then(|s| s.stories.live.as_mut())
        {
            live.pending_reaction = Some(quill::live_story::PendingLiveReaction::add(
                live.pending_reaction,
                stars,
                now,
            ));
        }
        cx.notify();
    }

    /// Not enough Stars (tdesktop `MaybeRequestBalanceIncrease`): "N Stars
    /// Needed" and Quill's Stars top-up, the Stars box with its packs open.
    /// The comment or reaction stays for another try once the balance is
    /// up.
    /// Whether the top-up opened (it is refused for an agent's input).
    fn live_top_up(&mut self, stars: i64, cx: &mut Context<Self>) -> bool {
        // The Stars box is a payment surface: refused for an agent's input
        // (`open_stars` would say the same), and nothing opens behind it.
        if quill::agent::ui_driver::guard::refuse_hard_if_injecting(
            quill::agent::ui_driver::guard::HardSurface::Payments,
        ) {
            return false;
        }
        let have = self
            .session()
            .and_then(Session::live_spendable_stars)
            .unwrap_or(0);
        let needed = stars.saturating_sub(have).max(1);
        self.set_note(StatusNote::info(trn_with(
            keys::CREDITS_SMALL_BALANCE_TITLE,
            needed,
            &[("count", &group_digits(needed))],
        )));
        self.open_stars(cx);
        if let Some(live) = self.clients.live.as_mut() {
            live.driver.session.payments.hub.stars.expand_packs();
            let _ = live.driver.maybe_fetch_star_packs();
        } else if let Some(session) = self.clients.demo.as_deref_mut() {
            // box-host: open_stars above named the window
            session.payments.hub.stars.open();
            session.payments.hub.stars.expand_packs();
        }
        cx.notify();
        true
    }

    /// The toast's Undo.
    pub(super) fn undo_live_stars(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.clients.live.as_mut() {
            let _ = live.driver.undo_live_story_reaction();
        } else if let Some(live) = self
            .clients
            .demo
            .as_deref_mut()
            .and_then(|s| s.stories.live.as_mut())
        {
            live.pending_reaction = None;
        }
        cx.notify();
    }

    /// Opens the Stars box. `min` is the least it allows (the Stars a
    /// waiting comment needs); `then` sends that comment after (only a
    /// send that needs Stars asks for it).
    pub(super) fn open_live_stars_box(
        &mut self,
        mode: StarsBoxMode,
        min: i64,
        then: AfterStars,
        cx: &mut Context<Self>,
    ) {
        let max = self.session().map_or(2, Session::live_max_stars);
        let min = min.clamp(1, max);
        // A top-up the box waited on ends here; one for the same mode gives
        // its amount back, and its waiting comment.
        let kept = self
            .stories
            .live
            .stars
            .take_top_up()
            .filter(|(kept_mode, _)| *kept_mode == mode);
        let current = match kept.map(|(_, stars)| stars) {
            Some(stars) => stars,
            None if mode == StarsBoxMode::Comment => self.stories.live.chosen_stars,
            None => 0,
        };
        let start = if current > 0 { current } else { DEFAULT_STARS };
        let stars = start.clamp(min, max);
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(SLIDER_STEPS as f32)
                .step(1.)
                .default_value(step_for_amount(stars, max) as f32)
        });
        let account = self.windows.here().account;
        cx.subscribe(&slider, move |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            let max = this.account(account).map_or(2, Session::live_max_stars);
            if let Some(boxed) = this.stories.live.stars.boxed_mut() {
                boxed.stars = amount_for_step(value.end().round() as i64, max).max(boxed.min);
            }
            cx.notify();
        })
        .detach();
        self.stories.live.stars = StarsFlow::Box(LiveStarsBox {
            mode,
            stars,
            min,
            slider,
            then,
        });
        self.open_box(crate::ui::shell::DialogKind::LiveStoryStars);
        if let Some(live) = self.clients.live.as_mut() {
            // The balance under the button.
            let _ = live.driver.maybe_fetch_star_transactions();
        }
        cx.notify();
    }

    pub(super) fn close_live_stars_box(&mut self, cx: &mut Context<Self>) {
        // box-host: closing the flow opens nothing
        self.stories.live.stars = StarsFlow::Idle;
        cx.notify();
    }

    /// The box's button: the comment gets these Stars, or they are sent
    /// as a reaction.
    pub(super) fn submit_live_stars_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(boxed) = self.stories.live.stars.take_box() else {
            return;
        };
        if boxed.mode != StarsBoxMode::Admin
            && self
                .session()
                .is_some_and(|s| s.live_needs_top_up(boxed.stars))
        {
            if boxed.mode == StarsBoxMode::Comment {
                self.stories.live.chosen_stars = boxed.stars;
            }
            // The top-up carries the waiting comment; a refused top-up (an
            // agent's input) leaves nothing waiting.
            if self.live_top_up(boxed.stars, cx) {
                // box-host: the Stars box is closed; this only remembers
                // what to reopen it on after the top-up
                self.stories.live.stars = StarsFlow::TopUp {
                    mode: boxed.mode,
                    stars: boxed.stars,
                };
            }
            return;
        }
        match boxed.mode {
            StarsBoxMode::Admin => {}
            StarsBoxMode::Reaction => self.add_live_stars(boxed.stars, cx),
            StarsBoxMode::Comment => {
                self.stories.live.chosen_stars = boxed.stars;
                if boxed.then == AfterStars::SendComment {
                    self.send_live_comment(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// "Remove Stars" from the send button's menu.
    pub(super) fn clear_live_stars(&mut self, cx: &mut Context<Self>) {
        self.stories.live.chosen_stars = 0;
        // box-host: forgetting the flow opens nothing
        self.stories.live.stars = StarsFlow::Idle;
        cx.notify();
    }

    /// "Send message as...": who comments are sent as.
    pub(super) fn pick_live_sender(&mut self, sender: MessageSender, cx: &mut Context<Self>) {
        if let Some(live) = self.clients.live.as_mut() {
            if live.driver.set_live_story_sender(sender).is_err() {
                self.surface_live_note();
            }
        } else if let Some(call) = self
            .clients
            .demo
            .as_deref_mut()
            .and_then(|s| s.calls.story_stream.as_mut())
        {
            call.message_sender_id = Some(sender);
        }
        cx.notify();
    }

    /// Copy Text from a comment's menu.
    pub(super) fn copy_live_comment(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        cx.notify();
    }

    /// Delete from a comment's menu: the confirm box.
    pub(super) fn ask_delete_live_comment(
        &mut self,
        message_id: i32,
        sender: MessageSender,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .session()
            .map(|s| s.sender_label(sender))
            .unwrap_or_default();
        self.stories.live.delete = Some(LiveDelete {
            message_id,
            sender,
            name,
            report_spam: false,
            delete_all: false,
            ban: false,
        });
        self.open_box(crate::ui::shell::DialogKind::LiveStoryDelete);
        cx.notify();
    }

    pub(super) fn confirm_delete_live_comment(&mut self, cx: &mut Context<Self>) {
        let Some(delete) = self.stories.live.delete.take() else {
            return;
        };
        let all_from = delete.delete_all.then_some(delete.sender);
        if let Some(live) = self.clients.live.as_mut() {
            // tdesktop `deleteConfirmed`: Ban User bans the sender from the
            // channel, or blocks them on a user's live story, once the
            // delete went out.
            let result = live.driver.delete_live_story_comment_then_ban(
                delete.message_id,
                delete.report_spam,
                all_from,
                delete.ban.then_some(delete.sender),
            );
            match result {
                Ok(()) => {}
                Err(quill::connect::LiveDeleteFailed::Delete(_)) => {
                    self.set_note(StatusNote::error(tr(
                        keys::Q_MEDIA_COULD_NOT_SEND_THE_REQUEST,
                    )));
                }
                Err(quill::connect::LiveDeleteFailed::Ban(_)) => self.surface_live_note(),
            }
        } else if let Some(call) = self
            .clients
            .demo
            .as_deref_mut()
            .and_then(|s| s.calls.story_stream.as_mut())
        {
            call.messages.retain(|m| match all_from {
                Some(sender) => m.sender_id != sender,
                None => m.message_id != delete.message_id,
            });
        }
        cx.notify();
    }

    pub(in crate::ui) fn live_story_muted(&self) -> bool {
        self.clients.live.as_ref().is_some_and(|live| {
            live.driver
                .session
                .live_call()
                .is_some_and(|call| live.driver.group_call_playback_muted(call.id))
        })
    }

    /// The header's sound toggle (tdesktop's volume toggle): the story's
    /// sound only, not the call you are in.
    pub(in crate::ui) fn toggle_live_story_sound(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.clients.live.as_mut()
            && let Some(call_id) = live.driver.session.live_call().map(|c| c.id)
        {
            let muted = live.driver.group_call_playback_muted(call_id);
            if let Err(err) = live.driver.set_group_call_playback_muted(call_id, !muted) {
                self.set_note(StatusNote::error(err.to_string()));
            }
        }
        cx.notify();
    }

    /// The live overlay's Retry: join the watched story's call again.
    pub(super) fn retry_live_story(&mut self, cx: &mut Context<Self>) {
        if let Some((chat_id, story_id)) = self.stories.live.watching() {
            // The failed slot is left and joined afresh: the join waits
            // on its new request, so until the new call shows, its
            // absence is not the stream's end; a join that is refused
            // shows "Join live".
            self.join_live_story_from_viewer(chat_id, story_id, cx);
        }
    }

    /// An account switch leaves the live story: the outgoing account goes
    /// on in the background, where nothing could close the stream or stop
    /// its sound. A story in the PiP goes with it.
    pub(in crate::ui) fn leave_live_story_for_switch(&mut self, cx: &mut Context<Self>) {
        if self.live_pip_story().is_some() {
            self.close_live_pip(cx);
        }
        if self.stories.viewer.is_open() {
            self.close_story_viewer(cx);
        }
        self.leave_live_story_view(cx);
    }

    /// The emoji button opens the shared panel for the comment field
    /// (emoji only: tdesktop's video stream field takes no stickers or
    /// GIFs). Closing it lets the reply row go too.
    pub(super) fn toggle_live_emoji(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.stories.viewer_ui_mut() {
            open.open_reply();
        }
        self.toggle_story_reply_panel(PanelTab::Emoji, cx);
        if !self.story_reply_panel_active() {
            self.stories
                .with_viewer_ui(|open| open.close(PanelKind::Reply));
        }
    }
}

/// Whether the comments list shows its newest comment (within a couple of
/// pixels), so a new one may scroll it.
fn scrolled_to_bottom(scroll: &ScrollHandle) -> bool {
    let max = scroll.max_offset().y;
    -scroll.offset().y >= max - px(2.)
}
