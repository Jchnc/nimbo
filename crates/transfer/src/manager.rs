//! The transfer manager: public commands, scheduling and publication.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use nimbo_core::{FOLDER_MIME, FileEntry, FileId};
use nimbo_drive_api::DriveClient;
use tokio::sync::{broadcast, watch};
use tokio::time::MissedTickBehavior;
use tracing::{debug, warn};

use crate::config::ManagerConfig;
use crate::content::ContentSource;
use crate::error::TransferError;
use crate::event::{QueueSnapshot, TransferEvent};
use crate::job::{Job, Outcome};
use crate::queue::{Queue, Signal};
use crate::store::{SessionStore, TransferId, TransferKind, TransferRecord, TransferStatus};
use crate::{download, upload};

const EVENT_BACKLOG: usize = 64;

/// Global transfer queue.
///
/// Commands are `async` and must be polled inside a Tokio runtime; they return
/// as soon as the in-memory state and the store are updated, never when the
/// transfer itself finishes. Cheap to clone; clones share the queue.
#[derive(Clone)]
pub struct TransferManager {
    inner: Arc<Inner>,
}

impl fmt::Debug for TransferManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransferManager").finish_non_exhaustive()
    }
}

pub(crate) struct Inner {
    pub client: DriveClient,
    pub config: Arc<ManagerConfig>,
    store: Arc<dyn SessionStore>,
    state: Mutex<State>,
    view: watch::Sender<Arc<QueueSnapshot>>,
    events: broadcast::Sender<TransferEvent>,
}

struct State {
    queue: Queue,
    next_id: u64,
    /// State changed since the last published snapshot.
    dirty: bool,
    ticker_running: bool,
}

impl TransferManager {
    /// Creates an empty manager; call [`restore`](Self::restore) to pick up
    /// transfers saved by a previous run.
    pub fn new(client: DriveClient, store: Arc<dyn SessionStore>, config: ManagerConfig) -> Self {
        let queue = Queue::new(config.speed_window);
        let (view, _) = watch::channel(Arc::new(QueueSnapshot::default()));
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        Self {
            inner: Arc::new(Inner {
                client,
                config: Arc::new(config),
                store,
                state: Mutex::new(State {
                    queue,
                    next_id: 1,
                    dirty: false,
                    ticker_running: false,
                }),
                view,
                events,
            }),
        }
    }

    /// Loads unfinished transfers from the store and schedules them.
    ///
    /// Transfers that were queued or active resume where they stopped; paused
    /// and failed ones stay as they are; finished ones are pruned. Returns the
    /// number of transfers restored.
    pub async fn restore(&self) -> Result<usize, TransferError> {
        let inner = &self.inner;
        let mut restored = 0;
        for mut record in inner.store.load_all().await? {
            match record.status {
                TransferStatus::Done | TransferStatus::Canceled => {
                    inner.store.remove(record.id).await?;
                    continue;
                }
                TransferStatus::Active | TransferStatus::Queued => {
                    record.status = TransferStatus::Queued;
                }
                TransferStatus::Paused | TransferStatus::Error => {}
            }
            let mut state = inner.lock();
            state.next_id = state.next_id.max(record.id.0 + 1);
            if state.queue.get(record.id).is_none() {
                state.queue.insert(record);
                restored += 1;
            }
        }
        inner.publish_now();
        inner.schedule();
        Ok(restored)
    }

    /// A reader of Drive content that bypasses the queue, for files dragged
    /// out of the window.
    pub fn content_source(&self) -> ContentSource {
        ContentSource::new(self.inner.client.clone(), self.inner.config.export.clone())
    }

