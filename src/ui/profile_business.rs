//! Telegram Business rows of a user profile (business hours and
//! location) and the Fragment note of the phone row menu. Behaviour
//! follows tdesktop's `info_profile_actions.cpp` and
//! `info_profile_phone_menu.cpp`; see
//! `docs/decisions/codex-profile-business-rows.md`.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::fragment_link::text_with_link;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use quill::business_info::{
    self, BusinessInfo, OpeningHours, format_day, opens_in_text, week_minute,
};
use quill::lang::{keys, tr, tr_with};
use quill::local_time::{civil_local, now_unix, weekday_name};

/// Expanded schedule and chosen time zone of one profile's hours row.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct HoursView {
    pub(super) expanded: bool,
    /// Show the schedule in the business's own time zone.
    pub(super) business_time: bool,
}

/// The hours row's view, for the one profile it was set on: another
/// profile (or a user the panel moved to) starts folded in the viewer's
/// own zone.
#[derive(Default)]
pub(crate) struct BusinessHoursUi {
    view: Option<(i64, HoursView)>,
}

impl BusinessHoursUi {
    pub(super) fn of(&self, user_id: i64) -> HoursView {
        match self.view {
            Some((owner, view)) if owner == user_id => view,
            _ => HoursView::default(),
        }
    }

    pub(super) fn update(&mut self, user_id: i64, change: impl FnOnce(&mut HoursView)) {
        let mut view = self.of(user_id);
        change(&mut view);
        self.view = Some((user_id, view));
    }
}

/// The note under the phone row menu for an anonymous Fragment number
/// (`lng_info_mobile_context_menu_fragment_about`): the sentence with
/// "Fragment" as the link to the address from the app config.
pub(super) fn fragment_note_menu(
    menu: PopupMenu,
    muted: Hsla,
    url: String,
    app: WeakEntity<QuillApp>,
) -> PopupMenu {
    let label = format!(
        "{} {}.",
        tr(keys::Q_PEOPLE_THIS_NUMBER_IS_NOT_TIED),
        tr(keys::INFO_MOBILE_CONTEXT_MENU_FRAGMENT_ABOUT_LINK)
    );
    menu.separator().item(
        PopupMenuItem::element(move |_, cx| {
            div()
                .w(px(220.))
                .text_xs()
                .text_color(muted)
                .child(text_with_link(
                    "fragment-phone-note",
                    tr(keys::Q_PEOPLE_THIS_NUMBER_IS_NOT_TIED),
                    tr(keys::INFO_MOBILE_CONTEXT_MENU_FRAGMENT_ABOUT_LINK),
                    ".",
                    url.clone(),
                    app.clone(),
                    cx,
                ))
        })
        .accessibility_label(label),
    )
}

fn now_week_minute() -> u32 {
    let now = civil_local(now_unix());
    week_minute(now.weekday, now.hour, now.minute)
}

impl QuillApp {
    /// The business hours and location rows, in tdesktop's order (hours
    /// after the birthday and personal channel, location last).
    pub(super) fn business_rows(&self, user_id: i64, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(info) = self
            .window_session()
            .and_then(|s| s.user_full_info(user_id))
            .and_then(|i| i.extras.business.clone())
        else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if info.opening_hours.is_some() {
            rows.push(self.business_hours_row(user_id, &info, cx));
        }
        if let Some(location) = info.location.clone() {
            rows.push(self.business_location_row(&location, cx));
        }
        rows
    }

