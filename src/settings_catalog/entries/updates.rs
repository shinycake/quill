//! App Updates page entries.

use crate::lang::keys;
use crate::settings_catalog::{Entry, Page};

const P: Page = Page::AppUpdates;

pub(super) const ENTRIES: &[Entry] = &[
    Entry::new(
        "updates.auto_update",
        P,
        keys::SETTINGS_UPDATE_AUTOMATICALLY,
    )
    .section(keys::Q_OPS_QUILL_UPDATES)
    .keywords(&["auto update", "disable updates", "upgrade", "background"]),
    Entry::new("updates.check_updates", P, keys::Q_OPS_CHECK_FOR_UPDATES)
        .section(keys::Q_OPS_QUILL_UPDATES)
        .keywords(&["upgrade", "new version"]),
    Entry::new("updates.release_notes", P, keys::Q_OPS_RELEASE_NOTES).keywords(&["changelog"]),
];
