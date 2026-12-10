//! What the app remembers between launches: window bounds, the active
//! account, the last place of each account, the details panel, the sort order
//! and the expanded sidebar folders. Stored in `state.toml` next to the user
//! configuration.
//!
//! This is the pure part: the data, its TOML form, atomic writing and the
//! validation of what was read. The file holds identifiers and layout only,
//! never credentials. A missing or unreadable file means defaults; the caller
//! decides how to report it.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result, parse_toml};
use crate::user_config::write_atomic;

/// Name of the file inside the configuration directory.
pub const STATE_FILE: &str = "state.toml";

/// Layout of the file. A file written by a newer layout is ignored.
const VERSION: u32 = 1;

/// Everything remembered between launches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionState {
    version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowState>,
    /// Whether the details panel was open; the configured default applies
    /// until the user toggles it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details_open: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<SortState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_account: Option<String>,
    /// Per account, by account id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub accounts: BTreeMap<String, AccountState>,
    /// App Lock choices per account, by account id; absent values fall back
    /// to the `[lock]` section of the configuration.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lock: BTreeMap<String, LockPrefs>,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            version: VERSION,
            window: None,
            details_open: None,
            sort: None,
            active_account: None,
            accounts: BTreeMap::new(),
            lock: BTreeMap::new(),
        }
    }
}

/// Position and size of the window, in logical pixels. When maximized these
/// are the bounds to return to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

/// A rectangle in logical pixels, such as the bounds of a display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    fn right(&self) -> f32 {
        self.x + self.width
    }

    fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Length of the overlap of the horizontal spans of `self` and `other`.
    fn overlap_x(&self, other: &Rect) -> f32 {
        self.right().min(other.right()) - self.x.max(other.x)
    }
}

/// What a restored window has to satisfy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowLimits {
    pub min_width: f32,
    pub min_height: f32,
    /// How much of the title strip must be on a display for the window to be
    /// reachable, both in width and in height.
    pub min_visible: f32,
}

impl WindowState {
    pub fn bounds(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }

    /// The saved window when it can be shown as it was: finite numbers, not
    /// smaller than the minimum size, not larger than the displays together,
    /// and with its title strip on one of `displays` so it can still be
    /// grabbed. `None` means the defaults apply.
    pub fn validated(&self, displays: &[Rect], limits: WindowLimits) -> Option<Self> {
        let finite = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite());
        if !finite
            || self.width < limits.min_width
            || self.height < limits.min_height
            || displays.is_empty()
        {
            return None;
        }
        let left = displays.iter().map(|d| d.x).fold(f32::INFINITY, f32::min);
        let top = displays.iter().map(|d| d.y).fold(f32::INFINITY, f32::min);
        let right = displays
            .iter()
            .map(Rect::right)
            .fold(f32::NEG_INFINITY, f32::max);
        let bottom = displays
            .iter()
            .map(Rect::bottom)
            .fold(f32::NEG_INFINITY, f32::max);
        if self.width > right - left || self.height > bottom - top {
            return None;
        }
        let strip = Rect {
            height: limits.min_visible,
            ..self.bounds()
        };
        let reachable = displays.iter().any(|display| {
            strip.overlap_x(display) >= limits.min_visible
                && strip.y >= display.y
                && strip.bottom() <= display.bottom()
        });
        reachable.then_some(*self)
    }
}

/// Column of the sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortColumn {
    Name,
    Modified,
    Size,
    Kind,
}

/// Direction of the sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDir {
    Ascending,
    Descending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortState {
    pub column: SortColumn,
    pub direction: SortDir,
}

/// A place the content area can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedView {
    MyDrive,
    Recent,
    Starred,
    SharedWithMe,
    SharedDrives,
    Trash,
    /// A folder, by Drive id.
    Folder(String),
}

/// Flat form of [`SavedView`], so the file reads `view = "folder"` and
/// `folder = "<id>"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ViewKind {
    #[default]
    MyDrive,
    Recent,
    Starred,
    SharedWithMe,
    SharedDrives,
    Trash,
    Folder,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct AccountRaw {
    view: ViewKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    expanded: Vec<String>,
}

impl Default for AccountRaw {
    fn default() -> Self {
        AccountState::default().into()
    }
}

/// What is remembered about one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "AccountRaw", into = "AccountRaw")]
pub struct AccountState {
    /// Where the account was left.
    pub view: SavedView,
    /// Folders unfolded in the sidebar tree, by Drive id.
    pub expanded: Vec<String>,
}

impl Default for AccountState {
    fn default() -> Self {
        Self {
            view: SavedView::MyDrive,
            expanded: Vec::new(),
        }
    }
}

