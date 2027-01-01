//! File tracking, downloads and auto-download policy.
use super::*;
use crate::text::TextEntityKind;

/// Clips of the inline results and GIF panels fetched for autoplay, and
/// the largest one.
const INLINE_CLIPS_PREFETCH: usize = 24;
const INLINE_CLIP_MAX: i64 = 5 * 1024 * 1024;
/// Loaded histories up to this size are scanned in full for thumbnails and
/// automatic media downloads. Larger histories scope downloads around the
/// reader anchor so updates in a long chat do not rescan every old message.
const VIEWPORT_MEDIA_FULL_SCAN_LIMIT: usize = 120;
/// Messages scanned on each side of `ReaderPosition::Away { top }`.
const VIEWPORT_MEDIA_ANCHOR_RADIUS: usize = 40;
/// Newest messages scanned when `ReaderPosition::Tail` is active on a
/// history larger than [`VIEWPORT_MEDIA_FULL_SCAN_LIMIT`].
const VIEWPORT_MEDIA_TAIL_WINDOW: usize = 80;

fn visit_scoped_messages(
    messages: &HistoryMessages,
    reader: ReaderPosition,
    mut visit: impl FnMut(&HistoryMessage),
) {
    if messages.len() <= VIEWPORT_MEDIA_FULL_SCAN_LIMIT {
        for message in messages.values() {
            visit(message);
        }
        return;
    }
    match reader {
        ReaderPosition::Tail => {
            for message in messages.values().rev().take(VIEWPORT_MEDIA_TAIL_WINDOW) {
                visit(message);
            }
        }
        ReaderPosition::Away { top } => {
            for (_, message) in messages
                .range(..top.0)
                .rev()
                .take(VIEWPORT_MEDIA_ANCHOR_RADIUS)
            {
                visit(message);
            }
            for (_, message) in messages
                .range(top.0..)
                .take(VIEWPORT_MEDIA_ANCHOR_RADIUS + 1)
            {
                visit(message);
            }
        }
    }
}

impl Session {
    pub(crate) fn upsert_file(&mut self, mut file: ParsedFile, from_file_update: bool) {
        // The file on disk changed: drop the sandbox verdicts for its path.
        if !file.local.path().is_empty() {
            crate::local_path::invalidate_display_path(file.local.path());
        }
        let missing = self.check_original(&mut file);
        if !from_file_update
            && !missing
            && self.media.files.get(&file.id.0).is_some_and(|current| {
                (current.usable_path().is_some() && file.usable_path().is_none())
                    || (current.local.is_downloading_active() && file.local.is_idle_incomplete())
            })
        {
            return;
        }
        if from_file_update
            && file.local.is_downloading_completed()
            && !self
                .media
                .files
                .get(&file.id.0)
                .is_some_and(|current| current.local.is_downloading_completed())
        {
            self.settings.storage_cleanup.downloaded();
        }
        let id = file.id.0;
        let idle_incomplete = file.local.is_idle_incomplete();
        // TDLib dropping a copy that is gone, on the way to downloading it:
        // the request for it stands (`OriginalFile::Gone`).
        let dropped_copy = !missing
            && idle_incomplete
            && file.local.path().is_empty()
            && matches!(self.media.originals.get(&id), Some(OriginalFile::Gone(_)));
        if file.local.is_downloading_completed() {
            self.record_completed_user_download(id);
            self.queue_folder_save(id, file.usable_path());
            self.media.downloads.forget(id);
        }
        if from_file_update && !file.local.is_downloading_active() {
            self.media.downloads.confirm_cancel(id);
        }
        if from_file_update && file.local.is_downloading_active() {
            self.media.downloads.resume_stalled(id);
        }
        let paused = self.media.downloads.is_paused(id);
        if from_file_update
            && idle_incomplete
            && !paused
            && !dropped_copy
            && self.media.downloads.is_requested(id)
        {
            // A request went idle without completing (an error that did
            // not fail the request, or a stall): a user download offers
            // Retry, an automatic one is not re-sent per ingest. Explicit
            // cancels are no longer requested.
            self.media.downloads.stall(id);
        }
        if file.local.is_downloading_completed()
            || !file.local.can_be_downloaded()
            || (from_file_update && idle_incomplete && !paused && !dropped_copy)
        {
            self.unstick_download(id);
        }
        let sound_id = self.settings.sound_file_ids.get(&file.id.0).copied();
        if let Some(sound_id) = sound_id {
            if let Some(path) = file.usable_path() {
                if self.settings.take_sound_preview(sound_id) {
                    // Parity slice: a completed notification-sound download
                    // with playback requested → hand the path to the UI for
                    // the in-process player. The reducer never spawns processes.
                    self.settings.pending_sound_plays.push(path.into());
                }
            } else if from_file_update && file.local.is_idle_incomplete() {
                // Parity slice: a sound download that errored/cancelled
                // (active → idle without completing) must not leave the id in
                // `pending_sound_downloads` — otherwise a stale late
                // completion could trigger a belated play.
                self.settings.take_sound_preview(sound_id);
            }
        }
        self.calls
            .packet_recovery_model
            .on_file_updated(&file, from_file_update, paused);
        self.note_avatar_file_changed(file.id.0);
        self.media.edit_uploads.note_file(&file);
        self.media.files.insert(file);
        self.evict_unused_files();
    }

