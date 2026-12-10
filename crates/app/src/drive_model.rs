//! The Drive content the window shows: the open view and its listing, the
//! selection, navigation history, the sidebar tree and the storage quota.
//!
//! # Data flow
//!
//! Every change of what is shown (navigation, sort, filter, search, a sync
//! event) ends in [`DriveModel::reload`], which reads one
//! [`Snapshot`](crate::snapshot::Snapshot) on the services runtime and
//! applies it here when it arrives. Each reload bumps a generation counter,
//! so the result of a superseded one is discarded. Nothing in this module
//! touches the disk or the network on the UI thread.

mod actions;
mod breakdown;
mod cleanup;
mod drag_out;
mod load;
mod locate;
mod restore;
mod select;
mod sharing;
mod sidebar;
mod sync;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::{Context, Entity, EventEmitter, Task};
use nimbo_config::Loading;
use nimbo_core::{
    AccountId, DatePreset, EntryFilters, FileEntry, FileFilter, FileId, OwnerFilter, SortKey,
    SortOrder, View,
};

use crate::account_services::AccountServices;
use crate::cleanup::CleanupTab;
use crate::listing::pick_sort;
use crate::loading::{Loader, Phase};
use crate::navigation::{History, parent_view};
use crate::selection::Selection;
use crate::shared_drives::Registry;
use crate::sidebar_tree::{SidebarFolder, SidebarTree};
use crate::snapshot::Snapshot;
use crate::state::{FolderNode, ShellState, Storage, view_title_key};
use crate::state_map::sort_to_state;
use crate::state_store::StateStore;
use crate::theme::EnvExt;
use load::ContentsSearch;

pub use actions::{Toast, ToastKind};
pub use select::SelectionInfo;

/// Notifications for views that keep state of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveEvent {
    /// The user moved to another view; per-view input such as the search
    /// box and the scroll position should reset.
    Navigated,
    /// The entry at this index of the listing was selected on arrival (a link
    /// to a file) and should be scrolled into view.
    Revealed(usize),
    /// The model set the search text itself (from the command palette).
    SearchSet,
}

/// Drive's answer to a search inside file contents.
#[derive(Debug, Clone)]
struct ContentsHits {
    search: ContentsSearch,
    entries: Arc<Vec<FileEntry>>,
}

/// Why a listing could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// Google Drive could not be reached.
    Network,
    Other(String),
}

/// How far loading the current view has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Nothing to show yet; a skeleton stands in for the rows.
    Loading,
    Ready,
    Failed(LoadError),
}

/// A piece of text the views translate or print as is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    /// An i18n key.
    Key(&'static str),
    Text(String),
    /// The title of a whole-drive search for this query.
    SearchResults(String),
}

/// A clickable part of the path above the open folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    pub view: View,
    pub label: Label,
}

/// Where a place lives, for the details panel: a root and the folders below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// i18n key of the root, My Drive or Shared drives.
    pub root: &'static str,
    pub folders: Vec<String>,
}

