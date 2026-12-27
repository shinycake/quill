//! The style file named by `QUILL_STYLE_FILE`: read at start and again each
//! time a Quill window comes to the front, off the interface thread
//! (docs/decisions/style-files.md).

use super::*;
use quill::style::{Loaded, Refused, Style};
use quill::thread_guard::spawn_guarded;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Stage of the style file. `Watching` owns the task that reads it: leaving
/// the stage ends the reading, and there is one reader at a time.
#[derive(Default)]
pub(in crate::ui) enum StyleFileWatch {
    /// No file was named: nothing is read, now or later.
    #[default]
    Unnamed,
    Watching {
        _task: Task<()>,
    },
}

/// What a read found, to tell a changed file from the same one. The text
/// itself is not kept.
#[derive(Clone, PartialEq, Eq)]
enum Seen {
    Text(u64),
    Refused(Refused),
}

/// One read of the file that found something new.
struct Reading {
    seen: Seen,
    loaded: Result<Loaded, Refused>,
}

/// Read `path`, or `None` when it is as `before`. Blocks.
fn read_if_changed(path: &Path, before: Option<&Seen>) -> Option<Reading> {
    let bytes = quill::style::read(path);
    let seen = match &bytes {
        Ok(bytes) => {
            let mut hasher = DefaultHasher::new();
            bytes.hash(&mut hasher);
            Seen::Text(hasher.finish())
        }
        Err(refused) => Seen::Refused(refused.clone()),
    };
    if before == Some(&seen) {
        return None;
    }
    let loaded = bytes.and_then(|bytes| Style::parse(&bytes));
    let notes = loaded.as_ref().map(|loaded| loaded.notes.as_slice());
    if let Some(report) = quill::style::report(path, notes) {
        // Not `eprintln!`, which panics when nothing reads the other end.
        let _ = writeln!(std::io::stderr(), "{report}");
        quill::advanced::debug_mode::style_log(&report);
    }
    Some(Reading { seen, loaded })
}

/// The style read while the app was starting.
static EARLY: OnceLock<Option<Arc<Style>>> = OnceLock::new();

/// Begin reading the named file while the window is still being made, so its
/// first frame can have the style. The first call starts the read, a later
/// one takes what is there; nothing waits for it, whatever the disk does.
pub(super) fn early_style() -> Option<Arc<Style>> {
    static STARTED: OnceLock<()> = OnceLock::new();
    let path = quill::style::named_file()?;
    STARTED.get_or_init(|| {
        // Without a thread the watcher reads it a little later.
        let _ = spawn_guarded("quill-style-file", move || {
            // Silent: the watcher reads it again and reports.
            let style = quill::style::load(&path).ok().map(|loaded| loaded.style);
            let _ = EARLY.set(style);
        });
    });
    EARLY.get().cloned().flatten()
}

impl QuillApp {
    /// Start following the file `QUILL_STYLE_FILE` names, once.
    pub(super) fn sync_style_file(&mut self, cx: &mut Context<Self>) {
        if let StyleFileWatch::Unnamed = self.preferences.style_file
            && let Some(path) = quill::style::named_file()
        {
            self.follow_style_file(path, cx);
        }
    }

    /// Read `path` now and whenever a window comes to the front.
    pub(super) fn follow_style_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // screen-scope: the style is the app's, whichever account is on screen.
        let task = cx.spawn(async move |this, cx| {
            let mut seen = None;
            loop {
                // Taken before the read, so a window that comes to the front
                // meanwhile asks for another one.
                let epoch = quill::wake::STYLE_FILE.epoch();
                let (file, before) = (path.clone(), seen.clone());
                let reading = cx
                    .background_executor()
                    .spawn(async move { read_if_changed(&file, before.as_ref()) })
                    .await;
                if let Some(reading) = reading {
                    seen = Some(reading.seen);
                    let taken = this.update(cx, |app, cx| app.take_style(reading.loaded, cx));
                    if taken.is_err() {
                        return;
                    }
                }
                quill::wake::STYLE_FILE.wait_since(epoch).await;
            }
        });
        self.preferences.style_file = StyleFileWatch::Watching { _task: task };
    }

    /// Draw with what was read. A refused file changes nothing: the last
    /// good style stays, or the chosen layout when there was none.
    fn take_style(&mut self, loaded: Result<Loaded, Refused>, cx: &mut Context<Self>) {
        let Ok(Loaded { style, .. }) = loaded else {
            return;
        };
        if self.appearance.style.as_ref() != Some(&style) {
            self.change_appearance(AppearanceSource::StyleFile, cx, |appearance| {
                appearance.style = Some(style);
            });
        }
    }
}

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "style_file_tests.rs"]
mod tests;

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "style_file_list_tests.rs"]
mod list_tests;

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "style_file_message_tests.rs"]
mod message_tests;

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "style_file_bar_tests.rs"]
mod bar_tests;

#[cfg(test)]
#[cfg(feature = "demo-capture")]
#[path = "time_and_gradient_tests.rs"]
mod time_and_gradient_tests;
