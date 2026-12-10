//! UI state of the shell: what is shown, which popover is open and the data
//! the sidebar and header reflect. Drive data arrives from outside (see
//! [`Workspace`]); this model owns no I/O.

use std::collections::HashMap;
use std::mem;

use gpui_kit::{Context, EventEmitter};
use nimbo_core::{FileFilter, FileId, SortDirection, SortKey, SortOrder, View};

/// Which top-level screen the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// No account is signed in.
    Welcome,
    /// Sign-in started; the user is finishing it in the browser.
    WaitingForBrowser,
    /// No OAuth client credentials are configured.
    MissingCredentials,
    /// An account is active and the file manager is shown.
    Ready,
}

/// The popovers anchored to the shell. At most one is open at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popover {
    Sort,
    Filter,
    Account,
    Appearance,
}

/// A folder in the sidebar tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderNode {
    pub id: FileId,
    pub name: String,
    /// `None` for folders directly under My Drive.
    pub parent: Option<FileId>,
}

/// Storage quota of the active account, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Storage {
    pub used: u64,
    pub total: u64,
}

/// Everything account specific the shell displays. Replaced whenever the
/// active account changes.
#[derive(Debug, Clone)]
pub struct Workspace {
    /// Known folders, parents before their children, in sidebar order.
    pub folders: Vec<FolderNode>,
    pub storage: Option<Storage>,
    pub view: View,
    /// Number of entries in the current folder.
    pub item_count: usize,
    pub pending_transfers: usize,
}

/// Why a sign-in attempt failed, as far as the user needs to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInFailure {
    /// The user declined access on the consent screen.
    Denied,
    TimedOut,
    Other,
}

/// A modal dialog over the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    /// Google rejected the stored session of this account.
    SessionExpired {
        email: String,
    },
    SignInFailed(SignInFailure),
}

/// Notifications for views that hold state of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellEvent {
    /// The current view changed; per-view input such as search should reset.
    Navigated,
}

#[derive(Debug)]
pub struct ShellState {
    screen: Screen,
    popover: Option<Popover>,
    view: View,
    back: Vec<View>,
    forward: Vec<View>,
    folders: Vec<FolderNode>,
    storage: Option<Storage>,
    item_count: usize,
    sort: SortOrder,
    filter: FileFilter,
    filter_counts: HashMap<FileFilter, usize>,
    details_open: bool,
    pending_transfers: usize,
    dialog: Option<Dialog>,
}

impl EventEmitter<ShellEvent> for ShellState {}

impl ShellState {
    pub fn new(details_open: bool) -> Self {
        Self {
            screen: Screen::Welcome,
            popover: None,
            view: View::MyDriveRoot,
            back: Vec::new(),
            forward: Vec::new(),
            folders: Vec::new(),
            storage: None,
            item_count: 0,
            sort: SortOrder::default(),
            filter: FileFilter::All,
            filter_counts: HashMap::new(),
            details_open,
            pending_transfers: 0,
            dialog: None,
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref()
    }

    pub fn show_dialog(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        self.dialog = Some(dialog);
        self.popover = None;
        cx.notify();
    }

    pub fn close_dialog(&mut self, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            cx.notify();
        }
    }

    pub fn set_screen(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = screen;
        self.popover = None;
        cx.notify();
    }

    /// Replaces the account specific data and returns to a clean state.
    pub fn load_workspace(&mut self, workspace: Workspace, cx: &mut Context<Self>) {
        self.folders = workspace.folders;
        self.storage = workspace.storage;
        self.view = workspace.view;
        self.item_count = workspace.item_count;
        self.pending_transfers = workspace.pending_transfers;
        self.back.clear();
        self.forward.clear();
        self.filter = FileFilter::All;
        self.popover = None;
        cx.emit(ShellEvent::Navigated);
        cx.notify();
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn storage(&self) -> Option<Storage> {
        self.storage
    }

    pub fn item_count(&self) -> usize {
        self.item_count
    }

    pub fn pending_transfers(&self) -> usize {
        self.pending_transfers
    }

    pub fn sort(&self) -> SortOrder {
        self.sort
    }

    pub fn filter(&self) -> FileFilter {
        self.filter
    }

    pub fn filter_count(&self, filter: FileFilter) -> usize {
        self.filter_counts.get(&filter).copied().unwrap_or(0)
    }

    pub fn details_open(&self) -> bool {
        self.details_open
    }

    pub fn popover(&self) -> Option<Popover> {
        self.popover
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn navigate(&mut self, view: View, cx: &mut Context<Self>) {
        if view == self.view {
            return;
        }
        self.back.push(mem::replace(&mut self.view, view));
        self.forward.clear();
        self.finish_navigation(cx);
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = self.back.pop() {
            self.forward.push(mem::replace(&mut self.view, previous));
            self.finish_navigation(cx);
        }
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.forward.pop() {
            self.back.push(mem::replace(&mut self.view, next));
            self.finish_navigation(cx);
        }
    }

    fn finish_navigation(&mut self, cx: &mut Context<Self>) {
        self.filter = FileFilter::All;
        self.popover = None;
        cx.emit(ShellEvent::Navigated);
        cx.notify();
    }

    pub fn toggle_details(&mut self, cx: &mut Context<Self>) {
        self.details_open = !self.details_open;
        cx.notify();
    }

    /// Opens `popover`, or closes it when it is already open.
    pub fn toggle_popover(&mut self, popover: Popover, cx: &mut Context<Self>) {
        self.popover = (self.popover != Some(popover)).then_some(popover);
        cx.notify();
    }

    /// Closes `popover` only if it is the one currently open.
    pub fn close_popover(&mut self, popover: Popover, cx: &mut Context<Self>) {
        if self.popover == Some(popover) {
            self.close_popovers(cx);
        }
    }

    pub fn close_popovers(&mut self, cx: &mut Context<Self>) {
        if self.popover.take().is_some() {
            cx.notify();
        }
    }

    pub fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        let direction = match key {
            SortKey::Name | SortKey::Kind => SortDirection::Ascending,
            SortKey::Modified | SortKey::Size => SortDirection::Descending,
        };
        self.sort = SortOrder::new(key, direction);
        self.popover = None;
        cx.notify();
    }

    pub fn set_filter(&mut self, filter: FileFilter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.popover = None;
        cx.notify();
    }

    /// The folder shown when the view is a real folder.
    pub fn current_folder(&self) -> Option<&FolderNode> {
        match &self.view {
            View::Folder(id) => self.folder(id),
            _ => None,
        }
    }

    fn folder(&self, id: &FileId) -> Option<&FolderNode> {
        self.folders.iter().find(|folder| &folder.id == id)
    }

    /// The path above the current folder as navigation targets, My Drive
    /// first. Empty when the view is not a folder.
    pub fn trail<'a>(&'a self, my_drive: &'a str) -> Vec<(View, &'a str)> {
        if self.current_folder().is_none() {
            return Vec::new();
        }
        let ancestors = self
            .ancestors()
            .into_iter()
            .map(|folder| (View::Folder(folder.id.clone()), folder.name.as_str()));
        std::iter::once((View::MyDriveRoot, my_drive))
            .chain(ancestors)
            .collect()
    }

