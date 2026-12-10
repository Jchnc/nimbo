//! Background synchronization of one account's cache with Drive.
//!
//! The engine indexes the whole drive once (resumable only by restarting the
//! listing), then follows the Changes API. The UI never waits on it: it reads
//! the cache, calls [`SyncEngine::fetch_folder_now`] for instant content while
//! indexing runs, and reacts to [`SyncEvent`]s.

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use futures::TryStreamExt;
use nimbo_config::SyncSettings;
use nimbo_core::{FileEntry, FileId};
use nimbo_drive_api::model::StorageQuota;
use nimbo_drive_api::{DriveClient, DriveError, ListParams};
use tokio::sync::{broadcast, mpsc, watch};
use tokio::time::MissedTickBehavior;
use tracing::{debug, info, warn};

use crate::state::keys;
use crate::{CacheDb, SyncError, SyncEvent};

/// Alias Drive accepts for the My Drive root folder.
const ROOT_ALIAS: &str = "root";

/// Events buffered per subscriber before the slowest one starts lagging.
const EVENT_CAPACITY: usize = 256;

/// HTTP status Drive answers with when a change token is too old.
const GONE: u16 = 410;

/// Tuning of a [`SyncEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncConfig {
    /// Time between automatic polls of the Changes API.
    pub poll_interval: Duration,
}

impl From<&SyncSettings> for SyncConfig {
    fn from(settings: &SyncSettings) -> Self {
        Self {
            poll_interval: Duration::from_secs(settings.poll_interval_s),
        }
    }
}

#[derive(Debug)]
enum Command {
    SyncNow,
}

#[derive(Debug)]
struct Shared {
    client: DriveClient,
    db: CacheDb,
    events: broadcast::Sender<SyncEvent>,
    quota: watch::Sender<Option<StorageQuota>>,
}

/// Handle to the background sync task of one account.
///
/// Cloning is cheap. The task stops once every clone has been dropped.
#[derive(Debug, Clone)]
pub struct SyncEngine {
    shared: Arc<Shared>,
    commands: mpsc::Sender<Command>,
}

impl SyncEngine {
    /// Spawns the sync task: it starts (or resumes) the initial indexing
    /// immediately, then polls every `config.poll_interval`.
    ///
    /// Must be called from within a tokio runtime.
    pub fn start(client: DriveClient, db: CacheDb, config: SyncConfig) -> Self {
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let (quota, _) = watch::channel(None);
        let (commands, inbox) = mpsc::channel(1);
        let shared = Arc::new(Shared {
            client,
            db,
            events,
            quota,
        });
        tokio::spawn(run(Arc::clone(&shared), inbox, config.poll_interval));
        Self { shared, commands }
    }

    /// Subscribes to sync events.
    pub fn subscribe(&self) -> broadcast::Receiver<SyncEvent> {
        self.shared.events.subscribe()
    }

    /// Requests an immediate sync (window focus, F5). Requests made while one
    /// is already pending are coalesced.
    pub fn sync_now(&self) {
        // A full channel means a sync is already queued; a closed one cannot
        // happen while this handle exists.
        let _ = self.commands.try_send(Command::SyncNow);
    }

    /// The most recently read storage quota.
    pub fn quota(&self) -> Option<StorageQuota> {
        self.shared.quota.borrow().clone()
    }

    /// The cache this engine writes to.
    pub fn db(&self) -> &CacheDb {
        &self.shared.db
    }

    /// Lists `folder` straight from Drive and caches the result, so the UI
    /// has content before indexing reaches it. Emits
    /// [`SyncEvent::FolderUpdated`] when done.
    ///
    /// `folder` may be the alias `root`, which is resolved to the real id.
    pub async fn fetch_folder_now(&self, folder: &FileId) -> Result<(), SyncError> {
        let folder = self.shared.resolve_folder(folder).await?;
        self.shared
            .index(ListParams::children(&folder), false)
            .await?;
        self.shared.emit(SyncEvent::FolderUpdated(folder));
        Ok(())
    }
}

/// Runs a step on a fixed cadence; on-demand requests add a step without
/// shifting the schedule.
async fn run(shared: Arc<Shared>, mut inbox: mpsc::Receiver<Command>, period: Duration) {
    let mut ticks = tokio::time::interval(period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticks.tick() => {}
            command = inbox.recv() => match command {
                Some(Command::SyncNow) => debug!("sync requested"),
                None => return,
            },
        }
        shared.step().await;
    }
}

