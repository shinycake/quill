//! A picture's smaller file shown in the larger one's place while that
//! decodes.
#![deny(clippy::indexing_slicing)]

use super::*;

/// [`sized_media`] of `path`, or of `small` until that is decoded. The two
/// are different files (a photo's sizes), so the cache can't stand one in
/// for the other by itself as it does for two decodes of one file.
pub(in crate::ui) fn sized_media_over(
    path: &Path,
    small: &Path,
    frame: (Pixels, Pixels),
    dims: Option<(i32, i32)>,
    fit: Fit,
) -> ImageSource {
    let logical = shorter_side_in_frame((frame.0 / px(1.), frame.1 / px(1.)), dims, fit);
    let [path, small] = [path, small].map(|path| SizedSource::Path(Arc::from(path)));
    ImageSource::Custom(Arc::new(move |window: &mut Window, cx: &mut App| {
        let edge = bucket_edge(display_edge(px(logical), window.scale_factor()));
        let mut load = |source: &SizedSource| {
            let source = source.clone();
            load_scoped(&SizedKey { source, edge }, Sharpness::Close, window, cx)
        };
        load(&path).or_else(|| load(&small).filter(Result::is_ok))
    }))
}
