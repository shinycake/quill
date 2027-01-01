//! Settings opened from search, newest first (tdesktop keeps the recent
//! searches and shows them for an empty query). Ids, so they survive a
//! language change; ids no longer in the catalogue are dropped on read.

use serde::{Deserialize, Deserializer, Serialize};

/// How many picks are kept.
pub const MAX_RECENT: usize = 8;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecentSearches {
    #[serde(default, deserialize_with = "saved_ids")]
    ids: Vec<String>,
}

/// Ids a saved file may still hold for settings that moved to another page.
const MOVED: [(&str, &str); 3] = [
    ("system.auto_update", "updates.auto_update"),
    ("system.check_updates", "updates.check_updates"),
    ("system.release_notes", "updates.release_notes"),
];

/// The saved ids under their present names, each once.
fn saved_ids<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
    let mut ids: Vec<String> = Vec::new();
    for saved in Vec::<String>::deserialize(from)? {
        let id = MOVED
            .iter()
            .find(|(old, _)| *old == saved)
            .map_or(saved, |(_, new)| (*new).to_string());
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

impl RecentSearches {
    /// Newest first, only ids the catalogue still knows.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.ids
            .iter()
            .map(String::as_str)
            .filter(|id| super::target(id).is_some())
    }

    /// Remember `id` as the newest pick.
    pub fn record(&mut self, id: &str) {
        self.ids.retain(|known| known != id);
        self.ids.insert(0, id.to_string());
        self.ids.truncate(MAX_RECENT);
    }

    pub fn remove(&mut self, id: &str) {
        self.ids.retain(|known| known != id);
    }

    /// The ids as search ranking wants them.
    pub fn as_slice(&self) -> &[String] {
        &self.ids
    }
}