    /// Folders from My Drive down to, and excluding, the current one.
    fn ancestors(&self) -> Vec<&FolderNode> {
        let mut chain = Vec::new();
        let mut next = self
            .current_folder()
            .and_then(|folder| folder.parent.as_ref());
        while let Some(folder) = next.and_then(|id| self.folder(id)) {
            chain.push(folder);
            next = folder.parent.as_ref();
        }
        chain.reverse();
        chain
    }

    /// Sidebar folders with their nesting depth: the root folders plus the
    /// children of every folder on the path to the current one.
    pub fn visible_folders(&self) -> Vec<(&FolderNode, usize)> {
        let mut expanded: Vec<&FileId> = self.ancestors().iter().map(|f| &f.id).collect();
        expanded.extend(self.current_folder().map(|folder| &folder.id));
        self.folders
            .iter()
            .filter(|folder| folder.parent.as_ref().is_none_or(|p| expanded.contains(&p)))
            .map(|folder| (folder, self.depth(folder)))
            .collect()
    }

    fn depth(&self, folder: &FolderNode) -> usize {
        let mut depth = 0;
        let mut next = folder.parent.as_ref();
        while let Some(parent) = next.and_then(|id| self.folder(id)) {
            depth += 1;
            next = parent.parent.as_ref();
        }
        depth
    }
}

/// i18n key naming a view that is not a folder.
pub fn view_title_key(view: &View) -> Option<&'static str> {
    match view {
        View::Folder(_) => None,
        View::MyDriveRoot => Some("sidebar.my_drive"),
        View::Recent => Some("sidebar.recent"),
        View::Starred => Some("sidebar.starred"),
        View::SharedWithMe => Some("sidebar.shared_with_me"),
        View::SharedDrives => Some("sidebar.shared_drives"),
        View::Trash => Some("sidebar.trash"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, parent: Option<&str>) -> FolderNode {
        FolderNode {
            id: FileId::new(id),
            name: id.to_owned(),
            parent: parent.map(FileId::new),
        }
    }

    fn state_at(current: &str) -> ShellState {
        let mut state = ShellState::new(true);
        state.folders = vec![
            node("assets", None),
            node("projects", None),
            node("games", Some("projects")),
            node("levels", Some("games")),
            node("portfolio", Some("projects")),
            node("backups", None),
        ];
        state.view = View::Folder(FileId::new(current));
        state
    }

    #[test]
    fn sidebar_expands_the_current_path() {
        let state = state_at("games");
        let shown: Vec<_> = state
            .visible_folders()
            .into_iter()
            .map(|(folder, depth)| (folder.id.as_str().to_owned(), depth))
            .collect();
        let expected = [
            ("assets", 0),
            ("projects", 0),
            ("games", 1),
            ("levels", 2),
            ("portfolio", 1),
            ("backups", 0),
        ];
        assert_eq!(
            shown,
            expected.map(|(id, depth)| (id.to_owned(), depth)).to_vec()
        );
    }

    #[test]
    fn collapsed_folders_hide_their_children() {
        let state = state_at("assets");
        assert_eq!(state.visible_folders().len(), 3);
    }

    #[test]
    fn ancestors_run_from_the_top() {
        let state = state_at("levels");
        let names: Vec<_> = state.ancestors().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["projects", "games"]);
    }
}
