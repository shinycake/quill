//! Reading the file that replaces an edited message's media, in the
//! background: a video is probed, and a picture goes through what the
//! ordinary send does to one (`check_photo`, then the photo size limit).

use super::*;
use crate::ui::send_box_media_check::{MediaCheck, check_photo};
use quill::composer::{EditMediaKind, RenderJob, RenderToken, ReplacementProbe};
use quill::scratch::TempFile;
use std::path::Path;

/// What the read of a replacement file found.
#[derive(Debug)]
pub(in crate::ui) enum Read {
    /// The probe, and the first frame for the preview.
    Video(Result<quill::video::VideoProbe, String>, Option<TempFile>),
    /// The picture goes out as it is.
    Picture,
    /// It goes out as this copy, which is removed if nobody takes it.
    Converted(TempFile),
    /// A picture Telegram takes only as a file (too narrow, too large).
    FileOnly,
    Unreadable,
}

fn read_picture(path: &Path) -> Read {
    let converted = match check_photo(path) {
        MediaCheck::AsIs => None,
        MediaCheck::Jpeg(jpeg) => Some(jpeg),
        MediaCheck::FileOnly => {
            return if crate::ui::image_decode::dimensions(path).is_some() {
                Read::FileOnly
            } else {
                Read::Unreadable
            };
        }
    };
    let source = converted.as_ref().map_or(path, TempFile::path);
    // Edits send at the default quality, as a send does with "High Quality" off.
    let Ok(scaled) = quill::composer::scaled_photo_for_send(source, false) else {
        return Read::Unreadable;
    };
    match converted {
        _ if scaled != source => Read::Converted(TempFile::new(scaled)),
        Some(jpeg) => Read::Converted(jpeg),
        None => Read::Picture,
    }
}

impl QuillApp {
    /// Read the staged replacement when it is `Staged`. The answer is applied
    /// only while the replacement still waits for this read, and a read that
    /// fails drops the replacement with the reason, so Save never waits for
    /// good.
    pub(in crate::ui) fn probe_edit_replacement(&mut self, cx: &mut Context<Self>) {
        let Some((path, kind)) = self
            .chat_ui
            .pending_edit()
            .and_then(|edit| edit.media_edit.replacement.as_ref())
            .filter(|rep| matches!(rep.probe, ReplacementProbe::Staged))
            .map(|rep| (rep.path.clone(), rep.kind))
        else {
            return;
        };
        let worker = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                match kind {
                    EditMediaKind::Video => {
                        let frame = crate::ui::send_card::read_preview(&path).frame;
                        Read::Video(
                            quill::video::probe_local_video(&path),
                            frame.map(|frame| TempFile::new(frame.path)),
                        )
                    }
                    _ => read_picture(&path),
                }
            }
        });
        let token = RenderToken::new();
        let task = self.spawn_scoped(cx, {
            let token = token.clone();
            async move |this, cx| {
                let read = worker.await;
                let _ = this.update(cx, |this, cx| {
                    this.finish_edit_replacement_read(&path, &token, read, cx)
                });
            }
        });
        if let Some(replacement) = self
            .chat_ui
            .pending_edit_mut()
            .and_then(|edit| edit.media_edit.replacement.as_mut())
        {
            replacement.probe = ReplacementProbe::Probing {
                job: RenderJob::new(token, task),
            };
        }
    }

    pub(in crate::ui) fn finish_edit_replacement_read(
        &mut self,
        path: &Path,
        token: &RenderToken,
        read: Read,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.chat_ui.pending_edit_mut() else {
            return;
        };
        let in_album = edit.media_edit.in_album;
        let Some(replacement) = edit
            .media_edit
            .replacement
            .as_mut()
            .filter(|rep| rep.path == path && rep.probe.waits_for(token))
        else {
            return;
        };
        let refusal = match read {
            Read::Video(Ok(probe), frame) => {
                replacement.preview = frame.map(TempFile::claim);
                replacement.probe = ReplacementProbe::Ready(probe);
                None
            }
            Read::Video(Err(reason), _) => Some(reason),
            Read::Picture => {
                replacement.probe = ReplacementProbe::Picture {
                    file: replacement.path.clone(),
                    read: token.clone(),
                };
                None
            }
            Read::Converted(file) => {
                replacement.probe = ReplacementProbe::Picture {
                    file: file.claim(),
                    read: token.clone(),
                };
                None
            }
            Read::FileOnly if in_album => Some(quill::composer::EDIT_MEDIA_ALBUM_ERROR.to_string()),
            Read::FileOnly => {
                replacement.kind = EditMediaKind::Document;
                replacement.probe = ReplacementProbe::NotNeeded;
                None
            }
            Read::Unreadable => Some(quill::composer::EDIT_MEDIA_INVALID_FILE.to_string()),
        };
        if let Some(reason) = refusal {
            edit.media_edit.replacement = None;
            // A Save that waited for this file is not sent without it.
            self.chat_ui.back_to_editing();
            self.set_note(StatusNote::error(reason));
        }
        cx.notify();
    }

    /// The chip's small picture of what will replace the media: the photo or
    /// GIF itself, a video's cover or first frame. A file without a picture
    /// keeps the paperclip.
    pub(in crate::ui) fn edit_replacement_preview(
        &self,
        replacement: &quill::composer::EditMediaReplacement,
    ) -> Option<AnyElement> {
        let file = replacement.sent_file();
        let picture = match replacement.kind {
            EditMediaKind::Video => replacement
                .cover
                .as_ref()
                .or(replacement.preview.as_ref())?,
            EditMediaKind::Photo
                if matches!(replacement.probe, ReplacementProbe::Picture { .. }) =>
            {
                file
            }
            EditMediaKind::Document
                if quill::composer::is_gif_path(file)
                    || quill::composer::direct_media_kind_for(file)
                        == Some(quill::composer::AttachmentKind::Photo) =>
            {
                file
            }
            EditMediaKind::Photo | EditMediaKind::Document | EditMediaKind::Audio => return None,
        };
        Some(
            img(picture.to_path_buf())
                .id("composer-edit-replacement-preview")
                .size(px(36.))
                .flex_none()
                .rounded(px(6.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
        )
    }
}
