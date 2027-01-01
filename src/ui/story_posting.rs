//! Posting a story the way Telegram Desktop 7.4.7 does around its editor:
//! the drafts chooser before a photo or video is picked
//! (`ShowStoryDraftsBox`, `boxes/story_drafts_box.cpp`), the close prompt
//! that offers Save Draft (`media_stories_discard_prompt.cpp`), and the
//! composer that closes once Post is sent while the upload goes on in the
//! stories strip (`story_upload_strip.rs`).
//!
//! The drafts are the account's (`quill::story_drafts`), read at first use
//! into [`StoryPosting`], which lives with the account's screen. Their
//! files are copied off the UI thread; each save holds its task until it
//! lands.
#![deny(clippy::indexing_slicing)]

use super::app::QuillApp;
use super::shell::DialogKind;
use super::status_note::StatusNote;
use super::story_editor::{DraftPicture, EditorDraft};
use gpui_kit::*;
use quill::ids::ChatId;
use quill::lang::{keys, tr};
use quill::settings::{AccountPaths, safe_app_root};
use quill::state::UploadId;
use quill::story_composer::{StoryExpiry, StoryMediaKind};
use quill::story_drafts::{
    DraftInput, DraftMedia, PendingSave, StoryDraft, StoryDrafts, delete_files, folder_in,
    store_media,
};
use quill::story_music::{StoryMusicPick, StoryMusicSlot};
use std::path::PathBuf;

/// Who a drafts box lists drafts for, and what picking one does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DraftsFor {
    /// Before a new story of `poster` (`None` = the user's own): a draft
    /// opens in the composer, "Choose photo or video" starts a fresh one.
    Choose { poster: Option<i64> },
    /// From the own story menu: every draft, and a Close button.
    Manage,
}

/// The posting box over the window (one at a time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PostingBox {
    #[default]
    Closed,
    Drafts(DraftsFor),
    /// "Are you sure you want to delete this story draft?", over `list`.
    DeleteDraft {
        list: DraftsFor,
        draft: u64,
    },
    /// The composer `composer` (its id) has changes and Close was pressed.
    Discard {
        composer: u64,
    },
    /// Stop the upload `upload`?
    StopUpload(UploadId),
}

/// What the composer held when it opened: closing asks only when it
/// changed (tdesktop `SetupStoryEditorClose`).
#[derive(Debug, Clone, Default)]
struct ComposerContent {
    media: Option<String>,
    caption: String,
    link_url: String,
    reactions: String,
    expiry: StoryExpiry,
    /// The picked music (`story_composer_music.rs`).
    music: Option<StoryMusicPick>,
}

impl ComposerContent {
    /// The caption, the period and the music are the same: what the story
    /// editor leaves to the composer.
    fn same_words(&self, other: &Self) -> bool {
        self.caption == other.caption
            && self.expiry == other.expiry
            && match (&self.music, &other.music) {
                (Some(one), Some(two)) => one.sounds_like(two),
                (one, two) => one.is_none() && two.is_none(),
            }
    }

    fn same(&self, other: &Self) -> bool {
        self.same_words(other)
            && self.media == other.media
            && self.link_url == other.link_url
            && self.reactions == other.reactions
    }
}

/// The composer that is open, as it opened.
#[derive(Debug, Clone)]
struct Opened {
    composer: u64,
    /// The draft it was opened from: Save becomes Keep Draft, Discard
    /// becomes Delete Draft, and a post deletes it once live.
    draft: Option<u64>,
    start: ComposerContent,
}

/// A draft whose files are being copied.
struct DraftSave {
    draft: u64,
    _copy: Task<()>,
}

