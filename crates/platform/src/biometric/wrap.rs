//! Wrapping a secret with a key derived from a deterministic signature.
//!
//! Windows Hello cannot encrypt directly. What it can do is sign a challenge
//! with a key that only unlocks after the user verifies. A deterministic
//! signature over a fixed challenge is therefore a secret that exists only
//! after verification, and is used as input key material:
//!
//! ```text
//! challenge = random(32)                       stored in the blob
//! kek       = HKDF-SHA256(salt = challenge,
//!                         ikm  = signature(challenge),
//!                         info = LABEL || account_id)
//! blob      = header | challenge | nonce(24) | XChaCha20-Poly1305(kek, secret)
//! ```
//!
//! The key-encryption key is never stored. The header, the challenge and the
//! account id are authenticated, so a blob cannot be moved to another account
//! or be edited. An authentication failure means the signature changed, which
//! happens when the credential was deleted, recreated or reset: it is reported
//! as [`Error::KeyChanged`].
//!
//! The signature source is a trait so the construction is testable without a
//! prompt.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use super::blob::{self, Kind};
use super::{Error, Result};

/// Size of the random challenge that is signed, in bytes.
pub(crate) const CHALLENGE_LEN: usize = 32;

/// Size of the XChaCha20-Poly1305 nonce, in bytes.
pub(crate) const NONCE_LEN: usize = 24;

/// Size of the XChaCha20-Poly1305 key, in bytes.
pub(crate) const KEK_LEN: usize = 32;

/// Size of the Poly1305 authentication tag, in bytes.
pub(crate) const TAG_LEN: usize = 16;

/// Domain separation for the key-encryption key. Changing it invalidates
/// every existing blob, so it is tied to the blob format version.
const KDF_LABEL: &[u8] = b"nimbo-platform/biometric/v1/kek";

/// Produces the signature a key-encryption key is derived from.
pub(crate) trait Signer {
    /// Signs `challenge`, which may involve a user verification prompt. For a
    /// given credential and challenge the result must be the same every time.
    fn sign(&self, challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>>;
}

/// Wraps `secret` for `account_id`, asking `signer` for the key material.
///
/// The challenge is signed twice and the results compared: if they differ, the
/// signature scheme is not deterministic and nothing derived from it could be
/// reproduced later, so the secret is not wrapped.
pub(crate) fn seal(signer: &dyn Signer, account_id: &str, secret: &[u8]) -> Result<Vec<u8>> {
    let mut challenge = [0u8; CHALLENGE_LEN];
    rand::fill(&mut challenge[..]);
    let mut nonce = XNonce::default();
    rand::fill(&mut nonce[..]);

    let first = signer.sign(&challenge)?;
    let second = signer.sign(&challenge)?;
    if first.as_slice() != second.as_slice() {
        return Err(Error::Platform(
            "the platform signature is not deterministic, so it cannot protect a key".into(),
        ));
    }

    let cipher = cipher(&first, &challenge, account_id)?;
    let aad = associated_data(&challenge, account_id);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: secret,
                aad: &aad,
            },
        )
        .map_err(|_| Error::Platform("could not encrypt the secret".into()))?;

    let mut payload = Vec::with_capacity(CHALLENGE_LEN + NONCE_LEN + ciphertext.len());
    payload.extend_from_slice(&challenge);
    payload.extend_from_slice(&nonce);
    payload.extend_from_slice(&ciphertext);
    Ok(blob::encode(Kind::WindowsHello, &payload))
}

/// Unwraps a blob made by [`seal`], asking `signer` for the key material.
pub(crate) fn open(
    signer: &dyn Signer,
    account_id: &str,
    wrapped: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let payload = blob::decode(wrapped, Kind::WindowsHello)?;
    if payload.len() < CHALLENGE_LEN + NONCE_LEN + TAG_LEN {
        return Err(Error::InvalidBlob);
    }
    let (challenge, rest) = payload.split_at(CHALLENGE_LEN);
    let (nonce, ciphertext) = rest.split_at(NONCE_LEN);

    let signature = signer.sign(challenge)?;
    let cipher = cipher(&signature, challenge, account_id)?;
    let nonce = XNonce::try_from(nonce).map_err(|_| Error::InvalidBlob)?;
    let aad = associated_data(challenge, account_id);
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map(Zeroizing::new)
        // The only inputs that can differ between wrapping and unwrapping are
        // the signature (credential replaced) and the account id (blob moved).
        .map_err(|_| Error::KeyChanged)
}

/// Derives the cipher from a signature.
fn cipher(signature: &[u8], challenge: &[u8], account_id: &str) -> Result<XChaCha20Poly1305> {
    let mut info = Vec::with_capacity(KDF_LABEL.len() + account_id.len());
    info.extend_from_slice(KDF_LABEL);
    info.extend_from_slice(account_id.as_bytes());

    let mut kek = Zeroizing::new([0u8; KEK_LEN]);
    Hkdf::<Sha256>::new(Some(challenge), signature)
        .expand(&info, &mut kek[..])
        .map_err(|_| Error::Platform("could not derive the key-encryption key".into()))?;
    XChaCha20Poly1305::new_from_slice(&kek[..])
        .map_err(|_| Error::Platform("the derived key has an unexpected length".into()))
}