    /// `revision` minus the `updateFile`s that moved no usable path: what a
    /// view showing names, avatars and headers (not transfer progress)
    /// depends on.
    pub fn revision_without_file_progress(&self) -> u64 {
        self.revision.wrapping_sub(self.media.files.quiet_updates())
    }

    /// Bound `media.files` ([`FileMap::evict`]). Kept whatever they were
    /// last used for: a file transferring, asked for or paused, one the
    /// Downloads panel lists, a queued playlist track, an avatar the chat
    /// list shows, the open chat's automatic downloads and the
    /// notification sounds. A file a row shows is read on every render,
    /// so it is among the most recently used (kept by recency, not held).
    fn evict_unused_files(&mut self) {
        if !self.media.files.evict_due() {
            return;
        }
        let media = &mut self.media;
        let downloads = &media.downloads;
        let avatars = &media.avatar_file_refs;
        let extras = &media.download_extras;
        let sounds = &self.settings.sound_file_ids;
        // Queued tracks are not rendered, so no read keeps them recent.
        let queued: HashSet<i32> = media
            .playlists
            .values()
            .flat_map(|playlist| playlist.tracks().iter().map(|track| track.file_id.0))
            .collect();
        media.files.evict(|file| {
            let id = file.id.0;
            file.local.is_downloading_active()
                || file.local.is_uploading()
                || downloads.is_requested(id)
                || downloads.is_paused(id)
                || downloads.is_user(id)
                || downloads.is_listed(id)
                || queued.contains(&id)
                || avatars.contains_key(&id)
                || extras.has_file(id)
                || sounds.contains_key(&id)
        });
        self.forget_unseen_originals();
    }

    /// Stop tracking the in-flight request for `file_id`; an end already
    /// recorded (Retry, stalled) stays.
    pub(crate) fn unstick_download(&mut self, file_id: i32) {
        self.note_avatar_file_changed(file_id);
        self.media.downloads.settle(file_id);
        self.media.download_extras.remove_file(file_id);
    }

    /// `file_id` finished at `path`: queue the copy the user asked for at
    /// the click (`ui::folder_saves`). Every completion path calls this
    /// before the intent goes, so the target is taken whichever comes
    /// first; a path not known yet leaves it for the update that has one.
    pub(crate) fn queue_folder_save(&mut self, file_id: i32, path: Option<&str>) {
        if let Some(source) = path
            && let Some(target) = self.media.downloads.take_target(file_id)
        {
            self.media
                .folder_saves
                .push_due(file_id, std::path::PathBuf::from(source), target);
        }
    }

    /// The finished file's path in TDLib's cache, when the file map has it.
    pub(crate) fn queue_folder_save_from_map(&mut self, file_id: i32) {
        let path = self
            .media
            .files
            .get(&file_id)
            .and_then(|file| file.usable_path())
            .map(str::to_string);
        self.queue_folder_save(file_id, path.as_deref());
    }

    /// Record a finished user-initiated download in the downloads manager's
    /// recent list. Shared by the `updateFile` completion path and the
    /// list-API `updateFileDownload` path.
    pub(crate) fn record_completed_user_download(&mut self, file_id: i32) {
        if self.media.downloads.is_user(file_id) {
            self.media.downloads.record_finished(file_id);
        }
    }

    pub fn file(&self, id: FileId) -> Option<&ParsedFile> {
        self.media.files.get(&id.0)
    }

    /// Local path for `file_id` from in-memory session state only: prefers a
    /// saved copy tracked in `media.folder_saves` (by session `file_id` or
    /// `remote.unique_id`), falling back to TDLib's `usable_path()`. Does no
    /// filesystem `stat()` during UI render.
    pub fn local_file_path(&self, file_id: FileId) -> Option<&std::path::Path> {
        let file = self.media.files.get(&file_id.0);
        let remote = file.map(|f| f.remote_unique_id.as_str());
        if let Some(copy) = self.media.folder_saves.copy_for(file_id.0, remote) {
            return Some(copy);
        }
        file.and_then(|f| f.usable_path()).map(std::path::Path::new)
    }

    /// Whether `file_id` is available locally either in TDLib's cache or as
    /// a saved copy in `media.folder_saves`.
    pub fn has_local_file(&self, file_id: FileId) -> bool {
        self.local_file_path(file_id).is_some()
    }

    /// The display files of the custom emoji in `entities` that are known
    /// but not downloaded yet.
    fn custom_emoji_files_to_download(&self, entities: &[crate::text::TextEntity]) -> Vec<FileId> {
        let mut ids = Vec::new();
        for entity in entities {
            let TextEntityKind::CustomEmoji { custom_emoji_id } = entity.kind else {
                continue;
            };
            let resolved = self
                .stickers
                .emoji
                .custom_emoji_stickers
                .lookup(custom_emoji_id);
            if let Some(file_id) = resolved.and_then(|s| s.display_file_id())
                && self.should_download(file_id)
            {
                ids.push(file_id);
            }
        }
        ids
    }

