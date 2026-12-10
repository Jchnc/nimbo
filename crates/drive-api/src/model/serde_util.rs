//! Serde helpers for Google's JSON conventions.

use serde::de::Error;
use serde::{Deserialize, Deserializer};

/// Deserializes an optional 64-bit integer that Google encodes as a string.
pub(super) fn opt_u64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Number(u64),
        Text(String),
    }

    match Option::<Raw>::deserialize(deserializer)? {
        None => Ok(None),
        Some(Raw::Number(value)) => Ok(Some(value)),
        Some(Raw::Text(text)) => text.parse().map(Some).map_err(D::Error::custom),
    }
}