/// The account's story posting state on screen.
#[derive(Default)]
pub(crate) struct StoryPosting {
    /// The drafts, read from the account's folder at first use.
    drafts: Option<StoryDrafts>,
    /// Saves whose files are on their way.
    saves: Vec<DraftSave>,
    /// The next new draft's id is at least this (saves in flight are not
    /// in the list yet, and each needs its own id).
    next_draft: u64,
    opened: Option<Opened>,
    pub(super) boxed: PostingBox,
    /// The upload rings of the strip (`story_upload_strip.rs`).
    pub(super) rings: super::story_upload_strip::UploadRings,
}

impl StoryPosting {
    /// Drafts shown in `list`, newest first.
    pub(super) fn listed(&self, list: DraftsFor) -> Vec<StoryDraft> {
        let Some(drafts) = &self.drafts else {
            return Vec::new();
        };
        match list {
            DraftsFor::Choose { poster } => drafts.for_poster(poster).cloned().collect(),
            DraftsFor::Manage => drafts.list().to_vec(),
        }
    }

    pub(super) fn draft_media_path(&self, draft: &StoryDraft) -> Option<PathBuf> {
        self.drafts.as_ref().map(|drafts| drafts.media_path(draft))
    }

    /// The composer `composer` was opened from a draft.
    pub(super) fn opened_draft(&self, composer: u64) -> Option<u64> {
        self.opened
            .as_ref()
            .filter(|opened| opened.composer == composer)
            .and_then(|opened| opened.draft)
    }

    /// A demo's drafts (a demo has no account folder).
    pub(super) fn set_demo_drafts(&mut self, drafts: StoryDrafts) {
        self.drafts = Some(drafts);
    }
}

/// `period` seconds as the composer's expiry (the default for 0 or an
/// unknown value).
fn expiry_of(period: i32) -> StoryExpiry {
    StoryExpiry::ALL
        .into_iter()
        .find(|expiry| expiry.seconds() == period)
        .unwrap_or_default()
}