    pub fn should_download(&self, file_id: FileId) -> bool {
        if file_id.0 == 0 {
            return false;
        }
        if self.media.downloads.is_requested(file_id.0) || self.requests.has_download(file_id) {
            return false;
        }
        match self.media.files.get(&file_id.0) {
            // A transfer TDLib already runs with no request of ours (another
            // device, a resume) is not requested a second time. After our
            // own request ended, TDLib's idle update is what clears it.
            Some(file)
                if file.local.is_downloading_active()
                    && !self.media.downloads.has_record(file_id.0) =>
            {
                false
            }
            // Cancelled, TDLib's idle update still on its way: an automatic
            // download must not undo the cancel.
            Some(file)
                if file.local.is_downloading_active()
                    && self.media.downloads.is_cancelling(file_id.0) =>
            {
                false
            }
            Some(file) => file.needs_download(),
            None => true,
        }
    }

    /// A press on Play should ask for `file_id`: nothing fetches it yet, or
    /// only an automatic download does, at a background priority, which
    /// the user's request then replaces.
    pub fn wants_play_download(&self, file_id: FileId) -> bool {
        if self.should_download(file_id) {
            return true;
        }
        let downloads = &self.media.downloads;
        file_id.0 != 0
            && self
                .media
                .files
                .get(&file_id.0)
                .is_some_and(|file| file.needs_download())
            && !downloads.is_user(file_id.0)
            && !downloads.is_cancelling(file_id.0)
    }

    /// An automatic download request goes out.
    pub fn begin_download(&mut self, file_id: FileId) {
        self.media.downloads.begin(file_id.0, DownloadOrigin::Auto);
    }

    /// A user-initiated (listed) download request goes out.
    pub fn begin_user_download(&mut self, file_id: FileId) {
        self.media.downloads.begin(file_id.0, DownloadOrigin::User);
    }

    /// The user cancelled the download: the row stops showing progress at
    /// once, TDLib's idle update confirms it.
    pub fn abort_download(&mut self, file_id: FileId) {
        self.note_avatar_file_changed(file_id.0);
        self.media.downloads.cancel(file_id.0);
        self.media.download_extras.remove_file(file_id.0);
    }

    /// Files the inline results panel shows, most urgent first: each
    /// result's still image and MP4 preview loop (small, so all of them),
    /// then the full clips of the first screens (tdesktop loads the GIFs of
    /// the panel). Downloaded ahead of the chat's own thumbnails: the panel
    /// is what the user is looking at.
    pub fn inline_result_file_ids_to_download(&self) -> Vec<FileId> {
        let mut ids = Vec::new();
        let Some(InlineQuerySlot {
            fetch: InlineQueryFetch::Loaded { results, .. },
            ..
        }) = &self.bots.inline_query
        else {
            return ids;
        };
        let prefs = &self.settings.media_prefs;
        let autoplay = prefs.autoplay_gifs && !prefs.data_saver;
        for result in results {
            if let Some(media) = result.media
                && self.should_download(media.file_id)
            {
                ids.push(media.file_id);
            }
            if autoplay
                && let Some(preview) = result.preview_clip
                && self.should_download(preview)
            {
                ids.push(preview);
            }
        }
        if autoplay {
            for clip in results
                .iter()
                .filter_map(|result| result.clip)
                .take(INLINE_CLIPS_PREFETCH)
            {
                let small = self
                    .file(clip)
                    .is_none_or(|file| file.size.max(file.expected_size) <= INLINE_CLIP_MAX);
                if small && self.should_download(clip) {
                    ids.push(clip);
                }
            }
        }
        ids
    }

    /// Files the GIF panel shows, most urgent first: every tile's still
    /// picture, then the MP4 preview loops of the first screens, then the
    /// small full clips of the first screens' GIFs that have no preview
    /// (tdesktop `VideoPreviewState::automaticLoad`). Downloaded ahead of
    /// the chat's own thumbnails: the panel is what the user is looking at.
    pub fn gif_panel_file_ids_to_download(&self) -> Vec<FileId> {
        let mut ids = Vec::new();
        if !self.stickers.gifs.open {
            return ids;
        }
        let shown = self.stickers.gifs.visible_animations();
        let prefs = &self.settings.media_prefs;
        let autoplay = prefs.autoplay_gifs && !prefs.data_saver;
        ids.extend(
            shown
                .iter()
                .filter_map(AnimationItem::still_thumb)
                .filter(|id| self.should_download(*id)),
        );
        if autoplay {
            let first = shown.iter().take(INLINE_CLIPS_PREFETCH);
            ids.extend(
                first
                    .clone()
                    .filter_map(AnimationItem::preview_clip)
                    .filter(|id| self.should_download(*id)),
            );
            ids.extend(
                first
                    .filter(|animation| animation.preview_clip().is_none())
                    .map(|animation| animation.file_id)
                    .filter(|clip| {
                        self.file(*clip)
                            .is_none_or(|file| file.size.max(file.expected_size) <= INLINE_CLIP_MAX)
                            && self.should_download(*clip)
                    }),
            );
        }
        ids
    }

