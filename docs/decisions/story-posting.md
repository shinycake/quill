# Story posting: drafts, uploads in the strip, Add Story buttons

Owner request (Idan, 2026-12-02): bring Quill's story posting up to
Telegram Desktop 7.4.5 to 7.4.7 (tdesktop commits of 2026-11-19 to
2026-11-26). Quill posts stories from a form (the story composer), not
tdesktop's visual editor, so each tdesktop behaviour lands on the form;
the visual editor is a separate piece of work and stores its scene in the
same drafts.

## What tdesktop does

- **Drafts** (`data/data_story_drafts.cpp`, `boxes/story_drafts_box.cpp`).
  Closing the editor with changes asks "Discard changes": Save Draft (Keep
  Draft for a draft), Cancel, Discard (Delete Draft for a draft). Drafts
  are kept on the device, 50 at most, newest first, each for seven days,
  and go with a log-out. Before a new story the poster's drafts are
  offered in a "New Story" box with "Choose photo or video"; the own story
  menu has Drafts while there are any. A draft is deleted once its story
  is posted.
- **Uploads** (`api/api_stories.cpp`, `dialogs_stories_list.cpp`,
  `dialogs_story_upload_cancel.cpp`). Post closes the editor at once. The
  poster's avatar in the strip shows an arc that turns once every three
  seconds and grows with the upload; a hover shows a cancel cross, and the
  menu has "Stop uploading". Both ask "Are you sure you want to stop
  uploading the story?". A failed post turns the ring red, and its menu
  has Try Again and Remove. A finished post folds the arc into the
  poster's first story segment.
- **Entry points.** The user's own stories come first in the strip, with a
  "My Story" place when only others have stories; a "+" badge on the own
  avatar posts a story. With an empty strip an Add Story button sits in
  the search field; its menu hides it and the own story menu has "Return
  Story button". A channel's profile has Add Story after Mute. A photo or
  video dropped on the own avatar, the search button or the profile button
  opens the new story with it.
- **Privacy.** A new story starts with the privacy and people chosen last
  time.

## What Quill does

- `quill::story_drafts` holds the drafts of an account in
  `<account>/story_drafts/` (an index and a copy of each draft's media and
  scene files). The list is pure; the UI copies files off the UI thread
  and each save holds its task until it lands (`ui/story_posting.rs`).
  `account_data::forget` deletes the folder. An index entry that is not a
  plain file name is dropped, so an edited index never reaches outside the
  folder.
- The composer closes when `postStory` is sent. The post is a
  `StoryUpload` in the session (`state/story_uploads.rs`) whose stage names
  the request it waits for: Sending, Uploading (with the temporary story),
  Stopping, Posted, Failed. Stop sends `deleteStory` for the temporary
  story, which TDLib turns into a cancelled upload. A request the session
  dropped unanswered fails the post. Try Again sends the same `postStory`
  again.
- The ring's motion is pure (`quill::story_upload_ring`): progress eases
  over 300 ms, the arc is never under 4 degrees, the red ring fades in over
  350 ms and the fold takes 500 ms. The strip asks for frames only while a
  ring moves.
- The visual editor saves and opens drafts too. Save Draft (Keep Draft)
  and Discard (Delete Draft) are in its own close prompt; it asks when the
  scene, the caption, the period or the music changed. The draft keeps the
  scene (`StoryScene::to_draft`), a copy of the picked media, and what the
  items are drawn from (`story_scene::draft_assets`: sticker pictures, a
  reposted post's words and picture), so it opens offline as it was left.
  A draft opens in the editor; one with a typed link or reactions (saved
  from the form) opens in the form, as does media the editor can't read.
- A draft keeps its music: a copy of the track with the range and volume.
- Drafts expire when a drafts box is about to show, not only at start, so
  a Quill that runs for days keeps them seven days as well.
- The close prompt compares the composer with what it opened with (media,
  caption, link, reactions, expiry), like tdesktop's `edited()`, caption
  and period check. Picking a photo counts as a change, since the form has
  no separate editor step. Save Draft is offered only for a new story
  with its media; edits and reposts get Cancel and Discard.
- Privacy is remembered per account (`quill::story_privacy`) when a story
  of the user's own is sent, and restored when a new one opens.
- The own story menu follows tdesktop: Stop uploading or Try Again and
  Remove first, then Drafts, Posted Stories (Quill's story page holds both
  the posted list and the archive, so one entry stands for tdesktop's two)
  and Return Story button. It no longer offers Send Message.
- `ready-story-posting` shows all of it offline; `QUILL_DEMO_STORY_POSTING`
  picks the scene (see `ui/story_posting_demo.rs`).
- Quill decides who may post to a channel from the owner or administrator
  status it knows; the `canPostStory` check before every post has the
  final word, as before.

## Not done here

- The profile's Add Story button has no Hide entry (tdesktop's top bar
  action hiding); the search field's button does.
- The form composer cannot show a visual editor scene. It gets one only
  when the editor can't read the draft's media; Keep Draft there keeps the
  scene and its files as they were.
