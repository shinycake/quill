//! What a draft keeps beside its scene so it opens again as it looked,
//! with no request: the pictures of its stickers (the scene names them by
//! document only) and what a reposted post's bubble is drawn from. They sit
//! in the draft blob under `"assets"`, which tdesktop does not have, and
//! their files follow the scene's own in the draft's file list.
#![deny(clippy::indexing_slicing)]

use serde_json::{Value, json};

/// The words and picture of a reposted post's bubble.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftPost {
    pub chat_id: i64,
    pub message_id: i64,
    pub channel: String,
    pub text: String,
    /// Views and time, as the bubble's corner shows them.
    pub footer: String,
    /// The post's picture, a file of the draft.
    pub photo: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftAssets {
    /// A sticker's document (or custom emoji) id and its picture's file.
    pub stickers: Vec<(i64, String)>,
    pub posts: Vec<DraftPost>,
}

impl DraftAssets {
    /// Write these into `blob` (`StoryScene::to_draft`), their files after
    /// the ones `files` already has.
    pub fn attach(&self, blob: &mut Value, files: &mut Vec<String>) {
        if self == &Self::default() {
            return;
        }
        let mut index = |file: &String| {
            files.push(file.clone());
            files.len() - 1
        };
        let stickers: Vec<Value> = self
            .stickers
            .iter()
            .map(|(id, file)| json!({"id": id.to_string(), "file": index(file)}))
            .collect();
        let posts: Vec<Value> = self
            .posts
            .iter()
            .map(|post| {
                json!({
                    "peer": post.chat_id.to_string(),
                    "msgid": post.message_id,
                    "channel": post.channel,
                    "text": post.text,
                    "footer": post.footer,
                    "photo": post.photo.as_ref().map(&mut index),
                })
            })
            .collect();
        if let Some(object) = blob.as_object_mut() {
            object.insert(
                "assets".into(),
                json!({"stickers": stickers, "posts": posts}),
            );
        }
    }

    /// What `blob` keeps, its files looked up in `files`. An entry that
    /// does not read is left out.
    pub fn read(blob: &Value, files: &[String]) -> Self {
        let entries = |kind: &str| {
            blob.get("assets")
                .and_then(|assets| assets.get(kind))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let file = |value: Option<&Value>| {
            let index = usize::try_from(value?.as_u64()?).ok()?;
            files.get(index).cloned()
        };
        let id = |value: Option<&Value>| value?.as_str()?.parse::<i64>().ok();
        let words = |entry: &Value, key: &str| {
            entry
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            stickers: entries("stickers")
                .iter()
                .filter_map(|entry| Some((id(entry.get("id"))?, file(entry.get("file"))?)))
                .collect(),
            posts: entries("posts")
                .iter()
                .filter_map(|entry| {
                    Some(DraftPost {
                        chat_id: id(entry.get("peer"))?,
                        message_id: entry.get("msgid")?.as_i64()?,
                        channel: words(entry, "channel"),
                        text: words(entry, "text"),
                        footer: words(entry, "footer"),
                        photo: file(entry.get("photo")),
                    })
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_follow_the_scene_files_and_read_back() {
        let assets = DraftAssets {
            stickers: vec![(7, "s.png".into())],
            posts: vec![DraftPost {
                chat_id: -100,
                message_id: 5,
                channel: "News".into(),
                text: "Hello".into(),
                footer: "12:30".into(),
                photo: Some("p.png".into()),
            }],
        };
        let mut blob = json!({"v": 1, "scene": []});
        let mut files = vec!["stroke.png".to_string()];
        assets.attach(&mut blob, &mut files);
        assert_eq!(files, vec!["stroke.png", "s.png", "p.png"]);
        // The store gives the files back under new names, in order.
        let stored: Vec<String> = ["a", "b", "c"].map(String::from).into();
        let back = DraftAssets::read(&blob, &stored);
        assert_eq!(back.stickers, vec![(7, "b".to_string())]);
        let photo = back.posts.first().and_then(|post| post.photo.clone());
        assert_eq!(photo.as_deref(), Some("c"));
    }

    #[test]
    fn a_damaged_or_plain_blob_reads_as_what_it_has() {
        assert_eq!(DraftAssets::read(&json!({}), &[]), DraftAssets::default());
        let bad = json!({"assets": {"stickers": [{"id": "7", "file": 9}, 3], "posts": [{}]}});
        assert_eq!(DraftAssets::read(&bad, &[]), DraftAssets::default());
        let mut blob = json!({"v": 1});
        DraftAssets::default().attach(&mut blob, &mut Vec::new());
        assert_eq!(blob, json!({"v": 1}));
    }
}
