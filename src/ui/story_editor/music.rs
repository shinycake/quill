//! Music in the story editor (tdesktop's "Audio" media button and
//! `AudioDiscButton`): the picked track shows as a disc beside the
//! canvas's bottom corner in Paint. A click on it opens the music card: the
//! track's name, its timeline (how loud it is along its length, with the
//! kept range between two handles), its volume and Remove Audio. A story
//! of clips lasts at least as long as the kept range; the track itself is
//! mixed in when the story is posted (`quill::story_music`).
//!
//! The range and the volume are the pick's own (`StoryMusicPick::trim`), so
//! they go with it into the post and the draft; the timeline's pointer
//! rules are `quill::video_timeline::Timeline`'s, as the video strip's are.
#![deny(clippy::indexing_slicing)]

use super::bars::menu_card;
use super::video::StripDrag;
use super::video_strip::{STRIP_HEIGHT, STRIP_WIDTH, paint_range};
use super::{Panel, StoryEditor};
use crate::ui::app::QuillApp;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::*;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Icon, Sizable, StyledExt};
use gpui_kit::*;
use quill::lang::{keys, tr};
use quill::story_music::{StoryMusicPick, StoryMusicSlot};
use quill::story_video::MAX_LENGTH_MS;
use quill::video_edit::VideoEdits;
use quill::video_timeline::{Grab, Moved, Timeline};
use std::sync::Arc;

/// The disc's diameter (the video lock button's).
const DISC: f32 = 40.;
/// The shortest music a story takes: its length goes out in whole seconds.
const MIN_MUSIC_MS: i64 = 1_000;

/// The track's timeline. The whole range moves by its middle, so it opens
/// on the part the pick keeps.
fn timeline(music: &StoryMusicPick) -> Timeline {
    let duration = music.duration_ms();
    let kept = music.kept();
    let edits = VideoEdits {
        from_ms: kept.from_ms,
        till_ms: kept.till_ms,
        cover_ms: kept.from_ms,
        ..VideoEdits::full(duration)
    };
    Timeline {
        width: STRIP_WIDTH,
        ..Timeline::new(duration, MAX_LENGTH_MS, MIN_MUSIC_MS, &edits)
    }
}

/// The volume slider of the music card, made with the account's screen.
pub(in crate::ui) fn volume_slider(cx: &mut Context<QuillApp>) -> Entity<SliderState> {
    let slider = cx.new(|_| {
        SliderState::new()
            .min(0.0)
            .max(100.0)
            .step(1.0)
            .default_value(100.0)
            .label(tr(keys::Q_MEDIA_PIP_VOLUME))
    });
    cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
        this.set_story_music_volume(f64::from(value.end()) / 100.0, cx);
    })
    .detach();
    slider
}

impl StoryEditor {
    /// The music card opens in Paint, in place of whatever was open.
    fn toggle_music_card(&mut self) {
        self.music_drag = StripDrag::Idle;
        self.panel = if self.panel == Panel::Music {
            Panel::None
        } else {
            Panel::Music
        };
    }
}

impl QuillApp {
    /// The kept music's length in milliseconds, 0 without one.
    pub(super) fn story_music_ms(&self) -> i64 {
        self.stories
            .composer
            .music
            .picked()
            .map_or(0, |music| music.kept().length_ms())
    }

    fn story_music_mut(&mut self) -> Option<&mut StoryMusicPick> {
        match &mut self.stories.composer.music {
            StoryMusicSlot::Picked(pick) => Some(pick),
            StoryMusicSlot::Empty | StoryMusicSlot::Reading { .. } => None,
        }
    }

    pub(super) fn set_story_music_volume(&mut self, volume: f64, cx: &mut Context<Self>) {
        if let Some(music) = self.story_music_mut() {
            music.trim.volume = volume.clamp(0.0, 1.0);
            cx.notify();
        }
    }

    /// The picked track was read: in Paint its card opens over the disc,
    /// in place of the stickers panel its button is in.
    pub(in crate::ui) fn story_music_landed(&mut self, cx: &mut Context<Self>) {
        let opens = self.story_editor_in_front()
            && self.stories.editor.as_deref().is_some_and(|editor| {
                editor.mode.is_paint() && matches!(editor.panel, Panel::None | Panel::Media)
            });
        if !opens {
            return;
        }
        if self.story_editor_panel_active() {
            self.close_media_panel(cx);
        }
        if let Some(editor) = self.stories.editor.as_deref_mut() {
            editor.panel = Panel::None;
            editor.toggle_music_card();
        }
    }

