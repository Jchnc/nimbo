use serde::Deserialize;

use crate::error::{Result, parse_toml};

/// Application identity and links, from `assets/app.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppMeta {
    /// Display name.
    pub name: String,
    /// Reverse-DNS identifier, also used as the keyring service name.
    pub id: String,
    /// `directories` qualifier.
    pub qualifier: String,
    /// `directories` organization.
    pub organization: String,
    /// `directories` application name.
    pub application: String,
    pub repository: String,
    /// Where the OAuth credentials setup is documented.
    pub readme_setup_url: String,
    /// GitHub API endpoint of the latest release.
    pub releases_api: String,
    /// Ending of the installer asset name for this platform.
    pub installer_suffix: String,
}

impl AppMeta {
    /// Parses metadata from TOML; `source_name` labels errors.
    pub fn from_toml(source_name: &str, source: &str) -> Result<Self> {
        parse_toml(source_name, source)
    }
}
