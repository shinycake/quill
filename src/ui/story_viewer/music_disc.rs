//! The music disc on a story with music (tdesktop `Media::Stories::MusicDisc`,
//! `media_stories_music.cpp`): a round button with the track's album cover
//! at the media's bottom-right corner, the track's name as its tooltip. A
//! click opens its menu: the name (a click copies it), "Add to Saved
//! Messages" and, when the track is not in your profile yet, "Add to
//! Profile". The story holds still while the menu is open. The sound
//! itself is already mixed into the story's video when it was posted.
#![deny(clippy::indexing_slicing)]

use super::*;
use crate::ui::status_note::StatusNote;
use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use quill::lang::{keys, tr};
use quill::telegram::envelope::AudioContent;

/// The disc's diameter.
const DISC: f32 = 40.;

/// What a disc menu entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiscAct {
    CopyName,
    AddToSaved,
    AddToProfile,
}

/// The track's name as tdesktop shows it (`FormatSongNameFor`).
pub(super) fn music_name(music: &AudioContent) -> String {
    quill::story_music::track_name(&music.title, &music.performer, &music.file_name)
}

impl QuillApp {
    /// The disc over the current story, when it has music.
    pub(super) fn story_music_disc(
        &self,
        item: &StoryViewerItem,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let music = item.music.as_ref()?;
        let name = music_name(music);
        let story = item.key();
        let roots = self.media_display_roots();
        let session = self.window_session();
        let cover = music.cover_file_id().and_then(|id| {
            session?
                .media
                .files
                .get(&id.0)
                .and_then(|file| file.usable_path())
                .and_then(|path| sandboxed_display_path(path, &roots))
        });
        let in_profile =
            session.is_some_and(|session| session.profile_audio_known(music.file_id) == Some(true));
        let mut acts = vec![DiscAct::AddToSaved];
        if !in_profile {
            acts.push(DiscAct::AddToProfile);
        }
        let face: AnyElement = match cover {
            Some(path) => img(crate::ui::image_budget::sized_media(
                &path,
                (px(DISC), px(DISC)),
                None,
                crate::ui::image_budget::Fit::Cover,
            ))
            .size_full()
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
            None => Icon::new(IconName::Music)
                .size(px(18.))
                .text_color(gpui_kit::white())
                .into_any_element(),
        };
        let owner = cx.entity().downgrade();
        let opened = owner.clone();
        let drawn_in = self.windows.in_place;
        let menu_name = name.clone();
        let button = Button::new(SharedString::from(format!(
            "story-music-{}-{}",
            story.0.0, story.1
        )))
        .debug_selector(|| "story-music-disc".into())
        .custom(
            ButtonCustomVariant::new(cx)
                .color(gpui_kit::black().opacity(0.55))
                .foreground(gpui_kit::white())
                .hover(gpui_kit::black().opacity(0.7))
                .active(gpui_kit::black().opacity(0.8)),
        )
        .size(px(DISC))
        .rounded_full()
        .p_0()
        .overflow_hidden()
        .border_2()
        .border_color(gpui_kit::white().opacity(0.85))
        .child(face)
        .tooltip(name.clone())
        .accessibility_label(name)
        .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, _, _| {
            let act = |act: DiscAct| {
                let owner = owner.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let _ = owner.update(cx, |this, cx| this.run_music_disc(act, story, cx));
                }
            };
            menu = menu
                .item(
                    PopupMenuItem::new(menu_name.clone())
                        .icon(IconName::Music)
                        .on_click(act(DiscAct::CopyName)),
                )
                .separator();
            for entry in &acts {
                let (label, icon) = match entry {
                    DiscAct::AddToSaved => (tr(keys::STORY_MUSIC_ADD_TO_SAVED), IconName::Bookmark),
                    DiscAct::AddToProfile | DiscAct::CopyName => {
                        (tr(keys::STORY_MUSIC_ADD_TO_PROFILE), IconName::User)
                    }
                };
                menu = menu.item(PopupMenuItem::new(label).icon(icon).on_click(act(*entry)));
            }
            menu
        })
        // The story holds still while the menu is open, and the menu
        // learns whether the track is in your profile.
        .on_open_change(move |open, _, cx| {
            let open = *open;
            let _ = opened.update(cx, |this, cx| {
                this.in_window_scope(drawn_in, cx, |this, cx| {
                    this.stories.with_viewer_ui(|ui| ui.menu.set(story, open));
                    if open && let Some(live) = this.window_client_mut() {
                        live.driver.check_story_music(story.0, story.1);
                    }
                    cx.notify();
                });
            });
        });
        Some(
            div()
                .absolute()
                .right(px(10.))
                .bottom(px(10.))
                // A press on the disc is not the media's hold-to-pause.
                .swallow_press()
                .child(button)
                .into_any_element(),
        )
    }

    fn run_music_disc(&mut self, act: DiscAct, story: (ChatId, i32), cx: &mut Context<Self>) {
        let Some(name) = self
            .stories
            .viewer
            .current()
            .filter(|item| item.key() == story)
            .and_then(|item| item.music.as_ref())
            .map(music_name)
        else {
            return;
        };
        let note = match (act, self.window_client_mut()) {
            (DiscAct::CopyName, _) => {
                cx.write_to_clipboard(ClipboardItem::new_string(name));
                StatusNote::info(tr(keys::TEXT_COPIED))
            }
            (DiscAct::AddToSaved, Some(live)) => {
                match live.driver.send_story_music_to_saved(story.0, story.1) {
                    Ok(_) => StatusNote::silent(tr(keys::Q_CHAT_SAVED_TO_SAVED_MESSAGES)),
                    Err(_) => StatusNote::error(tr(keys::Q_CHAT_COULD_NOT_SAVE_TO_YOUR)),
                }
            }
            (DiscAct::AddToProfile, Some(live)) => {
                match live.driver.save_story_music_to_profile(story.0, story.1) {
                    Ok(_) => StatusNote::silent(tr(keys::SAVED_MUSIC_ADDED)),
                    Err(_) => StatusNote::error(tr(keys::Q_CHAT_COULD_NOT_SAVE_TO_YOUR)),
                }
            }
            // The demo has no account to save to.
            (DiscAct::AddToSaved, None) => {
                StatusNote::info(tr(keys::Q_CHAT_SAVED_TO_SAVED_MESSAGES))
            }
            (DiscAct::AddToProfile, None) => StatusNote::info(tr(keys::SAVED_MUSIC_ADDED)),
        };
        self.set_note(note);
        cx.notify();
    }

    /// The current story's album cover, for the disc (a one-shot download,
    /// like other display chrome).
    pub(super) fn ensure_story_music_cover(&mut self) {
        let Some(cover) = self
            .stories
            .viewer
            .current()
            .and_then(|item| item.music.as_ref())
            .and_then(AudioContent::cover_file_id)
        else {
            return;
        };
        let Some(live) = self.window_client_mut() else {
            return;
        };
        let wanted = live
            .driver
            .session
            .media
            .files
            .get(&cover.0)
            .is_none_or(|file| file.usable_path().is_none() && !file.local.is_downloading_active());
        if wanted {
            let _ = live.driver.download_file(cover, 1);
        }
    }
}
