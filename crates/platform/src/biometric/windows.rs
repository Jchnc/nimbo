//! Windows Hello backend.
//!
//! A per-account key credential (`Nimbo.Lock.<account id>`) is created with
//! `KeyCredentialManager`. Its private key lives in the TPM (or software, if
//! there is no TPM) and every signing request makes Windows ask the user to
//! verify. [`HelloSigner`] exposes that as the [`Signer`] used by
//! [`wrap`](super::wrap).
//!
//! The signature is an RSA PKCS#1 v1.5 signature, which is deterministic. That
//! is not a documented guarantee, so [`wrap::seal`] signs twice and refuses to
//! continue if the results differ.

use windows::Security::Credentials::UI::{UserConsentVerifier, UserConsentVerifierAvailability};
use windows::Security::Credentials::{
    KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialRetrievalResult,
    KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::{DataReader, IBuffer};
use windows::core::HSTRING;
use zeroize::Zeroizing;

use super::blob::{self, Kind};
use super::wrap::{self, Signer};
use super::{Availability, BiometricKind, Error, RawWindowHandle, Result, UnavailableReason};

mod focus;

use focus::PromptFocus;

/// Prefix of the name of the key credential; the account id follows it.
const CREDENTIAL_PREFIX: &str = "Nimbo.Lock.";

/// `HRESULT` returned when the credential's key was invalidated, for example
/// after the user reset Windows Hello (`NTE_BAD_KEYSET`).
const HRESULT_BAD_KEYSET: i32 = 0x8009_0016_u32 as i32;

/// `HRESULT` Windows Hello returns when a prompt was left unanswered for too
/// long, typically because it stayed hidden behind other windows. It is not
/// documented; it is the code other desktop apps report for that case.
const HRESULT_TIMED_OUT: i32 = 0x8009_8044_u32 as i32;

pub(super) fn availability() -> Availability {
    match UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join()) {
        Ok(UserConsentVerifierAvailability::Available) => {}
        Ok(UserConsentVerifierAvailability::DeviceNotPresent) => {
            return Availability::Unavailable(UnavailableReason::NoHardware);
        }
        Ok(UserConsentVerifierAvailability::NotConfiguredForUser) => {
            return Availability::Unavailable(UnavailableReason::NotEnrolled);
        }
        Ok(UserConsentVerifierAvailability::DisabledByPolicy) => {
            return Availability::Unavailable(UnavailableReason::DisabledByPolicy);
        }
        Ok(UserConsentVerifierAvailability::DeviceBusy) => {
            return Availability::Unavailable(UnavailableReason::Busy);
        }
        Ok(_) | Err(_) => return Availability::Unavailable(UnavailableReason::Unknown),
    }
    // Hello can be configured and still refuse key credentials (for example
    // when a policy disallows them), which is what the lock needs.
    match KeyCredentialManager::IsSupportedAsync().and_then(|op| op.join()) {
        Ok(true) => Availability::Available {
            kind: BiometricKind::WindowsHello,
        },
        Ok(false) => Availability::Unavailable(UnavailableReason::NotEnrolled),
        Err(_) => Availability::Unavailable(UnavailableReason::Unknown),
    }
}

pub(super) fn protect(
    account_id: &str,
    secret: &[u8],
    window: Option<RawWindowHandle>,
) -> Result<Vec<u8>> {
    ensure_supported()?;
    let _focus = PromptFocus::start(window);
    let name = credential_name(account_id);
    let created = KeyCredentialManager::RequestCreateAsync(
        &name,
        KeyCredentialCreationOption::ReplaceExisting,
    )
    .and_then(|op| op.join())
    .map_err(platform_error)?;
    let credential = credential_from(&created)?;
    let signer = HelloSigner { credential };
    let result = wrap::seal(&signer, account_id, secret);
    if result.is_err() {
        // Do not leave a credential behind that no stored blob refers to.
        let _ = delete(&name);
    }
    result
}

pub(super) fn release(
    account_id: &str,
    blob: &[u8],
    _reason: &str,
    window: Option<RawWindowHandle>,
) -> Result<Zeroizing<Vec<u8>>> {
    blob::decode(blob, Kind::WindowsHello)?;
    ensure_supported()?;
    let _focus = PromptFocus::start(window);
    let name = credential_name(account_id);
    let opened = KeyCredentialManager::OpenAsync(&name)
        .and_then(|op| op.join())
        .map_err(platform_error)?;
    let credential = credential_from(&opened)?;
    wrap::open(&HelloSigner { credential }, account_id, blob)
}

