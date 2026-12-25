//! The originals of files you sent. TDLib reports the file you picked as
//! their local copy, outside the account's media folders, so the sandbox
//! allows those exact paths and nothing around them.

use crate::locks::RwLockExt;
use std::collections::HashSet;
use std::sync::{LazyLock, RwLock};

static ORIGINALS: LazyLock<RwLock<HashSet<String>>> =
    LazyLock::new(|| RwLock::new(HashSet::new()));

/// Let [`super::sandboxed_display_path`] show `path`, the local copy TDLib
/// reports for a file you sent (`state::own_originals` decides which).
pub(crate) fn allow_own_original(path: &str) {
    if path.is_empty() || ORIGINALS.read_or_recover().contains(path) {
        return;
    }
    ORIGINALS.write_or_recover().insert(path.to_owned());
    super::invalidate_display_path(path);
}

pub(super) fn is_own_original(path: &str) -> bool {
    ORIGINALS.read_or_recover().contains(path)
}
