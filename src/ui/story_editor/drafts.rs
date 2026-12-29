//! The story editor's side of a draft (`ui/story_posting.rs` and
//! `quill::story_drafts` keep the list): what Save Draft takes from the
//! editor, and the editor opened again on it. The scene is
//! `StoryScene::to_draft`'s blob; what its items are drawn from (sticker
//! pictures, a reposted post's words and picture) goes with it as
//! `DraftAssets`, so a draft opens offline and as it was left.
#![deny(clippy::indexing_slicing)]

use super::clips::{CutClip, cut_clip};
use super::paint::new_scene_file;
use super::post_card::{PostCard, PostCards};
use super::video::{OpenedVideo, open_video};
use super::{StoryEditor, load_photo};
use crate::ui::app::QuillApp;
use gpui_kit::Context;
use gpui_kit::component::ActiveTheme;
use image::RgbaImage;
use quill::story_drafts::DraftMedia;
use quill::story_scene::draft_assets::{DraftAssets, DraftPost};
use quill::story_scene::{ItemKind, ReactionId, SceneFile, StoryScene};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A picture of the draft that is only in the editor's memory: written to
/// `path` before the draft's files are copied.
pub(in crate::ui) struct DraftPicture {
    path: PathBuf,
    pixels: Arc<RgbaImage>,
}

impl DraftPicture {
    /// Blocks; call it off the UI thread. `false` when it did not land.
    pub(in crate::ui) fn write(&self) -> bool {
        self.path
            .parent()
            .is_some_and(|folder| std::fs::create_dir_all(folder).is_ok())
            && self
                .pixels
                .save_with_format(&self.path, image::ImageFormat::Png)
                .is_ok()
    }
}

/// What Save Draft takes from the editor.
pub(in crate::ui) struct EditorDraft {
    pub(in crate::ui) media: PathBuf,
    pub(in crate::ui) kind: DraftMedia,
    pub(in crate::ui) scene: Option<Value>,
    pub(in crate::ui) scene_files: Vec<PathBuf>,
    pub(in crate::ui) pictures: Vec<DraftPicture>,
}

/// A draft read back off the UI thread.
struct LoadedDraft {
    base: Base,
    scene: Option<LoadedScene>,
}

enum Base {
    Photo(RgbaImage),
    Video(OpenedVideo),
}

struct LoadedScene {
    scene: StoryScene,
    pictures: Vec<(SceneFile, RgbaImage)>,
    clips: Vec<(SceneFile, CutClip)>,
    stickers: Vec<(i64, RgbaImage)>,
    posts: Vec<((i64, i64), PostCards)>,
}

/// Read a draft's media and scene. `None` when the media does not open; an
/// item whose file does not read is left off the canvas. Blocks.
fn load(
    media: &Path,
    kind: DraftMedia,
    scene: Option<&Value>,
    files: &[PathBuf],
    dark: bool,
) -> Option<LoadedDraft> {
    let base = match kind {
        DraftMedia::Photo => Base::Photo(load_photo(media)?),
        DraftMedia::Video => Base::Video(open_video(media)?),
    };
    Some(LoadedDraft {
        base,
        scene: scene.and_then(|blob| load_scene(blob, files, dark)),
    })
}

fn load_scene(blob: &Value, files: &[PathBuf], dark: bool) -> Option<LoadedScene> {
    let files: Vec<String> = files
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let mut scene = StoryScene::from_draft(blob, &files)?;
    let assets = DraftAssets::read(blob, &files);
    let mut loaded = LoadedScene {
        scene: StoryScene::new(),
        pictures: Vec::new(),
        clips: Vec::new(),
        stickers: Vec::new(),
        posts: Vec::new(),
    };
    for (id, file) in &assets.stickers {
        if let Some(pixels) = load_photo(Path::new(file)) {
            loaded.stickers.push((*id, pixels));
        }
    }
    for post in assets.posts {
        let photo = post
            .photo
            .as_ref()
            .and_then(|file| load_photo(Path::new(file)));
        let cards = PostCards::draw(PostCard {
            channel: post.channel,
            text: post.text,
            footer: post.footer,
            photo: photo.map(Arc::new),
        });
        if let Some(cards) = cards {
            loaded.posts.push(((post.chat_id, post.message_id), cards));
        }
    }
    let items: Vec<_> = scene
        .items()
        .into_iter()
        .map(|(number, item)| (number, item.kind.clone()))
        .collect();
    let mut read: BTreeSet<String> = BTreeSet::new();
    for (number, kind) in items {
        let shows = match &kind {
            ItemKind::Image(image) => loaded.picture(&image.file, &mut read),
            ItemKind::Line(line) => loaded.picture(&line.file, &mut read),
            ItemKind::Video(video) => loaded.clip(&video.file, &mut read),
            ItemKind::Sticker(sticker) => loaded
                .stickers
                .iter()
                .any(|(id, _)| *id == sticker.document_id),
            ItemKind::Message(post) => loaded
                .posts
                .iter()
                .any(|(key, _)| *key == (post.chat_id, post.message_id)),
            _ => true,
        };
        if !shows {
            scene.remove(number);
        } else if let ItemKind::Message(_) = kind
            && let Some(item) = scene.item_mut(number)
            && let ItemKind::Message(post) = &mut item.kind
        {
            // A draft without a look (tdesktop's "follows the theme").
            post.dark.get_or_insert(dark);
        }
    }
    loaded.scene = scene;
    Some(loaded)
}