    /// Whether the history identified by `key` is large enough that
    /// automatic media/thumbnail downloads are viewport-scoped around
    /// `reader`, and its current [`ReaderPosition`]. Returns `None` for small
    /// histories and for views whose scroll position is not tracked by
    /// [`Self::note_history_reader`] (such as Saved Messages sublists and tag
    /// filters).
    pub fn scoped_history_reader(
        &self,
        (chat, topic, thread): ScrollKey,
    ) -> Option<ReaderPosition> {
        let (len, reader) = if thread != 0 {
            let view = self
                .threads
                .thread
                .as_ref()
                .filter(|view| view.chat_id.0 == chat && view.thread_id == thread)?;
            (view.history.messages.len(), view.history.reader)
        } else if let Some(topic) = topic {
            let history = self.threads.topic_histories.get(&(chat, topic))?;
            (history.messages.len(), history.reader)
        } else {
            let history = self.histories.get(&chat)?;
            (history.messages.len(), history.reader)
        };
        (len > VIEWPORT_MEDIA_FULL_SCAN_LIMIT).then_some(reader)
    }

    /// Visit every message of the open view eligible for automatic media /
    /// thumbnail download. Small histories (`<= 120` messages) are scanned in
    /// full; larger main, forum-topic, and comment-thread histories are scoped
    /// around the reader's position. Saved Messages sublists and tag filters
    /// are left unscoped because `note_history_reader` does not track their
    /// negative-thread scroll keys.
    fn for_each_view_media_message(&self, mut visit: impl FnMut(&HistoryMessage)) {
        let chat = self.open_chat_id();
        if let Some(history) = chat.and_then(|chat| self.histories.get(&chat.0)) {
            visit_scoped_messages(&history.messages, history.reader, &mut visit);
        }
        if let Some(history) = chat
            .zip(self.open_forum_topic())
            .and_then(|(chat, topic)| self.threads.topic_histories.get(&(chat.0, topic)))
        {
            visit_scoped_messages(&history.messages, history.reader, &mut visit);
        }
        if let Some(thread) = chat.and_then(|chat| self.thread_for_chat(chat)) {
            visit_scoped_messages(&thread.history.messages, thread.history.reader, &mut visit);
        }
        if chat.is_some_and(|chat| self.is_saved_messages(chat)) {
            if let Some(sublist) = self.threads.saved.sublist.as_ref() {
                for message in sublist.history.messages.values() {
                    visit(message);
                }
            }
            if let Some(search) = self.threads.saved.tag_view.search() {
                for message in search.history.messages.values() {
                    visit(message);
                }
            }
        }
    }

    /// [`Self::for_each_view_media_message`] by content, each article's
    /// items after it, and the items of the Instant View page open here.
    fn for_each_view_media_content(&self, mut visit: impl FnMut(&MessageContent)) {
        self.for_each_view_media_message(|message| {
            crate::rich::with_article_items(&message.content).for_each(&mut visit);
        });
        if let Some(page) = &self.messages.instant_view {
            crate::rich::article_items(&page.rich.blocks).for_each(|item| visit(&item.content));
        }
    }