impl From<AccountRaw> for AccountState {
    fn from(raw: AccountRaw) -> Self {
        let view = match raw.view {
            ViewKind::MyDrive => SavedView::MyDrive,
            ViewKind::Recent => SavedView::Recent,
            ViewKind::Starred => SavedView::Starred,
            ViewKind::SharedWithMe => SavedView::SharedWithMe,
            ViewKind::SharedDrives => SavedView::SharedDrives,
            ViewKind::Trash => SavedView::Trash,
            // A folder without an id cannot be opened.
            ViewKind::Folder => raw.folder.map_or(SavedView::MyDrive, SavedView::Folder),
        };
        Self {
            view,
            expanded: raw.expanded,
        }
    }
}

impl From<AccountState> for AccountRaw {
    fn from(state: AccountState) -> Self {
        let (view, folder) = match state.view {
            SavedView::MyDrive => (ViewKind::MyDrive, None),
            SavedView::Recent => (ViewKind::Recent, None),
            SavedView::Starred => (ViewKind::Starred, None),
            SavedView::SharedWithMe => (ViewKind::SharedWithMe, None),
            SavedView::SharedDrives => (ViewKind::SharedDrives, None),
            SavedView::Trash => (ViewKind::Trash, None),
            SavedView::Folder(id) => (ViewKind::Folder, Some(id)),
        };
        Self {
            view,
            folder,
            expanded: state.expanded,
        }
    }
}

impl AccountState {
    /// The place to reopen, given how to tell whether a folder id still names
    /// a folder the cache knows. A folder that is gone falls back to My Drive.
    pub fn view_to_open(&self, folder_exists: impl FnOnce(&str) -> bool) -> SavedView {
        match &self.view {
            SavedView::Folder(id) if !folder_exists(id) => SavedView::MyDrive,
            other => other.clone(),
        }
    }

    /// The expanded folders that still exist, in the order saved.
    pub fn existing_expanded(&self, mut exists: impl FnMut(&str) -> bool) -> Vec<String> {
        self.expanded
            .iter()
            .filter(|id| exists(id))
            .cloned()
            .collect()
    }
}

