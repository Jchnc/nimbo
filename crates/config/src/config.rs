use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

use crate::catalog::Catalog;
use crate::embedded;
use crate::error::{Error, Result, parse_toml};
use crate::session_state::LockPrefs;

/// Largest `files.list` page size accepted by the Drive API.
const DRIVE_MAX_PAGE_SIZE: u32 = 1000;

/// Effective configuration: embedded defaults overlaid with user layers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub appearance: Appearance,
    pub runtime: Runtime,
    pub layout: Layout,
    pub ui: Ui,
    pub sync: SyncSettings,
    pub transfers: Transfers,
    pub auth: Auth,
    pub export: Export,
    pub updates: Updates,
    pub logging: Logging,
    pub state: StateSettings,
    pub loading: Loading,
    pub drag_out: DragOut,
    pub cleanup: Cleanup,
    pub lock: Lock,
    #[serde(default)]
    pub oauth: OAuth,
    pub navigation: Navigation,
}

/// Theme, accent and language selection.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    pub theme: String,
    pub accent: String,
    pub language: String,
}

/// Settings of the background runtime.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    /// Worker threads of the tokio runtime that does network, keychain and
    /// database work.
    pub worker_threads: u32,
}

/// Panel sizes and visibility.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub sidebar_width: u32,
    pub details_width: u32,
    pub details_open: bool,
    /// How the file list is drawn.
    pub view_mode: ViewMode,
}

/// How the file list is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    /// One row per entry with the Name, Modified, Type and Size columns.
    #[default]
    Table,
    /// The table with shorter rows.
    Compact,
    /// Cards laid out in a responsive grid.
    Grid,
}

impl ViewMode {
    /// Every mode, in the order the switcher shows them.
    pub const ALL: [ViewMode; 3] = [Self::Table, Self::Compact, Self::Grid];

    /// The value written to `layout.view_mode` in the config file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Compact => "compact",
            Self::Grid => "grid",
        }
    }
}

/// Behavior of the interface that is not layout.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ui {
    /// How long a notice about an action stays on screen, in milliseconds.
    pub toast_duration_ms: u64,
}

/// Metadata synchronization settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncSettings {
    pub poll_interval_s: u64,
    pub page_size: u32,
    pub sync_on_focus: bool,
    /// Overall timeout of one listing or sync request, in seconds.
    pub request_timeout_s: u64,
    /// Number of entries the Recent view shows.
    pub recent_limit: u32,
    /// Minimum time between list refreshes while the first indexing runs.
    pub progress_refresh_ms: u64,
}

/// Transfer engine settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfers {
    pub max_concurrent: u32,
    pub chunk_size_mb: u32,
    pub simple_upload_max_mb: u32,
    pub parallel_download_min_mb: u32,
    pub parallel_download_parts: u32,
    pub speed_window_s: u32,
    /// Minimum time between progress updates published to the UI.
    pub progress_interval_ms: u64,
    pub retry_max_attempts: u32,
    pub retry_base_ms: u64,
    pub retry_max_ms: u64,
    /// Empty means the OS Downloads folder; see [`Transfers::download_dir`].
    pub default_download_dir: String,
}

impl Transfers {
    /// The configured download directory, or `None` to use the OS default.
    pub fn download_dir(&self) -> Option<&Path> {
        let dir = self.default_download_dir.trim();
        (!dir.is_empty()).then(|| Path::new(dir))
    }
}

/// Sign-in and token refresh timing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Auth {
    /// Seconds to wait for the browser sign-in to complete.
    pub sign_in_timeout_s: u64,
    /// Seconds before expiry at which an access token counts as stale.
    pub token_expiry_margin_s: u64,
}

/// Export formats for native Google files.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub document: String,
    pub spreadsheet: String,
    pub presentation: String,
    pub drawing: String,
}

/// Self-update of installed copies from the published releases.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Updates {
    pub enabled: bool,
    /// Delay after launch before the first check, in seconds.
    pub startup_delay_s: u64,
    /// Time between checks, in hours.
    pub check_interval_h: u64,
}

