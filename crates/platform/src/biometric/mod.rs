//! Protecting a small secret with the platform's biometric verification.
//!
//! The App Lock keeps a random per-account key. The password path wraps it
//! with a key derived from the user's password; this module is the other path:
//! the operating system holds the means to recover the key and releases it
//! only after the user verifies (Windows Hello fingerprint, face or PIN, or
//! Touch ID on macOS). The caller stores the opaque blob returned by
//! [`protect`] and hands it back to [`release`].
//!
//! # Threading
//!
//! Every function here blocks, and [`protect`] and [`release`] block until the
//! user answers a system prompt. Call them from a background thread, never from
//! the UI thread. On Windows the thread must not be a single-threaded
//! apartment (a plain `std::thread` or a Tokio blocking thread is fine).
//!
//! # The prompt and the window
//!
//! `window` is the application window the prompt belongs to; pass it so the
//! prompt can appear in front of the app.
//!
//! * **Windows.** Hello key operations (`KeyCredentialManager`) take no window
//!   handle, and the Windows SDK has no window-parented variant for them (only
//!   `IUserConsentVerifierInterop`, which verifies the user but guards no key,
//!   has one). The prompt is shown by a separate system process and, from a
//!   desktop app, often opens behind the app window. While a request is
//!   pending, a helper raises the prompt window (class
//!   `Credential Dialog Xaml Host`, owned by `CredentialUIBroker.exe`), and
//!   `window` is first brought to the foreground so the app is allowed to do so.
//! * **macOS.** The system prompt is a sheet owned by the system and does not
//!   take a window; `window` is ignored.
//!
//! # Blobs
//!
//! The blob is opaque and versioned. It holds no key: on Windows it is a
//! sealed secret that only the user's Hello credential can reopen, on macOS a
//! record that names a keychain item. It is useless on another machine, and
//! useless once [`remove`] has deleted the platform material.
//!
//! # Unsupported systems
//!
//! Linux has no dependable system-wide biometric prompt (fprintd and polkit
//! differ too much between desktops), so [`availability`] reports
//! [`UnavailableReason::UnsupportedPlatform`] there; the password path covers it.

mod blob;
#[cfg_attr(not(any(windows, test)), allow(dead_code))] // Only the Windows backend wraps secrets.
mod wrap;

#[cfg(windows)]
#[path = "windows.rs"]
mod backend;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod backend;

#[cfg(not(any(windows, target_os = "macos")))]
#[path = "unsupported.rs"]
mod backend;

use zeroize::Zeroizing;

pub use raw_window_handle::RawWindowHandle;

/// The largest secret [`protect`] accepts, in bytes. The App Lock stores a
/// 32-byte key; the limit only guards against misuse.
pub const MAX_SECRET_LEN: usize = 1024;

/// The longest account id accepted, in bytes.
pub const MAX_ACCOUNT_ID_LEN: usize = 128;

/// What the platform offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// Verification can be used.
    Available {
        /// The kind of verification, for labelling the setting.
        kind: BiometricKind,
    },
    /// Verification cannot be used, and why.
    Unavailable(UnavailableReason),
}

impl Availability {
    /// Whether verification can be used.
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available { .. })
    }
}

/// The kind of verification a system offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BiometricKind {
    /// Windows Hello. Windows does not say whether the user will be asked for a
    /// fingerprint, a face or a PIN, so they are not told apart.
    WindowsHello,
    /// Touch ID.
    TouchId,
    /// Some other system verification.
    Generic,
}

/// Why verification cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UnavailableReason {
    /// The user has not set it up (no Windows Hello sign-in, no enrolled finger).
    #[error("it is not set up for this user")]
    NotEnrolled,
    /// This device has no hardware for it.
    #[error("this device has no supported hardware")]
    NoHardware,
    /// A policy turns it off.
    #[error("it is disabled by policy")]
    DisabledByPolicy,
    /// The hardware is busy or temporarily locked.
    #[error("the hardware is busy or locked")]
    Busy,
    /// This operating system is not supported.
    #[error("this operating system is not supported")]
    UnsupportedPlatform,
    /// The system reported something this module does not recognise.
    #[error("the system reported it as unavailable")]
    Unknown,
}

