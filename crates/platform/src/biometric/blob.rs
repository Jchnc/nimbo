//! The opaque blob handed to the caller for storage.
//!
//! Layout (all fields are fixed-width, so no length prefixes are needed):
//!
//! ```text
//! magic (4) | version (1) | kind (1) | payload (rest)
//! ```
//!
//! The payload is defined by the backend named by `kind`. The header is also
//! authenticated by the Windows backend, so a blob cannot be re-labelled as a
//! different kind or version without detection.

use super::{Error, Result};

/// Identifies a Nimbo biometric blob.
pub(crate) const MAGIC: [u8; 4] = *b"NBIO";

/// Current blob format version. Bump it when any payload layout changes.
pub(crate) const VERSION: u8 = 1;

/// Size of the header: magic, version and kind.
pub(crate) const HEADER_LEN: usize = MAGIC.len() + 2;

/// Which backend produced a blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    /// A secret sealed with a key derived from a Windows Hello signature.
    WindowsHello = 1,
    /// A secret stored in the macOS keychain behind an access control.
    Keychain = 2,
}

impl Kind {
    fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            b if b == Self::WindowsHello as u8 => Some(Self::WindowsHello),
            b if b == Self::Keychain as u8 => Some(Self::Keychain),
            _ => None,
        }
    }
}

/// Builds the header for `kind` at the current version.
pub(crate) fn header(kind: Kind) -> [u8; HEADER_LEN] {
    let mut header = [0; HEADER_LEN];
    header[..MAGIC.len()].copy_from_slice(&MAGIC);
    header[MAGIC.len()] = VERSION;
    header[MAGIC.len() + 1] = kind as u8;
    header
}

/// Encodes a blob from its kind and payload.
pub(crate) fn encode(kind: Kind, payload: &[u8]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(HEADER_LEN + payload.len());
    blob.extend_from_slice(&header(kind));
    blob.extend_from_slice(payload);
    blob
}

/// Splits a blob into its kind and payload, rejecting anything that is not a
/// current-version blob of `expected`.
pub(crate) fn decode(blob: &[u8], expected: Kind) -> Result<&[u8]> {
    let (header, payload) = blob
        .split_at_checked(HEADER_LEN)
        .ok_or(Error::InvalidBlob)?;
    let (magic, rest) = header.split_at(MAGIC.len());
    if magic != MAGIC {
        return Err(Error::InvalidBlob);
    }
    let [version, kind] = rest else {
        return Err(Error::InvalidBlob);
    };
    if *version != VERSION || Kind::from_byte(*kind) != Some(expected) {
        return Err(Error::InvalidBlob);
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_payload() {
        let blob = encode(Kind::WindowsHello, b"payload");
        assert_eq!(decode(&blob, Kind::WindowsHello).unwrap(), b"payload");
    }

    #[test]
    fn rejects_other_kind() {
        let blob = encode(Kind::Keychain, b"x");
        assert!(matches!(
            decode(&blob, Kind::WindowsHello),
            Err(Error::InvalidBlob)
        ));
    }

    #[test]
    fn rejects_other_version() {
        let mut blob = encode(Kind::WindowsHello, b"x");
        blob[MAGIC.len()] = VERSION + 1;
        assert!(matches!(
            decode(&blob, Kind::WindowsHello),
            Err(Error::InvalidBlob)
        ));
    }

    #[test]
    fn rejects_bad_magic_and_truncation() {
        let mut blob = encode(Kind::WindowsHello, b"x");
        blob[0] ^= 0xff;
        assert!(matches!(
            decode(&blob, Kind::WindowsHello),
            Err(Error::InvalidBlob)
        ));
        assert!(matches!(
            decode(&[], Kind::WindowsHello),
            Err(Error::InvalidBlob)
        ));
        assert!(matches!(
            decode(&MAGIC, Kind::WindowsHello),
            Err(Error::InvalidBlob)
        ));
    }

    #[test]
    fn empty_payload_is_allowed_by_the_envelope() {
        let blob = encode(Kind::Keychain, &[]);
        assert!(decode(&blob, Kind::Keychain).unwrap().is_empty());
    }
}
