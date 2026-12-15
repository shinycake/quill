//! Ordered background writes, invalidated before an account is forgotten.
use super::{AccountPaths, DatabaseKey, RETAINED_FILE, RetainedDeletions, RetainedStore};
use crate::locks::lock_or_recover;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::thread::JoinHandle;

// The same lock covers a write and a forget. A writer whose account was
// removed can never recreate the file, even if it had queued snapshots.
fn writers() -> &'static Mutex<HashMap<PathBuf, Weak<AtomicBool>>> {
    static WRITERS: OnceLock<Mutex<HashMap<PathBuf, Weak<AtomicBool>>>> = OnceLock::new();
    WRITERS.get_or_init(Mutex::default)
}

fn register(path: &PathBuf) -> Arc<AtomicBool> {
    let mut writers = lock_or_recover(writers());
    if let Some(old) = writers.remove(path).and_then(|old| old.upgrade()) {
        old.store(false, Ordering::SeqCst);
    }
    let active = Arc::new(AtomicBool::new(true));
    writers.insert(path.clone(), Arc::downgrade(&active));
    active
}

/// Remove the account's file and invalidate every queued write to it.
pub fn forget(paths: &AccountPaths) {
    let path = paths.root.join(RETAINED_FILE);
    let mut writers = lock_or_recover(writers());
    if let Some(active) = writers.remove(&path).and_then(|entry| entry.upgrade()) {
        active.store(false, Ordering::SeqCst);
    }
    let _ = std::fs::remove_file(path);
}

struct Writer {
    sender: Option<mpsc::Sender<RetainedDeletions>>,
    errors: mpsc::Receiver<io::Error>,
    thread: Option<JoinHandle<Option<()>>>,
    active: Arc<AtomicBool>,
    queued_revision: u64,
}

impl Writer {
    fn start(mut store: RetainedStore, active: Arc<AtomicBool>) -> io::Result<Self> {
        let (sender, incoming) = mpsc::channel::<RetainedDeletions>();
        let (errors, failures) = mpsc::channel();
        let queued_revision = store.saved_revision;
        let allowed = active.clone();
        let thread = crate::thread_guard::spawn_guarded("quill-retained-messages", move || {
            while let Ok(mut latest) = incoming.recv() {
                // A burst of deletions only needs the newest snapshot.
                while let Ok(next) = incoming.try_recv() {
                    latest = next;
                }
                let _guard = lock_or_recover(writers());
                if !allowed.load(Ordering::SeqCst) {
                    break;
                }
                if let Err(err) = store.save(&latest) {
                    let _ = errors.send(err);
                    break;
                }
            }
        })?;
        Ok(Self {
            sender: Some(sender),
            errors: failures,
            thread: Some(thread),
            active,
            queued_revision,
        })
    }

    fn queue(&mut self, data: &RetainedDeletions) -> io::Result<()> {
        if let Ok(err) = self.errors.try_recv() {
            return Err(err);
        }
        if !self.active.load(Ordering::SeqCst) {
            return Err(io::Error::other("retained store was closed"));
        }
        if self.queued_revision != data.revision() {
            self.sender
                .as_ref()
                .ok_or_else(|| io::Error::other("retained writer closed"))?
                .send(data.clone())
                .map_err(|_| io::Error::other("retained writer stopped"))?;
            self.queued_revision = data.revision();
        }
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Drain the queue on normal shutdown. A forgotten account is already
        // invalidated under the write lock and its snapshots are discarded.
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Dormant,
    Open {
        owner: i64,
        writer: Writer,
    },
    Unavailable {
        owner: i64,
    },
}

/// Connection-owned persistence, opened only after the account is verified.
#[derive(Default)]
pub struct RetainedPersistence {
    stage: Stage,
}

impl RetainedPersistence {
    pub fn sync(
        &mut self,
        paths: &AccountPaths,
        key: &DatabaseKey,
        owner: i64,
        data: &mut RetainedDeletions,
    ) {
        let previous = match &self.stage {
            Stage::Dormant => None,
            Stage::Open { owner, .. } | Stage::Unavailable { owner } => Some(*owner),
        };
        if previous != Some(owner) {
            if previous.is_some() {
                *data = RetainedDeletions::default();
            }
            let mut store = RetainedStore::new(paths, key, owner);
            let active = register(&store.path);
            let opened = store.read().and_then(|saved| {
                if data.chats.is_empty() {
                    *data = saved;
                } else {
                    data.absorb(saved);
                }
                Writer::start(store, active)
            });
            self.stage = match opened {
                Ok(writer) => Stage::Open { owner, writer },
                Err(err) => {
                    eprintln!("quill: retained messages could not be opened: {err}");
                    Stage::Unavailable { owner }
                }
            };
        }
        if let Stage::Open { writer, .. } = &mut self.stage
            && let Err(err) = writer.queue(data)
        {
            eprintln!("quill: retained messages could not be saved: {err}");
            self.stage = Stage::Unavailable { owner };
        }
    }
}
