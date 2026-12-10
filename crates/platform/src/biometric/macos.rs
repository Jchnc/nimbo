//! macOS backend: a keychain item behind a biometric access control.
//!
//! The secret is stored as a generic password in the data-protection keychain
//! with an access control that requires the currently enrolled biometrics
//! (Touch ID), with the device passcode as the alternative. The system, not the
//! app, enforces it: reading the item shows the system sheet, and the secret is
//! returned only after the user verifies. If the enrolled fingerprints change,
//! the item is invalidated and reading it fails with `errSecItemNotFound`,
//! which is reported as [`Error::KeyChanged`].
//!
//! The data-protection keychain needs the app to be code signed with an
//! application identifier (the `keychain-access-groups` entitlement is derived
//! from it). An unsigned development build fails with `errSecMissingEntitlement`
//! (-34018), reported as a platform error that says so.
//!
//! The blob is a record naming the item: the header and the account id.

#![allow(unsafe_code)] // Objective-C and Core Foundation interop; each block states its invariant.

use core_foundation::base::{CFType, TCFType};
use objc2::rc::Retained;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LABiometryType, LAContext, LAError, LAPolicy};
use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::item::{ItemClass, ItemSearchOptions, SearchResult};
use security_framework::passwords::{
    delete_generic_password_options, set_generic_password_options,
};
use security_framework::passwords_options::{AccessControlOptions, PasswordOptions};
use zeroize::Zeroizing;

use super::blob::{self, Kind};
use super::{Availability, BiometricKind, Error, RawWindowHandle, Result, UnavailableReason};

/// Keychain service under which the items are stored.
const SERVICE: &str = "Nimbo App Lock";

/// `errSecUserCanceled`: the user dismissed the prompt.
const ERR_USER_CANCELED: i32 = -128;
/// `errSecAuthFailed`: authentication failed, e.g. too many attempts.
const ERR_AUTH_FAILED: i32 = -25293;
/// `errSecItemNotFound`: no such item, or it was invalidated.
const ERR_ITEM_NOT_FOUND: i32 = -25300;
/// `errSecMissingEntitlement`: the app is not signed for this keychain.
const ERR_MISSING_ENTITLEMENT: i32 = -34018;

pub(super) fn availability() -> Availability {
    // SAFETY: `new` and `canEvaluatePolicy:error:` have no preconditions.
    let context = unsafe { LAContext::new() };
    let outcome = unsafe {
        context.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthenticationWithBiometrics)
    };
    match outcome {
        Ok(()) => {
            // SAFETY: valid after a successful `canEvaluatePolicy`.
            let kind = match unsafe { context.biometryType() } {
                LABiometryType::TouchID => BiometricKind::TouchId,
                _ => BiometricKind::Generic,
            };
            Availability::Available { kind }
        }
        Err(error) => Availability::Unavailable(reason_for(&error)),
    }
}

fn reason_for(error: &NSError) -> UnavailableReason {
    match LAError(error.code()) {
        LAError::BiometryNotEnrolled | LAError::PasscodeNotSet => UnavailableReason::NotEnrolled,
        LAError::BiometryNotAvailable => UnavailableReason::NoHardware,
        LAError::BiometryLockout => UnavailableReason::Busy,
        _ => UnavailableReason::Unknown,
    }
}

pub(super) fn protect(
    account_id: &str,
    secret: &[u8],
    _window: Option<RawWindowHandle>,
) -> Result<Vec<u8>> {
    // Replace any earlier item for the account (removal of a missing one is fine).
    remove(account_id)?;

    let flags = AccessControlOptions::BIOMETRY_CURRENT_SET
        | AccessControlOptions::OR
        | AccessControlOptions::DEVICE_PASSCODE;
    let access_control = SecAccessControl::create_with_protection(
        Some(ProtectionMode::AccessibleWhenPasscodeSetThisDeviceOnly),
        flags.bits(),
    )
    .map_err(keychain_error)?;

    let mut options = PasswordOptions::new_generic_password(SERVICE, account_id);
    options.set_access_control(access_control);
    options.use_protected_keychain();
    set_generic_password_options(secret, options).map_err(keychain_error)?;

    Ok(blob::encode(Kind::Keychain, account_id.as_bytes()))
}

pub(super) fn release(
    account_id: &str,
    stored: &[u8],
    reason: &str,
    _window: Option<RawWindowHandle>,
) -> Result<Zeroizing<Vec<u8>>> {
    if blob::decode(stored, Kind::Keychain)? != account_id.as_bytes() {
        return Err(Error::InvalidBlob);
    }

    // SAFETY: `new` has no preconditions; the setter is a plain property write.
    let context = unsafe { LAContext::new() };
    unsafe { context.setLocalizedReason(&NSString::from_str(reason)) };
    let context = into_cf_type(context);

    let mut search = ItemSearchOptions::new();
    search
        .class(ItemClass::generic_password())
        .service(SERVICE)
        .account(account_id)
        .load_data(true)
        .ignore_legacy_keychains()
        .local_authentication_context(Some(context));
    let results = search.search().map_err(keychain_error)?;

    results
        .into_iter()
        .find_map(|result| match result {
            SearchResult::Data(bytes) => Some(Zeroizing::new(bytes)),
            _ => None,
        })
        .ok_or(Error::KeyChanged)
}

pub(super) fn remove(account_id: &str) -> Result<()> {
    let mut options = PasswordOptions::new_generic_password(SERVICE, account_id);
    options.use_protected_keychain();
    match delete_generic_password_options(options) {
        Ok(()) => Ok(()),
        Err(error) if error.code() == ERR_ITEM_NOT_FOUND => Ok(()),
        Err(error) => Err(keychain_error(error)),
    }
}

/// Hands an `LAContext` to Core Foundation APIs, which accept any Objective-C
/// object as a `CFTypeRef`.
fn into_cf_type(context: Retained<LAContext>) -> CFType {
    let raw = Retained::into_raw(context);
    // SAFETY: `into_raw` transfers ownership of one retain count, which
    // `wrap_under_create_rule` takes over and releases on drop.
    unsafe { CFType::wrap_under_create_rule(raw.cast()) }
}

/// Maps a keychain error to ours. Only the numeric code is kept.
fn keychain_error(error: security_framework::base::Error) -> Error {
    match error.code() {
        ERR_USER_CANCELED => Error::Cancelled,
        ERR_AUTH_FAILED => Error::Lockout,
        ERR_ITEM_NOT_FOUND => Error::KeyChanged,
        ERR_MISSING_ENTITLEMENT => {
            Error::Platform("the keychain needs a code-signed build (error -34018)".into())
        }
        code => Error::Platform(format!("keychain error {code}")),
    }
}