    /// Photo thumbs in the open view that are not secret/spoiler and still need a download.
    pub fn thumb_file_ids_to_download(&self) -> Vec<FileId> {
        let mut ids = Vec::new();
        self.for_each_view_media_message(|message| {
            // The effect badge on a message sent with an effect, and the
            // effect itself, ready to play when the message shows
            // (tdesktop `preloadEffectImageFor` and `preloadEffect`).
            if let Some(effect) = self.stickers.effects.get(message.extras.effect_id) {
                let animation = effect.animation().map(|animation| animation.file);
                for file in effect.icon_file().into_iter().chain(animation) {
                    if self.should_download(file) && !ids.contains(&file) {
                        ids.push(file);
                    }
                }
            }
        });
        self.for_each_view_media_content(|content| {
            match content {
                MessageContent::Photo(photo) => {
                    if photo.is_secret || photo.has_spoiler {
                        return;
                    }
                    if let Some(size) = photo.thumb_size()
                        && self.should_download(size.file_id)
                    {
                        ids.push(size.file_id);
                    }
                }
                // A chat-photo change / suggested profile photo shows its
                // picture under the service row.
                MessageContent::Action(action) => {
                    if let crate::telegram::envelope::ServiceAction::ChatPhoto {
                        photo: Some(photo),
                        ..
                    }
                    | crate::telegram::envelope::ServiceAction::SuggestProfilePhoto {
                        photo: Some(photo),
                        ..
                    } = action.as_ref()
                        && let Some(size) = photo.thumb_size().or_else(|| photo.largest_size())
                        && self.should_download(size.file_id)
                    {
                        ids.push(size.file_id);
                    }
                    // A gift / giveaway card shows its sticker.
                    if let crate::telegram::envelope::ServiceAction::WithCard { card, .. } =
                        action.as_ref()
                        && let Some(file_id) =
                            card.sticker.as_ref().and_then(|s| s.display_file_id())
                        && self.should_download(file_id)
                    {
                        ids.push(file_id);
                    }
                }
                MessageContent::Text(text) => {
                    if let Some(preview) = &text.link_preview
                        && let Some(photo) = &preview.photo
                        && let Some(size) = photo.thumb_size()
                        && self.should_download(size.file_id)
                    {
                        ids.push(size.file_id);
                    }
                    // Wallpaper and theme cards paint from their document,
                    // an album's strip from its items' small sizes.
                    if let Some(preview) = &text.link_preview {
                        ids.extend(
                            preview
                                .kind
                                .picture_files()
                                .into_iter()
                                .filter(|id| self.should_download(*id)),
                        );
                    }
                    // Custom emoji stickers referenced by the text need
                    // their display file (thumbnail first, else static
                    // WEBP) before the inline image can render.
                    for entity in &text.entities {
                        let TextEntityKind::CustomEmoji { custom_emoji_id } = entity.kind else {
                            continue;
                        };
                        let resolved = self
                            .stickers
                            .emoji
                            .custom_emoji_stickers
                            .lookup(custom_emoji_id);
                        if let Some(file_id) = resolved.and_then(|s| s.display_file_id())
                            && self.should_download(file_id)
                        {
                            ids.push(file_id);
                        }
                    }
                }
                MessageContent::Sticker(sticker) => {
                    if let Some(file_id) = sticker.display_file_id()
                        && self.should_download(file_id)
                    {
                        ids.push(file_id);
                    }
                }
                // A dice's roll and landing: their thumbnails are the
                // stills shown until the animations decode.
                MessageContent::Dice(dice) => {
                    for file_id in dice
                        .stickers()
                        .flat_map(|stickers| stickers.layers())
                        .filter_map(|sticker| sticker.display_file_id())
                    {
                        if self.should_download(file_id) {
                            ids.push(file_id);
                        }
                    }
                }
                MessageContent::Animation(animation) => {
                    if animation.is_secret || animation.has_spoiler {
                        return;
                    }
                    if let Some(file_id) = animation.thumb_file_id()
                        && self.should_download(file_id)
                    {
                        ids.push(file_id);
                    }
                }
                MessageContent::Video(video) => {
                    if video.is_secret || video.has_spoiler {
                        return;
                    }
                    if let Some(file_id) = video.thumb_file_id()
                        && self.should_download(file_id)
                    {
                        ids.push(file_id);
                    }
                }
                MessageContent::VideoNote(note) => {
                    if note.is_secret {
                        return;
                    }
                    if let Some(file_id) = note.thumb_file_id()
                        && self.should_download(file_id)
                    {
                        ids.push(file_id);
                    }
                }
                MessageContent::Audio(audio) => {
                    if let Some(file_id) = audio.cover_file_id()
                        && self.should_download(file_id)
                    {
                        ids.push(file_id);
                    }
                }
                // The picture of a thumbed file row (image files and the
                // other documents that carry a thumbnail).
                MessageContent::Document(doc) => {
                    if let Some(thumb) = &doc.thumbnail
                        && self.should_download(thumb.file_id)
                    {
                        ids.push(thumb.file_id);
                    }
                }
                // The pictures beside poll options, and the custom emoji in
                // their text.
                MessageContent::Poll(poll) => {
                    for option in &poll.poll.options {
                        let thumb = option
                            .media
                            .as_ref()
                            .and_then(|media| media.thumb_candidates().into_iter().next());
                        if let Some(file_id) = thumb
                            && self.should_download(file_id)
                        {
                            ids.push(file_id);
                        }
                        ids.extend(self.custom_emoji_files_to_download(&option.entities));
                    }
                }
                _ => {}
            }
        });
        // The received-gifts dialog shows each gift's sticker.
        if self.payments.hub.received.is_open() {
            for gift in &self.payments.hub.received.rows {
                if let Some(file_id) = gift
                    .gift
                    .sticker
                    .as_ref()
                    .and_then(|sticker| sticker.display_file_id())
                    && self.should_download(file_id)
                {
                    ids.push(file_id);
                }
            }
        }
        {
            let visible = if self.stickers.stickers.open {
                self.stickers.stickers.visible_stickers()
            } else {
                &[]
            };
            for sticker in visible
                .iter()
                .chain(self.stickers.stickers.suggestions.iter())
            {
                let file_id = sticker.display_file_id();
                if let Some(file_id) = file_id
                    && self.should_download(file_id)
                {
                    ids.push(file_id);
                }
            }
        }
        if self.stickers.emoji.open {
            for sticker in &self.stickers.emoji.custom_emoji_stickers {
                let file_id = sticker.display_file_id();
                if let Some(file_id) = file_id
                    && self.should_download(file_id)
                {
                    ids.push(file_id);
                }
            }
        }
        // Sponsored rows in the open chat: content + sponsor thumbs at priority 1.
        if let Some(chat_id) = self.open_chat_id()
            && let Some(entry) = self.messages.sponsored.get(&chat_id.0)
        {
            for message in &entry.messages {
                for file_id in message.thumb_file_ids() {
                    if self.should_download(file_id) {
                        ids.push(file_id);
                    }
                }
            }
        }
        // Thumbnails the reply strips draw (fetched originals, other-chat
        // replies).
        for file_id in self.reply_thumb_file_ids() {
            if self.should_download(file_id) {
                ids.push(file_id);
            }
        }
        // Recent-post thumbnails of the open statistics panel.
        for file_id in self.stats_thumb_file_ids() {
            if self.should_download(file_id) {
                ids.push(file_id);
            }
        }
        ids.extend(self.map_thumb_file_ids_to_download());
        ids.sort_by_key(|id| id.0);
        ids.dedup();
        ids
    }

