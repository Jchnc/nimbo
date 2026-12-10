//! Systems without a biometric backend (Linux and anything else).

use zeroize::Zeroizing;

use super::{Availability, Error, RawWindowHandle, Result, UnavailableReason};

pub(super) fn availability() -> Availability {
    Availability::Unavailable(UnavailableReason::UnsupportedPlatform)
}

pub(super) fn protect(
    _account_id: &str,
    _secret: &[u8],
    _window: Option<RawWindowHandle>,
) -> Result<Vec<u8>> {
    Err(Error::Unavailable)
}

pub(super) fn release(
    _account_id: &str,
    _blob: &[u8],
    _reason: &str,
    _window: Option<RawWindowHandle>,
) -> Result<Zeroizing<Vec<u8>>> {
    Err(Error::Unavailable)
}

pub(super) fn remove(_account_id: &str) -> Result<()> {
    Ok(())
}