/// The data bound to the ciphertext: header, challenge and account id.
fn associated_data(challenge: &[u8], account_id: &str) -> Vec<u8> {
    let mut aad = Vec::with_capacity(blob::HEADER_LEN + challenge.len() + account_id.len());
    aad.extend_from_slice(&blob::header(Kind::WindowsHello));
    aad.extend_from_slice(challenge);
    aad.extend_from_slice(account_id.as_bytes());
    aad
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use hkdf::Hkdf;

    use super::*;

    /// A deterministic signer: HMAC-like, keyed by a per-credential seed.
    struct FakeSigner {
        seed: u8,
        calls: Cell<u32>,
    }

    impl FakeSigner {
        fn new(seed: u8) -> Self {
            Self {
                seed,
                calls: Cell::new(0),
            }
        }
    }

    impl Signer for FakeSigner {
        fn sign(&self, challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
            self.calls.set(self.calls.get() + 1);
            let mut signature = vec![0u8; 256];
            Hkdf::<Sha256>::new(Some(&[self.seed]), challenge)
                .expand(b"fake signature", &mut signature)
                .unwrap();
            Ok(Zeroizing::new(signature))
        }
    }

    /// A signer whose output changes on every call, like a randomized scheme.
    struct RandomSigner;

    impl Signer for RandomSigner {
        fn sign(&self, _challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
            let mut signature = vec![0u8; 256];
            rand::fill(&mut signature[..]);
            Ok(Zeroizing::new(signature))
        }
    }

    /// A signer that fails like a cancelled prompt.
    struct CancelledSigner;

    impl Signer for CancelledSigner {
        fn sign(&self, _challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
            Err(Error::Cancelled)
        }
    }

    #[test]
    fn seal_then_open_returns_the_secret() {
        let signer = FakeSigner::new(1);
        let blob = seal(&signer, "acct", b"0123456789abcdef0123456789abcdef").unwrap();
        let secret = open(&signer, "acct", &blob).unwrap();
        assert_eq!(secret.as_slice(), b"0123456789abcdef0123456789abcdef");
    }

    #[test]
    fn seal_signs_twice_and_open_signs_once() {
        let signer = FakeSigner::new(1);
        let blob = seal(&signer, "acct", b"secret").unwrap();
        assert_eq!(signer.calls.get(), 2);
        open(&signer, "acct", &blob).unwrap();
        assert_eq!(signer.calls.get(), 3);
    }

    #[test]
    fn blob_does_not_contain_the_secret_or_key_material() {
        let signer = FakeSigner::new(1);
        let secret = b"a-very-recognisable-secret-value";
        let blob = seal(&signer, "acct", secret).unwrap();
        assert!(!blob.windows(secret.len()).any(|w| w == secret));
        let signature = signer
            .sign(&blob[blob::HEADER_LEN..][..CHALLENGE_LEN])
            .unwrap();
        assert!(!blob.windows(32).any(|w| w == &signature[..32]));
    }

    #[test]
    fn blob_layout_is_header_challenge_nonce_ciphertext() {
        let blob = seal(&FakeSigner::new(1), "acct", b"12345678").unwrap();
        assert_eq!(&blob[..4], b"NBIO");
        assert_eq!(blob[4], blob::VERSION);
        assert_eq!(blob[5], Kind::WindowsHello as u8);
        assert_eq!(
            blob.len(),
            blob::HEADER_LEN + CHALLENGE_LEN + NONCE_LEN + 8 + TAG_LEN
        );
    }

    #[test]
    fn two_seals_of_the_same_secret_differ() {
        let signer = FakeSigner::new(1);
        let a = seal(&signer, "acct", b"secret").unwrap();
        let b = seal(&signer, "acct", b"secret").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn replaced_credential_reports_key_changed() {
        let blob = seal(&FakeSigner::new(1), "acct", b"secret").unwrap();
        let result = open(&FakeSigner::new(2), "acct", &blob);
        assert!(matches!(result, Err(Error::KeyChanged)));
    }

    #[test]
    fn blob_is_bound_to_its_account() {
        let signer = FakeSigner::new(1);
        let blob = seal(&signer, "acct-a", b"secret").unwrap();
        assert!(matches!(
            open(&signer, "acct-b", &blob),
            Err(Error::KeyChanged)
        ));
    }

    #[test]
    fn tampering_is_detected() {
        let signer = FakeSigner::new(1);
        let blob = seal(&signer, "acct", b"secret").unwrap();
        for index in [
            blob::MAGIC.len() + 1,            // kind
            blob::HEADER_LEN,                 // challenge
            blob::HEADER_LEN + CHALLENGE_LEN, // nonce
            blob.len() - 1,                   // tag
        ] {
            let mut tampered = blob.clone();
            tampered[index] ^= 1;
            assert!(open(&signer, "acct", &tampered).is_err(), "byte {index}");
        }
    }

    #[test]
    fn truncated_and_foreign_blobs_are_invalid() {
        let signer = FakeSigner::new(1);
        let blob = seal(&signer, "acct", b"secret").unwrap();
        assert!(matches!(
            open(&signer, "acct", &blob[..blob::HEADER_LEN + 10]),
            Err(Error::InvalidBlob)
        ));
        assert!(matches!(
            open(
                &signer,
                "acct",
                b"not a blob at all, but long enough to pass the length check"
            ),
            Err(Error::InvalidBlob)
        ));
        let keychain = blob::encode(Kind::Keychain, &[0; 80]);
        assert!(matches!(
            open(&signer, "acct", &keychain),
            Err(Error::InvalidBlob)
        ));
    }

    #[test]
    fn non_deterministic_signatures_are_refused() {
        assert!(matches!(
            seal(&RandomSigner, "acct", b"secret"),
            Err(Error::Platform(_))
        ));
    }

    #[test]
    fn signer_errors_propagate() {
        assert!(matches!(
            seal(&CancelledSigner, "acct", b"secret"),
            Err(Error::Cancelled)
        ));
        let blob = seal(&FakeSigner::new(1), "acct", b"secret").unwrap();
        assert!(matches!(
            open(&CancelledSigner, "acct", &blob),
            Err(Error::Cancelled)
        ));
    }
}