    pub(super) fn toggle_story_music_card(&mut self, cx: &mut Context<Self>) {
        if self.story_editor_panel_active() {
            self.close_media_panel(cx);
        }
        if let Some(editor) = self.stories.editor.as_deref_mut() {
            editor.toggle_music_card();
        }
        cx.notify();
    }

    pub(super) fn remove_story_music(&mut self, cx: &mut Context<Self>) {
        self.stories.composer.music = StoryMusicSlot::Empty;
        if let Some(editor) = self.stories.editor.as_deref_mut()
            && editor.panel == Panel::Music
        {
            editor.toggle_music_card();
        }
        cx.notify();
    }

    /// The timeline was pressed `x` px from its left.
    pub(super) fn story_music_press(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(line) = self.stories.composer.music.picked().map(timeline) else {
            return;
        };
        // There is no playhead to grab: inside the range a press holds the
        // whole of it.
        let grabbed = line.grab_at(x);
        let (grab, shift) = match grabbed {
            Grab::Head => (
                Grab::Window,
                x - (line.x_at(line.from) + line.x_at(line.till)) / 2.0,
            ),
            grab => (grab, line.grab_shift(grab, x)),
        };
        let Some(editor) = self.stories.editor.as_deref_mut() else {
            return;
        };
        editor.music_drag = StripDrag::Holding { grab, shift };
        // Outside the range the press itself moves it there; anywhere else
        // only a drag does, so a click never nudges the range by a pixel's
        // worth of the track.
        if grabbed == Grab::Window {
            self.story_music_drag(x, cx);
        }
    }

    pub(super) fn story_music_drag(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(StripDrag::Holding { grab, shift }) = self
            .stories
            .editor
            .as_deref()
            .map(|editor| editor.music_drag)
        else {
            return;
        };
        let Some(music) = self.story_music_mut() else {
            return;
        };
        let mut line = timeline(music);
        if line.drag(grab, x - shift) == Moved::Nothing {
            return;
        }
        music.trim.from_ms = line.from;
        music.trim.till_ms = line.till;
        cx.notify();
    }

    pub(super) fn story_music_release(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.stories.editor.as_deref_mut()
            && editor.music_drag != StripDrag::Idle
        {
            editor.music_drag = StripDrag::Idle;
            cx.notify();
        }
    }

