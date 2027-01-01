//! Editing an owned set from the box: reorder, rename, delete a sticker or
//! the set, add a new image or an existing sticker (tdesktop
//! `api/api_stickers_creator.cpp`). Live sessions go through the connect
//! driver; the demo applies what it can to its own session.
use super::state::{CreateSticker, PickExisting};
use super::*;
use crate::ui::status_note::StatusNote;
use quill::ids::FileId;
use quill::lang::{keys, tr};
use quill::sticker_image::{Corners, prepared_sticker_image};
use quill::sticker_set_box::{
    EMOJI_REQUIRED_NOTE, MAX_EMOJIS, OPEN_FAILED_NOTE, emoji_or_default, joined_emojis,
    valid_set_name,
};
use quill::telegram::envelope::StickerFormat;
use std::path::PathBuf;

/// What the chooser says when a sticker cannot join the set
/// (`lng_stickers_set_is_full`, `lng_emoji_set_is_full`,
/// `lng_stickers_already_in_set`, `lng_emoji_already_in_set`).
fn full_note(kind: SetKind) -> &'static str {
    match kind {
        SetKind::Stickers => tr(keys::STICKERS_SET_IS_FULL),
        SetKind::Emoji => tr(keys::EMOJI_SET_IS_FULL),
    }
}

fn already_note(kind: SetKind) -> &'static str {
    match kind {
        SetKind::Stickers => tr(keys::STICKERS_ALREADY_IN_SET),
        SetKind::Emoji => tr(keys::EMOJI_ALREADY_IN_SET),
    }
}

impl QuillApp {
    /// "Edit Stickers" / "Reorder": cells drag to a new place.
    pub(super) fn begin_edit_stickers(&mut self, cx: &mut Context<Self>) {
        self.sticker_box.editing.begin_reordering();
        cx.notify();
    }

    /// "Done" in reorder mode.
    pub(super) fn finish_edit_stickers(&mut self, cx: &mut Context<Self>) {
        self.sticker_box.editing.finish_reordering();
        cx.notify();
    }

    /// A cell was dropped on the cell at `to`: the box reorders at once and
    /// TDLib hears the new position.
    pub(super) fn drop_sticker_in_set(
        &mut self,
        set_id: i64,
        file_id: FileId,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        let Some((_, _, _, stickers)) = self.viewed_set() else {
            return;
        };
        let Some(from) = stickers.iter().position(|s| s.file_id == file_id) else {
            return;
        };
        if let Some(live) = self.window_client_mut() {
            if live.driver.move_sticker_in_set(set_id, from, to).is_err() {
                self.set_note(StatusNote::error(tr(
                    keys::Q_MEDIA_COULDNT_MOVE_THE_STICKER,
                )));
            }
        } else if let Some(session) = self.window_demo_mut() {
            session.move_viewed_sticker(set_id, from, to);
        }
        cx.notify();
    }

    /// The ⋯ menu's "Edit name": the box with the current title.
    pub(super) fn open_rename_set(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self
            .window_session()
            .and_then(|s| s.stickers.sticker_set_view.as_ref())
            .and_then(|view| match &view.stage {
                StickerSetViewStage::Ready { title, .. } => Some(title.clone()),
                _ => None,
            })
            .unwrap_or_default();
        self.sticker_box
            .rename_input
            .update(cx, |input, cx| input.set_value(&title, window, cx));
        self.sticker_box.confirm = crate::ui::sticker_set_box::state::SetConfirm::Rename;
        cx.notify();
    }

    /// "Done" in the rename box; an empty or too long name is refused.
    pub(super) fn confirm_rename_set(&mut self, set_id: i64, cx: &mut Context<Self>) -> bool {
        let raw = self.sticker_box.rename_input.read(cx).value().to_string();
        let Some(title) = valid_set_name(&raw) else {
            return false;
        };
        if let Some(live) = self.window_client_mut() {
            if live.driver.rename_sticker_set(set_id, &title).is_err() {
                self.set_note(StatusNote::error(tr(keys::Q_MEDIA_COULDNT_RENAME_THE_SET)));
            }
        } else if let Some(session) = self.window_demo_mut()
            && let Some(view) = session.stickers.sticker_set_view.as_mut()
            && let StickerSetViewStage::Ready { title: current, .. } = &mut view.stage
        {
            *current = title;
        }
        self.sticker_box.confirm.close_rename();
        cx.notify();
        true
    }