    /// Queues one local file for upload into `parent`.
    ///
    /// Use [`enqueue_uploads`](Self::enqueue_uploads) for folders.
    pub async fn enqueue_upload(
        &self,
        path: &Path,
        parent: &FileId,
    ) -> Result<TransferId, TransferError> {
        let metadata = tokio::fs::metadata(path)
            .await
            .map_err(|source| TransferError::io(path, source))?;
        if !metadata.is_file() {
            return Err(TransferError::Unsupported(format!(
                "{} is not a regular file",
                path.display()
            )));
        }
        let name = upload::file_name(path)?;
        let record = self.inner.draft(
            TransferKind::Upload,
            path.to_owned(),
            name,
            metadata.len(),
            Some(parent.clone()),
            None,
        );
        self.inner.add(record).await
    }

    /// Queues files and folders for upload into `parent`.
    ///
    /// Each folder is first recreated in Drive (this call returns after the
    /// whole tree exists), then its files are queued under the matching
    /// folders. Symbolic links are skipped. If folder creation fails midway,
    /// the folders created so far remain in Drive and no file of that folder
    /// is queued.
    pub async fn enqueue_uploads(
        &self,
        paths: &[PathBuf],
        parent: &FileId,
    ) -> Result<Vec<TransferId>, TransferError> {
        let mut ids = Vec::new();
        for path in paths {
            let metadata = tokio::fs::metadata(path)
                .await
                .map_err(|source| TransferError::io(path, source))?;
            if metadata.is_dir() {
                let files = upload::mirror_tree(&self.inner.client, path, parent).await?;
                for file in files {
                    ids.push(self.enqueue_upload(&file.path, &file.parent).await?);
                }
            } else {
                ids.push(self.enqueue_upload(path, parent).await?);
            }
        }
        Ok(ids)
    }

    /// Queues a download of `file` into `dest_dir`.
    ///
    /// The local name is the Drive name made safe for the file system, with
    /// the export extension appended for Google-native files, and a
    /// ` (n)` suffix if the name is already taken. Shortcuts are followed.
    pub async fn enqueue_download(
        &self,
        file: &FileEntry,
        dest_dir: &Path,
    ) -> Result<TransferId, TransferError> {
        let (remote_id, mime_type) = match (&file.shortcut_target_id, &file.shortcut_target_mime) {
            (Some(target), mime) => (target.clone(), mime.clone().unwrap_or_default()),
            (None, _) => (file.id.clone(), file.mime_type.clone()),
        };
        if mime_type == FOLDER_MIME {
            return Err(TransferError::Unsupported(
                "folders cannot be downloaded".to_owned(),
            ));
        }
        let name = download::local_name(&file.name, &mime_type, &self.inner.config.export)?;
        let path = self.inner.unique_path(dest_dir, &name).await;
        let record = self.inner.draft(
            TransferKind::Download,
            path,
            file.name.clone(),
            file.size.unwrap_or(0),
            None,
            Some(remote_id),
        );
        self.inner.add(record).await
    }

    /// Queues downloads of several files into `dest_dir`.
    pub async fn enqueue_downloads(
        &self,
        files: &[FileEntry],
        dest_dir: &Path,
    ) -> Result<Vec<TransferId>, TransferError> {
        let mut ids = Vec::with_capacity(files.len());
        for file in files {
            ids.push(self.enqueue_download(file, dest_dir).await?);
        }
        Ok(ids)
    }

    /// Pauses a transfer: a queued one right away, an active one after its
    /// in-flight chunk or range, keeping its resume state.
    pub async fn pause(&self, id: TransferId) -> Result<(), TransferError> {
        let inner = &self.inner;
        let saved = {
            let mut state = inner.lock();
            let entry = state
                .queue
                .get_mut(id)
                .ok_or(TransferError::UnknownTransfer(id))?;
            match entry.record.status {
                TransferStatus::Paused => return Ok(()),
                TransferStatus::Queued => {
                    entry.record.status = TransferStatus::Paused;
                    Some(entry.record.clone())
                }
                TransferStatus::Active => {
                    if let Some(control) = &entry.control {
                        control.send_if_modified(|signal| {
                            let run = *signal == Signal::Run;
                            if run {
                                *signal = Signal::Pause;
                            }
                            run
                        });
                    }
                    None
                }
                status => return Err(invalid(id, "pause", status)),
            }
        };
        inner.publish_now();
        if let Some(record) = saved {
            inner.store.save(&record).await?;
        }
        Ok(())
    }

