//! Downloading, unpacking and deleting the speech models.
//!
//! TDLib downloads a file into the account that listed it; from there it is
//! unpacked into the app's own folder and TDLib's copy is deleted. A job
//! names its account, so a switch does not lose it, and holds its stage.
#![deny(clippy::indexing_slicing)]

use super::{DeleteAsk, Shelf, models_folder};
use crate::ui::app::QuillApp;
use gpui_kit::{AppContext as _, Context, Task};
use quill::dictation::bundled;
use quill::dictation::catalog::{
    Catalog, Installed, Kind, Offer, RowState, installed_for, rows, superseded,
};
use quill::dictation::store::{self, StoreError};
use quill::ids::AccountId;
use quill::settings::{AutoDownloadKind, AutoDownloadSource};
use quill::state::DownloadStatusView;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The files on their way, by their id.
pub(super) type Jobs = BTreeMap<String, Job>;

pub(super) struct Job {
    offer: Offer,
    account: AccountId,
    pub(super) stage: JobStage,
}

pub(super) enum JobStage {
    /// TDLib downloads the offer's file; its file state says how far.
    Transfer,
    Unpacking {
        _task: Task<()>,
    },
    /// Cancelled while it was being unpacked, which cannot be stopped
    /// halfway: the model goes again as soon as it is there.
    Dropping {
        _task: Task<()>,
    },
    Failed(Trouble),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trouble {
    Network,
    NoSpace,
    Damaged,
    Disk,
}

impl From<StoreError> for Trouble {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::NoSpace => Self::NoSpace,
            StoreError::Damaged => Self::Damaged,
            StoreError::Disk => Self::Disk,
        }
    }
}

/// How a speech model's row stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum RowProgress {
    /// Nothing is on its way.
    Still,
    /// The downloaded part, 0 to 1.
    Downloaded(f32),
    Broken(Trouble),
}