/// Errors raised by biometric operations.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The user dismissed the prompt or chose another way to sign in.
    #[error("the verification was cancelled")]
    Cancelled,
    /// Verification is not available, or the system could not show it.
    #[error("biometric verification is not available")]
    Unavailable,
    /// Too many failed attempts; the hardware is locked for a while.
    #[error("too many failed attempts")]
    Lockout,
    /// The protected key no longer exists or no longer matches: the credential
    /// was deleted or reset, or the enrolled biometrics changed. The secret
    /// cannot be recovered this way; fall back to the password and call
    /// [`protect`] again.
    #[error("the protected key is no longer valid")]
    KeyChanged,
    /// The blob is not a blob this build can read.
    #[error("the stored blob is not valid")]
    InvalidBlob,
    /// The input was rejected before reaching the platform.
    #[error("invalid argument: {0}")]
    InvalidArgument(&'static str),
    /// The platform reported an unexpected failure. The text carries no secret.
    #[error("platform error: {0}")]
    Platform(String),
}

/// Result alias for biometric operations.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What the platform offers. Cheap enough to call when a settings page opens,
/// but it still blocks briefly on Windows (an asynchronous system query).
pub fn availability() -> Availability {
    backend::availability()
}

/// Protects `secret` for `account_id` and returns the blob to store.
///
/// `account_id` is an opaque, stable identifier chosen by the caller (not an
/// email address): it names the platform credential and is bound into the
/// blob. Calling it again for the same account replaces the credential, so
/// older blobs for that account stop working.
///
/// May show system prompts (on Windows, two, because the signature is checked
/// for reproducibility). Blocking: see the module documentation.
pub fn protect(
    account_id: &str,
    secret: &[u8],
    window: Option<RawWindowHandle>,
) -> Result<Vec<u8>> {
    check_account_id(account_id)?;
    if secret.is_empty() || secret.len() > MAX_SECRET_LEN {
        return Err(Error::InvalidArgument("secret length is out of range"));
    }
    backend::protect(account_id, secret, window)
}

/// Shows the system prompt with `reason` and returns the secret once the user
/// has verified.
///
/// `reason` is shown to the user where the system lets an app set it (Touch
/// ID); Windows Hello does not display it. Pass an already localised string.
///
/// Errors: [`Error::Cancelled`] when dismissed, [`Error::Lockout`] after too
/// many attempts, [`Error::KeyChanged`] when the key is gone or invalidated
/// (use the password and [`protect`] again). Blocking: see the module
/// documentation.
pub fn release(
    account_id: &str,
    blob: &[u8],
    reason: &str,
    window: Option<RawWindowHandle>,
) -> Result<Zeroizing<Vec<u8>>> {
    check_account_id(account_id)?;
    backend::release(account_id, blob, reason, window)
}

/// Deletes the platform-side material for `account_id` (the Hello credential
/// or the keychain item). Missing material is not an error. Best effort: a
/// failure is returned but leaves nothing that opens without the user.
pub fn remove(account_id: &str) -> Result<()> {
    check_account_id(account_id)?;
    backend::remove(account_id)
}

fn check_account_id(account_id: &str) -> Result<()> {
    if account_id.is_empty() || account_id.len() > MAX_ACCOUNT_ID_LEN {
        return Err(Error::InvalidArgument("account id length is out of range"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_arguments_before_the_platform() {
        assert!(matches!(
            protect("", b"secret", None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            protect("acct", &[], None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            protect("acct", &vec![0; MAX_SECRET_LEN + 1], None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            protect(&"a".repeat(MAX_ACCOUNT_ID_LEN + 1), b"s", None),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(remove(""), Err(Error::InvalidArgument(_))));
    }

    #[test]
    fn invalid_blob_is_reported_without_a_prompt() {
        assert!(matches!(
            release("nimbo-unit-test", b"garbage", "reason", None),
            Err(Error::InvalidBlob | Error::Unavailable)
        ));
    }
}