/// Fails with [`Error::Unavailable`] when Windows Hello cannot hold key
/// credentials (not set up, no TPM and no policy allowing software keys).
fn ensure_supported() -> Result<()> {
    match KeyCredentialManager::IsSupportedAsync().and_then(|op| op.join()) {
        Ok(true) => Ok(()),
        Ok(false) => Err(Error::Unavailable),
        Err(error) => Err(platform_error(error)),
    }
}

pub(super) fn remove(account_id: &str) -> Result<()> {
    delete(&credential_name(account_id)).map_err(platform_error)
}

fn delete(name: &HSTRING) -> windows::core::Result<()> {
    KeyCredentialManager::DeleteAsync(name).and_then(|op| op.join())
}

/// The name of the credential for `account_id`.
fn credential_name(account_id: &str) -> HSTRING {
    HSTRING::from(format!("{CREDENTIAL_PREFIX}{account_id}"))
}

/// Extracts the credential from a create or open result, mapping its status.
fn credential_from(result: &KeyCredentialRetrievalResult) -> Result<KeyCredential> {
    map_status(result.Status().map_err(platform_error)?)?;
    result.Credential().map_err(platform_error)
}

/// Maps a Hello status to an error; `Success` is `Ok`.
fn map_status(status: KeyCredentialStatus) -> Result<()> {
    match status {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err(Error::Cancelled)
        }
        KeyCredentialStatus::NotFound => Err(Error::KeyChanged),
        KeyCredentialStatus::SecurityDeviceLocked => Err(Error::Lockout),
        KeyCredentialStatus::CredentialAlreadyExists => {
            Err(Error::Platform("the credential already exists".into()))
        }
        other => Err(Error::Platform(format!(
            "Windows Hello returned status {}",
            other.0
        ))),
    }
}

/// Maps a Windows error to ours. Only the numeric code is kept.
fn platform_error(error: windows::core::Error) -> Error {
    match error.code().0 {
        HRESULT_BAD_KEYSET => Error::KeyChanged,
        HRESULT_TIMED_OUT => Error::Platform(
            "Windows Hello timed out waiting for the user; the prompt may have stayed hidden"
                .into(),
        ),
        code => Error::Platform(format!("Windows error {code:#010x}")),
    }
}

/// Signs challenges with a Hello key credential.
struct HelloSigner {
    credential: KeyCredential,
}

impl Signer for HelloSigner {
    fn sign(&self, challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let buffer = CryptographicBuffer::CreateFromByteArray(challenge).map_err(platform_error)?;
        let result = self
            .credential
            .RequestSignAsync(&buffer)
            .and_then(|op| op.join())
            .map_err(platform_error)?;
        map_status(result.Status().map_err(platform_error)?)?;
        let signature = result.Result().map_err(platform_error)?;
        read_buffer(&signature)
    }
}

/// Copies an `IBuffer` into memory that is wiped on drop.
fn read_buffer(buffer: &IBuffer) -> Result<Zeroizing<Vec<u8>>> {
    let length = buffer.Length().map_err(platform_error)? as usize;
    let mut bytes = Zeroizing::new(vec![0u8; length]);
    DataReader::FromBuffer(buffer)
        .and_then(|reader| reader.ReadBytes(&mut bytes))
        .map_err(platform_error)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a credential (or without Hello at all) `release` must fail
    /// without showing a prompt and without hanging.
    #[test]
    fn release_without_a_credential_fails_quietly() {
        let payload = vec![0u8; wrap::CHALLENGE_LEN + wrap::NONCE_LEN + wrap::TAG_LEN + 1];
        let blob = blob::encode(Kind::WindowsHello, &payload);
        let result = release("nimbo-unit-test-missing", &blob, "reason", None);
        assert!(
            matches!(result, Err(Error::Unavailable | Error::KeyChanged)),
            "unexpected result: {:?}",
            result.map(|_| "secret")
        );
    }

    #[test]
    fn removing_a_missing_credential_is_not_an_error() {
        if availability().is_available() {
            assert!(remove("nimbo-unit-test-missing").is_ok());
        }
    }

    #[test]
    fn status_mapping() {
        assert!(map_status(KeyCredentialStatus::Success).is_ok());
        assert!(matches!(
            map_status(KeyCredentialStatus::UserCanceled),
            Err(Error::Cancelled)
        ));
        assert!(matches!(
            map_status(KeyCredentialStatus::UserPrefersPassword),
            Err(Error::Cancelled)
        ));
        assert!(matches!(
            map_status(KeyCredentialStatus::NotFound),
            Err(Error::KeyChanged)
        ));
        assert!(matches!(
            map_status(KeyCredentialStatus::SecurityDeviceLocked),
            Err(Error::Lockout)
        ));
        assert!(matches!(
            map_status(KeyCredentialStatus::UnknownError),
            Err(Error::Platform(_))
        ));
    }
}
