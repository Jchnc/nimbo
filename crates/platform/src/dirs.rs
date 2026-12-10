use std::path::{Path, PathBuf};
use std::{fs, io};

use directories::{ProjectDirs, UserDirs};

use crate::{Error, Result};

/// Standard per-user locations for the application.
///
/// Nothing is ever written next to the installed binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    config: PathBuf,
    data: PathBuf,
    cache: PathBuf,
    downloads: PathBuf,
}

impl AppDirs {
    /// Resolves the OS-standard directories for the given application identity.
    ///
    /// The identity strings come from the caller (the app configuration); see
    /// [`directories::ProjectDirs::from`] for how each OS uses them.
    pub fn new(qualifier: &str, organization: &str, application: &str) -> Result<Self> {
        let project =
            ProjectDirs::from(qualifier, organization, application).ok_or(Error::NoHomeDir)?;
        let user = UserDirs::new().ok_or(Error::NoHomeDir)?;
        let downloads = user
            .download_dir()
            .unwrap_or_else(|| user.home_dir())
            .to_path_buf();
        Ok(Self::from_roots(
            project.config_dir(),
            project.data_dir(),
            project.cache_dir(),
            downloads,
        ))
    }

    /// Builds the layout from explicit roots, e.g. for tests or portable mode.
    pub fn from_roots(
        config: impl Into<PathBuf>,
        data: impl Into<PathBuf>,
        cache: impl Into<PathBuf>,
        downloads: impl Into<PathBuf>,
    ) -> Self {
        Self {
            config: config.into(),
            data: data.into(),
            cache: cache.into(),
            downloads: downloads.into(),
        }
    }

    /// User configuration (`config.toml`).
    pub fn config_dir(&self) -> &Path {
        &self.config
    }

    /// Persistent application data.
    pub fn data_dir(&self) -> &Path {
        &self.data
    }

    /// Disposable cached data.
    pub fn cache_dir(&self) -> &Path {
        &self.cache
    }

    /// Log files, inside the data directory.
    pub fn logs_dir(&self) -> PathBuf {
        self.data.join("logs")
    }

    /// Parent of all per-account directories.
    pub fn accounts_dir(&self) -> PathBuf {
        self.data.join("accounts")
    }

    /// Directory of a single account; `account_id` must be a plain identifier,
    /// not a path.
    pub fn account_dir(&self, account_id: &str) -> PathBuf {
        self.accounts_dir().join(account_id)
    }

    /// Default download destination: the OS Downloads folder, or the home
    /// directory when the OS has none.
    pub fn downloads_dir(&self) -> &Path {
        &self.downloads
    }

    /// Creates the config, data, cache, logs and accounts directories.
    pub fn ensure(&self) -> Result<()> {
        [
            self.config.clone(),
            self.data.clone(),
            self.cache.clone(),
            self.logs_dir(),
            self.accounts_dir(),
        ]
        .into_iter()
        .try_for_each(|path| create_dir(&path))
    }
}

fn create_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|source: io::Error| Error::CreateDir {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs_in(root: &Path) -> AppDirs {
        AppDirs::from_roots(
            root.join("config"),
            root.join("data"),
            root.join("cache"),
            root.join("downloads"),
        )
    }

    #[test]
    fn derives_nested_directories() {
        let dirs = dirs_in(Path::new("root"));
        assert_eq!(dirs.logs_dir(), Path::new("root/data/logs"));
        assert_eq!(dirs.accounts_dir(), Path::new("root/data/accounts"));
        assert_eq!(dirs.account_dir("abc"), Path::new("root/data/accounts/abc"));
    }

    #[test]
    fn ensure_creates_directories_idempotently() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = dirs_in(tmp.path());
        dirs.ensure().unwrap();
        dirs.ensure().unwrap();
        for path in [dirs.config_dir(), dirs.data_dir(), dirs.cache_dir()] {
            assert!(path.is_dir());
        }
        assert!(dirs.logs_dir().is_dir());
        assert!(dirs.accounts_dir().is_dir());
    }

    #[test]
    fn ensure_reports_the_failing_path() {
        let tmp = tempfile::tempdir().unwrap();
        let blocker = tmp.path().join("file");
        fs::write(&blocker, b"").unwrap();
        let dirs = dirs_in(&blocker);
        assert!(matches!(dirs.ensure(), Err(Error::CreateDir { .. })));
    }

    #[test]
    fn resolves_system_directories() {
        let dirs = AppDirs::new("dev", "Example", "Sample").unwrap();
        // Linux lowercases the application name in its XDG paths.
        let data_dir = dirs.data_dir().to_string_lossy().to_lowercase();
        assert!(data_dir.contains("sample"));
        assert!(dirs.downloads_dir().is_absolute());
    }
}