    /// A cell's "Delete sticker": the confirmation box.
    pub(super) fn ask_delete_sticker(&mut self, item: StickerItem, cx: &mut Context<Self>) {
        self.sticker_box.confirm =
            crate::ui::sticker_set_box::state::SetConfirm::DeleteSticker(item);
        cx.notify();
    }

    /// "Delete" in that box.
    pub(super) fn confirm_delete_sticker(&mut self, set_id: i64, cx: &mut Context<Self>) {
        let Some(item) = self.sticker_box.confirm.close_delete_sticker() else {
            return;
        };
        if let Some(live) = self.window_client_mut() {
            if live
                .driver
                .remove_sticker_from_set(set_id, item.file_id)
                .is_err()
            {
                self.set_note(StatusNote::error(tr(
                    keys::Q_MEDIA_COULDNT_DELETE_THE_STICKER,
                )));
            }
        } else if let Some(session) = self.window_demo_mut()
            && let Some(view) = session.stickers.sticker_set_view.as_mut()
            && let StickerSetViewStage::Ready { stickers, .. } = &mut view.stage
        {
            stickers.retain(|s| s.file_id != item.file_id);
        }
        cx.notify();
    }

    /// "Remove" in "Delete for Everyone": the set is gone for good.
    pub(super) fn confirm_delete_set_everyone(&mut self, set_id: i64, cx: &mut Context<Self>) {
        self.sticker_box.confirm.close_delete_set();
        if let Some(live) = self.window_client_mut() {
            if live.driver.delete_owned_sticker_set(set_id).is_err() {
                self.set_note(StatusNote::error(tr(keys::Q_MEDIA_COULDNT_DELETE_THE_SET)));
            }
        } else {
            self.close_sticker_set_dialog(cx);
        }
        cx.notify();
    }

    /// "Remove" in "Delete for Myself": the set is uninstalled.
    pub(super) fn confirm_remove_set(&mut self, set_id: i64, cx: &mut Context<Self>) {
        self.sticker_box.confirm.close_remove_set();
        self.toggle_viewed_sticker_set(set_id, false, cx);
    }

    /// The sticker set box is on `set_id`: what a set's editor finishes
    /// is for the set the box shows, or for nothing.
    pub(super) fn sticker_box_shows(&self, set_id: i64) -> bool {
        self.window_session()
            .and_then(|s| s.stickers.sticker_set_view.as_ref())
            .is_some_and(|view| view.set_id == set_id)
    }