/// Log file retention.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Logging {
    /// Daily log files kept on disk; older ones are deleted when a new one is
    /// created.
    pub retention_days: u32,
}

/// How the window and view state is remembered between launches.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateSettings {
    /// Quiet time after the last change before `state.toml` is written, in
    /// milliseconds.
    pub save_debounce_ms: u64,
}

/// Timing of the loading placeholders.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Loading {
    /// How long a load runs before a skeleton replaces the content, in
    /// milliseconds; faster loads never show one.
    pub skeleton_delay_ms: u64,
    /// Least time a skeleton stays once shown, in milliseconds, so it does not
    /// blink.
    pub skeleton_min_ms: u64,
}

/// The path bar and the command palette.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Navigation {
    /// Folders the path bar proposes while typing.
    pub path_suggestions: u32,
    /// Ancestors fetched from Drive when a link points at an item the cache lacks.
    pub link_fetch_depth: u32,
    /// Entries the command palette lists at most.
    pub palette_results: u32,
    /// Quiet time after a keystroke before the palette searches the cache.
    pub palette_debounce_ms: u64,
    /// Recently used palette entries remembered and listed first.
    pub palette_recent: u32,
}

/// Dragging files out of the window into other applications.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DragOut {
    pub enabled: bool,
    /// Most files a single drag may carry, counting those inside folders.
    pub max_files: u32,
    /// Seconds the drop target waits for the file list of a drag, which
    /// takes a while when folders must be listed from Drive.
    pub plan_timeout_s: u32,
}

/// The "Free up space" view.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cleanup {
    /// Largest files listed.
    pub largest_limit: u32,
    /// Duplicate groups listed, biggest reclaimable size first.
    pub duplicate_groups_limit: u32,
}

/// App Lock defaults. The lock itself is switched on per account; these are
/// the values an account starts with, and an account can override most of
/// them through its [`LockPrefs`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    /// Minutes without input in the window before an unlocked account locks.
    pub idle_minutes: u32,
    /// Lock when the operating system locks the session or goes to sleep.
    pub lock_on_os_lock: bool,
    /// Lock when the window is minimized.
    pub lock_on_minimize: bool,
    /// Locking drops the key from memory and stops syncing until unlock. When
    /// off, locking only hides the account and syncing continues.
    pub strict: bool,
    /// Shortest password accepted when App Lock is switched on or the
    /// password is changed.
    pub min_password_length: u32,
    /// Wipe the account's local data after this many failed unlocks in a row;
    /// 0 turns it off.
    pub wipe_after_failures: u32,
    /// Leave the email address off the lock screen.
    pub hide_email: bool,
}

impl Lock {
    /// Largest `idle_minutes`: one day.
    pub const MAX_IDLE_MINUTES: u32 = 24 * 60;
    /// Bounds of `min_password_length`.
    pub const PASSWORD_LENGTH_RANGE: std::ops::RangeInclusive<u32> = 4..=128;
    /// Fewest failures `wipe_after_failures` may name; a smaller number would
    /// let a couple of typos erase the cache.
    pub const MIN_WIPE_FAILURES: u32 = 3;
    /// Most failures `wipe_after_failures` may name.
    pub const MAX_WIPE_FAILURES: u32 = 100;

    /// The settings of one account: these defaults with the account's own
    /// choices on top. A choice that is out of range, such as one edited by
    /// hand in `state.toml`, is ignored.
    pub fn with_prefs(&self, prefs: &LockPrefs) -> Self {
        Self {
            idle_minutes: prefs
                .idle_minutes
                .filter(|minutes| (1..=Self::MAX_IDLE_MINUTES).contains(minutes))
                .unwrap_or(self.idle_minutes),
            lock_on_os_lock: prefs.lock_on_os_lock.unwrap_or(self.lock_on_os_lock),
            lock_on_minimize: prefs.lock_on_minimize.unwrap_or(self.lock_on_minimize),
            strict: prefs.strict.unwrap_or(self.strict),
            min_password_length: self.min_password_length,
            wipe_after_failures: prefs
                .wipe_after_failures
                .filter(|failures| Self::valid_wipe_after(*failures))
                .unwrap_or(self.wipe_after_failures),
            hide_email: prefs.hide_email.unwrap_or(self.hide_email),
        }
    }