    /// Full media files in the open view that download by themselves under
    /// the automatic media download settings (`auto_download_allowed`).
    /// Unlike the thumbnail pass, each media kind has its own size limit;
    /// secret and spoiler content is never downloaded by itself (same
    /// safeguard as the thumb hook).
    pub fn auto_download_media_file_ids(&self) -> Vec<FileId> {
        let Some(chat_id) = self.open_chat_id() else {
            return Vec::new();
        };
        if self.settings.media_prefs.data_saver {
            return Vec::new();
        }
        let mut ids = Vec::new();
        self.for_each_view_media_content(|content| {
            if let Some((kind, file_id)) = auto_download_target(content)
                && self.auto_download_file_allowed(chat_id, kind, file_id)
                && self.should_download(file_id)
            {
                ids.push(file_id);
            }
        });
        ids.sort_by_key(|id| id.0);
        ids.dedup();
        ids
    }

    /// Whether a `size`-byte file of `kind` in `chat_id` downloads by
    /// itself: Telegram Desktop's automatic media download settings for the
    /// chat's source and exceptions. Data saver, and a full disk, pause
    /// every automatic download; secret chats count as private.
    pub fn auto_download_allowed(
        &self,
        chat_id: ChatId,
        kind: AutoDownloadKind,
        size: i64,
    ) -> bool {
        if self.settings.media_prefs.data_saver || self.media.disk.holds_auto_downloads() {
            return false;
        }
        let source = self
            .chats
            .get(&chat_id.0)
            .map_or(AutoDownloadSource::Private, |chat| {
                AutoDownloadSource::of_chat(&chat.kind)
            });
        self.settings
            .media_prefs
            .auto_download
            .allows(chat_id, source, kind, size)
    }

    /// Whether an autoplaying clip that is not on disk yet is fetched in
    /// the background: only when Data and Storage downloads it in this
    /// chat (its source, kind, size limit and exceptions, and the master
    /// switch). Autoplay decides what plays, never what is downloaded.
    pub fn should_prefetch_clip(
        &self,
        chat_id: ChatId,
        kind: AutoDownloadKind,
        file_id: FileId,
    ) -> bool {
        self.should_download(file_id) && self.auto_download_file_allowed(chat_id, kind, file_id)
    }

    /// [`Self::auto_download_allowed`] for a file whose size the session
    /// knows (an unknown size does not block).
    pub fn auto_download_file_allowed(
        &self,
        chat_id: ChatId,
        kind: AutoDownloadKind,
        file_id: FileId,
    ) -> bool {
        let size = self
            .media
            .files
            .get(&file_id.0)
            .map_or(0, |file| file.display_size());
        self.auto_download_allowed(chat_id, kind, size)
    }
}

/// The file automatic download fetches for `content`, with the media-type
/// bit that allows it.
pub(super) fn auto_download_target(content: &MessageContent) -> Option<(AutoDownloadKind, FileId)> {
    match content {
        MessageContent::Photo(photo) if !photo.is_secret && !photo.has_spoiler => {
            Some((AutoDownloadKind::Photo, photo.largest_size()?.file_id))
        }
        // A link preview's large picture is a photo (tdesktop
        // `WebPage::_attach`); an article's small one only wants the small
        // size, which the thumbnail pass fetches.
        MessageContent::Text(text) => {
            let preview = text.link_preview.as_ref()?;
            let photo = preview
                .photo
                .as_ref()
                .filter(|_| preview.show_large_media)?;
            Some((AutoDownloadKind::Photo, photo.largest_size()?.file_id))
        }
        // A picture file that shows as a photo loads like one.
        MessageContent::Document(doc)
            if crate::media_viewer::shows_as_photo(doc)
                && (1..=crate::media_viewer::PICTURE_FILE_AUTO_DOWNLOAD_MAX)
                    .contains(&doc.size) =>
        {
            Some((AutoDownloadKind::Photo, doc.file_id))
        }
        MessageContent::Document(doc) => Some((AutoDownloadKind::File, doc.file_id)),
        MessageContent::Animation(animation) if !animation.is_secret && !animation.has_spoiler => {
            Some((AutoDownloadKind::Gif, animation.file_id))
        }
        MessageContent::Video(video) if !video.is_secret && !video.has_spoiler => {
            Some((AutoDownloadKind::Video, video.file_id))
        }
        MessageContent::VideoNote(note) if !note.is_secret => {
            Some((AutoDownloadKind::VideoMessage, note.file_id))
        }
        MessageContent::VoiceNote(voice) => Some((AutoDownloadKind::Voice, voice.file_id)),
        MessageContent::Audio(audio) => Some((AutoDownloadKind::Music, audio.file_id)),
        _ => None,
    }
}

#[cfg(test)]
mod viewport_media_tests {
    use super::*;
    use crate::diagnostics::{DiagnosticSink, DiscardSink};
    use crate::ids::AccountKey;
    use crate::telegram::client::copy_and_parse;
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    fn photo_message_json(
        chat_id: i64,
        msg_id: i64,
        thumb_file_id: i32,
        full_file_id: i32,
    ) -> String {
        let file = |id: i32| {
            json!({
                "@type": "file",
                "id": id,
                "size": 1024,
                "expected_size": 1024,
                "local": {
                    "@type": "localFile",
                    "path": "",
                    "can_be_downloaded": true,
                    "is_downloading_active": false,
                    "is_downloading_completed": false
                },
                "remote": {
                    "@type": "remoteFile",
                    "id": format!("r{id}"),
                    "unique_id": format!("u{id}"),
                    "is_uploading_active": false,
                    "is_uploading_completed": true,
                    "uploaded_size": 1024
                }
            })
        };
        json!({
            "@type": "updateNewMessage",
            "message": {
                "@type": "message",
                "id": msg_id,
                "chat_id": chat_id,
                "is_outgoing": false,
                "date": msg_id,
                "content": {
                    "@type": "messagePhoto",
                    "photo": {
                        "@type": "photo",
                        "has_stickers": false,
                        "sizes": [
                            {"@type": "photoSize", "type": "m", "photo": file(thumb_file_id), "width": 320, "height": 240},
                            {"@type": "photoSize", "type": "x", "photo": file(full_file_id), "width": 1280, "height": 960}
                        ]
                    },
                    "caption": {"@type": "formattedText", "text": "", "entities": []},
                    "has_spoiler": false,
                    "is_secret": false
                }
            }
        })
        .to_string()
    }