    /// "Create a New Sticker" / "Create a New Emoji": pick an image, then
    /// the photo editor on the sticker canvas.
    pub(super) fn begin_create_sticker(
        &mut self,
        set_id: i64,
        kind: SetKind,
        cx: &mut Context<Self>,
    ) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(keys::Q_MEDIA_CHOOSE_IMAGE).into()),
        });
        // The set is the account's own: no editor for it over another
        // account (`spawn_scoped` carries the screen).
        let task = self.spawn_scoped(cx, async move |this, cx| {
            let chosen = match picker.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.sticker_box.editing.finish_choosing();
                if let Some(path) = chosen {
                    this.edit_image_for_set(set_id, kind, &path, cx);
                }
                cx.notify();
            });
        });
        self.sticker_box.editing.begin_choosing(task);
        cx.notify();
    }

    /// Open `path` in the photo editor for the set: the image on a
    /// transparent square canvas (tdesktop `PrepareEditorState`).
    pub(in crate::ui) fn edit_image_for_set(
        &mut self,
        set_id: i64,
        kind: SetKind,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        self.decode_image_then(
            path.to_path_buf(),
            move |this, result, cx| this.edit_pixels_for_set(set_id, kind, result.ok(), cx),
            cx,
        );
    }

    /// The editor on `pixels` for the set, or the "Could not load image."
    /// toast when there are none or the editor refuses them.
    pub(super) fn edit_pixels_for_set(
        &mut self,
        set_id: i64,
        kind: SetKind,
        pixels: Option<image::RgbaImage>,
        cx: &mut Context<Self>,
    ) {
        let editor = pixels.and_then(|pixels| {
            super::super::photo_editor::PhotoEditor::for_set(pixels, set_id, kind)
        });
        match editor {
            // The pick or the decode outlived its box: the box shows
            // another set now (`claim_sticker_set_box`), whose "New
            // Sticker" this editor's Done would fill.
            Some(_) if !self.sticker_box_shows(set_id) => {}
            Some(editor) => self.viewer.photo_editor.open(editor),
            None => self.set_note(StatusNote::error(OPEN_FAILED_NOTE)),
        }
        cx.notify();
    }

    /// The editor's "Done" for a set image: fit it to the set's side, cut
    /// the corners and write it off the UI thread, then ask for its emoji.
    pub(in crate::ui) fn finish_set_image(
        &mut self,
        set_id: i64,
        kind: SetKind,
        job: super::super::photo_editor_set::SetRenderJob,
        corners: Corners,
        cx: &mut Context<Self>,
    ) {
        let task = self.run_off_ui_scoped_task(
            move || {
                let prepared = prepared_sticker_image(&job.render(), kind.image_side(), corners);
                super::super::edit_media_tools::write_edited_png(&prepared)
            },
            move |this, written, cx| {
                match written {
                    // The box moved to another set while it was written.
                    Some(path) if !this.sticker_box_shows(set_id) => {
                        this.sticker_box.editing.finish_writing();
                        let _ = std::fs::remove_file(path);
                    }
                    Some(path) => {
                        this.sticker_box.editing.begin_create(CreateSticker {
                            set_id,
                            kind,
                            preview: Some(path.clone()),
                            path,
                            format: StickerFormat::Webp,
                            emojis: Vec::new(),
                            video: None,
                        });
                    }
                    None => {
                        this.sticker_box.editing.finish_writing();
                        this.set_note(StatusNote::error(tr(keys::Q_MEDIA_COULDNT_SAVE_THE_IMAGE)))
                    }
                }
                cx.notify();
            },
            cx,
        );
        self.sticker_box.editing.begin_writing(task);
    }

    /// An emoji in the "New Sticker" box toggles on or off (at most seven).
    pub(super) fn toggle_create_emoji(&mut self, emoji: &str, cx: &mut Context<Self>) {
        if let Some(create) = self.sticker_box.editing.create_mut() {
            if let Some(index) = create.emojis.iter().position(|e| e == emoji) {
                create.emojis.remove(index);
            } else if create.emojis.len() < MAX_EMOJIS {
                create.emojis.push(emoji.to_string());
            }
        }
        cx.notify();
    }

    /// "Done" in the "New Sticker" box: upload and add; a video is encoded
    /// first (`video_create.rs`).
    pub(super) fn confirm_create_sticker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(create) = self.sticker_box.editing.create().cloned() else {
            return false;
        };
        if create.emojis.is_empty() {
            self.set_note(StatusNote::info(EMOJI_REQUIRED_NOTE));
            cx.notify();
            return false;
        }
        if let Some(job) = create.video.clone() {
            return self.encode_created_video(create, job, window, cx);
        }
        self.upload_created_sticker(create, cx)
    }

    /// Hand the finished file to TDLib and leave the box. When the request
    /// cannot go out the box stays on its naming stage, with the user's
    /// edited image and chosen emoji, so Done can be pressed again; returns
    /// whether the box was left.
    pub(super) fn upload_created_sticker(
        &mut self,
        create: CreateSticker,
        cx: &mut Context<Self>,
    ) -> bool {
        let emojis = joined_emojis(&create.emojis);
        if let Some(live) = self.window_client_mut() {
            let path = create.path.to_string_lossy().into_owned();
            if live
                .driver
                .add_new_sticker_to_set(create.set_id, &path, &emojis, create.format)
                .is_err()
            {
                self.set_note(StatusNote::error(
                    quill::sticker_set_box::UPLOAD_FAILED_NOTE,
                ));
                cx.notify();
                return false;
            }
        } else {
            self.set_note(StatusNote::silent(tr(
                keys::Q_MEDIA_DEMO_STICKERS_UPLOAD_WITH_LIVE,
            )));
        }
        self.sticker_box.editing.finish_upload();
        create.uploaded();
        cx.notify();
        true
    }

    /// "Add an Existing Sticker" / "Adapt from a Sticker": the chooser.
    pub(super) fn open_pick_existing(
        &mut self,
        set_id: i64,
        kind: SetKind,
        adapt: bool,
        cx: &mut Context<Self>,
    ) {
        self.sticker_box
            .editing
            .enter(super::state::SetEditing::Picking(PickExisting {
                set_id,
                kind,
                adapt,
            }));
        cx.notify();
    }

    /// The stickers the chooser offers: favorites, recent and the loaded
    /// sets, without the set being edited.
    pub(super) fn pick_candidates(&self, pick: PickExisting) -> Vec<StickerItem> {
        let Some(session) = self.window_session() else {
            return Vec::new();
        };
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        let library = &session.media.media_library;
        let sources: Vec<&StickerItem> = session
            .stickers
            .stickers
            .favorites
            .iter()
            .chain(&session.stickers.stickers.recent)
            .chain(library.values().flat_map(|items| items.iter()))
            .collect();
        for item in sources {
            if item.set_id == pick.set_id || !seen.insert(item.file_id) {
                continue;
            }
            // Emoji sets take custom emoji; sticker sets take stickers;
            // adapting takes stickers into an emoji set.
            let is_emoji = item.custom_emoji_id.is_some();
            let wanted = match (pick.kind, pick.adapt) {
                (SetKind::Emoji, false) => is_emoji,
                _ => !is_emoji,
            };
            if wanted {
                out.push(item.clone());
            }
        }
        out
    }

    /// A sticker was chosen: add it (or adapt it) to the set
    /// (`AdaptStickerToEmoji`).
    pub(super) fn pick_existing_sticker(
        &mut self,
        item: &StickerItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pick) = self.sticker_box.editing.pick() else {
            return;
        };
        // The chooser closes with the pick, which also ends any earlier
        // one still decoding or downloading.
        self.sticker_box
            .editing
            .enter(super::state::SetEditing::Idle);
        if !pick.adapt {
            self.add_existing_to_owned_set(pick.set_id, pick.kind, item, cx);
            return;
        }
        match item.format {
            // Animated stickers become emoji as they are.
            StickerFormat::Tgs => {
                self.add_existing_to_owned_set(pick.set_id, pick.kind, item, cx);
            }
            // A video sticker goes through the video editor; the chooser
            // stays while the file is still downloading.
            StickerFormat::Webm => {
                let emoji = emoji_or_default(&item.emoji).to_string();
                self.pick_video_for_set(pick, item.file_id, Some(emoji), window, cx);
            }
            StickerFormat::Webp | StickerFormat::Unknown => {
                let file_id = item.file_id;
                // A sticker not downloaded yet is fetched, and decoded
                // when it arrives (`sticker_box_window_upkeep`).
                if self.local_media_path(file_id).is_none() {
                    if !self.ask_pick_file(file_id, cx) {
                        return;
                    }
                    self.sticker_box.editing = super::state::SetEditing::Waiting(
                        super::state::PickWait::Downloading(super::state::PendingVideo {
                            pick,
                            file_id,
                            file: super::state::PickedFile::Still(item.format),
                            emoji: None,
                            window: self.windows.here(),
                        }),
                    );
                    cx.notify();
                    return;
                }
                self.decode_still_pick(pick, file_id, item.format, cx);
            }
        }
    }

    /// Decode the downloaded still sticker `file_id` off the UI thread; the
    /// editor opens on it when it is done (`land_still_pick`).
    pub(super) fn decode_still_pick(
        &mut self,
        pick: PickExisting,
        file_id: FileId,
        format: StickerFormat,
        cx: &mut Context<Self>,
    ) {
        let path = self.local_media_path(file_id);
        let job = self.run_off_ui_scoped_task(
            move || {
                path.and_then(|path| {
                    super::super::editor_art::sticker_pixels(std::path::Path::new(&path), format)
                })
            },
            move |this, pixels, cx| this.land_still_pick(pick, file_id, pixels, cx),
            cx,
        );
        self.sticker_box.editing =
            super::state::SetEditing::Waiting(super::state::PickWait::Decoding {
                pick,
                file_id,
                _job: job,
            });
    }

    /// A picked still sticker is decoded: open the editor on it, unless the
    /// set box closed or another sticker was picked meanwhile.
    pub(super) fn land_still_pick(
        &mut self,
        pick: PickExisting,
        file_id: FileId,
        pixels: Option<image::RgbaImage>,
        cx: &mut Context<Self>,
    ) {
        if !self.sticker_box.editing.finish_decoding(pick, file_id) {
            return;
        }
        self.edit_pixels_for_set(pick.set_id, pick.kind, pixels, cx);
    }

    /// Add a sticker that already exists to an owned set, refusing a full
    /// set or a repeat (tdesktop `ChooseStickerSetToAdd` checks).
    pub(in crate::ui) fn add_existing_to_owned_set(
        &mut self,
        set_id: i64,
        kind: SetKind,
        item: &StickerItem,
        cx: &mut Context<Self>,
    ) {
        // tdesktop checks the target's count for every owned set, and a
        // repeat wherever the set's stickers are known (the open box or the
        // panel's cache).
        let count = self
            .window_session()
            .and_then(|s| s.owned_sticker_set_count(set_id))
            .unwrap_or(0);
        if count >= kind.owned_limit() {
            self.set_note(StatusNote::info(full_note(kind)));
            cx.notify();
            return;
        }
        let known: Option<Vec<StickerItem>> = match self.viewed_set() {
            Some((viewed_id, _, _, stickers)) if viewed_id == set_id => Some(stickers),
            _ => self
                .window_session()
                .and_then(|s| s.media.media_library.get(&set_id).cloned()),
        };
        if known.is_some_and(|stickers| {
            stickers
                .iter()
                .any(|s| s.file_id == item.file_id || (item.id != 0 && s.id == item.id))
        }) {
            self.set_note(StatusNote::info(already_note(kind)));
            cx.notify();
            return;
        }
        let emoji = emoji_or_default(&item.emoji).to_string();
        if let Some(live) = self.window_client_mut() {
            if live
                .driver
                .add_existing_sticker_to_set(set_id, item.file_id, item.format, &emoji)
                .is_err()
            {
                self.set_note(StatusNote::error(
                    quill::sticker_set_box::ADD_EXISTING_FAILED_NOTE,
                ));
            }
        } else {
            self.set_note(StatusNote::silent(tr(
                keys::Q_MEDIA_DEMO_STICKERS_ARE_ADDED_WITH,
            )));
        }
        self.close_message_menu();
        cx.notify();
    }

    /// Each poll: an edit's toast, a confirmed deletion (the box closes),
    /// and the refresh after an edit.
    pub(in crate::ui) fn sticker_set_box_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(live) = self.clients.of_window_mut(self.screen.windows.in_place) else {
            return false;
        };
        let mut changed = false;
        if let Some(note) = live.driver.session.take_sticker_set_edit_note() {
            self.screen
                .connection
                .set_note_for(&self.screen.windows, StatusNote::info(note));
            changed = true;
        }
        // A saved change of the manager box that was lost on the way (the
        // box is closed by then).
        if live
            .driver
            .session
            .stickers
            .manager
            .failure
            .take()
            .is_some()
        {
            self.screen.connection.set_note_for(
                &self.screen.windows,
                StatusNote::error(tr(keys::Q_MEDIA_COULDNT_UPDATE_STICKERS_TRY_AGAIN)),
            );
            changed = true;
        }
        let Some(live) = self.window_client_mut() else {
            return changed;
        };
        let deleted = live
            .driver
            .session
            .stickers
            .sticker_set_view
            .as_ref()
            .is_some_and(|view| view.edits.deleted());
        if deleted {
            // tdesktop just closes the box once the set is gone.
            self.close_sticker_set_dialog(cx);
            return true;
        }
        // The box's Add / Remove / Archive was answered: a done one closes
        // the box (every window that shows the set) with its note, a
        // refused one says so and leaves the box as it was.
        let stage = live
            .driver
            .session
            .stickers
            .sticker_set_view
            .as_ref()
            .map(|view| view.change);
        if let Some(stage @ (SetChangeStage::Done(_) | SetChangeStage::Failed(_))) = stage {
            live.driver.session.settle_set_change();
            let note = match stage {
                SetChangeStage::Done(SetChange::Install) => {
                    StatusNote::silent(tr(keys::Q_MEDIA_STICKER_SET_ADDED))
                }
                SetChangeStage::Done(SetChange::Remove) => {
                    StatusNote::silent(tr(keys::Q_MEDIA_STICKER_SET_REMOVED))
                }
                SetChangeStage::Done(SetChange::Archive) => StatusNote::info(ARCHIVED_NOTE),
                SetChangeStage::Failed(SetChange::Archive) => {
                    StatusNote::error(tr(keys::Q_MEDIA_COULD_NOT_ARCHIVE_THE_STICKER))
                }
                SetChangeStage::Failed(_)
                | SetChangeStage::Idle
                | SetChangeStage::Working { .. } => {
                    StatusNote::error(tr(keys::Q_MEDIA_COULD_NOT_CHANGE_THE_STICKER))
                }
            };
            self.set_note(note);
            if matches!(stage, SetChangeStage::Done(_)) {
                self.close_sticker_set_dialog(cx);
            }
            cx.notify();
            return true;
        }
        if let Ok(Some(_)) = live.driver.sync_sticker_set_view() {
            changed = true;
        }
        changed
    }

    /// The still picture a "New Sticker" box shows.
    pub(super) fn create_preview_path(&self) -> Option<PathBuf> {
        self.sticker_box.editing.create()?.preview.clone()
    }
}
