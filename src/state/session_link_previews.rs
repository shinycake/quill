//! Resolution selection for pictures in link previews.
use super::*;
use crate::telegram::envelope::{PhotoContent, PhotoSizeView};

/// Select the smallest server-provided image covering the physical pixel
/// box. If none covers it, use the largest available image.
pub fn preview_photo_size(photo: &PhotoContent, width: u32, height: u32) -> Option<&PhotoSizeView> {
    let valid = || {
        photo
            .sizes
            .iter()
            .filter(|size| size.file_id.0 != 0 && size.width > 0 && size.height > 0)
    };
    let area = |size: &&PhotoSizeView| i64::from(size.width) * i64::from(size.height);
    valid()
        .filter(|size| size.width as u32 >= width.max(1) && size.height as u32 >= height.max(1))
        .min_by_key(area)
        .or_else(|| valid().max_by_key(area))
}

/// The small image can arrive first while the selected image downloads.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PreviewDownloads {
    pub thumbnail: Option<FileId>,
    pub quality: Option<FileId>,
}

impl Session {
    pub fn link_preview_downloads(
        &self,
        chat: ChatId,
        photo: &PhotoContent,
        width: u32,
        height: u32,
    ) -> PreviewDownloads {
        let Some(target) = preview_photo_size(photo, width, height) else {
            return PreviewDownloads::default();
        };
        let due =
            |id: FileId| self.should_download(id) && !self.media.downloads.is_stalled_auto(id.0);
        let area = |size: &PhotoSizeView| i64::from(size.width) * i64::from(size.height);
        let target_area = area(target);
        let local_area = photo
            .sizes
            .iter()
            .filter(|size| {
                size.width > 0
                    && size.height > 0
                    && self
                        .media
                        .files
                        .get(&size.file_id.0)
                        .and_then(ParsedFile::usable_path)
                        .is_some()
            })
            .map(area)
            .max()
            .unwrap_or(0);
        if local_area >= target_area {
            return PreviewDownloads::default();
        }
        // Small previews are ordinary display thumbnails. Only the upgrade
        // uses the photo auto-download policy and its size limits.
        let baseline = photo.thumb_size().filter(|size| {
            size.file_id.0 != 0
                && (1..=320).contains(&size.width)
                && (1..=320).contains(&size.height)
                && area(size) <= target_area
        });
        let thumbnail = baseline
            .filter(|size| area(size) > local_area && due(size.file_id))
            .map(|size| size.file_id);
        let quality = (baseline.is_none_or(|size| size.file_id != target.file_id)
            && due(target.file_id)
            && self.auto_download_file_allowed(chat, AutoDownloadKind::Photo, target.file_id))
        .then_some(target.file_id);
        PreviewDownloads { thumbnail, quality }
    }
}

#[cfg(test)]
mod tests;
