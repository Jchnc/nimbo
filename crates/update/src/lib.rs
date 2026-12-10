//! Self-update from GitHub releases.
//!
//! [`Updater::check`] reads the latest published release and returns it when
//! it is newer than the running version and carries a Windows installer with
//! its `.sha256` file. [`Updater::download`] streams the installer to disk,
//! hashing it on the way, and only keeps it when the digest matches.
//! [`install_and_relaunch`] hands the verified installer to `msiexec`, which
//! replaces the running app once it has quit, and starts it again.

mod version;

use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt as _;

pub use version::Version;

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("could not write the installer: {0}")]
    Io(#[from] std::io::Error),
    #[error("`{0}` is not a version")]
    InvalidVersion(String),
    #[error("the checksum file is malformed")]
    InvalidChecksum,
    #[error("the downloaded installer does not match its checksum")]
    ChecksumMismatch,
    #[error("installing updates is only supported on Windows")]
    Unsupported,
}

pub type Result<T, E = UpdateError> = std::result::Result<T, E>;

/// A downloadable file of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// A release newer than the running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The release page, for "what's new".
    pub page: String,
    pub installer: Asset,
    pub checksum: Asset,
}

/// Where releases are published and which asset installs on this machine.
#[derive(Debug, Clone)]
pub struct Updater {
    http: reqwest::Client,
    /// The "latest release" endpoint of the GitHub API.
    latest_url: String,
    /// Ending of the installer's file name, such as `-windows-x64.msi`.
    installer_suffix: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

impl From<&ApiAsset> for Asset {
    fn from(asset: &ApiAsset) -> Self {
        Self {
            name: asset.name.clone(),
            url: asset.browser_download_url.clone(),
            size: asset.size,
        }
    }
}

impl Updater {
    pub fn new(
        http: reqwest::Client,
        latest_url: impl Into<String>,
        installer_suffix: impl Into<String>,
    ) -> Self {
        Self {
            http,
            latest_url: latest_url.into(),
            installer_suffix: installer_suffix.into(),
        }
    }

    /// The latest release when it is newer than `current` and installable
    /// here; `None` otherwise.
    pub async fn check(&self, current: &Version) -> Result<Option<Release>> {
        let release: ApiRelease = self
            .http
            .get(&self.latest_url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if release.draft || release.prerelease {
            return Ok(None);
        }
        let version: Version = release.tag_name.parse()?;
        if version <= *current {
            return Ok(None);
        }
        let Some(installer) = release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with(&self.installer_suffix))
        else {
            tracing::info!(%version, "release has no installer for this platform");
            return Ok(None);
        };
        let checksum_name = format!("{}.sha256", installer.name);
        let Some(checksum) = release
            .assets
            .iter()
            .find(|asset| asset.name == checksum_name)
        else {
            tracing::warn!(%version, "release has no installer checksum; skipping it");
            return Ok(None);
        };
        Ok(Some(Release {
            version,
            page: release.html_url,
            installer: installer.into(),
            checksum: checksum.into(),
        }))
    }

    /// Downloads the installer of `release` into `dir`, verified against its
    /// published SHA-256, and returns its path. An installer already there
    /// and intact is reused. `progress` receives bytes done and the total.
    pub async fn download(
        &self,
        release: &Release,
        dir: &Path,
        progress: impl Fn(u64, u64),
    ) -> Result<PathBuf> {
        let expected = self.expected_digest(&release.checksum).await?;
        let target = dir.join(&release.installer.name);
        if tokio::fs::try_exists(&target).await? && digest_of(&target).await? == expected {
            return Ok(target);
        }
        tokio::fs::create_dir_all(dir).await?;
        let partial = dir.join(format!("{}.part", release.installer.name));
        let mut response = self
            .http
            .get(&release.installer.url)
            .send()
            .await?
            .error_for_status()?;
        let total = response.content_length().unwrap_or(release.installer.size);
        let mut file = tokio::fs::File::create(&partial).await?;
        let mut hasher = Sha256::new();
        let mut done = 0;
        while let Some(chunk) = response.chunk().await? {
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
            done += chunk.len() as u64;
            progress(done, total);
        }
        file.flush().await?;
        drop(file);
        if hex(&hasher.finalize()) != expected {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(UpdateError::ChecksumMismatch);
        }
        tokio::fs::rename(&partial, &target).await?;
        Ok(target)
    }

