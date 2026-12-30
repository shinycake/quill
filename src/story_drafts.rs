//! Story drafts kept on this device (tdesktop `Data::StoryDrafts`,
//! `data/data_story_drafts.cpp`): closing the story composer with changes
//! offers Save Draft, the composer opens with a chooser of the poster's
//! drafts before a photo or video is picked, and a draft lives seven days.
//! At most fifty are kept, newest first.
//!
//! Each account keeps its drafts in `<account>/story_drafts/`: an index
//! (`story_drafts.json`) and a copy of each draft's media, so a draft does
//! not depend on the original file staying where it was. A log-out deletes
//! the folder (`account_data::forget`).
//!
//! The visual story editor stores its scene in [`StoryDraft::scene`] (its
//! versioned JSON) with the files the scene needs in
//! [`StoryDraft::scene_files`], copied into the folder like the media.
//!
//! The list here is pure: it says which files to copy and which to delete,
//! and the UI does that off the UI thread ([`store_media`],
//! [`delete_files`]).
#![deny(clippy::indexing_slicing)]

use crate::story_composer::StoryMediaKind;
use crate::story_music::StoryMusicPick;
use crate::story_video::VideoTrim;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The folder in an account's root.
pub const FOLDER: &str = "story_drafts";
/// The index file in [`FOLDER`].
const INDEX: &str = "story_drafts.json";
/// `kLifeSeconds`: a draft goes a week after it was first saved.
pub const LIFE_SECONDS: i64 = 7 * 86400;
/// `kMaxDrafts`.
pub const MAX_DRAFTS: usize = 50;

/// What a draft's media is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DraftMedia {
    Photo,
    Video,
}

impl StoryDraft {
    /// The channel whose post the draft reposts: its media is the clear
    /// canvas under the post, with nothing to show in a list.
    pub fn reposted_channel(&self) -> Option<String> {
        let assets = crate::story_scene::draft_assets::DraftAssets::read(self.scene.as_ref()?, &[]);
        assets.posts.into_iter().next().map(|post| post.channel)
    }
}

impl DraftMedia {
    pub fn of(kind: StoryMediaKind) -> Option<Self> {
        match kind {
            StoryMediaKind::Photo => Some(Self::Photo),
            StoryMediaKind::Video => Some(Self::Video),
            StoryMediaKind::Unknown => None,
        }
    }

    pub fn kind(self) -> StoryMediaKind {
        match self {
            Self::Photo => StoryMediaKind::Photo,
            Self::Video => StoryMediaKind::Video,
        }
    }
}

/// One saved draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoryDraft {
    /// Never 0; also the stem of its files.
    pub id: u64,
    /// When it was first saved (unix seconds): it expires a week later.
    pub date: i64,
    /// The channel it is for; `None` for the user's own stories.
    #[serde(default)]
    pub poster: Option<i64>,
    /// The copy of its media, a file name in the drafts folder.
    pub media: String,
    pub kind: DraftMedia,
    #[serde(default)]
    pub caption: String,
    /// `active_period` in seconds; 0 for the default.
    #[serde(default)]
    pub period: i32,
    /// The link area's URL and the suggested-reaction emoji, as typed.
    #[serde(default)]
    pub link_url: String,
    #[serde(default)]
    pub reactions: String,
    /// The visual editor's scene (its own versioned JSON).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<Value>,
    /// Files the scene needs, file names in the drafts folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scene_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<DraftMusic>,
}

/// The story's music, with the range and volume chosen for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftMusic {
    /// The copy of the track, a file name in the drafts folder.
    pub file: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub performer: String,
    pub duration: f64,
    pub from: i64,
    pub till: i64,
    pub vol: f64,
}

/// What the composer holds when Save Draft is pressed.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftInput {
    /// The draft it was opened from: saving replaces it (Keep Draft).
    pub replaces: Option<u64>,
    pub poster: Option<i64>,
    /// The media as picked (anywhere) or the draft's own copy.
    pub media: PathBuf,
    pub kind: DraftMedia,
    pub caption: String,
    pub period: i32,
    pub link_url: String,
    pub reactions: String,
    /// The editor's scene blob and the files it needs, in its order
    /// (`StoryScene::to_draft`).
    pub scene: Option<Value>,
    pub scene_files: Vec<PathBuf>,
    pub music: Option<StoryMusicPick>,
}

/// A save on its way: make each copy (source, target), then
/// [`StoryDrafts::commit`] the draft.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingSave {
    pub draft: StoryDraft,
    /// The media first, when it is not the draft's own copy already, then
    /// the scene files and the music that are not.
    pub copies: Vec<(PathBuf, PathBuf)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    drafts: Vec<StoryDraft>,
}

