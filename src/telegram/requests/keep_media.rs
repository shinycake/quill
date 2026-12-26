//! The `editMessageMedia` that puts a message's media back as it is, by
//! file id. TDLib cancels the upload of an earlier, unfinished media edit
//! when a newer one arrives (`do_edit_message_media` →
//! `cancel_edit_message_media`) and treats the server's
//! `MESSAGE_NOT_MODIFIED` as success, so this is how an edit upload is
//! cancelled: nothing is uploaded and the message keeps what it showed.
#![deny(clippy::indexing_slicing)]

use crate::composer::FormattedText;
use crate::ids::FileId;
use crate::telegram::envelope::MessageContent;
use serde_json::{Value, json};

fn by_id(file: FileId) -> Value {
    json!({ "@type": "inputFileId", "id": file.0 })
}

fn caption(text: &str, entities: &[crate::text::TextEntity]) -> Value {
    FormattedText::new(text, entities.to_vec()).to_json(false)
}

/// `inputMessage*` for the media already on a message. `None` for content
/// that `editMessageMedia` cannot replace.
pub fn current_media_content(content: &MessageContent) -> Option<Value> {
    Some(match content {
        MessageContent::Photo(photo) => {
            let size = photo.largest_size()?;
            json!({
                "@type": "inputMessagePhoto",
                "photo": {
                    "@type": "inputPhoto",
                    "photo": by_id(size.file_id),
                    "thumbnail": Value::Null,
                    "video": Value::Null,
                    "added_sticker_file_ids": [],
                    "width": size.width,
                    "height": size.height
                },
                "caption": caption(&photo.caption, &photo.caption_entities),
                "show_caption_above_media": photo.show_caption_above_media,
                "self_destruct_type": Value::Null,
                "has_spoiler": photo.has_spoiler
            })
        }
        MessageContent::Video(video) => json!({
            "@type": "inputMessageVideo",
            "video": {
                "@type": "inputVideo",
                "video": by_id(video.file_id),
                "thumbnail": Value::Null,
                "cover": Value::Null,
                "start_timestamp": video.start_timestamp,
                "added_sticker_file_ids": [],
                "duration": video.duration,
                "width": video.width,
                "height": video.height,
                "supports_streaming": video.supports_streaming
            },
            "caption": caption(&video.caption, &video.caption_entities),
            "show_caption_above_media": video.show_caption_above_media,
            "self_destruct_type": Value::Null,
            "has_spoiler": video.has_spoiler
        }),
        MessageContent::Animation(animation) => json!({
            "@type": "inputMessageAnimation",
            "animation": {
                "@type": "inputAnimation",
                "animation": by_id(animation.file_id),
                "thumbnail": Value::Null,
                "added_sticker_file_ids": [],
                "duration": animation.duration,
                "width": animation.width,
                "height": animation.height
            },
            "caption": caption(&animation.caption, &animation.caption_entities),
            "show_caption_above_media": animation.show_caption_above_media,
            "has_spoiler": animation.has_spoiler
        }),
        MessageContent::Document(doc) => json!({
            "@type": "inputMessageDocument",
            "document": {
                "@type": "inputDocument",
                "document": by_id(doc.file_id),
                "thumbnail": Value::Null,
                "disable_content_type_detection": true
            },
            "caption": caption(&doc.caption, &doc.caption_entities)
        }),
        MessageContent::Audio(audio) => json!({
            "@type": "inputMessageAudio",
            "audio": {
                "@type": "inputAudio",
                "audio": by_id(audio.file_id),
                "album_cover_thumbnail": Value::Null,
                "duration": audio.duration,
                "title": audio.title,
                "performer": audio.performer
            },
            "caption": caption(&audio.caption, &audio.caption_entities)
        }),
        _ => return None,
    })
}