    /// Whether `failures` is an acceptable `wipe_after_failures`: off, or
    /// within the allowed range.
    pub fn valid_wipe_after(failures: u32) -> bool {
        failures == 0 || (Self::MIN_WIPE_FAILURES..=Self::MAX_WIPE_FAILURES).contains(&failures)
    }

    fn validate(&self) -> Result<()> {
        if !(1..=Self::MAX_IDLE_MINUTES).contains(&self.idle_minutes) {
            return Err(Error::invalid(
                "lock.idle_minutes",
                format!("must be between 1 and {}", Self::MAX_IDLE_MINUTES),
            ));
        }
        if !Self::PASSWORD_LENGTH_RANGE.contains(&self.min_password_length) {
            return Err(Error::invalid(
                "lock.min_password_length",
                format!(
                    "must be between {} and {}",
                    Self::PASSWORD_LENGTH_RANGE.start(),
                    Self::PASSWORD_LENGTH_RANGE.end()
                ),
            ));
        }
        if !Self::valid_wipe_after(self.wipe_after_failures) {
            return Err(Error::invalid(
                "lock.wipe_after_failures",
                format!(
                    "must be 0 (off) or between {} and {}",
                    Self::MIN_WIPE_FAILURES,
                    Self::MAX_WIPE_FAILURES
                ),
            ));
        }
        Ok(())
    }
}

/// Optional OAuth client credentials overriding the build-time ones.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OAuth {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