impl LoadedScene {
    fn picture(&mut self, file: &SceneFile, read: &mut BTreeSet<String>) -> bool {
        if read.insert(file.0.clone())
            && let Some(pixels) = load_photo(Path::new(&file.0))
        {
            self.pictures.push((file.clone(), pixels));
        }
        self.pictures.iter().any(|(known, _)| known == file)
    }

    fn clip(&mut self, file: &SceneFile, read: &mut BTreeSet<String>) -> bool {
        if read.insert(file.0.clone())
            && let Some(clip) = cut_clip(Path::new(&file.0))
        {
            self.clips.push((file.clone(), clip));
        }
        self.clips.iter().any(|(known, _)| known == file)
    }
}

impl StoryEditor {
    /// The draft this edit makes. Touches no file: the pictures only this
    /// editor has come back to be written off the UI thread.
    pub(in crate::ui) fn to_draft(&self) -> EditorDraft {
        let mut pictures = Vec::new();
        let mut keep = |stem: &str, pixels: &Arc<RgbaImage>| {
            let file = new_scene_file(&self.work_dir, stem);
            pictures.push(DraftPicture {
                path: PathBuf::from(&file.0),
                pixels: pixels.clone(),
            });
            file.0
        };
        let (media, kind) = match (&self.video, &self.source) {
            (Some(video), _) => (video.path.clone(), DraftMedia::Video),
            (None, Some(source)) if source.is_file() => (source.clone(), DraftMedia::Photo),
            // A repost's clear canvas, or a photo whose file went away.
            (None, _) => (
                PathBuf::from(keep("canvas", &self.photo.pixels)),
                DraftMedia::Photo,
            ),
        };
        let mut assets = DraftAssets::default();
        for (_, item) in self.scene.items() {
            let sticker = match &item.kind {
                ItemKind::Sticker(sticker) => Some(sticker.document_id),
                ItemKind::Reaction(reaction) => match reaction.reaction {
                    ReactionId::Custom(id) => Some(id),
                    ReactionId::Emoji(_) => None,
                },
                _ => None,
            };
            if let Some(id) = sticker
                && !assets.stickers.iter().any(|(known, _)| *known == id)
                && let Some(pixels) = self.assets.stickers.get(&id)
            {
                assets.stickers.push((id, keep("sticker", pixels)));
            }
            if let ItemKind::Message(post) = &item.kind
                && !assets.posts.iter().any(|known| {
                    (known.chat_id, known.message_id) == (post.chat_id, post.message_id)
                })
                && let Some(cards) = self.assets.posts.get(&(post.chat_id, post.message_id))
            {
                assets.posts.push(DraftPost {
                    chat_id: post.chat_id,
                    message_id: post.message_id,
                    channel: cards.card.channel.clone(),
                    text: cards.card.text.clone(),
                    footer: cards.card.footer.clone(),
                    photo: cards.card.photo.as_ref().map(|photo| keep("post", photo)),
                });
            }
        }
        let (mut scene, mut files) = self.scene.to_draft();
        assets.attach(&mut scene, &mut files);
        EditorDraft {
            media,
            kind,
            scene: Some(scene),
            scene_files: files.into_iter().map(PathBuf::from).collect(),
            pictures,
        }
    }

    /// The editor as the draft left it; nothing counts as changed yet.
    fn from_draft(composer_id: u64, media: PathBuf, loaded: LoadedDraft) -> Self {
        let mut editor = match loaded.base {
            Base::Photo(pixels) => Self::new_photo(composer_id, pixels, media),
            Base::Video(opened) => Self::new_video(composer_id, opened, media),
        };
        let Some(loaded) = loaded.scene else {
            return editor;
        };
        // A blob with no range (or one from a longer clip) keeps the
        // opening one.
        let opening = editor.scene.edits.video;
        editor.scene = loaded.scene;
        editor.scene.edits.video = editor.video.as_ref().and_then(|video| {
            let saved = editor.scene.edits.video.or(opening)?;
            Some(saved.clamped(video.info.duration_ms))
        });
        let assets = &mut editor.assets;
        let pictures = loaded.pictures.into_iter();
        assets
            .files
            .extend(pictures.map(|(file, pixels)| (file, Arc::new(pixels))));
        let stickers = loaded.stickers.into_iter();
        assets
            .stickers
            .extend(stickers.map(|(id, pixels)| (id, Arc::new(pixels))));
        let posts = loaded.posts.into_iter();
        assets
            .posts
            .extend(posts.map(|(key, cards)| (key, Arc::new(cards))));
        for (file, clip) in loaded.clips {
            editor.keep_clip(file, clip);
        }
        editor.opened_as = editor.scene.to_draft().0;
        editor
    }
}

impl QuillApp {
    /// Open the editor on a draft's files for the composer just opened from
    /// it. Media the editor can't read goes to the form as it is.
    pub(in crate::ui) fn open_story_draft_editor(
        &mut self,
        media: PathBuf,
        kind: DraftMedia,
        scene: Option<Value>,
        files: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let asked = self.stories.composer.id;
        let dark = cx.theme().is_dark();
        let source = media.clone();
        self.run_off_ui_scoped_then(
            move || load(&source, kind, scene.as_ref(), &files, dark),
            move |this, loaded, cx| {
                if this.stories.composer.id != asked || !this.stories.composer.is_open() {
                    return;
                }
                match loaded {
                    Some(loaded) => {
                        let editor = StoryEditor::from_draft(asked, media, loaded);
                        this.stories.editor = Some(Box::new(editor));
                        this.start_story_video(cx);
                    }
                    None => this.story_draft_to_form(&media),
                }
                cx.notify();
            },
            cx,
        );
    }
}