    /// Resumes a paused transfer by putting it back in the queue.
    pub async fn resume(&self, id: TransferId) -> Result<(), TransferError> {
        let inner = &self.inner;
        let saved = {
            let mut state = inner.lock();
            let entry = state
                .queue
                .get_mut(id)
                .ok_or(TransferError::UnknownTransfer(id))?;
            match entry.record.status {
                TransferStatus::Paused => {
                    entry.record.status = TransferStatus::Queued;
                    Some(entry.record.clone())
                }
                TransferStatus::Queued => return Ok(()),
                TransferStatus::Active => {
                    // A pause that has not taken effect yet is withdrawn.
                    if let Some(control) = &entry.control {
                        control.send_if_modified(|signal| {
                            let pause = *signal == Signal::Pause;
                            if pause {
                                *signal = Signal::Run;
                            }
                            pause
                        });
                    }
                    None
                }
                status => return Err(invalid(id, "resume", status)),
            }
        };
        if let Some(record) = saved {
            inner.store.save(&record).await?;
        }
        inner.publish_now();
        inner.schedule();
        Ok(())
    }

    /// Cancels a transfer and deletes its partial local data.
    ///
    /// A canceled upload's Drive session is abandoned, never reused.
    pub async fn cancel(&self, id: TransferId) -> Result<(), TransferError> {
        let inner = &self.inner;
        let record = {
            let mut state = inner.lock();
            let entry = state
                .queue
                .get_mut(id)
                .ok_or(TransferError::UnknownTransfer(id))?;
            match entry.record.status {
                TransferStatus::Canceled => return Ok(()),
                TransferStatus::Done => return Err(invalid(id, "cancel", TransferStatus::Done)),
                TransferStatus::Active => {
                    // The running task finishes the cancellation.
                    if let Some(control) = &entry.control {
                        control.send_replace(Signal::Cancel);
                    }
                    return Ok(());
                }
                _ => {
                    entry.record.status = TransferStatus::Canceled;
                    entry.record.clone()
                }
            }
        };
        inner.publish_now();
        download::discard_partial(&record).await;
        inner.store.remove(id).await?;
        Ok(())
    }

    /// Re-queues a failed transfer. Uploads continue from their saved session
    /// and downloads from their completed ranges, when those survived.
    pub async fn retry(&self, id: TransferId) -> Result<(), TransferError> {
        let inner = &self.inner;
        let record = {
            let mut state = inner.lock();
            let entry = state
                .queue
                .get_mut(id)
                .ok_or(TransferError::UnknownTransfer(id))?;
            if entry.record.status != TransferStatus::Error {
                return Err(invalid(id, "retry", entry.record.status));
            }
            entry.record.status = TransferStatus::Queued;
            entry.record.error = None;
            entry.record.clone()
        };
        inner.store.save(&record).await?;
        inner.publish_now();
        inner.schedule();
        Ok(())
    }

    /// Forgets finished and canceled transfers.
    pub async fn clear_finished(&self) -> Result<(), TransferError> {
        let inner = &self.inner;
        let ids = {
            let mut state = inner.lock();
            let mut ids = state.queue.ids_with_status(TransferStatus::Done);
            ids.extend(state.queue.ids_with_status(TransferStatus::Canceled));
            for id in &ids {
                state.queue.remove(*id);
            }
            ids
        };
        inner.publish_now();
        for id in ids {
            inner.store.remove(id).await?;
        }
        Ok(())
    }

    /// Receiver of the published queue state; see [`crate::event`].
    pub fn subscribe(&self) -> watch::Receiver<Arc<QueueSnapshot>> {
        self.inner.view.subscribe()
    }

    /// The queue as of this instant (fresher than the last published one).
    pub fn snapshot(&self) -> Arc<QueueSnapshot> {
        let state = self.inner.lock();
        Arc::new(state.queue.snapshot(Instant::now()))
    }