/// The state of one account's content. One instance lives for the whole
/// window; [`attach`](Self::attach) points it at an account.
pub struct DriveModel {
    shell: Entity<ShellState>,
    account: Option<Arc<AccountServices>>,
    /// Navigation history per account, kept across account switches.
    histories: HashMap<AccountId, History<View>>,
    history: History<View>,
    sort: SortOrder,
    filter: FileFilter,
    /// Name filter typed in the search box.
    search: String,
    /// Whole-drive query, after Enter.
    everywhere: Option<String>,
    /// Modified and owner filters, next to the type filter.
    filters: EntryFilters,
    /// Whether the whole-drive query also looks inside file contents.
    in_contents: bool,
    /// What Drive answered to the last search inside contents.
    contents_hits: Option<ContentsHits>,
    /// The search inside contents that Drive has not answered yet.
    contents_pending: Option<ContentsSearch>,
    selection: Selection,
    info: Option<SelectionInfo>,
    snapshot: Snapshot,
    sidebar: SidebarTree,
    /// The tree of every account that is not the one shown.
    sidebars: HashMap<AccountId, SidebarTree>,
    /// Bytes per kind of the owned files, for the storage bar.
    breakdown: breakdown::Breakdown,
    /// Folders whose update means the current content may have changed.
    watched: HashSet<FileId>,
    status: Status,
    quota: Option<Storage>,
    initial_sync_done: bool,
    /// Whether the account is kept in sync at all (not for fixtures).
    synced: bool,
    registry: Registry,
    /// Folder being fetched from Drive because the cache lacks it.
    fetching: Option<FileId>,
    /// Folders already fetched this session.
    fetched: HashSet<FileId>,
    /// An entry to select as soon as the listing shows it.
    reveal: Option<FileId>,
    /// Bumped by every reload; results of older ones are dropped.
    generation: u64,
    /// Bumped when the account changes; guards tasks that outlive a reload.
    session: u64,
    last_progress_reload: Option<std::time::Instant>,
    /// Forwards sync events; dropping it stops the forwarding.
    pump: Option<Task<()>>,
    /// The notice about an action, and the timer that dismisses it.
    toast: Option<Toast>,
    toast_timer: Option<Task<()>>,
    /// The entry whose name is edited in its row.
    renaming: Option<FileId>,
    /// The saved place of the account is being checked; nothing is listed yet.
    restoring: bool,
    /// Skeleton timing of the listing, the details panel, the sidebar tree
    /// and the storage quota.
    listing_loader: Loader,
    details_loader: Loader,
    tree_loader: Loader,
    quota_loader: Loader,
    /// Numbers rows that exist only until Drive answers.
    sequence: u64,
    /// Counts finished sharing changes, so an open dialog knows to read again.
    sharing_revision: u64,
    /// The entries of the internal drag in progress, for dragging out.
    outbound: Option<drag_out::Outbound>,
    /// The list of the free-up-space view.
    cleanup_tab: CleanupTab,
}

impl EventEmitter<DriveEvent> for DriveModel {}