    fn session_with_photo_messages(chat_id: i64, count: i64) -> Session {
        let sink: Arc<dyn DiagnosticSink> = Arc::new(DiscardSink);
        let seq = AtomicU64::new(0);
        let mut session = Session::new(AccountKey::primary(), sink.clone());
        let chat = json!({
            "@type": "updateNewChat",
            "chat": {
                "id": chat_id,
                "title": "Media Chat",
                "unread_count": 0,
                "type": {"@type": "chatTypePrivate", "user_id": chat_id}
            }
        })
        .to_string();
        session.apply(copy_and_parse(&chat, &seq, &sink).unwrap());
        session.open_chat(ChatId(chat_id));
        for i in 1..=count {
            let thumb = i as i32;
            let full = 10_000 + i as i32;
            let raw = photo_message_json(chat_id, i, thumb, full);
            session.apply(copy_and_parse(&raw, &seq, &sink).unwrap());
        }
        session
    }

    #[test]
    fn small_history_scans_every_message_for_thumbs_and_media() {
        let session = session_with_photo_messages(77, VIEWPORT_MEDIA_FULL_SCAN_LIMIT as i64);
        let thumbs = session.thumb_file_ids_to_download();
        let media = session.auto_download_media_file_ids();
        assert_eq!(thumbs.len(), VIEWPORT_MEDIA_FULL_SCAN_LIMIT);
        assert_eq!(media.len(), VIEWPORT_MEDIA_FULL_SCAN_LIMIT);
        assert_eq!(thumbs.first(), Some(&FileId(1)));
        assert_eq!(
            thumbs.last(),
            Some(&FileId(VIEWPORT_MEDIA_FULL_SCAN_LIMIT as i32))
        );
    }

    #[test]
    fn large_history_at_tail_scopes_to_newest_window() {
        let session = session_with_photo_messages(77, 250);
        assert_eq!(
            session.histories.get(&77).map(|h| h.reader),
            Some(ReaderPosition::Tail)
        );
        let thumbs = session.thumb_file_ids_to_download();
        let media = session.auto_download_media_file_ids();
        assert_eq!(thumbs.len(), VIEWPORT_MEDIA_TAIL_WINDOW);
        assert_eq!(media.len(), VIEWPORT_MEDIA_TAIL_WINDOW);
        // Messages 171..=250 (80 newest) are included; older messages are skipped.
        assert_eq!(thumbs.first(), Some(&FileId(171)));
        assert_eq!(thumbs.last(), Some(&FileId(250)));
        assert_eq!(media.first(), Some(&FileId(10_171)));
        assert_eq!(media.last(), Some(&FileId(10_250)));
    }

    #[test]
    fn large_history_away_from_tail_scopes_around_reader_anchor() {
        let mut session = session_with_photo_messages(77, 250);
        session.note_history_reader(
            (77, None, 0),
            ReaderPosition::Away {
                top: MessageId(100),
            },
        );
        let thumbs = session.thumb_file_ids_to_download();
        let media = session.auto_download_media_file_ids();
        // Anchor 100 +- 40 => messages 60..=140 (81 messages total).
        assert_eq!(thumbs.len(), VIEWPORT_MEDIA_ANCHOR_RADIUS * 2 + 1);
        assert_eq!(media.len(), VIEWPORT_MEDIA_ANCHOR_RADIUS * 2 + 1);
        assert_eq!(thumbs.first(), Some(&FileId(60)));
        assert_eq!(thumbs.last(), Some(&FileId(140)));
        assert_eq!(media.first(), Some(&FileId(10_060)));
        assert_eq!(media.last(), Some(&FileId(10_140)));
    }