/// The drafts of one account.
#[derive(Debug, Clone, PartialEq)]
pub struct StoryDrafts {
    folder: PathBuf,
    list: Vec<StoryDraft>,
}

/// The drafts folder of the account whose root folder is `account_root`.
pub fn folder_in(account_root: &Path) -> PathBuf {
    account_root.join(FOLDER)
}

impl StoryDrafts {
    /// An empty list for `folder`.
    pub fn empty(folder: PathBuf) -> Self {
        Self {
            folder,
            list: Vec::new(),
        }
    }

    /// Read the index in `folder`. A draft whose media is gone is dropped
    /// (tdesktop `ParseStoryDraftJson`); the expired ones come back in the
    /// second value, with their files, to delete.
    pub fn load(folder: PathBuf, now: i64) -> (Self, Vec<PathBuf>) {
        let index: Index = crate::settings::read_with_pending(&folder.join(INDEX))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut drafts = Self::empty(folder);
        for draft in index.drafts {
            if drafts.list.len() >= MAX_DRAFTS {
                break;
            }
            if draft.id != 0
                && safe_name(&draft.media).is_some()
                && drafts.folder.join(&draft.media).is_file()
            {
                drafts.list.push(draft);
            }
        }
        let expired = drafts.remove_expired(now);
        (drafts, expired)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Newest first.
    pub fn list(&self) -> &[StoryDraft] {
        &self.list
    }

    /// The drafts for `poster` (`None` = the user's own stories).
    pub fn for_poster(&self, poster: Option<i64>) -> impl Iterator<Item = &StoryDraft> {
        self.list.iter().filter(move |draft| draft.poster == poster)
    }

    pub fn find(&self, id: u64) -> Option<&StoryDraft> {
        self.list.iter().find(|draft| draft.id == id)
    }

    /// The path of a draft's media copy.
    pub fn media_path(&self, draft: &StoryDraft) -> PathBuf {
        self.folder.join(&draft.media)
    }

    /// Plan a save of `input` at `now` (unix seconds; `now_ms` names a new
    /// draft). A draft that replaces another keeps its id and first date.
    pub fn prepare(&self, input: DraftInput, now: i64, now_ms: u64) -> PendingSave {
        let existing = input.replaces.and_then(|id| self.find(id));
        let (id, date) = match existing {
            Some(draft) => (draft.id, draft.date),
            None => {
                let mut id = now_ms.max(1);
                while self.find(id).is_some() {
                    id += 1;
                }
                (id, now)
            }
        };
        let new_name = |index: &str, source: &Path, fallback: &str| {
            let ext = source
                .extension()
                .and_then(|ext| ext.to_str())
                .filter(|ext| ext.chars().all(|c| c.is_ascii_alphanumeric()))
                .unwrap_or(fallback)
                .to_ascii_lowercase();
            // A new name, so the copy being replaced stays readable until
            // the save lands.
            format!("{id}_{now_ms}{index}.{ext}")
        };
        let mut copies = Vec::new();
        let kept_media = existing
            .filter(|draft| self.media_path(draft) == input.media)
            .map(|draft| draft.media.clone());
        let media = kept_media.unwrap_or_else(|| {
            let fallback = match input.kind {
                DraftMedia::Photo => "jpg",
                DraftMedia::Video => "mp4",
            };
            let name = new_name("", &input.media, fallback);
            copies.push((input.media.clone(), self.folder.join(&name)));
            name
        });
        let mut scene_files = Vec::new();
        for (index, source) in input.scene_files.iter().enumerate() {
            let name = match self.own_name(source) {
                Some(name) => name,
                None => {
                    let name = new_name(&format!("_scene{index}"), source, "png");
                    copies.push((source.clone(), self.folder.join(&name)));
                    name
                }
            };
            scene_files.push(name);
        }
        let music = input.music.map(|music| {
            let file = self.own_name(&music.path).unwrap_or_else(|| {
                let name = new_name("_music", &music.path, "mp3");
                copies.push((music.path.clone(), self.folder.join(&name)));
                name
            });
            let kept = music.kept();
            DraftMusic {
                file,
                title: music.title,
                performer: music.performer,
                duration: music.duration_secs,
                from: kept.from_ms,
                till: kept.till_ms,
                vol: kept.volume,
            }
        });
        PendingSave {
            draft: StoryDraft {
                id,
                date,
                poster: input.poster,
                media,
                kind: input.kind,
                caption: input.caption,
                period: input.period,
                link_url: input.link_url,
                reactions: input.reactions,
                scene: input.scene,
                scene_files,
                music,
            },
            copies,
        }
    }

    /// `path`'s name when it is a file of the drafts folder already.
    fn own_name(&self, path: &Path) -> Option<String> {
        (path.parent() == Some(self.folder.as_path()))
            .then(|| path.file_name().and_then(|name| name.to_str()))
            .flatten()
            .and_then(safe_name)
            .map(str::to_string)
    }

    /// The music of `draft` as it was picked; `None` with none, or once its
    /// copy is gone.
    pub fn music(&self, draft: &StoryDraft) -> Option<StoryMusicPick> {
        let music = draft.music.as_ref()?;
        let path = self.folder.join(safe_name(&music.file)?);
        if !path.is_file() {
            return None;
        }
        let mut pick = StoryMusicPick::opening(
            path,
            music.title.clone(),
            music.performer.clone(),
            music.duration,
        );
        pick.trim = VideoTrim {
            from_ms: music.from,
            till_ms: music.till,
            volume: music.vol,
        };
        pick.trim = pick.kept();
        Some(pick)
    }

    /// The scene files of `draft`, as absolute paths in their order (for
    /// `StoryScene::from_draft`).
    pub fn scene_paths(&self, draft: &StoryDraft) -> Vec<PathBuf> {
        draft
            .scene_files
            .iter()
            .filter_map(|name| safe_name(name))
            .map(|name| self.folder.join(name))
            .collect()
    }

    /// The media of `save` is in place: the draft joins (or replaces its
    /// earlier self at) the top. Returns the files that are no longer any
    /// draft's: a replaced copy, and the drafts past the cap.
    pub fn commit(&mut self, draft: StoryDraft) -> Vec<PathBuf> {
        let mut dropped = Vec::new();
        if let Some(at) = self.list.iter().position(|old| old.id == draft.id) {
            let old = self.list.remove(at);
            let kept = self.files_of(&draft);
            dropped = self.files_of(&old);
            dropped.retain(|file| !kept.contains(file));
        }
        self.list.insert(0, draft);
        while self.list.len() > MAX_DRAFTS {
            if let Some(last) = self.list.pop() {
                dropped.extend(self.files_of(&last));
            }
        }
        dropped
    }

    /// Delete draft `id`; returns its files.
    pub fn remove(&mut self, id: u64) -> Vec<PathBuf> {
        match self.list.iter().position(|draft| draft.id == id) {
            Some(at) => {
                let draft = self.list.remove(at);
                self.files_of(&draft)
            }
            None => Vec::new(),
        }
    }

    /// Drop the drafts a week old at `now`; returns their files.
    pub fn remove_expired(&mut self, now: i64) -> Vec<PathBuf> {
        let (expired, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.list)
            .into_iter()
            .partition(|draft| draft.date != 0 && draft.date + LIFE_SECONDS < now);
        self.list = kept;
        expired
            .iter()
            .flat_map(|draft| self.files_of(draft))
            .collect()
    }

    /// Queue the index for writing (the settings writer, off this thread).
    pub fn write_index(&self) {
        let index = Index {
            drafts: self.list.clone(),
        };
        crate::settings::write_json_deferred(&self.folder.join(INDEX), &index);
    }

    fn files_of(&self, draft: &StoryDraft) -> Vec<PathBuf> {
        std::iter::once(&draft.media)
            .chain(draft.scene_files.iter())
            .chain(draft.music.iter().map(|music| &music.file))
            .filter_map(|name| safe_name(name))
            .map(|name| self.folder.join(name))
            .collect()
    }
}

/// `name` when it is a plain file name (tdesktop `InFolder`): an index
/// edited to point elsewhere never makes Quill read or delete outside the
/// folder.
fn safe_name(name: &str) -> Option<&str> {
    let path = Path::new(name);
    let plain = path.file_name().and_then(|n| n.to_str()) == Some(name);
    (plain && name != "." && name != "..").then_some(name)
}

/// Copy the media and scene files of `save` into the drafts folder (off
/// the UI thread). Each a temp file renamed into place, so a half copy is
/// never a draft's file.
pub fn store_media(save: &PendingSave) -> std::io::Result<()> {
    for (source, target) in &save.copies {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let temp = target.with_extension("part");
        let copied = std::fs::copy(source, &temp).and_then(|_| std::fs::rename(&temp, target));
        if let Err(err) = copied {
            let _ = std::fs::remove_file(&temp);
            // A save that fails leaves nothing behind.
            delete_files(
                &save
                    .copies
                    .iter()
                    .map(|(_, t)| t.clone())
                    .collect::<Vec<_>>(),
            );
            return Err(err);
        }
    }
    Ok(())
}

/// Delete files a draft no longer needs (off the UI thread).
pub fn delete_files(files: &[PathBuf]) {
    for file in files {
        let _ = std::fs::remove_file(file);
    }
}

/// The drafts folder is going with the account's data: no queued index
/// write may bring it back.
pub fn forget(account_root: &Path) {
    let folder = folder_in(account_root);
    let _closed = crate::settings::close_deferred_writes_under(&folder);
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(test)]
#[path = "story_drafts_tests.rs"]
mod tests;
