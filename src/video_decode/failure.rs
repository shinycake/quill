//! Why a clip did not play, read from the decoder's error text so the
//! viewer can say it in plain words.
#![deny(clippy::indexing_slicing)]

/// The shim's words for a video codec this FFmpeg has no decoder for,
/// followed by FFmpeg's name of the codec (`quillvideo.c`).
const NO_DECODER: &str = "no video decoder for ";
/// FFmpeg's text for `AVERROR_INVALIDDATA`.
const INVALID_DATA: &str = "Invalid data found when processing input";
/// The decode loop's words for a file that ended without one picture.
pub(super) const NO_PICTURES: &str = "The video has no pictures";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureCause {
    /// The video is in a format there is no decoder for, by its usual name.
    Format(String),
    /// The file can't be read: damaged or cut short.
    Damaged,
    Other,
}

pub fn failure_cause(error: &str) -> FailureCause {
    if let Some(codec) = error.strip_prefix(NO_DECODER) {
        let name = match codec {
            // FFmpeg's placeholders for a tag it does not know.
            "none" | "unknown_codec" => return FailureCause::Other,
            "h264" => "H.264".to_string(),
            "mpeg4" => "MPEG-4".to_string(),
            other => other.to_ascii_uppercase(),
        };
        FailureCause::Format(name)
    } else if error.ends_with(INVALID_DATA) || error == NO_PICTURES {
        FailureCause::Damaged
    } else {
        FailureCause::Other
    }
}