impl fmt::Debug for OAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuth")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl Config {
    /// Loads the embedded defaults with no user overrides.
    pub fn defaults() -> Result<Self> {
        Self::load(None, None)
    }

    /// Overlays `user` (config.toml) and then `local` (config.local.toml) on the
    /// embedded defaults; later layers win. Unknown keys and invalid values are errors.
    pub fn load(user: Option<&str>, local: Option<&str>) -> Result<Self> {
        let mut merged: toml::Table =
            parse_toml("default-config.toml", embedded::default_config_source())?;
        for (name, layer) in [("config.toml", user), ("config.local.toml", local)] {
            if let Some(source) = layer {
                merge(&mut merged, parse_toml(name, source)?);
            }
        }
        let config: Self = merged.try_into().map_err(|source| Error::Parse {
            what: "merged configuration".to_owned(),
            source,
        })?;
        config.validate(&Catalog::embedded()?)?;
        Ok(config)
    }

    /// Like [`Config::load`], reading the layers from files that may not exist.
    pub fn load_files(user: &Path, local: &Path) -> Result<Self> {
        let (user, local) = (read_optional(user)?, read_optional(local)?);
        Self::load(user.as_deref(), local.as_deref())
    }

    fn validate(&self, catalog: &Catalog) -> Result<()> {
        if catalog.themes().get(&self.appearance.theme).is_none() {
            return Err(Error::invalid(
                "appearance.theme",
                format!("unknown theme `{}`", self.appearance.theme),
            ));
        }
        if catalog.accents().get(&self.appearance.accent).is_none() {
            return Err(Error::invalid(
                "appearance.accent",
                format!("unknown accent `{}`", self.appearance.accent),
            ));
        }
        if !embedded::languages().any(|id| id == self.appearance.language) {
            return Err(Error::invalid(
                "appearance.language",
                format!("unknown language `{}`", self.appearance.language),
            ));
        }

        let t = &self.transfers;
        let positive = [
            ("layout.sidebar_width", u64::from(self.layout.sidebar_width)),
            ("layout.details_width", u64::from(self.layout.details_width)),
            ("ui.toast_duration_ms", self.ui.toast_duration_ms),
            ("sync.poll_interval_s", self.sync.poll_interval_s),
            ("auth.sign_in_timeout_s", self.auth.sign_in_timeout_s),
            ("sync.page_size", u64::from(self.sync.page_size)),
            ("sync.request_timeout_s", self.sync.request_timeout_s),
            ("sync.recent_limit", u64::from(self.sync.recent_limit)),
            ("sync.progress_refresh_ms", self.sync.progress_refresh_ms),
            (
                "runtime.worker_threads",
                u64::from(self.runtime.worker_threads),
            ),
            ("transfers.max_concurrent", u64::from(t.max_concurrent)),
            ("transfers.chunk_size_mb", u64::from(t.chunk_size_mb)),
            (
                "transfers.simple_upload_max_mb",
                u64::from(t.simple_upload_max_mb),
            ),
            (
                "transfers.parallel_download_min_mb",
                u64::from(t.parallel_download_min_mb),
            ),
            (
                "transfers.parallel_download_parts",
                u64::from(t.parallel_download_parts),
            ),
            ("transfers.speed_window_s", u64::from(t.speed_window_s)),
            ("transfers.progress_interval_ms", t.progress_interval_ms),
            (
                "transfers.retry_max_attempts",
                u64::from(t.retry_max_attempts),
            ),
            ("transfers.retry_base_ms", t.retry_base_ms),
            ("transfers.retry_max_ms", t.retry_max_ms),
            (
                "logging.retention_days",
                u64::from(self.logging.retention_days),
            ),
            ("state.save_debounce_ms", self.state.save_debounce_ms),
            ("updates.check_interval_h", self.updates.check_interval_h),
            (
                "navigation.path_suggestions",
                u64::from(self.navigation.path_suggestions),
            ),
            (
                "navigation.link_fetch_depth",
                u64::from(self.navigation.link_fetch_depth),
            ),
            (
                "navigation.palette_results",
                u64::from(self.navigation.palette_results),
            ),
            (
                "navigation.palette_debounce_ms",
                self.navigation.palette_debounce_ms,
            ),
            (
                "navigation.palette_recent",
                u64::from(self.navigation.palette_recent),
            ),
            ("drag_out.max_files", u64::from(self.drag_out.max_files)),
            (
                "drag_out.plan_timeout_s",
                u64::from(self.drag_out.plan_timeout_s),
            ),
            (
                "cleanup.largest_limit",
                u64::from(self.cleanup.largest_limit),
            ),
            (
                "cleanup.duplicate_groups_limit",
                u64::from(self.cleanup.duplicate_groups_limit),
            ),
        ];
        if let Some((key, _)) = positive.iter().find(|(_, value)| *value == 0) {
            return Err(Error::invalid(*key, "must be greater than zero"));
        }
        if self.sync.page_size > DRIVE_MAX_PAGE_SIZE {
            return Err(Error::invalid(
                "sync.page_size",
                format!("must be at most {DRIVE_MAX_PAGE_SIZE}"),
            ));
        }
        if t.retry_base_ms > t.retry_max_ms {
            return Err(Error::invalid(
                "transfers.retry_base_ms",
                "must not exceed transfers.retry_max_ms",
            ));
        }

        self.lock.validate()?;

        let export = &self.export;
        for (key, format) in [
            ("export.document", &export.document),
            ("export.spreadsheet", &export.spreadsheet),
            ("export.presentation", &export.presentation),
            ("export.drawing", &export.drawing),
        ] {
            if format.is_empty()
                || !format
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            {
                return Err(Error::invalid(
                    key,
                    "must be a lowercase file extension such as `pdf`",
                ));
            }
        }
        Ok(())
    }
}

