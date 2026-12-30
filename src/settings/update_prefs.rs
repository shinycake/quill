//! "Update automatically" (`<app root>/app/update_prefs.json`), one choice
//! for the whole app (tdesktop `cAutoUpdate`, on by default).

use super::*;

const UPDATE_PREFS_FILE: &str = "update_prefs.json";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdatePrefs {
    /// Quill checks for releases, downloads them and installs a downloaded
    /// one at the next start, all without a click.
    pub auto_update: bool,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self { auto_update: true }
    }
}

/// `paths` is the app's own folder ([`app_prefs_paths`]). A missing or
/// corrupt file reads as on.
pub fn load_update_prefs(paths: &AccountPaths) -> UpdatePrefs {
    load_json_prefs(paths, UPDATE_PREFS_FILE)
}

pub fn save_update_prefs(paths: &AccountPaths, prefs: &UpdatePrefs) {
    save_json_prefs(paths, UPDATE_PREFS_FILE, prefs)
}

/// The prefs before the UI exists (`update_install::apply_on_start`). Only
/// reads: the file never lived in an account's folder, so there is nothing
/// for [`app_prefs_paths`] to move first.
pub fn update_prefs_at_start() -> UpdatePrefs {
    safe_app_root()
        .map(|root| load_update_prefs(&AccountPaths::in_folder(app_prefs_dir(&root))))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(name: &str) -> AccountPaths {
        let root = crate::scratch::process_dir(name);
        let _ = std::fs::remove_dir_all(&root);
        app_prefs_paths(&root)
    }

    #[test]
    fn updates_are_automatic_until_turned_off_and_the_choice_is_kept() {
        let paths = paths("quill-update-prefs-kept");
        assert!(load_update_prefs(&paths).auto_update, "no file");
        for auto_update in [false, true] {
            save_update_prefs(&paths, &UpdatePrefs { auto_update });
            flush_deferred_writes();
            assert!(paths.root.ends_with(APP_PREFS_DIR));
            assert!(paths.root.join(UPDATE_PREFS_FILE).is_file());
            assert_eq!(load_update_prefs(&paths), UpdatePrefs { auto_update });
        }
    }

    #[test]
    fn an_unreadable_file_reads_as_on() {
        let paths = paths("quill-update-prefs-corrupt");
        let file = paths.root.join(UPDATE_PREFS_FILE);
        for bytes in [
            &b""[..],
            b"{\"auto_update\":",
            b"{}",
            b"{\"auto_update\":\"no\"}",
            b"\xff\xfe",
        ] {
            std::fs::write(&file, bytes).unwrap();
            assert!(load_update_prefs(&paths).auto_update, "{bytes:?}");
        }
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(load_update_prefs(&paths).auto_update, "not a file");
    }

    #[test]
    fn the_start_reads_the_file_the_settings_write() {
        let root = safe_app_root().unwrap();
        let paths = app_prefs_paths(&root);
        save_update_prefs(&paths, &UpdatePrefs { auto_update: false });
        flush_deferred_writes();
        assert!(!update_prefs_at_start().auto_update);
        std::fs::remove_file(paths.root.join(UPDATE_PREFS_FILE)).unwrap();
        assert!(update_prefs_at_start().auto_update);
    }
}