impl std::fmt::Debug for DriveModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriveModel")
            .field("view", self.history.current())
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl DriveModel {
    pub fn new(shell: Entity<ShellState>, sort: SortOrder, loading: &Loading) -> Self {
        Self {
            shell,
            account: None,
            histories: HashMap::new(),
            history: History::new(View::MyDriveRoot),
            sort,
            filter: FileFilter::All,
            search: String::new(),
            everywhere: None,
            filters: EntryFilters::default(),
            in_contents: false,
            contents_hits: None,
            contents_pending: None,
            selection: Selection::default(),
            info: None,
            snapshot: Snapshot::default(),
            sidebar: SidebarTree::default(),
            sidebars: HashMap::new(),
            breakdown: breakdown::Breakdown::default(),
            watched: HashSet::new(),
            status: Status::Loading,
            quota: None,
            initial_sync_done: false,
            synced: false,
            registry: Registry::default(),
            fetching: None,
            fetched: HashSet::new(),
            reveal: None,
            generation: 0,
            session: 0,
            last_progress_reload: None,
            pump: None,
            toast: None,
            toast_timer: None,
            renaming: None,
            restoring: false,
            listing_loader: Loader::new(loading),
            details_loader: Loader::new(loading),
            tree_loader: Loader::new(loading),
            quota_loader: Loader::new(loading),
            sequence: 0,
            sharing_revision: 0,
            outbound: None,
            cleanup_tab: CleanupTab::default(),
        }
    }

    // --- Account -----------------------------------------------------------

    /// Starts showing `services`' account, restoring its navigation history.
    pub fn attach(&mut self, services: Arc<AccountServices>, cx: &mut Context<Self>) {
        self.park();
        let id = services.id().clone();
        let parked = self.histories.remove(&id);
        // The first time an account shows up in this run, it reopens where it was left.
        let saved = parked
            .is_none()
            .then(|| StateStore::get(cx).accounts.get(id.as_str()).cloned())
            .flatten();
        self.history = parked.unwrap_or_else(|| History::new(View::MyDriveRoot));
        self.quota = services.quota().as_ref().map(sync::storage_from);
        #[cfg(debug_assertions)]
        self.defer_fixture_quota(&services, cx);
        self.listing_loader.begin_immediate(cx);
        if self.quota.is_none() {
            self.quota_loader.begin(cx);
        } else {
            self.quota_loader.end(cx);
        }
        self.synced = services.is_synced();
        self.pump = self.start_pump(&services, cx);
        self.account = Some(services);
        self.reset_view_state();
        self.sidebar = self.sidebars.remove(&id).unwrap_or_default();
        self.shell.update(cx, |shell, cx| shell.close_popovers(cx));
        cx.emit(DriveEvent::Navigated);
        match saved {
            Some(saved) => self.restore_place(saved, cx),
            None => self.reload(cx),
        }
        self.refresh_breakdown(cx);
        cx.notify();
    }

    /// Stops showing any account.
    pub fn detach(&mut self, cx: &mut Context<Self>) {
        self.park();
        self.reset_view_state();
        self.quota = None;
        for loader in [
            &mut self.listing_loader,
            &mut self.details_loader,
            &mut self.tree_loader,
            &mut self.quota_loader,
        ] {
            loader.end(cx);
        }
        cx.notify();
    }

    /// Releases the current account, keeping its history for a later return.
    fn park(&mut self) {
        self.session += 1;
        self.pump = None;
        if let Some(account) = self.account.take() {
            let history = std::mem::replace(&mut self.history, History::new(View::MyDriveRoot));
            self.histories.insert(account.id().clone(), history);
            let tree = std::mem::take(&mut self.sidebar);
            self.sidebars.insert(account.id().clone(), tree);
        }
    }

    /// Forgets everything about the previous place: listing, search,
    /// selection, filter and what was learned about shared drives.
    fn reset_view_state(&mut self) {
        self.generation += 1;
        self.filter = FileFilter::All;
        self.search.clear();
        self.everywhere = None;
        self.clear_advanced_filters();
        self.selection.clear();
        self.info = None;
        self.snapshot = Snapshot::default();
        self.sidebar = SidebarTree::default();
        self.breakdown = breakdown::Breakdown::default();
        self.watched.clear();
        self.status = Status::Loading;
        self.initial_sync_done = false;
        self.registry.clear();
        self.fetching = None;
        self.fetched.clear();
        self.reveal = None;
        self.renaming = None;
        self.restoring = false;
        self.toast = None;
        self.toast_timer = None;
    }

    /// Forgets what the window said about names outside the list: the notice
    /// of the last action and a rename in progress. Called when the account
    /// locks, so none of it is there when it opens again.
    pub fn forget_transient(&mut self, cx: &mut Context<Self>) {
        self.toast = None;
        self.toast_timer = None;
        self.renaming = None;
        cx.notify();
    }

    // --- What is shown -----------------------------------------------------

    pub fn view(&self) -> &View {
        self.history.current()
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn entries(&self) -> &Arc<Vec<FileEntry>> {
        &self.snapshot.entries
    }

    pub fn sort(&self) -> SortOrder {
        self.sort
    }

    pub fn filter(&self) -> FileFilter {
        self.filter
    }

    pub fn filters(&self) -> EntryFilters {
        self.filters
    }

    /// Whether the whole-drive search looks inside file contents.
    pub fn in_contents(&self) -> bool {
        self.in_contents
    }

    /// Whether Drive is still answering a search inside contents; the listing
    /// shows the cache's matches meanwhile.
    pub fn contents_pending(&self) -> bool {
        self.contents_pending.is_some()
    }

    /// Whether a type, date, owner or contents filter is active.
    pub fn is_filtered(&self) -> bool {
        self.filter != FileFilter::All || self.has_advanced_filters()
    }

    /// Whether any filter besides the type narrows the listing.
    pub fn has_advanced_filters(&self) -> bool {
        !self.filters.is_empty() || self.in_contents
    }

    /// Entries per filter, for the filter menu.
    pub fn filter_count(&self, filter: FileFilter) -> usize {
        self.snapshot.counts.get(&filter).copied().unwrap_or(0)
    }

    /// Entries of the view before the type filter.
    pub fn total(&self) -> usize {
        self.snapshot.total()
    }

    /// Whether a search or filter narrows the listing.
    pub fn is_narrowed(&self) -> bool {
        self.filter != FileFilter::All
            || self.has_advanced_filters()
            || !self.search.trim().is_empty()
            || self.everywhere.is_some()
    }

    /// The visible rows of the My Drive tree.
    pub fn sidebar(&self) -> Vec<SidebarFolder> {
        self.sidebar.rows()
    }

    /// Whether the My Drive section of the sidebar is unfolded.
    pub fn sidebar_open(&self) -> bool {
        self.sidebar.section_open()
    }

    pub fn quota(&self) -> Option<Storage> {
        self.quota
    }

    /// How the placeholder of the listing stands.
    pub fn listing_phase(&self) -> Phase {
        self.listing_loader.phase()
    }

    /// How the placeholders of the details panel stand.
    pub fn details_phase(&self) -> Phase {
        self.details_loader.phase()
    }

    /// How the placeholder of folders being read in the sidebar stands.
    pub fn tree_phase(&self) -> Phase {
        self.tree_loader.phase()
    }

    /// How the placeholder of the storage quota stands.
    pub fn quota_phase(&self) -> Phase {
        self.quota_loader.phase()
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    /// The open folder, when the view is one and its entry is loaded.
    pub fn current_folder(&self) -> Option<&FileEntry> {
        match self.view() {
            View::Folder(id) => self.snapshot.current.as_ref().filter(|f| &f.id == id),
            _ => None,
        }
    }

    /// The title of the header: the folder, the special view or the search.
    pub fn title(&self) -> Label {
        if let Some(query) = &self.everywhere {
            return Label::SearchResults(query.clone());
        }
        match view_title_key(self.view()) {
            Some(key) => Label::Key(key),
            None => Label::Text(
                self.current_folder()
                    .map(|folder| folder.name.clone())
                    .unwrap_or_default(),
            ),
        }
    }

    /// The clickable path above the title; empty for special views.
    pub fn breadcrumb(&self) -> Vec<Crumb> {
        if self.everywhere.is_some() {
            return Vec::new();
        }
        let View::Folder(id) = self.view() else {
            return Vec::new();
        };
        let root = if self.registry.contains(id) {
            Crumb {
                view: View::SharedDrives,
                label: Label::Key("sidebar.shared_drives"),
            }
        } else {
            Crumb {
                view: View::MyDriveRoot,
                label: Label::Key("sidebar.my_drive"),
            }
        };
        std::iter::once(root)
            .chain(self.snapshot.trail.iter().map(|folder| Crumb {
                view: View::Folder(folder.id.clone()),
                label: Label::Text(folder.name.clone()),
            }))
            .collect()
    }

    /// Where the open folder lives, for the details panel.
    pub fn location(&self) -> Option<Location> {
        self.current_folder()?;
        let View::Folder(id) = self.view() else {
            return None;
        };
        Some(Location {
            root: if self.registry.contains(id) {
                "sidebar.shared_drives"
            } else {
                "sidebar.my_drive"
            },
            folders: self
                .snapshot
                .trail
                .iter()
                .map(|folder| folder.name.clone())
                .collect(),
        })
    }

    // --- Navigation --------------------------------------------------------

    /// Moves to `view`, clearing selection, filter and search.
    pub fn navigate(&mut self, view: View, cx: &mut Context<Self>) {
        self.history.visit(view);
        self.arrived(cx);
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.history.back().is_some() {
            self.arrived(cx);
        }
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        if self.history.forward().is_some() {
            self.arrived(cx);
        }
    }

    /// Moves to the parent folder (Backspace).
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        let View::Folder(id) = self.view() else {
            return;
        };
        let target = if self.registry.contains(id) {
            Some(match self.snapshot.trail.last() {
                Some(parent) => View::Folder(parent.id.clone()),
                None => View::SharedDrives,
            })
        } else {
            parent_view(self.view(), &self.snapshot.trail)
        };
        if let Some(target) = target {
            self.navigate(target, cx);
        }
    }

    /// Common tail of every move: a fresh start in the (new) current view.
    fn arrived(&mut self, cx: &mut Context<Self>) {
        self.restoring = false;
        self.renaming = None;
        self.reveal = None;
        self.filter = FileFilter::All;
        self.search.clear();
        self.everywhere = None;
        self.clear_advanced_filters();
        self.selection.clear();
        self.info = None;
        if self.is_remote_view() {
            // Slow and not cached: do not leave the previous folder on screen.
            self.snapshot.entries = Arc::default();
            self.status = Status::Loading;
            self.listing_loader.begin_immediate(cx);
        } else {
            self.listing_loader.begin(cx);
        }
        self.shell.update(cx, |shell, cx| shell.close_popovers(cx));
        cx.emit(DriveEvent::Navigated);
        self.reload(cx);
        self.remember_place(cx);
        cx.notify();
    }

    /// Whether the open view is listed from the API instead of the cache.
    fn is_remote_view(&self) -> bool {
        match self.view() {
            View::SharedDrives => true,
            View::Folder(id) => self.registry.contains(id),
            _ => false,
        }
    }

    // --- Sort, filter, search ----------------------------------------------

    /// Sorts by `key`, or flips the direction when it is already the key.
    pub fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        self.sort = pick_sort(self.sort, key);
        let sort = sort_to_state(self.sort);
        StateStore::update(cx, |state| state.sort = Some(sort));
        self.shell.update(cx, |shell, cx| shell.close_popovers(cx));
        self.reload(cx);
    }

    pub fn set_filter(&mut self, filter: FileFilter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.shell.update(cx, |shell, cx| shell.close_popovers(cx));
        self.reload(cx);
    }

    pub fn set_modified(&mut self, modified: Option<DatePreset>, cx: &mut Context<Self>) {
        self.filters.modified = modified;
        self.filters_changed(cx);
    }

    pub fn set_owner(&mut self, owner: Option<OwnerFilter>, cx: &mut Context<Self>) {
        self.filters.owner = owner;
        self.filters_changed(cx);
    }

    /// Looks inside file contents when searching the whole drive.
    pub fn set_in_contents(&mut self, in_contents: bool, cx: &mut Context<Self>) {
        self.in_contents = in_contents;
        self.filters_changed(cx);
    }

    /// Drops the type, modified, owner and contents filters.
    pub fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.filter = FileFilter::All;
        self.clear_advanced_filters();
        self.filters_changed(cx);
    }

    fn clear_advanced_filters(&mut self) {
        self.filters = EntryFilters::default();
        self.in_contents = false;
        self.contents_hits = None;
        self.contents_pending = None;
    }

    /// Reloads after a filter changed. The filter menu stays open so several
    /// can be combined.
    fn filters_changed(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
        cx.notify();
    }

    /// Filters the open view by name as the user types. Typing again after a
    /// whole-drive search returns to the view.
    pub fn set_search(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.search {
            return;
        }
        self.search = text;
        self.everywhere = None;
        self.reload(cx);
    }

    /// The text of the search box.
    pub fn search_text(&self) -> &str {
        &self.search
    }

    /// Searches the whole drive for `query` as if it had been typed in the
    /// search box and submitted.
    pub fn search_for(&mut self, query: String, cx: &mut Context<Self>) {
        self.search = query;
        cx.emit(DriveEvent::SearchSet);
        self.search_everywhere(cx);
    }

    /// Searches the whole drive for the typed text (Enter).
    pub fn search_everywhere(&mut self, cx: &mut Context<Self>) {
        let query = self.search.trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.everywhere = Some(query);
        self.selection.clear();
        self.info = None;
        if !self.initial_sync_done {
            // Answered by the API, which takes a moment.
            self.snapshot.entries = Arc::default();
            self.status = Status::Loading;
            self.listing_loader.begin_immediate(cx);
        } else {
            self.listing_loader.begin(cx);
        }
        self.reload(cx);
        cx.notify();
    }

    /// F5: polls for changes and reloads what is shown.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.sync_now();
        self.reload(cx);
    }

    /// Polls Drive for changes now (window focus, F5).
    pub fn sync_now(&self) {
        if let Some(account) = &self.account {
            account.sync_now();
        }
    }

    fn recent_limit(cx: &Context<Self>) -> u32 {
        cx.env().config.sync.recent_limit
    }
}

impl DriveModel {
    /// The shell-level view of where the content area is.
    fn location_node(&self) -> Option<FolderNode> {
        self.current_folder().map(|folder| FolderNode {
            id: folder.id.clone(),
            name: folder.name.clone(),
        })
    }
}

impl DriveModel {
    /// The account's services could not be started; shown as a load error.
    pub fn open_failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.status = Status::Failed(LoadError::Other(message));
        cx.notify();
    }
}
