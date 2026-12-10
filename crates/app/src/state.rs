//! UI state of the shell: which screen is up, which popover or dialog is
//! open, and the location the rest of the shell refers to. Drive data lives
//! in [`crate::drive_model::DriveModel`]; this model owns no I/O.

use gpui_kit::Context;
use nimbo_core::{FileId, View};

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
    Transfers,
}

/// The open folder, as other parts of the shell need to name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderNode {
    pub id: FileId,
    pub name: String,
}

/// Storage quota of the active account, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Storage {
    pub used: u64,
    /// `None` when the plan has no limit.
    pub total: Option<u64>,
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

#[derive(Debug)]
pub struct ShellState {
    screen: Screen,
    popover: Option<Popover>,
    view: View,
    folder: Option<FolderNode>,
    details_open: bool,
    dialog: Option<Dialog>,
}

impl ShellState {
    pub fn new(details_open: bool) -> Self {
        Self {
            screen: Screen::Welcome,
            popover: None,
            view: View::MyDriveRoot,
            folder: None,
            details_open,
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

    /// The view the content area shows.
    pub fn view(&self) -> &View {
        &self.view
    }

    /// The open folder, once its name is known.
    pub fn current_folder(&self) -> Option<&FolderNode> {
        self.folder.as_ref()
    }

    /// Records where the content area is; called by the drive model.
    pub fn set_location(&mut self, view: View, folder: Option<FolderNode>, cx: &mut Context<Self>) {
        if self.view != view || self.folder != folder {
            self.view = view;
            self.folder = folder;
            cx.notify();
        }
    }

    pub fn details_open(&self) -> bool {
        self.details_open
    }

    pub fn popover(&self) -> Option<Popover> {
        self.popover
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
