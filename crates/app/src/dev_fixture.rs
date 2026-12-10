//! Development aid: run the app against a prepared cache database instead of
//! a signed-in account. Set `NIMBO_FIXTURE_DB` to the path of a `cache.db`
//! (see `cargo run -p nimbo --example make_fixture`). Nothing is synced and
//! no request reaches Drive. Compiled into debug builds only.

use std::path::PathBuf;

use nimbo_core::AccountId;
use nimbo_drive_api::model::StorageQuota;

use crate::accounts::Account;

const ENV_VAR: &str = "NIMBO_FIXTURE_DB";
const TIB: u64 = 1 << 40;

/// The fixture database to open, when the variable names an existing file.
pub fn db_path() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(ENV_VAR)?);
    if path.is_file() {
        Some(path)
    } else {
        tracing::warn!(path = %path.display(), "{ENV_VAR} does not name a file; ignoring it");
        None
    }
}

/// The signed-in account the fixture pretends to be.
pub fn account() -> Account {
    Account {
        id: AccountId::new("fixture"),
        name: "Alex Morgan".to_owned(),
        email: "alex@example.com".to_owned(),
        avatar_url: None,
    }
}

/// A quota of 1.24 of 2 TB.
pub fn quota() -> StorageQuota {
    StorageQuota {
        limit: Some(2 * TIB),
        usage: Some(TIB * 124 / 100),
        usage_in_drive: None,
        usage_in_drive_trash: None,
    }
}

const LATENCY_VAR: &str = "NIMBO_DEBUG_LATENCY_MS";

/// Artificial delay added to every job on the services runtime, to look at
/// loading states that are normally too fast to see. Set `NIMBO_DEBUG_LATENCY_MS`
/// to a number of milliseconds.
pub fn latency() -> Option<std::time::Duration> {
    let millis = std::env::var(LATENCY_VAR).ok()?.trim().parse().ok()?;
    Some(std::time::Duration::from_millis(millis))
}

const LOCK_VAR: &str = "NIMBO_FAKE_LOCK";

/// The in-memory lock backend of fixture runs, set up from
/// `NIMBO_FAKE_LOCK`, a comma-separated list of:
///
/// * `locked`: the fixture accounts start with App Lock on and locked, so the
///   run opens on the lock screen (the second one stays open);
/// * `unlocked`: they start with App Lock on and open;
/// * `bio=cancel` / `bio=none`: the pretend biometric prompt is dismissed, or
///   the machine has no sensor;
/// * `fast`: no simulated delays;
/// * `offer`: the run opens with the offer to protect the account.
///
/// Without the variable the accounts start with App Lock off. Any password
/// but the one in [`crate::lock::fake::PASSWORD`] is wrong. `None` outside
/// fixture runs: a fake lock must never guard real accounts.
pub fn lock_service() -> Option<std::sync::Arc<dyn crate::lock::LockService>> {
    use crate::lock::fake::{BiometricMode, Delays, FakeLockService};

    db_path()?;
    let setting = std::env::var(LOCK_VAR).unwrap_or_default();
    let has = |token: &str| setting.split(',').any(|part| part.trim() == token);
    let biometric = if has("bio=none") {
        BiometricMode::Missing
    } else if has("bio=cancel") {
        BiometricMode::Cancels
    } else {
        BiometricMode::Works
    };
    let delays = if has("fast") {
        Delays::NONE
    } else {
        Delays::DEMO
    };
    let mut service = FakeLockService::new(biometric, delays);
    if has("locked") || has("unlocked") {
        let accounts = accounts();
        for (index, account) in accounts.iter().enumerate() {
            // The first account is the one the run opens on.
            service = service.with_enabled(account.id.clone(), has("locked") && index == 0);
        }
    }
    Some(std::sync::Arc::new(service))
}

const ACCOUNTS_VAR: &str = "NIMBO_FIXTURE_ACCOUNTS";

/// The signed-in accounts of a fixture run: the one from [`account`] and,
/// when `NIMBO_FIXTURE_ACCOUNTS` is 2, a second one that shows the same data.
/// Two accounts make the account menu and the lock screen's switcher visible.
pub fn accounts() -> Vec<Account> {
    let mut accounts = vec![account()];
    if std::env::var(ACCOUNTS_VAR).is_ok_and(|count| count.trim() == "2") {
        accounts.push(Account {
            id: AccountId::new("fixture-2"),
            name: "Ana M.".to_owned(),
            email: "ana@example.com".to_owned(),
            avatar_url: None,
        });
    }
    accounts
}

const THEME_VAR: &str = "NIMBO_FIXTURE_THEME";
const ACCENT_VAR: &str = "NIMBO_FIXTURE_ACCENT";
const LANGUAGE_VAR: &str = "NIMBO_FIXTURE_LANGUAGE";

/// Fixture runs can pick the theme, accent and language with
/// `NIMBO_FIXTURE_THEME`, `NIMBO_FIXTURE_ACCENT` and `NIMBO_FIXTURE_LANGUAGE`
/// (their ids), so a screenshot of each needs no change to the user's
/// settings. Only the in-memory config changes; nothing is saved unless the
/// appearance is changed from the interface.
pub fn themed(mut config: nimbo_config::Config) -> nimbo_config::Config {
    if db_path().is_none() {
        return config;
    }
    if let Ok(theme) = std::env::var(THEME_VAR) {
        config.appearance.theme = theme;
    }
    if let Ok(accent) = std::env::var(ACCENT_VAR) {
        config.appearance.accent = accent;
    }
    if let Ok(language) = std::env::var(LANGUAGE_VAR) {
        config.appearance.language = language;
    }
    config
}

/// Whether `NIMBO_FAKE_LOCK` has the `offer` token: the run opens with the
/// "Protect this account" offer that follows a first sign-in.
pub fn offers_protection() -> bool {
    std::env::var(LOCK_VAR)
        .unwrap_or_default()
        .split(',')
        .any(|part| part.trim() == "offer")
}
