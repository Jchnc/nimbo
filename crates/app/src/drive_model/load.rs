//! Reading the content of the open view: from the cache for the user's own
//! files, from the API for shared drives and for searches the cache cannot
//! answer yet.

use jiff::Zoned;
use nimbo_cache::{CacheError, SyncError};
use nimbo_core::{EntryFilters, FileEntry, FileFilter, FileId, View};
use nimbo_drive_api::{DriveClient, DriveError, SearchSpec};

use super::{Arc, ContentsHits, Context, DriveModel, HashSet, LoadError, Status, ToastKind};
use crate::services::Services;
use crate::shared_drives;
use crate::snapshot::{self, CleanupRequest, Request, Snapshot};
use crate::theme::EnvExt;

/// Drive's alias for the My Drive root, for folders the cache has not seen.
const ROOT_ALIAS: &str = "root";

/// Where a listing comes from.
enum Source {
    Cache,
    Remote(Remote),
}

/// A listing answered by the API.
#[derive(Debug, Clone)]
enum Remote {
    Drives,
    Folder { id: FileId, drive_root: bool },
    Search(SearchSpec),
}

/// A whole-drive search inside file contents, which only Drive can answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ContentsSearch {
    query: String,
    filters: EntryFilters,
}

impl ContentsSearch {
    /// The query for Drive. The type filter stays local so the menu's counts
    /// cover every type.
    fn spec(&self) -> SearchSpec {
        let resolved = self.filters.resolve(&Zoned::now());
        SearchSpec {
            text: self.query.clone(),
            in_contents: true,
            kind: FileFilter::All,
            modified_after: resolved.modified_after,
            owner: resolved.owner,
        }
    }
}