    #[test]
    fn large_topic_history_away_from_tail_scopes_around_reader_anchor() {
        let sink: Arc<dyn DiagnosticSink> = Arc::new(DiscardSink);
        let seq = AtomicU64::new(0);
        let mut session = Session::new(AccountKey::primary(), sink.clone());
        let chat_id = -1_000_000_000_042i64;
        let topic_id = 7i32;
        let chat = json!({
            "@type": "updateNewChat",
            "chat": {
                "id": chat_id,
                "title": "Forum",
                "view_as_topics": true,
                "unread_count": 0,
                "type": {"@type": "chatTypeSupergroup", "supergroup_id": 42, "is_channel": false}
            }
        })
        .to_string();
        session.apply(copy_and_parse(&chat, &seq, &sink).unwrap());
        session.open_chat(ChatId(chat_id));
        session.select_topic(ChatId(chat_id), topic_id);
        session
            .threads
            .topic_histories
            .entry((chat_id, topic_id))
            .or_default();
        for i in 1..=200i64 {
            let thumb = i as i32;
            let full = 20_000 + i as i32;
            let file = |id: i32| {
                json!({
                    "@type": "file",
                    "id": id,
                    "size": 1024,
                    "expected_size": 1024,
                    "local": {
                        "@type": "localFile",
                        "path": "",
                        "can_be_downloaded": true,
                        "is_downloading_active": false,
                        "is_downloading_completed": false
                    },
                    "remote": {
                        "@type": "remoteFile",
                        "id": format!("r{id}"),
                        "unique_id": format!("u{id}"),
                        "is_uploading_active": false,
                        "is_uploading_completed": true,
                        "uploaded_size": 1024
                    }
                })
            };
            let raw = json!({
                "@type": "updateNewMessage",
                "message": {
                    "@type": "message",
                    "id": i,
                    "chat_id": chat_id,
                    "is_outgoing": false,
                    "date": i,
                    "topic_id": {"@type": "messageTopicForum", "forum_topic_id": topic_id},
                    "content": {
                        "@type": "messagePhoto",
                        "photo": {
                            "@type": "photo",
                            "has_stickers": false,
                            "sizes": [
                                {"@type": "photoSize", "type": "m", "photo": file(thumb), "width": 320, "height": 240},
                                {"@type": "photoSize", "type": "x", "photo": file(full), "width": 1280, "height": 960}
                            ]
                        },
                        "caption": {"@type": "formattedText", "text": "", "entities": []},
                        "has_spoiler": false,
                        "is_secret": false
                    }
                }
            })
            .to_string();
            session.apply(copy_and_parse(&raw, &seq, &sink).unwrap());
        }
        // Drop main history so this test proves topic_histories scoping directly.
        session.histories.remove(&chat_id);
        assert_eq!(
            session
                .threads
                .topic_histories
                .get(&(chat_id, topic_id))
                .map(|h| h.messages.len()),
            Some(200)
        );
        session.note_history_reader(
            (chat_id, Some(topic_id), 0),
            ReaderPosition::Away { top: MessageId(90) },
        );
        let thumbs = session.thumb_file_ids_to_download();
        let media = session.auto_download_media_file_ids();
        assert_eq!(thumbs.len(), VIEWPORT_MEDIA_ANCHOR_RADIUS * 2 + 1);
        assert_eq!(media.len(), VIEWPORT_MEDIA_ANCHOR_RADIUS * 2 + 1);
        assert_eq!(thumbs.first(), Some(&FileId(50)));
        assert_eq!(thumbs.last(), Some(&FileId(130)));
        assert_eq!(media.first(), Some(&FileId(20_050)));
        assert_eq!(media.last(), Some(&FileId(20_130)));
    }

    #[test]
    fn saved_messages_sublist_and_tag_filter_are_not_cut_off_at_tail_window() {
        let my_id = 77i64;
        let mut session = session_with_photo_messages(my_id, 200);
        session.my_user_id = Some(my_id);
        let messages = session
            .histories
            .remove(&my_id)
            .expect("populated main history")
            .messages;

        // 1. Saved Messages sublist (> 120 messages) must scan all 200 rows.
        session.threads.saved.sublist = Some(SavedSublistView {
            topic_id: 99,
            history: TopicHistory {
                messages,
                ..TopicHistory::default()
            },
        });
        assert_eq!(
            session.scoped_history_reader((my_id, None, -99)),
            None,
            "negative-thread Saved Messages sublist key is not viewport-scoped"
        );
        let sublist_thumbs = session.thumb_file_ids_to_download();
        let sublist_media = session.auto_download_media_file_ids();
        assert_eq!(sublist_thumbs.len(), 200);
        assert_eq!(sublist_thumbs.first(), Some(&FileId(1)));
        assert_eq!(sublist_thumbs.last(), Some(&FileId(200)));
        assert_eq!(sublist_media.len(), 200);
        assert_eq!(sublist_media.first(), Some(&FileId(10_001)));
        assert_eq!(sublist_media.last(), Some(&FileId(10_200)));

        // 2. Saved Messages tag filter (> 120 messages) must also scan all 200 rows.
        let messages = session
            .threads
            .saved
            .sublist
            .take()
            .expect("sublist present")
            .history
            .messages;
        session.threads.saved.tag_view = TagView::Filtering(Box::new(SavedTagSearch {
            topic_id: 0,
            tag: crate::telegram::envelope::ReactionType::emoji("🔥"),
            history: TopicHistory {
                messages,
                ..TopicHistory::default()
            },
            untagged: 0,
            left: BTreeMap::new(),
        }));
        let tag_thumbs = session.thumb_file_ids_to_download();
        let tag_media = session.auto_download_media_file_ids();
        assert_eq!(tag_thumbs.len(), 200);
        assert_eq!(tag_thumbs.first(), Some(&FileId(1)));
        assert_eq!(tag_thumbs.last(), Some(&FileId(200)));
        assert_eq!(tag_media.len(), 200);
        assert_eq!(tag_media.first(), Some(&FileId(10_001)));
        assert_eq!(tag_media.last(), Some(&FileId(10_200)));
    }
}
