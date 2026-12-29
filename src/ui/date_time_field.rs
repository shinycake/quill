//! The kit's date and time picker, set up the way every Quill box uses it.
#![deny(clippy::indexing_slicing)]

use gpui_kit::component::date_picker::DatePickerState;
use gpui_kit::component::time_field::{HourCycle, TimePrecision};
use gpui_kit::{Context, Window};
use quill::lang::{keys, tr_with};
use quill::local_time::{CivilTime, month_name};
use quill::schedule::parse_picker_stamp;

/// A picker of a day and a minute, whose field reads "December 28, 2026 at
/// 21:42" in the app's language, on screen and to a screen reader.
pub(super) fn date_time_picker(
    window: &mut Window,
    cx: &mut Context<DatePickerState>,
) -> DatePickerState {
    DatePickerState::new(window, cx)
        .time_precision(TimePrecision::Minute)
        .hour_cycle(HourCycle::H23)
        .date_formatter(|value| {
            value
                .start()
                .and_then(|value| parse_picker_stamp(&value.strftime("%Y-%m-%d %H:%M").to_string()))
                .map_or_else(String::new, |time| field_text(&time))
        })
}

fn field_text(time: &CivilTime) -> String {
    let date = tr_with(
        keys::MONTH_DAY_YEAR,
        &[
            ("month", month_name(time.month)),
            ("day", &time.day.to_string()),
            ("year", &time.year.to_string()),
        ],
    );
    // 24-hour, like the time under the calendar.
    let time = format!("{:02}:{:02}", time.hour, time.minute);
    tr_with(
        keys::MEDIAVIEW_DATE_TIME,
        &[("date", &date), ("time", &time)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_spells_out_the_date() {
        let time = parse_picker_stamp("2026-12-08 21:05").expect("a stamp");
        assert_eq!(field_text(&time), "December 8, 2026 at 21:05");
    }
}
