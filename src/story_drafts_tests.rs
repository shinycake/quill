use super::*;

const NOW: i64 = 1_800_000_000;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(name: &str) -> Dir {
    let path =
        std::env::temp_dir().join(format!("quill-story-drafts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    Dir(path)
}

fn input(media: &Path, caption: &str) -> DraftInput {
    DraftInput {
        replaces: None,
        poster: None,
        media: media.to_path_buf(),
        kind: DraftMedia::Photo,
        caption: caption.into(),
        period: 86400,
        link_url: String::new(),
        reactions: String::new(),
        scene: None,
        scene_files: Vec::new(),
        music: None,
    }
}

/// Save the way the UI does: plan, copy, commit, write the index.
fn save(drafts: &mut StoryDrafts, input: DraftInput, now_ms: u64) -> u64 {
    let pending = drafts.prepare(input, NOW, now_ms);
    store_media(&pending).unwrap();
    let id = pending.draft.id;
    delete_files(&drafts.commit(pending.draft));
    drafts.write_index();
    id
}

#[test]
fn a_saved_draft_keeps_its_own_copy_and_reads_back() {
    let root = dir("save");
    let picked = root.0.join("picked.JPG");
    std::fs::write(&picked, b"photo").unwrap();
    let folder = folder_in(&root.0);
    let mut drafts = StoryDrafts::empty(folder.clone());
    let id = save(&mut drafts, input(&picked, "hello"), 5);
    assert_eq!(id, 5);
    let draft = drafts.find(id).unwrap().clone();
    assert_eq!(draft.media, "5_5.jpg");
    assert_eq!(draft.date, NOW);
    // The original can go: the draft has its copy.
    std::fs::remove_file(&picked).unwrap();
    crate::settings::flush_deferred_writes();
    let (read, expired) = StoryDrafts::load(folder, NOW + 60);
    assert!(expired.is_empty());
    assert_eq!(read.list(), std::slice::from_ref(&draft));
    assert_eq!(std::fs::read(read.media_path(&draft)).unwrap(), b"photo");
}

#[test]
fn keeping_a_draft_replaces_it_in_place() {
    let root = dir("keep");
    let first = root.0.join("a.png");
    std::fs::write(&first, b"a").unwrap();
    let mut drafts = StoryDrafts::empty(folder_in(&root.0));
    let id = save(&mut drafts, input(&first, "one"), 10);
    let other = save(&mut drafts, input(&first, "two"), 10);
    assert_eq!(other, 11, "ids never repeat");

    // Opened from the draft with its own media: no copy, same id and date.
    let own = drafts.media_path(drafts.find(id).unwrap());
    let mut again = input(&own, "one, edited");
    again.replaces = Some(id);
    let pending = drafts.prepare(again, NOW + 100, 99);
    assert!(pending.copies.is_empty());
    assert_eq!(pending.draft.id, id);
    assert_eq!(pending.draft.date, NOW);
    assert!(drafts.commit(pending.draft).is_empty());
    assert_eq!(
        drafts.list().first().map(|d| d.caption.as_str()),
        Some("one, edited")
    );
    assert_eq!(drafts.list().len(), 2);

    // New media replaces the copy, and the old copy is dropped.
    let second = root.0.join("b.mp4");
    std::fs::write(&second, b"b").unwrap();
    let mut swap = input(&second, "video");
    swap.replaces = Some(id);
    swap.kind = DraftMedia::Video;
    let pending = drafts.prepare(swap, NOW, 200);
    store_media(&pending).unwrap();
    assert_eq!(drafts.commit(pending.draft), vec![own]);
    assert_eq!(drafts.find(id).map(|d| d.kind), Some(DraftMedia::Video));
}

#[test]
fn a_scene_keeps_its_files_in_order() {
    let root = dir("scene");
    let picked = root.0.join("p.jpg");
    let sticker = root.0.join("sticker.webp");
    let paint = root.0.join("paint.png");
    for file in [&picked, &sticker, &paint] {
        std::fs::write(file, b"x").unwrap();
    }
    let mut drafts = StoryDrafts::empty(folder_in(&root.0));
    let mut with_scene = input(&picked, "");
    with_scene.scene = Some(serde_json::json!({"v": 1}));
    with_scene.scene_files = vec![sticker.clone(), paint.clone()];
    let id = save(&mut drafts, with_scene, 3);
    let draft = drafts.find(id).unwrap().clone();
    assert_eq!(draft.scene_files, vec!["3_3_scene0.webp", "3_3_scene1.png"]);
    let paths = drafts.scene_paths(&draft);
    assert!(paths.iter().all(|p| p.is_file()));

    // Kept as is: the copies are reused, nothing is copied again.
    let mut again = input(&drafts.media_path(&draft), "");
    again.replaces = Some(id);
    again.scene_files = paths.clone();
    let pending = drafts.prepare(again, NOW, 4);
    assert!(pending.copies.is_empty());
    assert_eq!(pending.draft.scene_files, draft.scene_files);

    // One file dropped from the scene is deleted on commit.
    let mut fewer = input(&drafts.media_path(&draft), "");
    fewer.replaces = Some(id);
    fewer.scene_files = paths.iter().take(1).cloned().collect();
    let pending = drafts.prepare(fewer, NOW, 5);
    assert_eq!(
        drafts.commit(pending.draft),
        paths.iter().skip(1).cloned().collect::<Vec<_>>()
    );
}

#[test]
fn a_draft_keeps_its_music_with_the_range_and_volume() {
    let root = dir("music");
    let picked = root.0.join("p.jpg");
    let song = root.0.join("song.mp3");
    std::fs::write(&picked, b"p").unwrap();
    std::fs::write(&song, b"s").unwrap();
    let folder = folder_in(&root.0);
    let mut drafts = StoryDrafts::empty(folder.clone());
    let mut pick = StoryMusicPick::opening(song.clone(), "Song".into(), "Band".into(), 120.0);
    pick.trim = VideoTrim {
        from_ms: 30_000,
        till_ms: 45_000,
        volume: 0.4,
    };
    let mut with_music = input(&picked, "");
    with_music.music = Some(pick.clone());
    let id = save(&mut drafts, with_music, 6);
    std::fs::remove_file(&song).unwrap();
    crate::settings::flush_deferred_writes();

    let (read, _) = StoryDrafts::load(folder.clone(), NOW);
    let draft = read.find(id).unwrap().clone();
    let back = read.music(&draft).unwrap();
    assert_eq!(back.path, folder.join("6_6_music.mp3"));
    assert_eq!(back.trim, pick.trim);
    assert_eq!(back.name(), "Band \u{2013} Song");

    // Kept again: its own copy stays; without the music the copy goes.
    let mut again = input(&read.media_path(&draft), "");
    again.replaces = Some(id);
    again.music = Some(back);
    assert!(read.prepare(again.clone(), NOW, 7).copies.is_empty());
    again.music = None;
    let mut read = read;
    let pending = read.prepare(again, NOW, 8);
    assert_eq!(
        read.commit(pending.draft),
        vec![folder.join("6_6_music.mp3")]
    );
}

#[test]
fn a_week_old_draft_expires_and_the_list_is_capped() {
    let root = dir("cap");
    let picked = root.0.join("p.jpg");
    std::fs::write(&picked, b"p").unwrap();
    let folder = folder_in(&root.0);
    let mut drafts = StoryDrafts::empty(folder.clone());
    for n in 0..(MAX_DRAFTS as u64 + 2) {
        save(&mut drafts, input(&picked, &format!("{n}")), 1000 + n);
    }
    assert_eq!(drafts.list().len(), MAX_DRAFTS);
    // The oldest two went, with their copies.
    assert!(drafts.find(1000).is_none() && drafts.find(1001).is_none());
    assert!(!folder.join("1000_1000.jpg").exists());
    assert_eq!(
        drafts.list().first().map(|d| d.id),
        Some(1000 + MAX_DRAFTS as u64 + 1)
    );

    crate::settings::flush_deferred_writes();
    let (read, expired) = StoryDrafts::load(folder, NOW + LIFE_SECONDS + 1);
    assert!(read.list().is_empty());
    assert_eq!(expired.len(), MAX_DRAFTS);
}

#[test]
fn a_removed_draft_takes_its_files_and_forget_takes_the_folder() {
    let root = dir("remove");
    let picked = root.0.join("p.jpg");
    std::fs::write(&picked, b"p").unwrap();
    let folder = folder_in(&root.0);
    let mut drafts = StoryDrafts::empty(folder.clone());
    let id = save(&mut drafts, input(&picked, ""), 7);
    let mut channel = input(&picked, "");
    channel.poster = Some(-100);
    save(&mut drafts, channel, 8);
    assert_eq!(drafts.for_poster(None).count(), 1);
    assert_eq!(drafts.for_poster(Some(-100)).count(), 1);

    let files = drafts.remove(id);
    assert_eq!(files, vec![folder.join("7_7.jpg")]);
    delete_files(&files);
    assert!(!files.iter().any(|f| f.exists()));

    forget(&root.0);
    assert!(!folder.exists());
}

#[test]
fn an_index_never_points_outside_its_folder() {
    let root = dir("escape");
    let folder = folder_in(&root.0);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(root.0.join("secret.jpg"), b"s").unwrap();
    std::fs::write(
        folder.join(INDEX),
        br#"{"drafts":[{"id":1,"date":1800000000,"media":"../secret.jpg","kind":"photo"}]}"#,
    )
    .unwrap();
    let (read, _) = StoryDrafts::load(folder, NOW);
    assert!(read.list().is_empty());
    assert!(root.0.join("secret.jpg").exists());
}