/// What one account chose about App Lock, over the `[lock]` defaults. A value
/// that is `None` follows the configuration. Whether the lock is switched on
/// is not stored here: that belongs to the account's key store.
///
/// These are preferences, not secrets: the file is plain text and anyone who
/// can edit it can already read it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LockPrefs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_minutes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_on_os_lock: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_on_minimize: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wipe_after_failures: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_email: Option<bool>,
    /// The user answered the offer to protect the account after signing in,
    /// so it is not made again.
    #[serde(skip_serializing_if = "is_false")]
    pub offer_dismissed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl SessionState {
    /// Parses the contents of a state file. A file written by a newer layout
    /// is rejected rather than half understood.
    pub fn parse(source: &str) -> Result<Self> {
        let state: Self = parse_toml(STATE_FILE, source)?;
        if state.version != VERSION {
            return Err(Error::invalid(
                "version",
                format!("layout {} is not supported", state.version),
            ));
        }
        Ok(state)
    }

    /// The TOML form of the state.
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).map_err(|source| Error::Serialize {
            what: STATE_FILE.to_owned(),
            source,
        })
    }

    /// Reads `path`. A missing file is the empty state.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(Error::io(path, err)),
        }
    }

    /// Reads `path`, falling back to the empty state when the file cannot be
    /// used. The reason comes back for the caller to log.
    pub fn load_or_default(path: &Path) -> (Self, Option<Error>) {
        match Self::load(path) {
            Ok(state) => (state, None),
            Err(error) => (Self::default(), Some(error)),
        }
    }

    /// Writes the state to `path` atomically: a sibling temporary file is
    /// renamed over it, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, &self.to_toml()?)
    }

    /// Forgets the accounts not in `known`: their places and, when it names
    /// one of them, the active account.
    pub fn retain_accounts(&mut self, known: &[&str]) {
        self.accounts.retain(|id, _| known.contains(&id.as_str()));
        self.lock.retain(|id, _| known.contains(&id.as_str()));
        if self
            .active_account
            .as_deref()
            .is_some_and(|id| !known.contains(&id))
        {
            self.active_account = None;
        }
    }

    /// The saved active account when it is still signed in; otherwise the
    /// first of `known`.
    pub fn resolve_active<'a>(&self, known: &[&'a str]) -> Option<&'a str> {
        let saved = self.active_account.as_deref()?;
        known.iter().copied().find(|id| *id == saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: WindowLimits = WindowLimits {
        min_width: 800.,
        min_height: 500.,
        min_visible: 100.,
    };

    fn display() -> Rect {
        Rect {
            x: 0.,
            y: 0.,
            width: 1920.,
            height: 1080.,
        }
    }

    fn window(x: f32, y: f32, width: f32, height: f32) -> WindowState {
        WindowState {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    fn sample() -> SessionState {
        let mut state = SessionState {
            window: Some(WindowState {
                maximized: true,
                ..window(40., 60., 1280., 800.)
            }),
            details_open: Some(false),
            sort: Some(SortState {
                column: SortColumn::Name,
                direction: SortDir::Ascending,
            }),
            active_account: Some("111".to_owned()),
            ..SessionState::default()
        };
        state.accounts.insert(
            "111".to_owned(),
            AccountState {
                view: SavedView::Folder("folder-1".to_owned()),
                expanded: vec!["a".to_owned(), "b".to_owned()],
            },
        );
        state.accounts.insert(
            "222".to_owned(),
            AccountState {
                view: SavedView::Trash,
                expanded: Vec::new(),
            },
        );
        state
    }

    #[test]
    fn round_trips_through_toml() {
        let state = sample();
        let text = state.to_toml().unwrap();
        assert_eq!(SessionState::parse(&text).unwrap(), state);
    }

    #[test]
    fn empty_state_round_trips_and_reads_as_defaults() {
        let text = SessionState::default().to_toml().unwrap();
        assert_eq!(SessionState::parse(&text).unwrap(), SessionState::default());
        assert_eq!(SessionState::parse("").unwrap(), SessionState::default());
    }

    #[test]
    fn written_file_is_readable_and_names_views_and_folders() {
        let text = sample().to_toml().unwrap();
        assert!(text.contains("view = \"folder\""), "{text}");
        assert!(text.contains("folder = \"folder-1\""), "{text}");
        assert!(text.contains("view = \"trash\""), "{text}");
        assert!(text.contains("column = \"name\""), "{text}");
    }

    #[test]
    fn unset_values_are_not_written() {
        let text = SessionState::default().to_toml().unwrap();
        assert!(!text.contains("window"), "{text}");
        assert!(!text.contains("sort"), "{text}");
        assert!(!text.contains("active_account"), "{text}");
    }

    #[test]
    fn corrupt_or_newer_files_are_rejected() {
        assert!(SessionState::parse("this is = = not toml").is_err());
        assert!(SessionState::parse("details_open = \"yes\"").is_err());
        assert!(SessionState::parse("version = 99").is_err());
        assert!(SessionState::parse("[sort]\ncolumn = \"color\"\ndirection = \"up\"").is_err());
    }

    #[test]
    fn unknown_keys_are_tolerated() {
        let state = SessionState::parse("future_setting = 3\n[window]\nx = 1.0\ny = 2.0\nwidth = 900.0\nheight = 600.0\nextra = true\n").unwrap();
        assert_eq!(state.window.unwrap().width, 900.);
    }

    #[test]
    fn a_folder_view_without_an_id_opens_my_drive() {
        let state =
            SessionState::parse("[accounts.a]\nview = \"folder\"\nexpanded = [\"x\"]\n").unwrap();
        let account = &state.accounts["a"];
        assert_eq!(account.view, SavedView::MyDrive);
        assert_eq!(account.expanded, ["x"]);
    }

    #[test]
    fn missing_file_is_the_empty_state_and_corrupt_file_reports_why() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STATE_FILE);
        let (state, error) = SessionState::load_or_default(&path);
        assert_eq!(state, SessionState::default());
        assert!(error.is_none());

        fs::write(&path, "{{{{").unwrap();
        let (state, error) = SessionState::load_or_default(&path);
        assert_eq!(state, SessionState::default());
        assert!(error.is_some());
    }

    #[test]
    fn save_replaces_the_file_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join(STATE_FILE);
        sample().save(&path).unwrap();
        assert_eq!(SessionState::load(&path).unwrap(), sample());

        let mut changed = sample();
        changed.details_open = Some(true);
        changed.save(&path).unwrap();
        assert_eq!(SessionState::load(&path).unwrap(), changed);
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(leftovers, [std::ffi::OsString::from(STATE_FILE)]);
    }

    #[test]
    fn window_inside_a_display_is_kept() {
        let saved = window(100., 80., 1280., 800.);
        assert_eq!(saved.validated(&[display()], LIMITS), Some(saved));
    }

    #[test]
    fn maximized_flag_survives_validation() {
        let saved = WindowState {
            maximized: true,
            ..window(0., 0., 1920., 1080.)
        };
        assert_eq!(saved.validated(&[display()], LIMITS), Some(saved));
    }

    #[test]
    fn window_below_the_minimum_size_is_rejected() {
        assert!(
            window(0., 0., 799., 600.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
        assert!(
            window(0., 0., 1000., 499.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
    }

    #[test]
    fn window_on_a_display_that_is_gone_is_rejected() {
        let saved = window(2000., 100., 1000., 700.);
        assert!(saved.validated(&[display()], LIMITS).is_none());
        let second = Rect {
            x: 1920.,
            ..display()
        };
        assert!(saved.validated(&[display(), second], LIMITS).is_some());
    }

    #[test]
    fn window_whose_title_strip_is_off_screen_is_rejected() {
        // Above the top edge, and so low that the strip is cut by the bottom.
        assert!(
            window(100., -50., 1000., 700.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
        assert!(
            window(100., 1050., 1000., 700.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
        // Only a sliver horizontally on screen.
        assert!(
            window(1880., 100., 1000., 700.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
    }

    #[test]
    fn window_partly_off_a_side_is_kept_while_reachable() {
        let saved = window(-300., 100., 1000., 700.);
        assert_eq!(saved.validated(&[display()], LIMITS), Some(saved));
    }

    #[test]
    fn window_larger_than_every_display_is_rejected() {
        assert!(
            window(0., 0., 5000., 700.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
    }

    #[test]
    fn non_finite_bounds_and_no_displays_are_rejected() {
        assert!(
            window(f32::NAN, 0., 1000., 700.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
        assert!(
            window(0., 0., f32::INFINITY, 700.)
                .validated(&[display()], LIMITS)
                .is_none()
        );
        assert!(window(0., 0., 1000., 700.).validated(&[], LIMITS).is_none());
    }

    #[test]
    fn missing_folder_falls_back_to_my_drive() {
        let account = AccountState {
            view: SavedView::Folder("gone".to_owned()),
            expanded: Vec::new(),
        };
        assert_eq!(account.view_to_open(|_| false), SavedView::MyDrive);
        assert_eq!(
            account.view_to_open(|id| id == "gone"),
            SavedView::Folder("gone".to_owned())
        );
    }

    #[test]
    fn special_views_are_not_checked_against_the_cache() {
        let account = AccountState {
            view: SavedView::Starred,
            expanded: Vec::new(),
        };
        assert_eq!(
            account.view_to_open(|_| unreachable!("no folder to look up")),
            SavedView::Starred
        );
    }

    #[test]
    fn expanded_folders_that_are_gone_are_dropped_in_order() {
        let account = AccountState {
            view: SavedView::MyDrive,
            expanded: ["a", "b", "c"].map(String::from).to_vec(),
        };
        assert_eq!(account.existing_expanded(|id| id != "b"), ["a", "c"]);
    }

    #[test]
    fn lock_choices_round_trip_and_unset_ones_are_not_written() {
        let mut state = SessionState::default();
        state.lock.insert(
            "111".to_owned(),
            LockPrefs {
                idle_minutes: Some(10),
                strict: Some(true),
                offer_dismissed: true,
                ..LockPrefs::default()
            },
        );
        let text = state.to_toml().unwrap();
        assert!(text.contains("idle_minutes = 10"), "{text}");
        assert!(!text.contains("hide_email"), "{text}");
        assert_eq!(SessionState::parse(&text).unwrap(), state);
        assert!(!SessionState::default().to_toml().unwrap().contains("lock"));
    }

    #[test]
    fn lock_choices_of_signed_out_accounts_are_forgotten() {
        let mut state = SessionState::default();
        state.lock.insert("111".to_owned(), LockPrefs::default());
        state.lock.insert("222".to_owned(), LockPrefs::default());
        state.retain_accounts(&["222"]);
        assert!(!state.lock.contains_key("111"));
        assert!(state.lock.contains_key("222"));
    }

    #[test]
    fn signed_out_accounts_are_forgotten() {
        let mut state = sample();
        state.retain_accounts(&["222"]);
        assert!(state.accounts.contains_key("222"));
        assert!(!state.accounts.contains_key("111"));
        assert_eq!(state.active_account, None);

        let mut state = sample();
        state.retain_accounts(&["111", "222"]);
        assert_eq!(state.active_account.as_deref(), Some("111"));
        assert_eq!(state.accounts.len(), 2);
    }

    #[test]
    fn active_account_must_still_be_signed_in() {
        let state = sample();
        assert_eq!(state.resolve_active(&["000", "111"]), Some("111"));
        assert_eq!(state.resolve_active(&["000", "222"]), None);
        assert_eq!(SessionState::default().resolve_active(&["000"]), None);
    }
}