fn now_millis() -> u64 {
    quill::clock::SystemTime::now()
        .duration_since(quill::clock::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or(1)
}

impl QuillApp {
    /// The account's own folder; `None` in a demo, which keeps nothing.
    pub(super) fn story_account_root(&self) -> Option<PathBuf> {
        if self.main_demo().is_some() {
            return None;
        }
        let account = self.window_session()?.account.clone();
        safe_app_root().map(|root| AccountPaths::for_root(&root, &account).root)
    }

    /// The account's drafts, read at first use. `None` with no account (or
    /// in a demo, whose drafts are set by the demo).
    pub(super) fn story_drafts(&mut self) -> Option<&mut StoryDrafts> {
        if self.stories.posting.drafts.is_none() && self.main_demo().is_none() {
            let root = self.story_account_root()?;
            let (drafts, expired) =
                StoryDrafts::load(folder_in(&root), super::format_helpers::now_unix_secs());
            delete_files(&expired);
            if !expired.is_empty() {
                drafts.write_index();
            }
            self.stories.posting.drafts = Some(drafts);
        }
        self.stories.posting.drafts.as_mut()
    }

    /// The drafts a box is about to list: one that turned a week old while
    /// Quill was running goes first.
    fn fresh_story_drafts(&mut self) -> Option<&StoryDrafts> {
        let now = super::format_helpers::now_unix_secs();
        let drafts = self.story_drafts()?;
        let expired = drafts.remove_expired(now);
        if !expired.is_empty() {
            drafts.write_index();
            delete_files(&expired);
        }
        Some(drafts)
    }

    /// Whether `poster` has drafts (`HasDraftsForPeer`).
    pub(super) fn has_story_drafts(&mut self, poster: Option<i64>) -> bool {
        self.fresh_story_drafts()
            .is_some_and(|drafts| drafts.for_poster(poster).next().is_some())
    }

    /// Any drafts at all (the own story menu's Drafts entry).
    pub(super) fn any_story_drafts(&self) -> bool {
        self.stories
            .posting
            .drafts
            .as_ref()
            .is_some_and(|drafts| !drafts.list().is_empty())
    }

    /// tdesktop `CanPostStory` for a chat other than the user's own: a
    /// channel the user owns or administers (the `canPostStory` check
    /// before the post has the final word).
    pub(super) fn can_post_story_to(&self, chat: ChatId) -> bool {
        self.window_session()
            .and_then(|s| s.chats.get(&chat.0))
            .is_some_and(|summary| summary.is_channel() && summary.is_admin_or_creator())
    }

    /// The draft poster key of a chat: `None` for the user's own stories.
    fn draft_poster(&self, poster: ChatId) -> Option<i64> {
        let me = self.window_session().and_then(|s| s.my_user_id);
        (Some(poster.0) != me).then_some(poster.0)
    }

    /// tdesktop `PostStory`: a new story for `poster`. With `media` (a
    /// drop) the composer opens with it; otherwise the poster's drafts are
    /// offered first, and with none the file dialog opens at once.
    pub(super) fn start_new_story(
        &mut self,
        poster: ChatId,
        media: Option<Vec<PathBuf>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.stories.composer.is_open() {
            if let Some(paths) = media {
                self.take_story_media(&paths, cx);
            }
            return;
        }
        let key = self.draft_poster(poster);
        if media.is_none() && self.has_story_drafts(key) {
            self.set_posting_box(PostingBox::Drafts(DraftsFor::Choose { poster: key }));
            cx.notify();
            return;
        }
        self.open_new_story_composer(key, window, cx);
        match media {
            Some(paths) => self.take_story_media(&paths, cx),
            None => self.choose_story_media(cx),
        }
    }

    /// The composer for a new story of `poster`, with the privacy chosen
    /// last time for the user's own stories.
    fn open_new_story_composer(
        &mut self,
        poster: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_story_composer(window, cx);
        if self.stories.composer.is_open() {
            self.stories.composer.set_post_as(poster);
        }
    }

    /// "Choose photo or video" in the drafts chooser.
    pub(super) fn choose_fresh_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PostingBox::Drafts(DraftsFor::Choose { poster }) = self.stories.posting.boxed else {
            return;
        };
        self.shut_posting_box();
        self.open_new_story_composer(poster, window, cx);
        self.choose_story_media(cx);
    }

    /// A draft picked in the drafts box opens in the story editor as it was
    /// left. One saved from the form (its areas are typed, not placed) opens
    /// in the form, and so does one whose media the editor can't read.
    pub(super) fn open_story_draft(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.story_drafts().and_then(|d| d.find(id)).cloned() else {
            return;
        };
        let media = self
            .stories
            .posting
            .draft_media_path(&draft)
            .filter(|path| path.is_file());
        let Some(media) = media else {
            // tdesktop `lng_story_draft_lost`: the draft cannot come back.
            self.remove_story_draft(id);
            self.set_note(StatusNote::error(tr(keys::STORY_DRAFT_LOST)));
            cx.notify();
            return;
        };
        let drafts = self.stories.posting.drafts.as_ref();
        let music = drafts.and_then(|drafts| drafts.music(&draft));
        let scene_files = drafts
            .map(|drafts| drafts.scene_paths(&draft))
            .unwrap_or_default();
        self.shut_posting_box();
        self.open_story_composer(window, cx);
        if !self.stories.composer.is_open() {
            return;
        }
        let composer = &mut self.stories.composer;
        composer.set_post_as(draft.poster);
        composer.expiry = expiry_of(draft.period);
        if let Some(music) = music {
            composer.music = StoryMusicSlot::Picked(music);
        }
        let in_editor =
            draft.scene.is_some() || (draft.link_url.is_empty() && draft.reactions.is_empty());
        if !in_editor {
            composer.pick_media(&media);
        }
        let set = |input: &Entity<gpui_kit::component::input::TextareaState>,
                   text: &str,
                   window: &mut Window,
                   cx: &mut Context<Self>| {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        };
        set(&self.stories.composer_caption, &draft.caption, window, cx);
        set(&self.stories.composer_link, &draft.link_url, window, cx);
        set(
            &self.stories.composer_reaction,
            &draft.reactions,
            window,
            cx,
        );
        self.note_story_composer_opened(Some(draft.id), cx);
        if in_editor {
            self.open_story_draft_editor(media, draft.kind, draft.scene, scene_files, cx);
        }
        cx.notify();
    }

    /// The editor could not open the draft's media: the form has it, as it
    /// opened.
    pub(super) fn story_draft_to_form(&mut self, media: &std::path::Path) {
        self.stories.composer.pick_media(media);
        let picked = self.stories.composer.media.as_ref().map(|m| m.path.clone());
        if let Some(opened) = &mut self.stories.posting.opened {
            opened.start.media = picked;
        }
    }

    /// What the composer holds now.
    fn story_composer_content(&self, cx: &App) -> ComposerContent {
        let (link_url, reactions) = self.story_area_text(cx);
        ComposerContent {
            media: self
                .stories
                .composer
                .media
                .as_ref()
                .map(|media| media.path.clone()),
            caption: self.stories.composer_caption.read(cx).value().to_string(),
            link_url,
            reactions,
            expiry: self.stories.composer.expiry,
            music: self.stories.composer.music.picked().cloned(),
        }
    }

    /// Remember how the composer opened (every opening calls this once its
    /// inputs are set), and give a new story of the user's own the privacy
    /// chosen last time.
    pub(super) fn note_story_composer_opened(
        &mut self,
        draft: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let composer = &self.stories.composer;
        let own_new = !composer.is_edit()
            && composer.repost_source().is_none()
            && composer.post_as().is_none();
        if own_new && let Some(root) = self.story_account_root() {
            let saved = quill::story_privacy::load(&root);
            self.stories.composer.privacy = saved.privacy.into();
            self.stories.composer.selected_user_ids = saved.user_ids;
        }
        let start = self.story_composer_content(cx);
        self.stories.posting.opened = Some(Opened {
            composer: self.stories.composer.id,
            draft,
            start,
        });
    }

    /// What the open composer opened with.
    fn story_composer_start(&self) -> ComposerContent {
        let id = self.stories.composer.id;
        self.stories
            .posting
            .opened
            .as_ref()
            .filter(|opened| opened.composer == id)
            .map(|opened| opened.start.clone())
            .unwrap_or_default()
    }

    /// The caption, the period or the music changed since the composer
    /// opened (the story editor asks about its scene itself).
    pub(super) fn story_words_changed(&self, cx: &App) -> bool {
        !self
            .story_composer_content(cx)
            .same_words(&self.story_composer_start())
    }

    /// Close was pressed on a composer with nothing out. `true` when the
    /// close prompt took over (the composer had changes).
    pub(super) fn story_composer_asks_to_close(&mut self, cx: &mut Context<Self>) -> bool {
        let id = self.stories.composer.id;
        if self
            .story_composer_content(cx)
            .same(&self.story_composer_start())
        {
            return false;
        }
        self.set_posting_box(PostingBox::Discard { composer: id });
        cx.notify();
        true
    }

    /// The composer ends: what it opened with goes too.
    pub(super) fn forget_story_composer_opening(&mut self) {
        self.stories.posting.opened = None;
        if matches!(self.stories.posting.boxed, PostingBox::Discard { .. }) {
            self.shut_posting_box();
        }
    }

    /// Save Draft is offered: a new story (not an edit or a repost) with
    /// its photo or video (`allowDraft`).
    pub(super) fn story_composer_can_save_draft(&self) -> bool {
        let composer = &self.stories.composer;
        !composer.is_edit()
            && composer.repost_source().is_none()
            && composer
                .media
                .as_ref()
                .is_some_and(|media| media.kind != StoryMediaKind::Unknown)
    }

    /// Save Draft / Keep Draft in the close prompt: the composer closes and
    /// the draft is written once its files are copied. The story editor
    /// gives its own media and scene, not the picture it last rendered.
    pub(super) fn save_story_draft_and_close(&mut self, cx: &mut Context<Self>) {
        self.shut_posting_box();
        let replaces = self.stories.posting.opened_draft(self.stories.composer.id);
        let edited = match self.stories.editor.as_deref() {
            Some(editor) => editor.to_draft(),
            None => {
                let media = self.stories.composer.media.as_ref();
                let Some((media, kind)) =
                    media.and_then(|media| Some((&media.path, DraftMedia::of(media.kind)?)))
                else {
                    return;
                };
                // The form can't show a draft's scene, and keeps it.
                let (scene, scene_files) = replaces
                    .and_then(|id| {
                        let drafts = self.stories.posting.drafts.as_ref()?;
                        let draft = drafts.find(id)?;
                        Some((draft.scene.clone(), drafts.scene_paths(draft)))
                    })
                    .unwrap_or_default();
                EditorDraft {
                    media: PathBuf::from(media),
                    kind,
                    scene,
                    scene_files,
                    pictures: Vec::new(),
                }
            }
        };
        let (link_url, reactions) = self.story_area_text(cx);
        let composer = &self.stories.composer;
        let input = DraftInput {
            replaces,
            poster: composer.post_as(),
            media: edited.media,
            kind: edited.kind,
            caption: self.stories.composer_caption.read(cx).value().to_string(),
            period: composer.expiry.seconds(),
            link_url,
            reactions,
            scene: edited.scene,
            scene_files: edited.scene_files,
            music: composer.music.picked().cloned(),
        };
        self.end_story_composer(cx);
        self.save_story_draft(input, edited.pictures, cx);
    }

    /// Save `input`, writing `pictures` (files of it that only the editor's
    /// memory has) first.
    fn save_story_draft(
        &mut self,
        input: DraftInput,
        pictures: Vec<DraftPicture>,
        cx: &mut Context<Self>,
    ) {
        let named = now_millis().max(self.stories.posting.next_draft);
        let Some(drafts) = self.story_drafts() else {
            self.set_note(StatusNote::error(tr(keys::STORY_DRAFT_FAILED)));
            return;
        };
        let pending = drafts.prepare(input, super::format_helpers::now_unix_secs(), named);
        let id = pending.draft.id;
        self.stories.posting.next_draft = self.stories.posting.next_draft.max(id + 1);
        let copy = cx.background_executor().spawn(async move {
            let written = pictures.iter().all(DraftPicture::write);
            match written && store_media(&pending).is_ok() {
                true => Ok(pending),
                false => Err(()),
            }
        });
        let task = self.spawn_screen(cx, async move |this, cx| {
            let stored = copy.await;
            let _ = this.update(cx, |this, cx| this.story_draft_stored(id, stored, cx));
        });
        self.stories.posting.saves.push(DraftSave {
            draft: id,
            _copy: task,
        });
    }

    /// The files of draft `id` are copied (or could not be).
    fn story_draft_stored(
        &mut self,
        id: u64,
        stored: Result<PendingSave, ()>,
        cx: &mut Context<Self>,
    ) {
        let saves = &mut self.stories.posting.saves;
        if let Some(at) = saves.iter().position(|save| save.draft == id) {
            // This task is the one running this call: detach lets it end,
            // dropping would cancel it.
            saves.remove(at)._copy.detach();
        }
        let saved = match stored {
            Ok(pending) => self.story_drafts().map(|drafts| {
                let dropped = drafts.commit(pending.draft);
                drafts.write_index();
                delete_files(&dropped);
            }),
            Err(()) => None,
        };
        self.set_note(match saved {
            Some(()) => StatusNote::info(tr(keys::STORY_DRAFT_SAVED)),
            None => StatusNote::error(tr(keys::STORY_DRAFT_FAILED)),
        });
        cx.notify();
    }

    /// Delete draft `id` and its files.
    pub(super) fn remove_story_draft(&mut self, id: u64) {
        if let Some(drafts) = self.story_drafts() {
            let files = drafts.remove(id);
            drafts.write_index();
            delete_files(&files);
        }
    }

    /// Discard / Delete Draft in the close prompt.
    pub(super) fn discard_story_composer(&mut self, cx: &mut Context<Self>) {
        self.shut_posting_box();
        if let Some(draft) = self.stories.posting.opened_draft(self.stories.composer.id) {
            self.remove_story_draft(draft);
        }
        self.end_story_composer(cx);
    }

    /// The `postStory` of the open composer went out as `request`: the
    /// composer closes and the post goes on in the strip, remembering the
    /// draft it came from and, for the user's own, who it was for.
    pub(super) fn story_post_sent(
        &mut self,
        request: quill::ids::RequestId,
        cx: &mut Context<Self>,
    ) {
        let composer = &self.stories.composer;
        let draft = self.stories.posting.opened_draft(composer.id);
        let own = composer.post_as().is_none();
        let saved =
            quill::story_privacy::SavedPrivacy::new(composer.privacy, &composer.selected_user_ids);
        if own && let Some(root) = self.story_account_root() {
            quill::story_privacy::save(&root, &saved);
        }
        if let (Some(draft), Some(session)) = (draft, self.window_session_mut()) {
            session.stories.uploads.set_draft(request, draft);
        }
        self.end_story_composer(cx);
    }

    /// Open the drafts box from the own story menu.
    pub(super) fn open_story_drafts(&mut self, cx: &mut Context<Self>) {
        if self.fresh_story_drafts().is_some() {
            self.set_posting_box(PostingBox::Drafts(DraftsFor::Manage));
            cx.notify();
        }
    }

    /// The drafts box's ✕ on a row: ask first.
    pub(super) fn ask_delete_story_draft(&mut self, draft: u64, cx: &mut Context<Self>) {
        if let PostingBox::Drafts(list) = self.stories.posting.boxed {
            self.set_posting_box(PostingBox::DeleteDraft { list, draft });
            cx.notify();
        }
    }

    /// The delete question answered: back to the list, which closes once
    /// it has nothing left to show.
    pub(super) fn answer_delete_story_draft(&mut self, delete: bool, cx: &mut Context<Self>) {
        let PostingBox::DeleteDraft { list, draft } = self.stories.posting.boxed else {
            return;
        };
        if delete {
            self.remove_story_draft(draft);
        }
        let empty = self.stories.posting.listed(list).is_empty();
        self.set_posting_box(match (empty, list) {
            (true, DraftsFor::Manage) => PostingBox::Closed,
            _ => PostingBox::Drafts(list),
        });
        cx.notify();
    }

    /// Close whichever posting box shows.
    pub(super) fn shut_posting_box(&mut self) {
        // box-host: closing names no window.
        self.stories.posting.boxed = PostingBox::Closed;
    }

    /// Show `boxed` in the window that asked for it.
    pub(super) fn set_posting_box(&mut self, boxed: PostingBox) {
        match boxed {
            PostingBox::Closed => {}
            PostingBox::Drafts(_) => self.open_box(DialogKind::StoryDrafts),
            PostingBox::DeleteDraft { .. } => self.open_box(DialogKind::StoryDraftDelete),
            PostingBox::Discard { .. } => self.open_box(DialogKind::StoryDiscard),
            PostingBox::StopUpload(_) => self.open_box(DialogKind::StoryStopUpload),
        }
        self.stories.posting.boxed = boxed;
    }

    pub(super) fn close_posting_box(&mut self, cx: &mut Context<Self>) {
        match self.stories.posting.boxed {
            PostingBox::DeleteDraft { .. } => self.answer_delete_story_draft(false, cx),
            _ => {
                self.shut_posting_box();
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "story_posting_tests.rs"]
mod tests;
