//! App Lock: an account that has it on shows nothing of its content until the
//! user enters the Nimbo password or passes a biometric check.
//!
//! * [`service`] is the seam to the key vault: a small trait the interface
//!   talks to, and the types that cross it.
//! * [`fake`] is an in-memory stand-in for development builds.
//! * [`model`] mirrors the state of every account and decides when to lock
//!   (manual, idle, session lock, sleep, minimize).
//! * [`policy`] holds the rules that need no window.
//! * [`probe`] notices input for the idle timer.
//!
//! * [`vault_service`] is the production backend over the key vault.
//!
//! [`default_service`] is the one place that chooses the implementation.

pub mod model;
pub mod policy;
pub mod probe;
pub mod service;
pub mod vault_service;

#[cfg(debug_assertions)]
pub mod fake;

use std::sync::Arc;

use gpui_kit::App;

pub use model::{Attempt, Entry, Failure, LockEvent, LockModel, Phase, Work};
pub use service::{BiometricKind, LockService, Password};

use crate::services::Services;

/// The lock backend of this run, or `None` when App Lock is not available
/// (no OAuth credentials, hence no real accounts).
///
/// Fixture runs of debug builds use the in-memory fake, so the interface can
/// be exercised without touching real accounts or the keychain.
pub fn default_service(cx: &App) -> Option<Arc<dyn LockService>> {
    #[cfg(debug_assertions)]
    if let Some(service) = crate::dev_fixture::lock_service() {
        return Some(service);
    }
    let service = cx.global::<Services>().lock()?.clone();
    Some(service)
}
