//! Base URLs of the Drive API, overridable for tests.

use url::Url;

use crate::DriveError;

const API_BASE: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD_BASE: &str = "https://www.googleapis.com/upload/drive/v3";

/// Base URLs of the Drive REST and upload endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// Base of the metadata API, without a trailing slash.
    pub api: String,
    /// Base of the media upload API, without a trailing slash.
    pub upload: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            api: API_BASE.to_owned(),
            upload: UPLOAD_BASE.to_owned(),
        }
    }
}

impl Endpoints {
    /// Points both bases at `root`, e.g. a mock server: `{root}/drive/v3` and
    /// `{root}/upload/drive/v3`.
    pub fn with_root(root: &str) -> Self {
        let root = root.trim_end_matches('/');
        Self {
            api: format!("{root}/drive/v3"),
            upload: format!("{root}/upload/drive/v3"),
        }
    }

    /// Builds `{api}/{segments...}`, percent-encoding each segment.
    pub(crate) fn api_url(&self, segments: &[&str]) -> Result<Url, DriveError> {
        let mut url = Url::parse(&self.api)?;
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        Ok(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_and_encodes_segments() {
        let url = Endpoints::default().api_url(&["files", "a b/c"]).unwrap();
        assert_eq!(
            url.as_str(),
            "https://www.googleapis.com/drive/v3/files/a%20b%2Fc"
        );
    }

    #[test]
    fn with_root_ignores_trailing_slash() {
        let endpoints = Endpoints::with_root("http://localhost:1/");
        assert_eq!(endpoints.api, "http://localhost:1/drive/v3");
    }
}