impl From<&DriveError> for LoadError {
    fn from(error: &DriveError) -> Self {
        match error {
            DriveError::Network(_) => Self::Network,
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<&SyncError> for LoadError {
    fn from(error: &SyncError) -> Self {
        match error {
            SyncError::Drive(error) => error.into(),
            SyncError::Cache(error) => Self::Other(error.to_string()),
        }
    }
}

async fn fetch(client: &DriveClient, remote: &Remote) -> Result<Vec<FileEntry>, DriveError> {
    match remote {
        Remote::Drives => shared_drives::list_drives(client).await,
        Remote::Folder { id, drive_root } => {
            shared_drives::list_folder(client, id, *drive_root).await
        }
        Remote::Search(spec) => shared_drives::search(client, spec).await,
    }
}

impl DriveModel {
    fn request(&self, cx: &Context<Self>) -> Request {
        Request {
            view: self.view().clone(),
            filter: self.filter,
            sort: self.sort,
            search: self.search.clone(),
            everywhere: self.everywhere.clone(),
            filters: self.filters.resolve(&Zoned::now()),
            remote_hits: self.current_hits(),
            recent_limit: Self::recent_limit(cx),
            cleanup: CleanupRequest {
                tab: self.cleanup_tab,
                largest_limit: cx.env().config.cleanup.largest_limit,
                groups_limit: cx.env().config.cleanup.duplicate_groups_limit,
            },
            open_folders: self.sidebar.expanded(),
        }
    }

    fn source(&self) -> Source {
        if let Some(query) = &self.everywhere
            && !self.initial_sync_done
            && self.synced
        {
            let search = ContentsSearch {
                query: query.clone(),
                filters: self.filters,
            };
            let spec = SearchSpec {
                in_contents: self.in_contents,
                ..search.spec()
            };
            return Source::Remote(Remote::Search(spec));
        }
        match self.view() {
            View::SharedDrives => Source::Remote(Remote::Drives),
            View::Folder(id) if self.registry.contains(id) => Source::Remote(Remote::Folder {
                id: id.clone(),
                drive_root: self.registry.is_drive_root(id),
            }),
            _ => Source::Cache,
        }
    }

    /// What Drive answered for the search that is on screen, if it did.
    fn current_hits(&self) -> Arc<Vec<FileEntry>> {
        match (&self.contents_hits, self.contents_search()) {
            (Some(hits), Some(search)) if hits.search == search => hits.entries.clone(),
            _ => Arc::default(),
        }
    }

    /// The search inside contents the user asked for, once the cache is the
    /// source of the listing (before that Drive answers every search).
    fn contents_search(&self) -> Option<ContentsSearch> {
        let query = self.everywhere.as_ref()?;
        (self.in_contents && self.synced).then(|| ContentsSearch {
            query: query.clone(),
            filters: self.filters,
        })
    }

    /// Asks Drive for the matches inside contents, once per search.
    fn fetch_contents(
        &mut self,
        account: &Arc<crate::account_services::AccountServices>,
        cx: &mut Context<Self>,
    ) {
        let Some(search) = self.contents_search() else {
            self.contents_pending = None;
            return;
        };
        let answered = self
            .contents_hits
            .as_ref()
            .is_some_and(|hits| hits.search == search);
        if answered || self.contents_pending.as_ref() == Some(&search) {
            return;
        }
        self.contents_pending = Some(search.clone());
        let client = account.client().clone();
        let spec = search.spec();
        let session = self.session;
        let found = cx
            .global::<Services>()
            .spawn(async move { shared_drives::search(&client, &spec).await });
        cx.spawn(async move |this, cx| {
            let Ok(result) = found.await else { return };
            this.update(cx, |this, cx| {
                this.contents_loaded(session, search, result, cx)
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn contents_loaded(
        &mut self,
        session: u64,
        search: ContentsSearch,
        result: Result<Vec<FileEntry>, DriveError>,
        cx: &mut Context<Self>,
    ) {
        if session != self.session || self.contents_pending.as_ref() != Some(&search) {
            return;
        }
        self.contents_pending = None;
        match result {
            Ok(entries) => {
                self.contents_hits = Some(ContentsHits {
                    search,
                    entries: Arc::new(entries),
                });
                self.reload(cx);
            }
            Err(error) => {
                tracing::warn!(%error, "could not search file contents on Drive");
                let text = cx.env().t("advanced_filter.contents_failed");
                self.show_toast(ToastKind::Error, text, cx);
            }
        }
    }

    /// Reads the current view again and shows it when it arrives.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            return;
        };
        self.generation += 1;
        let generation = self.generation;
        let request = self.request(cx);
        match self.source() {
            Source::Cache => {
                let db = account.db().clone();
                let loaded = cx.global::<Services>().spawn(async move {
                    db.call(move |db| snapshot::load_cached(db, &request)).await
                });
                cx.spawn(async move |this, cx| {
                    let Ok(result) = loaded.await else { return };
                    this.update(cx, |this, cx| this.cached_loaded(generation, result, cx))
                        .ok();
                })
                .detach();
                self.fetch_contents(&account, cx);
            }
            Source::Remote(remote) => {
                let client = account.client().clone();
                let loaded = cx.global::<Services>().spawn(async move {
                    let entries = fetch(&client, &remote).await;
                    (remote, entries)
                });
                cx.spawn(async move |this, cx| {
                    let Ok((remote, result)) = loaded.await else {
                        return;
                    };
                    this.update(cx, |this, cx| {
                        this.remote_loaded(generation, request, remote, result, cx)
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    fn cached_loaded(
        &mut self,
        generation: u64,
        result: Result<Snapshot, CacheError>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        match result {
            Ok(snapshot) => {
                self.initial_sync_done = snapshot.initial_sync_done;
                self.watched = snapshot
                    .trail
                    .iter()
                    .chain(&snapshot.current)
                    .map(|folder| folder.id.clone())
                    .chain(snapshot.root_id.clone())
                    .collect();
                self.install(snapshot, cx);
            }
            Err(error) => self.fail(LoadError::Other(error.to_string()), cx),
        }
    }

    fn remote_loaded(
        &mut self,
        generation: u64,
        request: Request,
        remote: Remote,
        result: Result<Vec<FileEntry>, DriveError>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        let all = match result {
            Ok(all) => all,
            Err(error) => {
                tracing::warn!(%error, "could not list from Drive");
                self.fail((&error).into(), cx);
                return;
            }
        };
        let (current, trail) = match &remote {
            Remote::Drives => {
                self.registry.record_drives(&all);
                (None, Vec::new())
            }
            Remote::Folder { id, .. } => {
                self.registry.record_children(&all);
                (self.registry.get(id).cloned(), self.registry.trail(id))
            }
            Remote::Search(_) => (None, Vec::new()),
        };
        self.watched = HashSet::new();
        let snapshot = Snapshot::from_remote(all, &request, current, trail, self.initial_sync_done);
        self.install(snapshot, cx);
    }

    /// Makes `snapshot` what is shown.
    fn install(&mut self, mut snapshot: Snapshot, cx: &mut Context<Self>) {
        if let Some(listing) = snapshot.sidebar.take() {
            self.sidebar.apply(listing);
            let path = snapshot
                .trail
                .iter()
                .chain(&snapshot.current)
                .map(|folder| folder.id.clone());
            let current = snapshot.current.as_ref().map(|folder| &folder.id);
            self.sidebar.follow(current, path);
        }
        self.snapshot = snapshot;
        self.selection.retain_listed(&self.snapshot.entries);
        self.fetch_if_missing(cx);
        self.apply_reveal(cx);
        self.status = self.derive_status();
        if self.status == Status::Loading {
            if !self.listing_loader.is_loading() {
                self.listing_loader.begin_immediate(cx);
            }
        } else {
            self.listing_loader.end(cx);
        }
        self.shell.update(cx, |shell, cx| {
            shell.set_location(self.history.current().clone(), self.location_node(), cx)
        });
        self.remember_place(cx);
        self.sync_tree_loader(cx);
        self.refresh_info(cx);
        cx.notify();
    }

    fn fail(&mut self, error: LoadError, cx: &mut Context<Self>) {
        self.status = Status::Failed(error);
        self.listing_loader.end(cx);
        cx.notify();
    }

    /// A skeleton shows while an empty listing is still expected to fill up.
    fn derive_status(&self) -> Status {
        let waiting = match self.view() {
            View::Folder(_) | View::MyDriveRoot => self.fetching.is_some(),
            _ => self.synced && !self.initial_sync_done,
        };
        let expecting_content = self.snapshot.total() == 0
            && waiting
            && self.everywhere.is_none()
            && !self.is_remote_view();
        if expecting_content {
            Status::Loading
        } else {
            Status::Ready
        }
    }

    /// While the first indexing runs the folder may not be cached yet: ask
    /// Drive for it directly, once.
    fn fetch_if_missing(&mut self, cx: &mut Context<Self>) {
        if self.initial_sync_done
            || !self.synced
            || self.everywhere.is_some()
            || self.is_remote_view()
        {
            return;
        }
        let target = match self.view() {
            View::Folder(id) => id.clone(),
            View::MyDriveRoot => FileId::new(ROOT_ALIAS),
            _ => return,
        };
        if self.fetching.as_ref() == Some(&target) || self.fetched.contains(&target) {
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        self.fetching = Some(target.clone());
        let session = self.session;
        let fetched = {
            let target = target.clone();
            cx.global::<Services>()
                .spawn(async move { account.fetch_folder_now(&target).await })
        };
        cx.spawn(async move |this, cx| {
            let Ok(result) = fetched.await else { return };
            this.update(cx, |this, cx| {
                this.fetched_folder(session, target, result, cx)
            })
            .ok();
        })
        .detach();
    }

    fn fetched_folder(
        &mut self,
        session: u64,
        target: FileId,
        result: Result<(), SyncError>,
        cx: &mut Context<Self>,
    ) {
        if session != self.session {
            return;
        }
        let was_current = self.fetching.as_ref() == Some(&target);
        if was_current {
            self.fetching = None;
        }
        match result {
            Ok(()) => {
                self.fetched.insert(target);
                self.reload(cx);
            }
            Err(error) => {
                tracing::warn!(%error, "could not fetch the folder");
                if was_current {
                    self.fail((&error).into(), cx);
                }
            }
        }
    }
}