impl QuillApp {
    /// Read the folder once, off the UI thread.
    pub(super) fn read_speech_shelf(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.preferences.dictation.shelf, Shelf::Unread) {
            return;
        }
        let folder = models_folder();
        let read = cx.background_spawn(async move {
            let mut installed = store::scan(&folder);
            bundled::unpack_missing(&folder, &mut installed);
            installed
        });
        self.adopt_speech_shelf(read, cx);
    }

    /// The folder is being read; what it holds is there once `read` ends.
    fn adopt_speech_shelf(&mut self, read: Task<Vec<Installed>>, cx: &mut Context<Self>) {
        // screen-scope: the models are the app's; a recording on whichever screen hears with them.
        let task = Self::spawn_app(cx, async move |this, cx| {
            let installed = read.await;
            let _ = this.update(cx, |this, cx| {
                this.preferences.dictation.shelf = Shelf::Read(installed);
                this.speech_models_changed(cx);
            });
        });
        self.preferences.dictation.shelf = Shelf::Reading { _task: task };
    }

    /// The models `account` is offered, asked for when missing or old.
    pub(super) fn refresh_speech_catalog(&mut self, account: AccountId) {
        if let Some(live) = self.account_client_mut(account) {
            let _ = live.driver.refresh_speech_models();
        }
    }

    pub(super) fn speech_catalog(&self, account: AccountId) -> Option<&Catalog> {
        self.account(account)?.media.speech.catalog()
    }

    /// Whether models may download by themselves: where voice messages of
    /// private chats do (tdesktop `Speech::AutoDownload`), and under what
    /// holds every automatic download.
    pub(super) fn speech_may_download(&self, account: AccountId) -> bool {
        self.account(account).is_some_and(|session| {
            let prefs = &session.settings.media_prefs;
            !prefs.data_saver
                && !session.media.disk.holds_auto_downloads()
                && prefs
                    .auto_download
                    .source(AutoDownloadSource::Private)
                    .limit(AutoDownloadKind::Voice)
                    > 0
        })
    }

    /// Download the speech model `id` through `account`, with the helpers it
    /// needs. What is on its way goes on; what failed is tried again.
    pub(super) fn download_speech_model(
        &mut self,
        account: AccountId,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let dictation = &self.preferences.dictation;
        let Some(catalog) = self.speech_catalog(account) else {
            return;
        };
        let asked: Vec<Offer> = catalog
            .wanted(id, dictation.installed())
            .into_iter()
            .cloned()
            .collect();
        for offer in &asked {
            self.keep_unpacking(&offer.id);
        }
        let dictation = &self.preferences.dictation;
        let wanted: Vec<Offer> = asked
            .into_iter()
            .filter(|offer| {
                dictation
                    .jobs
                    .get(&offer.id)
                    .is_none_or(|job| matches!(job.stage, JobStage::Failed(_)))
            })
            .collect();
        let folder = models_folder();
        let room = store::has_room(
            quill::disk_guard::read_volume_quick(&folder).free(),
            &wanted.iter().collect::<Vec<_>>(),
        );
        for offer in wanted {
            let stage = if room {
                self.send_speech_download(account, &offer)
            } else {
                JobStage::Failed(Trouble::NoSpace)
            };
            self.preferences.dictation.jobs.insert(
                offer.id.clone(),
                Job {
                    offer,
                    account,
                    stage,
                },
            );
        }
        self.poll_speech_downloads(cx);
        cx.notify();
    }

    /// Asked for again after a cancel, while it is still being unpacked: it
    /// stays once it is there.
    fn keep_unpacking(&mut self, id: &str) {
        let jobs = &mut self.preferences.dictation.jobs;
        if let Some(job) = jobs.remove(id) {
            let stage = match job.stage {
                JobStage::Dropping { _task } => JobStage::Unpacking { _task },
                stage => stage,
            };
            jobs.insert(id.to_owned(), Job { stage, ..job });
        }
    }

    fn send_speech_download(&mut self, account: AccountId, offer: &Offer) -> JobStage {
        let demo = self.in_demo();
        let sent = self.account_client_mut(account).map_or(demo, |live| {
            live.driver.download_speech_model(offer.file).is_ok()
        });
        if sent {
            JobStage::Transfer
        } else {
            JobStage::Failed(Trouble::Network)
        }
    }

    /// Follow the transfers: a finished one is unpacked, a broken one says
    /// so. Called after TDLib's updates were applied; true when a row of
    /// the settings page may show something new.
    pub(in crate::ui) fn poll_speech_downloads(&mut self, cx: &mut Context<Self>) -> bool {
        let transfers: Vec<(String, Offer, AccountId)> = self
            .preferences
            .dictation
            .jobs
            .iter()
            .filter(|(_, job)| matches!(job.stage, JobStage::Transfer))
            .map(|(id, job)| (id.clone(), job.offer.clone(), job.account))
            .collect();
        let moved = !transfers.is_empty();
        for (id, offer, account) in transfers {
            let stage = match self.account(account) {
                // The account is gone, and the download with it.
                None => Some(JobStage::Failed(Trouble::Network)),
                Some(session) => {
                    let file = session.media.files.get(&offer.file.0);
                    let path = file.and_then(|file| file.usable_path()).map(PathBuf::from);
                    let status = session
                        .media
                        .downloads
                        .status(offer.file.0, &session.media.files);
                    let ended = session.media.downloads.is_stalled_auto(offer.file.0)
                        && status != DownloadStatusView::Downloading;
                    match path {
                        Some(path) => Some(self.unpack_speech_model(offer, path, cx)),
                        None if ended => Some(JobStage::Failed(Trouble::Network)),
                        None => None,
                    }
                }
            };
            if let Some(stage) = stage
                && let Some(job) = self.preferences.dictation.jobs.get_mut(&id)
            {
                job.stage = stage;
            }
        }
        moved
    }

    fn unpack_speech_model(&self, offer: Offer, from: PathBuf, cx: &mut Context<Self>) -> JobStage {
        let folder = models_folder();
        let id = offer.id.clone();
        let mut there = self.preferences.dictation.installed().to_vec();
        let unpacked = cx.background_spawn(async move {
            let installed = store::install(&folder, &offer, &from)?;
            // The first model brings the helpers Quill ships.
            let before = there.len() + 1;
            there.push(installed.clone());
            bundled::unpack_missing(&folder, &mut there);
            Ok((installed, there.split_off(before)))
        });
        // screen-scope: the models are the app's; a recording on whichever screen hears with them.
        let task = Self::spawn_app(cx, async move |this, cx| {
            let result = unpacked.await;
            let _ = this.update(cx, |this, cx| {
                this.speech_model_unpacked(&id, result, cx);
            });
        });
        JobStage::Unpacking { _task: task }
    }

    fn speech_model_unpacked(
        &mut self,
        id: &str,
        result: Result<(Installed, Vec<Installed>), StoreError>,
        cx: &mut Context<Self>,
    ) {
        let dictation = &mut self.preferences.dictation;
        let Some(job) = dictation.jobs.remove(id) else {
            return;
        };
        let (offer, account, dropped) = (
            job.offer,
            job.account,
            matches!(job.stage, JobStage::Dropping { .. }),
        );
        // The task is the one running this: let it end by itself.
        if let JobStage::Unpacking { _task: task } | JobStage::Dropping { _task: task } = job.stage
        {
            task.detach();
        }
        // TDLib's copy has served, or is damaged and would be handed out
        // again by Retry.
        if let Some(live) = self.account_client_mut(account) {
            let _ = live.driver.delete_cached_file(offer.file);
        }
        let dictation = &mut self.preferences.dictation;
        match result {
            Ok((installed, _)) if dropped => remove_later(vec![installed], cx),
            Ok((installed, helpers)) => {
                if let Shelf::Read(shelf) = &mut dictation.shelf {
                    for helper in helpers {
                        if !shelf.iter().any(|file| file.kind == helper.kind) {
                            shelf.push(helper);
                        }
                    }
                    shelf.retain(|file| file.id != installed.id);
                    shelf.push(installed.clone());
                    let old = superseded(shelf, &installed);
                    shelf.retain(|file| !old.contains(file));
                    remove_later(old, cx);
                }
                self.speech_models_changed(cx);
            }
            Err(_) if dropped => {}
            Err(error) => {
                log::warn!("dictation: a speech model was not installed: {error:?}");
                let stage = JobStage::Failed(error.into());
                let job = Job {
                    offer: offer.clone(),
                    account,
                    stage,
                };
                dictation.jobs.insert(offer.id, job);
            }
        }
        cx.notify();
    }

    /// Stop the download of the speech model `id`, and of the helpers when
    /// no other model is on its way.
    pub(super) fn cancel_speech_download(&mut self, id: &str, cx: &mut Context<Self>) {
        let jobs = &self.preferences.dictation.jobs;
        let others = jobs.iter().any(|(other, job)| {
            other != id
                && job.offer.kind == Kind::Speech
                && !matches!(job.stage, JobStage::Failed(_))
        });
        let stopped: Vec<String> = jobs
            .iter()
            .filter(|(other, job)| *other == id || (!others && job.offer.kind != Kind::Speech))
            .map(|(id, _)| id.clone())
            .collect();
        for id in stopped {
            self.stop_speech_job(&id);
        }
        cx.notify();
    }

    fn stop_speech_job(&mut self, id: &str) {
        let Some(job) = self.preferences.dictation.jobs.remove(id) else {
            return;
        };
        match job.stage {
            JobStage::Transfer => {
                if let Some(live) = self.account_client_mut(job.account) {
                    let _ = live.driver.cancel_download(job.offer.file);
                }
            }
            JobStage::Unpacking { _task } | JobStage::Dropping { _task } => {
                let job = Job {
                    stage: JobStage::Dropping { _task },
                    ..job
                };
                self.preferences.dictation.jobs.insert(id.to_owned(), job);
            }
            JobStage::Failed(_) => {}
        }
    }

    /// Delete the speech model that holds `base`, whether it is there, on its
    /// way, or an older one of the same language.
    pub(super) fn delete_speech_model(&mut self, id: &str, base: &str, cx: &mut Context<Self>) {
        self.cancel_speech_download(id, cx);
        if let Shelf::Read(shelf) = &mut self.preferences.dictation.shelf {
            let held = installed_for(shelf, base).map(|file| file.id.clone());
            let gone = shelf
                .extract_if(.., |file| {
                    file.kind == Kind::Speech && (file.id == id || Some(&file.id) == held.as_ref())
                })
                .collect();
            remove_later(gone, cx);
        }
        self.speech_models_changed(cx);
    }

    /// Delete every model and every choice of a language.
    pub(super) fn delete_speech_models(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.preferences.dictation.jobs.keys().cloned().collect();
        for id in ids {
            self.stop_speech_job(&id);
        }
        let dictation = &mut self.preferences.dictation;
        dictation.delete = DeleteAsk::Hidden;
        if let Shelf::Read(shelf) = &mut dictation.shelf {
            // The helpers are part of Quill and stay.
            let speech = shelf.extract_if(.., |file| file.kind == Kind::Speech);
            remove_later(speech.collect(), cx);
        }
        self.change_dictation_prefs(
            |prefs| {
                prefs.added.clear();
            },
            cx,
        );
        self.speech_models_changed(cx);
    }

    /// The file at `path` turned out damaged: it goes, and is downloaded
    /// again where models download by themselves.
    pub(super) fn drop_damaged_model(
        &mut self,
        path: &std::path::Path,
        account: AccountId,
        cx: &mut Context<Self>,
    ) {
        let Shelf::Read(shelf) = &mut self.preferences.dictation.shelf else {
            return;
        };
        let name = path.file_name().and_then(|name| name.to_str());
        let Some(at) = shelf
            .iter()
            .position(|file| Some(file.name.as_str()) == name)
        else {
            return;
        };
        let damaged = shelf.remove(at);
        log::warn!("dictation: a damaged speech model is removed");
        let again = damaged.id.clone();
        if damaged.kind != Kind::Speech {
            // Quill has its own copy of a helper.
            self.unpack_helpers_again(damaged, cx);
            return;
        }
        remove_later(vec![damaged], cx);
        self.speech_models_changed(cx);
        if self.speech_may_download(account) {
            self.download_speech_model(account, &again, cx);
        }
    }

    fn unpack_helpers_again(&mut self, damaged: Installed, cx: &mut Context<Self>) {
        let folder = models_folder();
        let read = cx.background_spawn(async move {
            if let Err(error) = store::remove(&folder, &damaged) {
                log::warn!("dictation: a damaged helper could not be deleted: {error}");
            }
            let mut installed = store::scan(&folder);
            bundled::unpack_missing(&folder, &mut installed);
            installed
        });
        self.adopt_speech_shelf(read, cx);
    }

    /// How the download of the speech model `id` stands. A missing or
    /// failed voice detector keeps an installed model from working, so its
    /// trouble is the model's.
    pub(super) fn speech_fetching(&self, id: &str) -> RowProgress {
        let jobs = &self.preferences.dictation.jobs;
        let voice = || jobs.values().find(|job| job.offer.kind == Kind::Voice);
        let Some(job) = jobs.get(id).or_else(|| {
            let installed = self.preferences.dictation.installed();
            installed
                .iter()
                .any(|file| file.id == id)
                .then(voice)
                .flatten()
        }) else {
            return RowProgress::Still;
        };
        match &job.stage {
            JobStage::Transfer => {
                let ready = self
                    .account(job.account)
                    .and_then(|session| session.media.files.get(&job.offer.file.0))
                    .map_or(0, |file| file.local.downloaded_size());
                RowProgress::Downloaded((ready as f32 / job.offer.size.max(1) as f32).clamp(0., 1.))
            }
            JobStage::Unpacking { .. } => RowProgress::Downloaded(1.),
            JobStage::Dropping { .. } => RowProgress::Still,
            JobStage::Failed(trouble) => RowProgress::Broken(*trouble),
        }
    }

    /// Bring installed models to their newest version, where models download
    /// by themselves. Called when nobody is dictating: what is in use stays
    /// until the new one is there and checked.
    pub(super) fn update_speech_models(&mut self, account: AccountId, cx: &mut Context<Self>) {
        if !self.speech_may_download(account) {
            return;
        }
        let installed = self.preferences.dictation.installed();
        let old: Vec<String> = rows(self.speech_catalog(account), installed)
            .into_iter()
            .filter(|row| row.state == RowState::Outdated)
            .map(|row| row.id)
            .collect();
        for id in old {
            if !self.preferences.dictation.jobs.contains_key(&id) {
                self.download_speech_model(account, &id, cx);
            }
        }
    }

    fn speech_models_changed(&mut self, cx: &mut Context<Self>) {
        self.live_text_library_changed(cx);
        // A message may wait for the language that came.
        self.pump_transcripts(cx);
        cx.notify();
    }
}

/// Delete the files off the UI thread. One that stays (a virus scanner
/// holds it) is found again at the next start.
fn remove_later(files: Vec<Installed>, cx: &mut Context<QuillApp>) {
    if files.is_empty() {
        return;
    }
    let folder = models_folder();
    cx.background_spawn(async move {
        for file in files {
            if let Err(error) = store::remove(&folder, &file) {
                log::warn!("dictation: a speech model could not be deleted: {error}");
            }
        }
    })
    .detach();
}
