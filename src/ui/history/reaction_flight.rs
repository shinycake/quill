//! A picked reaction flying to its chip (Telegram Desktop
//! `ReactionFlyAnimation::paintGetArea`): 300ms along a parabola that
//! peaks `reactionFlyUp` above, the picked emoji fading into the chip's
//! picture. The chip stays empty until it lands, then plays.
#![deny(clippy::indexing_slicing)]

use crate::ui::app::QuillApp;
use gpui_kit::*;
use quill::clock::Instant;
use quill::ids::{ChatId, MessageId};
use quill::power_saving;
use quill::state::ReactionChoice;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// `kFlyDuration`.
const FLY: Duration = Duration::from_millis(300);
/// `st::reactionFlyUp`.
const FLY_UP: f32 = 50.;
/// The size of the emoji picked in the menu strip (`reaction_cell`).
const PICKED: f32 = 22.;
/// A chip that was not drawn this long after the pick is off screen: the
/// flight is dropped.
const AIM_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug)]
pub(crate) enum FlightPath {
    /// Picked; its chip has not been drawn yet.
    Aimed {
        asked: Instant,
    },
    /// On its way to the chip's art box.
    Flying {
        to: Bounds<Pixels>,
        started: Instant,
    },
    Over,
}

/// One flight. Clones share where it is.
#[derive(Clone)]
pub(crate) struct ReactionFlight {
    chat_id: ChatId,
    message_id: MessageId,
    choice: ReactionChoice,
    from: Point<Pixels>,
    path: Rc<Cell<FlightPath>>,
    /// The chip's picture, handed over by the chip as it is drawn.
    picture: Rc<Cell<Option<Arc<RenderImage>>>>,
}

/// The height of the path at `t` in `0..=1`
/// (`Ui::ComputeFlyParabola`): from `from` to `to`, peaking `up` above.
fn parabola(from: f32, to: f32, up: f32, t: f32) -> f32 {
    let rise = to - from;
    let (a, b) = if rise == 0. {
        (4. * up, -4. * up)
    } else {
        let ratio = (rise.min(0.) - up) / rise;
        let root = (ratio * (ratio - 1.)).sqrt();
        let peak = if rise > 0. {
            ratio + root
        } else {
            ratio - root
        };
        let a = rise / (1. - 2. * peak);
        (a, rise - a)
    };
    a * t * t + b * t + from
}

/// What a chip awaiting its flight draws: nothing, but it says where it is.
pub(super) fn landing_spot(
    flight: ReactionFlight,
    picture: Option<Arc<RenderImage>>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let FlightPath::Aimed { asked } = flight.path.get() else {
                return;
            };
            let now = cx.background_executor().now();
            if now.saturating_duration_since(asked) > AIM_WAIT {
                flight.path.set(FlightPath::Over);
            } else {
                flight.picture.set(picture.clone());
                flight.path.set(FlightPath::Flying {
                    to: bounds,
                    started: now,
                });
            }
            // The window draws the flight from the next frame.
            window.request_animation_frame();
        },
    )
    .size_full()
}

impl QuillApp {
    /// Pick `choice` in the menu strip or the selector at `from`: an added
    /// reaction flies to its chip.
    pub(in crate::ui) fn pick_reaction(
        &mut self,
        chat_id: ChatId,
        message_id: MessageId,
        choice: ReactionChoice,
        from: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let adding = self
            .session()
            .and_then(|s| s.loaded_message(chat_id, message_id))
            .is_some_and(|message| !message.chosen_reaction(&choice));
        if !self.toggle_reaction(chat_id, message_id, choice.clone(), cx) || !adding {
            return;
        }
        if cx.reduce_motion()
            || power_saving::on(power_saving::Flag::EmojiChat)
            || power_saving::on(power_saving::Flag::ChatEffects)
        {
            return;
        }
        let asked = cx.background_executor().now();
        self.history.reaction_flight.set(Some(ReactionFlight {
            chat_id,
            message_id,
            choice,
            from,
            path: Rc::new(Cell::new(FlightPath::Aimed { asked })),
            picture: Rc::default(),
        }));
        self.notify_conversation(cx);
    }

    fn flight(&self) -> Option<ReactionFlight> {
        let flight = self.history.reaction_flight.take();
        self.history.reaction_flight.set(flight.clone());
        flight
    }

    /// The flight headed for this chip, while it is.
    pub(super) fn flight_to(
        &self,
        chat_id: ChatId,
        message_id: MessageId,
        choice: &ReactionChoice,
    ) -> Option<ReactionFlight> {
        self.flight().filter(|flight| {
            flight.chat_id == chat_id
                && flight.message_id == message_id
                && &flight.choice == choice
                && !matches!(flight.path.get(), FlightPath::Over)
        })
    }

    /// The flying emoji, over everything in the window.
    pub(in crate::ui) fn reaction_flight_layer(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let flight = self.flight()?;
        let FlightPath::Flying { to, started } = flight.path.get() else {
            return None;
        };
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(started);
        let t = elapsed.as_secs_f32() / FLY.as_secs_f32();
        if t >= 1. {
            flight.path.set(FlightPath::Over);
            // Its chip takes over.
            self.defer_screen(cx, |this, cx| {
                this.history.reaction_flight.set(None);
                this.notify_conversation(cx);
            });
            return None;
        }
        self.request_app_tick(60, cx);
        // The picked emoji lands in the middle half of the art box, which
        // the picture fills (`lshift`, `rshift`).
        let inset = f32::from(to.size.width) / 4.;
        let lerp = |from: f32, to: f32| from + (to - from) * t;
        let side = lerp(PICKED, f32::from(to.size.width) - 2. * inset);
        let left = lerp(
            f32::from(flight.from.x) - PICKED / 2.,
            f32::from(to.origin.x) + inset,
        );
        let top = parabola(
            f32::from(flight.from.y) - PICKED / 2.,
            f32::from(to.origin.y) + inset,
            FLY_UP,
            t,
        );
        let picture = flight.picture.take();
        flight.picture.set(picture.clone());
        let margin = inset * t;
        let at = |x: f32, y: f32| anchored().position(point(px(x), px(y)));
        Some(
            div()
                .child(
                    at(left, top).child(
                        div()
                            .debug_selector(|| "reaction-flight".into())
                            .size(px(side))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(1. - t)
                            .child(self.reaction_glyph(&flight.choice, side)),
                    ),
                )
                .children(picture.map(|frame| {
                    at(left - margin, top - margin).child(
                        img(ImageSource::Render(frame))
                            .size(px(side + 2. * margin))
                            .opacity(t),
                    )
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::parabola;

    #[test]
    fn the_path_ends_where_it_aims_and_peaks_above() {
        for (from, to) in [(400., 300.), (300., 400.), (300., 300.)] {
            assert!((parabola(from, to, 50., 0.) - from).abs() < 0.01);
            assert!((parabola(from, to, 50., 1.) - to).abs() < 0.01);
            let peak = (0..=100)
                .map(|i| parabola(from, to, 50., i as f32 / 100.))
                .fold(f32::MAX, f32::min);
            assert!(
                (peak - (from.min(to) - 50.)).abs() < 0.5,
                "{from} {to} {peak}"
            );
        }
    }
}