    /// The digest from a `sha256sum`-style file: the hex digest first.
    async fn expected_digest(&self, checksum: &Asset) -> Result<String> {
        let text = self
            .http
            .get(&checksum.url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let digest = text
            .split_whitespace()
            .next()
            .map(str::to_ascii_lowercase)
            .ok_or(UpdateError::InvalidChecksum)?;
        let valid = digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit());
        valid.then_some(digest).ok_or(UpdateError::InvalidChecksum)
    }
}

async fn digest_of(path: &Path) -> Result<String> {
    let bytes = tokio::fs::read(path).await?;
    Ok(hex(&Sha256::digest(&bytes)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether `exe` runs from the per-user installation the installer creates
/// (`%LOCALAPPDATA%\Programs\Nimbo`). Development builds and portable copies
/// never update themselves.
pub fn is_installed(exe: &Path, local_app_data: &Path) -> bool {
    exe.parent()
        .is_some_and(|dir| dir == local_app_data.join("Programs").join("Nimbo"))
}

/// Starts the installer for `installer` without user interaction (a progress
/// window only) and, once it is done, `relaunch`. The caller quits right
/// after so the installer can replace its files. The installer writes its
/// log to `log`, replacing an earlier one.
///
/// Other platforms have no installer to hand over to and get
/// [`UpdateError::Unsupported`].
#[cfg(windows)]
pub fn install_and_relaunch(installer: &Path, log: &Path, relaunch: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;

    use base64::Engine as _;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // `-EncodedCommand` takes the script as base64 of its UTF-16LE text, so
    // no quoting rule of the outer command line can alter it.
    let script = install_script(installer, log, relaunch);
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
pub fn install_and_relaunch(_installer: &Path, _log: &Path, _relaunch: &Path) -> Result<()> {
    Err(UpdateError::Unsupported)
}

/// The PowerShell script that waits for `msiexec` to install `installer` and
/// then starts `relaunch`, whether or not the installation succeeded.
///
/// `Start-Process` joins `-ArgumentList` with spaces and quotes nothing, so
/// the arguments go as one string with the paths in double quotes; Windows
/// paths cannot contain `"`. The string itself is single-quoted, where only
/// `'` needs escaping (by doubling).
#[cfg(any(windows, test))]
fn install_script(installer: &Path, log: &Path, relaunch: &Path) -> String {
    let single = |text: &str| format!("'{}'", text.replace('\'', "''"));
    let arguments = format!(
        "/i \"{}\" /passive /norestart /log \"{}\"",
        installer.display(),
        log.display(),
    );
    format!(
        "Start-Process -FilePath msiexec.exe -Wait -ArgumentList {}; Start-Process -FilePath {}",
        single(&arguments),
        single(&relaunch.display().to_string()),
    )
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const INSTALLER: &[u8] = b"installer bytes";

    fn updater(server: &MockServer) -> Updater {
        Updater::new(
            reqwest::Client::new(),
            format!("{}/latest", server.uri()),
            "-windows-x64.msi",
        )
    }

    async fn publish(server: &MockServer, tag: &str, checksum: &str) {
        let base = server.uri();
        let body = serde_json::json!({
            "tag_name": tag,
            "html_url": format!("{base}/page"),
            "assets": [
                {"name": "nimbo-x-windows-x64.zip", "browser_download_url": format!("{base}/zip"), "size": 1},
                {"name": "nimbo-x-windows-x64.msi", "browser_download_url": format!("{base}/msi"), "size": INSTALLER.len()},
                {"name": "nimbo-x-windows-x64.msi.sha256", "browser_download_url": format!("{base}/sha"), "size": 90},
            ],
        });
        Mock::given(method("GET"))
            .and(path("/latest"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(server)
            .await;
        Mock::given(method("GET"))
            .and(path("/msi"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(INSTALLER))
            .mount(server)
            .await;
        Mock::given(method("GET"))
            .and(path("/sha"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(format!("{checksum}  nimbo-x-windows-x64.msi\n")),
            )
            .mount(server)
            .await;
    }

    fn good_digest() -> String {
        hex(&Sha256::digest(INSTALLER))
    }

    #[tokio::test]
    async fn offers_a_newer_release_with_its_installer() {
        let server = MockServer::start().await;
        publish(&server, "v0.4.0", &good_digest()).await;
        let release = updater(&server)
            .check(&"0.3.2".parse().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(release.version.to_string(), "0.4.0");
        assert_eq!(release.installer.name, "nimbo-x-windows-x64.msi");
        assert_eq!(release.checksum.name, "nimbo-x-windows-x64.msi.sha256");
    }

    #[tokio::test]
    async fn ignores_releases_that_are_not_newer() {
        let server = MockServer::start().await;
        publish(&server, "v0.3.2", &good_digest()).await;
        let current = "0.3.2".parse().unwrap();
        assert_eq!(updater(&server).check(&current).await.unwrap(), None);
    }

    #[tokio::test]
    async fn keeps_a_download_only_when_its_digest_matches() {
        let server = MockServer::start().await;
        publish(&server, "v1.0.0", &good_digest()).await;
        let updater = updater(&server);
        let release = updater
            .check(&"0.9.0".parse().unwrap())
            .await
            .unwrap()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = updater
            .download(&release, dir.path(), |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), INSTALLER);
    }

    #[tokio::test]
    async fn rejects_a_download_that_does_not_match() {
        let server = MockServer::start().await;
        publish(&server, "v1.0.0", &"0".repeat(64)).await;
        let updater = updater(&server);
        let release = updater
            .check(&"0.9.0".parse().unwrap())
            .await
            .unwrap()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let error = updater
            .download(&release, dir.path(), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(error, UpdateError::ChecksumMismatch));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn install_script_quotes_paths_with_spaces_and_apostrophes() {
        let script = install_script(
            Path::new(r"C:\Users\Ana María\cache\nimbo-1.0.0.msi"),
            Path::new(r"C:\Users\Ana María\cache\nimbo-1.0.0.log"),
            Path::new(r"C:\Users\O'Neil Smith\Programs\Nimbo\nimbo.exe"),
        );
        assert_eq!(
            script,
            r#"Start-Process -FilePath msiexec.exe -Wait -ArgumentList '/i "C:\Users\Ana María\cache\nimbo-1.0.0.msi" /passive /norestart /log "C:\Users\Ana María\cache\nimbo-1.0.0.log"'; Start-Process -FilePath 'C:\Users\O''Neil Smith\Programs\Nimbo\nimbo.exe'"#
        );
    }

    #[test]
    fn only_the_installed_copy_updates_itself() {
        // Built with `join` so the separators are right on every platform.
        let local = Path::new("home").join("AppData").join("Local");
        let installed = local.join("Programs").join("Nimbo").join("nimbo.exe");
        let portable = Path::new("dev")
            .join("nimbo")
            .join("target")
            .join("release")
            .join("nimbo.exe");
        assert!(is_installed(&installed, &local));
        assert!(!is_installed(&portable, &local));
    }
}