impl Shared {
    fn emit(&self, event: SyncEvent) {
        // No subscribers is fine.
        let _ = self.events.send(event);
    }

    async fn db<T, F>(&self, f: F) -> Result<T, SyncError>
    where
        T: Send + 'static,
        F: FnOnce(&CacheDb) -> crate::Result<T> + Send + 'static,
    {
        Ok(self.db.call(f).await?)
    }

    /// One unit of work: the initial indexing if it is not finished, otherwise
    /// a poll of the Changes API. Failures are published, not propagated.
    async fn step(&self) {
        let result = match self.db(|db| db.is_initial_sync_done()).await {
            Ok(true) => self.poll_changes().await,
            Ok(false) => self.initial_sync().await,
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            warn!(%error, "sync failed");
            self.emit(SyncEvent::Error(Arc::new(error)));
        }
    }

    async fn initial_sync(&self) -> Result<(), SyncError> {
        info!("starting initial sync");
        let root = self.client.file_get(&FileId::new(ROOT_ALIAS)).await?;
        self.store_root(&root.id).await?;

        // Taken before listing: anything that changes while we list shows up
        // in the first poll instead of being missed.
        let token = self.client.changes_start_page_token(None).await?;

        let indexed = self.index(ListParams::default(), true).await?;
        self.db(move |db| db.finish_initial_sync(&token)).await?;
        info!(indexed, "initial sync done");
        self.emit(SyncEvent::InitialSyncDone);
        self.refresh_quota().await;
        Ok(())
    }

    async fn poll_changes(&self) -> Result<(), SyncError> {
        let Some(token) = self.db(|db| db.start_page_token()).await? else {
            // Flag and token disagree; start over.
            self.db(|db| db.reset_sync()).await?;
            return self.initial_sync().await;
        };
        let set = match self.client.changes_list(&token).await {
            Ok(set) => set,
            Err(error) if token_expired(&error) => {
                warn!("change token expired; reindexing");
                self.db(|db| db.reset_sync()).await?;
                return self.initial_sync().await;
            }
            Err(error) => return Err(error.into()),
        };
        let applied = self.db(move |db| db.apply_changes(&set)).await?;
        debug!(
            upserted = applied.upserted,
            removed = applied.removed,
            "changes applied"
        );
        let changed = !applied.is_empty();
        if changed {
            for folder in applied.touched_folders {
                self.emit(SyncEvent::FolderUpdated(folder));
            }
            self.emit(SyncEvent::ChangesApplied);
        }
        if changed || self.quota.borrow().is_none() {
            self.refresh_quota().await;
        }
        Ok(())
    }

    /// Lists `params` page by page, caching each page as it arrives.
    async fn index(&self, params: ListParams, report_progress: bool) -> Result<u64, SyncError> {
        let mut pages = pin!(self.client.files_list(params));
        let mut indexed = 0;
        while let Some(page) = pages.try_next().await? {
            let entries: Vec<FileEntry> = page.files.into_iter().map(FileEntry::from).collect();
            indexed += entries.len() as u64;
            self.db(move |db| db.upsert_files(&entries)).await?;
            if report_progress {
                self.emit(SyncEvent::Progress { indexed });
            }
        }
        Ok(indexed)
    }

    async fn store_root(&self, id: &FileId) -> Result<(), SyncError> {
        let id = id.as_str().to_owned();
        self.db(move |db| db.set_state(keys::ROOT_ID, &id)).await
    }

    async fn resolve_folder(&self, folder: &FileId) -> Result<FileId, SyncError> {
        if folder.as_str() != ROOT_ALIAS {
            return Ok(folder.clone());
        }
        if let Some(root) = self.db(|db| db.root_id()).await? {
            return Ok(root);
        }
        let root = self.client.file_get(folder).await?.id;
        self.store_root(&root).await?;
        Ok(root)
    }

    /// Reads the quota; a failure only costs a stale gauge, so it is logged.
    async fn refresh_quota(&self) {
        match self.client.about().await {
            Ok(about) => {
                self.quota.send_replace(Some(about.storage_quota.clone()));
                self.emit(SyncEvent::QuotaUpdated(about.storage_quota));
            }
            Err(error) => warn!(%error, "could not read the storage quota"),
        }
    }
}

/// Whether Drive rejected the change token as too old or unknown.
fn token_expired(error: &DriveError) -> bool {
    matches!(error, DriveError::NotFound { .. })
        || matches!(error, DriveError::Http { status, .. } if *status == GONE)
}