    pub(in crate::ui) fn business_location_row(
        &self,
        location: &business_info::BusinessLocation,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().secondary;
        let url = location.map_url();
        let address = location.address.clone();
        let value = if address.is_empty() {
            tr(keys::Q_PEOPLE_OPEN_ON_MAP).to_string()
        } else {
            address.clone()
        };
        div()
            .id("info-business-location")
            .flex()
            .flex_col()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .cursor_pointer()
            .role(gpui_kit::Role::Button)
            .aria_label(tr_with(
                keys::Q_PEOPLE_LOCATION,
                &[("value", &value.to_string())],
            ))
            .tab_index(0)
            .hover(move |style| style.bg(hover))
            .child(super::bidi_line::aligned_block(value).text_sm())
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(tr(keys::INFO_LOCATION_LABEL)),
            )
            .on_click(cx.listener(move |this, _, _, cx| match &url {
                Some(url) => {
                    this.open_web_link(url, tr(keys::Q_PEOPLE_COULDNT_OPEN_THE_MAP), cx);
                }
                None => this.copy_profile_text(
                    &address,
                    tr(keys::Q_PEOPLE_ADDRESS_COPIED_TO_CLIPBOARD),
                    cx,
                ),
            }))
            .test_support()
            .into_any_element()
    }

    fn business_hours_row(
        &self,
        user_id: i64,
        info: &BusinessInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ui = self.dialogs.business_hours.of(user_id);
        let distinct = info.has_distinct_local_hours();
        let use_business = ui.business_time && distinct;
        let expanded = ui.expanded;
        let shown: OpeningHours = if use_business {
            info.opening_hours.clone()
        } else {
            info.local_opening_hours
                .clone()
                .or(info.opening_hours.clone())
        }
        .unwrap_or_default();
        let local_minute = now_week_minute();
        let until_open = info.minutes_until_open(local_minute);
        let is_open = until_open == Some(0);
        let today = usize::from(civil_local(now_unix()).weekday.min(6));
        let days = shown.days();
        // Today's hours only mean something when the shown schedule is in
        // the viewer's zone; otherwise expanded view lists every day.
        let timing = match until_open {
            Some(n) if n > 0 && !expanded => opens_in_text(n),
            _ => days
                .get(today)
                .map(format_day)
                .unwrap_or_default()
                .replace('\n', ", "),
        };
        let theme = cx.theme();
        let (muted, hover, border) = (theme.muted_foreground, theme.secondary, theme.border);
        let state_color = if is_open { theme.success } else { theme.danger };
        let state = if until_open.is_none() {
            None
        } else if is_open {
            Some(tr(keys::PROFILE_OPEN_APP_SHORT))
        } else {
            Some(tr(keys::INFO_WORK_CLOSED))
        };
        let switch_label = if use_business {
            tr(keys::INFO_HOURS_MY_TIME)
        } else {
            tr(keys::INFO_HOURS_LOCAL_TIME)
        };
        let mut column = div()
            .id("info-business-hours")
            .flex()
            .flex_col()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(border)
            .cursor_pointer()
            .role(gpui_kit::Role::Button)
            .aria_label(tr_with(
                keys::Q_PEOPLE_BUSINESS_HOURS,
                &[
                    ("unwrap_or", (state.unwrap_or("hours"))),
                    ("timing", &timing.to_string()),
                ],
            ))
            .tab_index(0)
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.dialogs
                    .business_hours
                    .update(user_id, |view| view.expanded = !view.expanded);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap_2()
                    .text_sm()
                    .child(div().when_some(state, |this, state| {
                        this.text_color(state_color).child(state)
                    }))
                    .child(div().text_color(muted).child(timing)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .text_xs()
                    .text_color(muted)
                    .child(tr(keys::INFO_HOURS_LABEL))
                    .when(distinct, |this| {
                        this.child(
                            div()
                                .id("info-business-hours-zone")
                                .cursor_pointer()
                                .text_color(cx.theme().accent_foreground)
                                .child(switch_label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.dialogs.business_hours.update(user_id, |view| {
                                        view.business_time = !use_business;
                                        view.expanded = true;
                                    });
                                    cx.notify();
                                })),
                        )
                    }),
            );
        if expanded {
            let mut list = div().flex().flex_col().gap_1().pt_2().text_sm();
            for (index, day) in days.iter().enumerate() {
                let bold = index == today;
                list = list.child(
                    div()
                        .flex()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .when(bold, |this| this.font_weight(FontWeight::SEMIBOLD))
                                .child(weekday_name(index as u8)),
                        )
                        .child(div().text_right().child(format_day(day))),
                );
            }
            column = column.child(list);
        }
        column.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::BusinessHoursUi;

    #[test]
    fn another_profile_starts_folded_in_the_viewers_zone() {
        let mut ui = BusinessHoursUi::default();
        ui.update(1, |view| {
            view.expanded = true;
            view.business_time = true;
        });
        assert!(ui.of(1).expanded && ui.of(1).business_time);
        assert_eq!(ui.of(2), Default::default());
        ui.update(2, |view| view.expanded = true);
        assert_eq!(ui.of(1), Default::default(), "the first one was replaced");
    }
}
