use super::super::app::QuillApp;
use super::super::scheduled::new_date_time_picker;
use crate::ui::scheduled::TimePicker;
use crate::ui::wall_clock::WallClock;
use gpui_kit::*;
use quill::ids::{ChatId, RequestId};
use quill::moderation::RestrictUntil;
use quill::telegram::envelope::{ChannelMemberStatus, ChatPermissions};

/// Slice G1: restrict/ban dialog (`setChatMemberStatus`, schema
/// 1.8.67, line 13592). `until` is how long it lasts: a preset or a date
/// and time picked with the same date picker as scheduled messages
/// (tdesktop `EditRestrictedBox::showRestrictUntil`).
pub struct RestrictDialog {
    pub(crate) chat_id: ChatId,
    pub(crate) user_id: i64,
    pub(crate) ban: bool,
    pub(crate) until: RestrictUntil,
    /// The custom date and time; shown while `until` is `Custom`.
    pub(crate) custom: TimePicker,
    /// Why the last Submit sent nothing.
    pub(crate) error: Option<RestrictRefusal>,
    /// What the person is now, which the box starts from.
    pub(crate) start: RestrictStart,
    /// Where the box's body is scrolled, which says whether more is below.
    pub(crate) scroll: ScrollHandle,
    /// Editing, or asking before a basic group is upgraded.
    pub(crate) step: RestrictStep,
    pub(crate) permissions: ChatPermissions,
    /// The last Submit: the box closes on its answer, stays on its error.
    pub(crate) submit: quill::state::Submit,
}

/// Where the box's knowledge of the person stands. Nothing can be edited or
/// saved before it is `Ready`, so a mute the box does not know about is never
/// lifted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestrictStart {
    /// The `getChatMember` out for this box (`GroupsState::box_lookup`).
    Asking(RequestId),
    /// The lookup failed: the reason, with Retry.
    Failed(String),
    /// What the person is; a ban needs no standing and says `Unknown`.
    Ready(ChannelMemberStatus),
}

/// Which page the box shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestrictStep {
    Editing,
    /// The group is basic: nothing is sent before the upgrade is confirmed.
    ConfirmUpgrade {
        until_date: i32,
    },
}

/// Why Submit sent nothing.
#[derive(Debug, Clone, Copy)]
pub enum RestrictRefusal {
    Time(TimeRefusal),
    /// An unrestricted member, and nothing switched off that the group
    /// allows: drawn only while that is still so.
    NothingSwitchedOff,
}

/// A custom end time refused before anything was sent; drawn only while the
/// picker still shows that pick, so correcting the time takes it off the box.
#[derive(Debug, Clone, Copy)]
pub struct TimeRefusal {
    /// What the picker showed when refused (`None`: nothing picked).
    pub(crate) picked: Option<i64>,
    pub(crate) reason: &'static str,
}

impl RestrictDialog {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<QuillApp>,
        chat_id: ChatId,
        user_id: i64,
        ban: bool,
        current: ChatPermissions,
    ) -> Self {
        // tdesktop opens the custom picker one day ahead.
        let tomorrow = WallClock::of(cx).now() + 86_400;
        Self {
            chat_id,
            user_id,
            ban,
            until: RestrictUntil::Forever,
            custom: new_date_time_picker(window, cx, tomorrow, 366 * 86_400),
            error: None,
            start: RestrictStart::Ready(ChannelMemberStatus::Unknown),
            scroll: ScrollHandle::new(),
            step: RestrictStep::Editing,
            permissions: current,
            submit: Default::default(),
        }
    }
}