    /// The disc beside the canvas while a track is picked, in Paint.
    pub(super) fn story_editor_music_disc(
        &self,
        area: gpui_kit::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.stories.editor.as_deref()?;
        if !editor.mode.is_paint() {
            return None;
        }
        let name = self.stories.composer.music.picked()?.name();
        let canvas = super::canvas::CanvasView::fit(Bounds::new(Point::default(), area)).bounds;
        let button = Button::new("story-editor-music-disc")
            .icon(IconName::Music)
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(gpui_kit::black().opacity(0.45))
                    .foreground(gpui_kit::white())
                    .hover(gpui_kit::black().opacity(0.6))
                    .active(gpui_kit::black().opacity(0.7))
                    .shadow(false),
            )
            .size(px(DISC))
            .rounded_full()
            .border_2()
            .border_color(gpui_kit::white().opacity(0.85))
            .tooltip(name.clone())
            .accessibility_label(name)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_story_music_card(cx)));
        Some(
            div()
                .debug_selector(|| "story-editor-music-disc".into())
                .absolute()
                .left(super::canvas::beside(canvas, area, px(DISC)))
                .top(canvas.origin.y + canvas.size.height - px(DISC))
                .occlude()
                .child(button)
                .into_any_element(),
        )
    }

    /// The music card: the name and Remove Audio, the timeline with the
    /// kept range as text, and the volume.
    pub(super) fn story_editor_music_card(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let music = self.stories.composer.music.picked()?;
        let percent = (music.kept().volume * 100.0).round() as f32;
        let slider = self.stories.editor_music_volume.clone();
        if (slider.read(cx).value().end() - percent).abs() >= 0.5 {
            slider.update(cx, |slider, cx| slider.set_value(percent, window, cx));
        }
        let line = timeline(music);
        let faint = gpui_kit::white().opacity(0.7);
        let remove = tr(keys::PHOTO_EDITOR_AUDIO_REMOVE);
        Some(
            menu_card()
                .debug_selector(|| "story-editor-music-card".into())
                .occlude()
                .p_3()
                .gap_2()
                .child(
                    div()
                        .w(px(STRIP_WIDTH))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(IconName::Music).size(px(16.)).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_medium()
                                .child(music.name()),
                        )
                        .child(
                            Button::new("story-editor-music-remove")
                                .icon(IconName::Trash)
                                .small()
                                .custom(super::bars::on_layer(cx))
                                .tooltip(remove)
                                .accessibility_label(remove)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.remove_story_music(cx)),
                                ),
                        ),
                )
                .child(music_strip(line, music.peaks.clone(), cx))
                .child(
                    div()
                        .text_xs()
                        .text_color(faint)
                        .child(line.duration_label()),
                )
                .child(
                    div()
                        .w(px(STRIP_WIDTH))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(if percent > 0.0 {
                                IconName::Volume2
                            } else {
                                IconName::VolumeX
                            })
                            .size(px(16.))
                            .flex_none(),
                        )
                        .child(
                            // White in both themes, as the layer is dark in both.
                            Slider::new(&slider)
                                .horizontal()
                                .flex_1()
                                .bg(gpui_kit::white())
                                .text_color(gpui_kit::black()),
                        )
                        .child(
                            div()
                                .w(px(38.))
                                .flex_none()
                                .text_xs()
                                .text_right()
                                .text_color(faint)
                                .child(format!("{percent:.0}%")),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// The timeline itself: a bar for each part of the track, the kept range
/// over them, and the pointer.
fn music_strip(line: Timeline, peaks: Arc<[u8]>, cx: &mut Context<QuillApp>) -> AnyElement {
    let app = cx.entity().downgrade();
    let strip = canvas(
        move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            paint_peaks(bounds, &line, &peaks, window);
            paint_range(bounds, &line, window);
            window.set_cursor_style(CursorStyle::ResizeLeftRight, &hitbox);
            let origin = bounds.origin.x;
            let down = app.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && hitbox.is_hovered(window)
                {
                    let x = f32::from(event.position.x - origin);
                    let _ = down.update(cx, |this, cx| this.story_music_press(x, cx));
                }
            });
            let moved = app.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left)
                {
                    let x = f32::from(event.position.x - origin);
                    let _ = moved.update(cx, |this, cx| this.story_music_drag(x, cx));
                }
            });
            let up = app.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    let _ = up.update(cx, |this, cx| this.story_music_release(cx));
                }
            });
        },
    )
    .size_full();
    div()
        .id("story-editor-music-trim")
        .debug_selector(|| "story-editor-music-trim".into())
        .role(gpui_kit::Role::Group)
        .aria_label(tr(keys::Q_STORY_MUSIC_TRIM))
        .w(px(STRIP_WIDTH))
        .h(px(STRIP_HEIGHT))
        .child(strip)
        .into_any_element()
}

fn paint_peaks(bounds: Bounds<Pixels>, line: &Timeline, peaks: &[u8], window: &mut Window) {
    let (left, width) = line.strip();
    let height = f32::from(bounds.size.height);
    let origin = bounds.origin;
    window.paint_quad(fill(
        Bounds::new(
            point(origin.x + px(left), origin.y),
            size(px(width), bounds.size.height),
        ),
        gpui_kit::white().opacity(0.1),
    ));
    let each = width / peaks.len().max(1) as f32;
    for (index, peak) in peaks.iter().enumerate() {
        let tall = (f32::from(*peak) / 255.0 * (height - 10.0)).max(2.0);
        window.paint_quad(fill(
            Bounds::new(
                point(
                    origin.x + px(left + each * index as f32),
                    origin.y + px((height - tall) / 2.0),
                ),
                size(px((each - 1.0).max(1.0)), px(tall)),
            ),
            gpui_kit::white().opacity(0.75),
        ));
    }
}