/// Recursively overlays `overlay` onto `base`; non-table values replace.
fn merge(base: &mut toml::Table, overlay: toml::Table) {
    for (key, value) in overlay {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(base_table)), toml::Value::Table(overlay_table)) => {
                merge(base_table, overlay_table);
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(Error::io(path, err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err_text(user: &str) -> String {
        Config::load(Some(user), None).unwrap_err().to_string()
    }

    #[test]
    fn defaults_match_plan() {
        let config = Config::defaults().unwrap();
        assert_eq!(config.appearance.theme, "oscuro");
        assert_eq!(config.transfers.max_concurrent, 3);
        assert_eq!(config.transfers.download_dir(), None);
        assert_eq!(config.ui.toast_duration_ms, 4000);
        assert_eq!(config.logging.retention_days, 7);
        assert_eq!(config.state.save_debounce_ms, 500);
        assert_eq!(config.loading.skeleton_delay_ms, 150);
        assert_eq!(config.loading.skeleton_min_ms, 400);
        assert_eq!(config.oauth, OAuth::default());
    }

    #[test]
    fn user_values_override_defaults() {
        let user = "[appearance]\ntheme = \"claro\"\n[transfers]\nmax_concurrent = 6\n";
        let config = Config::load(Some(user), None).unwrap();
        assert_eq!(config.appearance.theme, "claro");
        assert_eq!(config.appearance.accent, "celeste");
        assert_eq!(config.transfers.max_concurrent, 6);
        assert_eq!(config.transfers.chunk_size_mb, 64);
    }

    #[test]
    fn local_layer_wins_over_user_layer() {
        let user = "[oauth]\nclient_id = \"user\"\nclient_secret = \"s\"\n";
        let local = "[oauth]\nclient_id = \"local\"\n";
        let config = Config::load(Some(user), Some(local)).unwrap();
        assert_eq!(config.oauth.client_id.as_deref(), Some("local"));
        assert_eq!(config.oauth.client_secret.as_deref(), Some("s"));
    }

    #[test]
    fn debug_output_redacts_secret() {
        let local = "[oauth]\nclient_secret = \"hunter2\"\n";
        let config = Config::load(None, Some(local)).unwrap();
        let debug = format!("{config:?}");
        assert!(!debug.contains("hunter2"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn rejects_unknown_keys_naming_them() {
        assert!(err_text("[sync]\nbogus_key = 1\n").contains("bogus_key"));
        assert!(err_text("[nonsense]\nx = 1\n").contains("nonsense"));
    }

    #[test]
    fn rejects_invalid_values() {
        for (user, key) in [
            ("[appearance]\ntheme = \"nope\"", "appearance.theme"),
            ("[appearance]\naccent = \"nope\"", "appearance.accent"),
            ("[appearance]\nlanguage = \"xx\"", "appearance.language"),
            (
                "[transfers]\nmax_concurrent = 0",
                "transfers.max_concurrent",
            ),
            ("[sync]\npage_size = 5000", "sync.page_size"),
            ("[sync]\nrequest_timeout_s = 0", "sync.request_timeout_s"),
            ("[runtime]\nworker_threads = 0", "runtime.worker_threads"),
            (
                "[transfers]\nretry_base_ms = 99999",
                "transfers.retry_base_ms",
            ),
            ("[export]\ndocument = \"\"", "export.document"),
            ("[logging]\nretention_days = 0", "logging.retention_days"),
            ("[state]\nsave_debounce_ms = 0", "state.save_debounce_ms"),
            (
                "[updates]\ncheck_interval_h = 0",
                "updates.check_interval_h",
            ),
        ] {
            let text = err_text(user);
            assert!(text.contains(key), "expected `{key}` in `{text}`");
        }
    }

    #[test]
    fn rejects_negative_and_mistyped_values() {
        assert!(Config::load(Some("[sync]\npoll_interval_s = -5"), None).is_err());
        assert!(Config::load(Some("[layout]\ndetails_open = \"yes\""), None).is_err());
    }

    #[test]
    fn view_mode_defaults_to_table_and_rejects_unknown_values() {
        let defaults = Config::defaults().unwrap();
        assert_eq!(defaults.layout.view_mode, ViewMode::Table);
        for mode in ViewMode::ALL {
            let user = format!("[layout]\nview_mode = \"{}\"", mode.as_str());
            let config = Config::load(Some(&user), None).unwrap();
            assert_eq!(config.layout.view_mode, mode);
        }
        let text = err_text("[layout]\nview_mode = \"mosaic\"");
        assert!(text.contains("mosaic"), "{text}");
    }

    #[test]
    fn loading_timings_may_be_zero_to_disable_the_delay_or_the_minimum() {
        let user = "[loading]\nskeleton_delay_ms = 0\nskeleton_min_ms = 0";
        let config = Config::load(Some(user), None).unwrap();
        assert_eq!(config.loading.skeleton_delay_ms, 0);
        assert_eq!(config.loading.skeleton_min_ms, 0);
    }

    #[test]
    fn drag_out_and_cleanup_limits_must_be_positive() {
        let defaults = Config::defaults().unwrap();
        assert!(defaults.drag_out.enabled);
        for (user, key) in [
            ("[drag_out]\nmax_files = 0", "drag_out.max_files"),
            ("[drag_out]\nplan_timeout_s = 0", "drag_out.plan_timeout_s"),
            ("[cleanup]\nlargest_limit = 0", "cleanup.largest_limit"),
            (
                "[cleanup]\nduplicate_groups_limit = 0",
                "cleanup.duplicate_groups_limit",
            ),
        ] {
            assert!(err_text(user).contains(key), "{user}");
        }
    }

    #[test]
    fn lock_defaults_are_conservative() {
        let lock = Config::defaults().unwrap().lock;
        assert_eq!(lock.idle_minutes, 5);
        assert!(lock.lock_on_os_lock);
        assert!(!lock.lock_on_minimize);
        assert!(!lock.strict);
        assert_eq!(lock.min_password_length, 8);
        assert_eq!(lock.wipe_after_failures, 0);
        assert!(!lock.hide_email);
    }

    #[test]
    fn lock_values_are_validated() {
        for (user, key) in [
            ("[lock]\nidle_minutes = 0", "lock.idle_minutes"),
            ("[lock]\nidle_minutes = 1441", "lock.idle_minutes"),
            (
                "[lock]\nmin_password_length = 3",
                "lock.min_password_length",
            ),
            (
                "[lock]\nmin_password_length = 129",
                "lock.min_password_length",
            ),
            (
                "[lock]\nwipe_after_failures = 1",
                "lock.wipe_after_failures",
            ),
            (
                "[lock]\nwipe_after_failures = 101",
                "lock.wipe_after_failures",
            ),
        ] {
            assert!(err_text(user).contains(key), "{user}");
        }
        for user in [
            "[lock]\nwipe_after_failures = 0",
            "[lock]\nwipe_after_failures = 10",
            "[lock]\nidle_minutes = 1440",
        ] {
            assert!(Config::load(Some(user), None).is_ok(), "{user}");
        }
    }

    #[test]
    fn lock_rejects_unknown_keys() {
        assert!(err_text("[lock]\nbogus = 1").contains("bogus"));
    }

    #[test]
    fn account_choices_win_over_the_defaults() {
        let defaults = Config::defaults().unwrap().lock;
        let prefs = LockPrefs {
            idle_minutes: Some(15),
            strict: Some(true),
            hide_email: Some(true),
            wipe_after_failures: Some(10),
            ..LockPrefs::default()
        };
        let effective = defaults.with_prefs(&prefs);
        assert_eq!(effective.idle_minutes, 15);
        assert!(effective.strict);
        assert!(effective.hide_email);
        assert_eq!(effective.wipe_after_failures, 10);
        assert_eq!(effective.lock_on_os_lock, defaults.lock_on_os_lock);
        assert_eq!(effective.min_password_length, defaults.min_password_length);
    }

    #[test]
    fn out_of_range_account_choices_are_ignored() {
        let defaults = Config::defaults().unwrap().lock;
        let prefs = LockPrefs {
            idle_minutes: Some(0),
            wipe_after_failures: Some(1),
            ..LockPrefs::default()
        };
        assert_eq!(defaults.with_prefs(&prefs), defaults);
    }

    #[test]
    fn missing_files_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config::load_files(
            &dir.path().join("config.toml"),
            &dir.path().join("config.local.toml"),
        )
        .unwrap();
        assert_eq!(config, Config::defaults().unwrap());
    }
}