    /// Receiver of completion and failure events.
    pub fn events(&self) -> broadcast::Receiver<TransferEvent> {
        self.inner.events.subscribe()
    }
}

fn invalid(id: TransferId, action: &'static str, status: TransferStatus) -> TransferError {
    TransferError::InvalidState { id, action, status }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn draft(
        &self,
        kind: TransferKind,
        local_path: PathBuf,
        name: String,
        total_bytes: u64,
        remote_parent_id: Option<FileId>,
        remote_file_id: Option<FileId>,
    ) -> TransferRecord {
        let now = Timestamp::now();
        TransferRecord {
            id: TransferId(0),
            kind,
            local_path,
            remote_parent_id,
            remote_file_id,
            name,
            total_bytes,
            done_bytes: 0,
            session_uri: None,
            status: TransferStatus::Queued,
            error: None,
            created_at: now,
            updated_at: now,
        }
    }

    /// Assigns an id, stores the record and queues it.
    async fn add(
        self: &Arc<Self>,
        mut record: TransferRecord,
    ) -> Result<TransferId, TransferError> {
        {
            let mut state = self.lock();
            record.id = TransferId(state.next_id);
            state.next_id += 1;
            state.queue.insert(record.clone());
        }
        if let Err(error) = self.store.save(&record).await {
            self.lock().queue.remove(record.id);
            return Err(error.into());
        }
        self.publish_now();
        self.schedule();
        Ok(record.id)
    }

    async fn unique_path(&self, dir: &Path, name: &str) -> PathBuf {
        let mut attempt = 0;
        loop {
            let candidate = dir.join(download::numbered_name(name, attempt));
            let queued = self.lock().queue.contains_path(&candidate);
            let on_disk = tokio::fs::try_exists(&candidate).await.unwrap_or(true);
            if !queued && !on_disk {
                return candidate;
            }
            attempt += 1;
        }
    }

    fn publish(&self, state: &mut State) {
        state.dirty = false;
        self.view
            .send_replace(Arc::new(state.queue.snapshot(Instant::now())));
    }

    fn publish_now(&self) {
        let mut state = self.lock();
        self.publish(&mut state);
    }

    // Hooks used by `Job`.

    pub fn read_record(&self, id: TransferId) -> Result<TransferRecord, TransferError> {
        self.lock()
            .queue
            .get(id)
            .map(|entry| entry.record.clone())
            .ok_or(TransferError::UnknownTransfer(id))
    }

    pub fn update_record(&self, id: TransferId, change: impl FnOnce(&mut TransferRecord)) {
        let mut state = self.lock();
        if let Some(entry) = state.queue.get_mut(id) {
            change(&mut entry.record);
            entry.record.updated_at = Timestamp::now();
            state.dirty = true;
        }
    }

    pub fn report_progress(&self, id: TransferId, done_bytes: u64) {
        let mut state = self.lock();
        if let Some(entry) = state.queue.get_mut(id) {
            entry.record.done_bytes = done_bytes;
            entry.meter.record(Instant::now(), done_bytes);
            state.dirty = true;
        }
    }

    pub async fn persist(&self, id: TransferId) {
        let Ok(record) = self.read_record(id) else {
            return;
        };
        if let Err(error) = self.store.save(&record).await {
            warn!(%id, %error, "could not save transfer progress");
        }
    }

    // Scheduling.

    /// Starts queued transfers while there is spare concurrency.
    pub fn schedule(self: &Arc<Self>) {
        let mut started = Vec::new();
        let start_ticker;
        {
            let mut state = self.lock();
            while let Some(next) = state
                .queue
                .start_next(self.config.max_concurrent, Instant::now())
            {
                started.push(next);
            }
            start_ticker = !state.ticker_running && state.queue.active_count() > 0;
            state.ticker_running |= start_ticker;
            if !started.is_empty() {
                self.publish(&mut state);
            }
        }
        for next in started {
            tokio::spawn(Arc::clone(self).run(next.id, next.control));
        }
        if start_ticker {
            tokio::spawn(tick(Arc::downgrade(self), self.config.progress_interval));
        }
    }

    async fn run(self: Arc<Self>, id: TransferId, control: watch::Receiver<Signal>) {
        let job = Job::new(id, Arc::clone(&self), control.clone());
        job.persist().await;
        let result = tokio::select! {
            result = execute(&job) => Some(result),
            () = canceled(control) => None,
        };
        self.finish(id, result).await;
    }

    /// Records how a run ended, persists it and starts the next transfer.
    async fn finish(
        self: &Arc<Self>,
        id: TransferId,
        result: Option<Result<Outcome, TransferError>>,
    ) {
        // Corrupt or abandoned data is deleted while the transfer still counts
        // as active, so a quick retry cannot race with the cleanup.
        let discard = matches!(
            result,
            None | Some(Err(TransferError::ChecksumMismatch { .. }))
        );
        if discard && let Ok(record) = self.read_record(id) {
            download::discard_partial(&record).await;
        }

        let mut event = None;
        let record = {
            let mut state = self.lock();
            let Some(entry) = state.queue.get_mut(id) else {
                return;
            };
            let resume_requested = entry
                .control
                .as_ref()
                .is_some_and(|control| *control.borrow() == Signal::Run);
            entry.control = None;
            let record = &mut entry.record;
            record.updated_at = Timestamp::now();
            match result {
                None => {
                    record.status = TransferStatus::Canceled;
                }
                Some(Ok(Outcome::Done { md5_verified })) => {
                    record.status = TransferStatus::Done;
                    record.error = None;
                    record.session_uri = None;
                    if record.total_bytes == 0 {
                        record.total_bytes = record.done_bytes;
                    }
                    record.done_bytes = record.total_bytes;
                    entry.md5_verified = md5_verified;
                    event = Some(TransferEvent::Completed {
                        id,
                        kind: record.kind,
                        remote_file_id: record.remote_file_id.clone(),
                    });
                }
                Some(Ok(Outcome::Paused)) => {
                    record.status = if resume_requested {
                        TransferStatus::Queued
                    } else {
                        TransferStatus::Paused
                    };
                }
                Some(Err(error)) => {
                    warn!(%id, error = %error.redacted(), "transfer failed");
                    record.status = TransferStatus::Error;
                    record.error = Some(error.to_string());
                    if matches!(error, TransferError::ChecksumMismatch { .. }) {
                        // Corrupt data must not be resumed.
                        record.session_uri = None;
                        record.done_bytes = 0;
                    }
                    event = Some(TransferEvent::Failed {
                        id,
                        reason: error.to_string(),
                    });
                }
            }
            let record = record.clone();
            self.publish(&mut state);
            record
        };

        let saved = if record.status == TransferStatus::Canceled {
            self.store.remove(id).await
        } else {
            self.store.save(&record).await
        };
        if let Err(error) = saved {
            warn!(%id, %error, "could not save transfer state");
        }
        if let Some(event) = event {
            // Nobody listening is fine.
            let _ = self.events.send(event);
        }
        self.schedule();
    }
}

async fn execute(job: &Job) -> Result<Outcome, TransferError> {
    match job.record()?.kind {
        TransferKind::Upload => upload::run(job).await,
        TransferKind::Download => download::run(job).await,
    }
}

/// Completes when a cancel is requested; pends forever otherwise.
async fn canceled(mut control: watch::Receiver<Signal>) {
    loop {
        if *control.borrow_and_update() == Signal::Cancel {
            return;
        }
        if control.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Republishes the queue every `interval` while transfers are active, so
/// speeds stay fresh and a stalled transfer decays to zero.
async fn tick(inner: Weak<Inner>, interval: Duration) {
    let mut timer = tokio::time::interval(interval.max(Duration::from_millis(1)));
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let mut state = inner.lock();
        if state.queue.active_count() == 0 && !state.dirty {
            state.ticker_running = false;
            debug!("progress ticker stopped");
            return;
        }
        inner.publish(&mut state);
    }
}
