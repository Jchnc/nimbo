//! Keeps an installed copy up to date: after launch, and then periodically,
//! looks for a newer release, downloads and verifies its installer in the
//! background, and offers to restart into it.
//!
//! Only the copy the installer put in `%LOCALAPPDATA%\Programs\Nimbo` takes
//! part; development builds and portable copies never update themselves.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};
use nimbo_update::{Release, Updater, Version};

use crate::services::Services;
use crate::theme::EnvExt;

const SECONDS_PER_HOUR: u64 = 60 * 60;
/// The installer's log, beside the app logs: the updates folder is cleared on
/// the next start.
const INSTALLER_LOG: &str = "installer.log";

/// A downloaded, verified update waiting for a restart.
#[derive(Debug, Clone)]
pub struct ReadyUpdate {
    pub version: Version,
    /// The release page, for "what's new".
    pub page: String,
    installer: PathBuf,
}

pub struct UpdatesModel {
    ready: Option<ReadyUpdate>,
    /// The check loop; dropping it stops checking.
    _checks: Option<Task<()>>,
}

struct Handle(Entity<UpdatesModel>);

impl Global for Handle {}

impl UpdatesModel {
    /// Creates the model, registers it for the whole app and, for an
    /// installed copy with updates enabled, starts checking.
    pub fn install(cx: &mut App) {
        let model = cx.new(|cx| {
            let checks = installed_exe(cx).map(|exe| Self::start(exe, cx));
            Self {
                ready: None,
                _checks: checks,
            }
        });
        cx.set_global(Handle(model));
    }

    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<Handle>().0.clone()
    }

    pub fn ready(&self) -> Option<&ReadyUpdate> {
        self.ready.as_ref()
    }

    /// Hands the installer over and quits so it can replace the app; the
    /// installer starts the new version when it is done.
    pub fn restart_to_update(&self, cx: &mut App) {
        let Some(ready) = &self.ready else {
            return;
        };
        let relaunch = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => {
                tracing::error!(%error, "could not locate the running executable");
                return;
            }
        };
        let log = cx.env().dirs.logs_dir().join(INSTALLER_LOG);
        #[cfg(windows)]
        match nimbo_update::install_and_relaunch(&ready.installer, &log, &relaunch) {
            Ok(()) => cx.quit(),
            Err(error) => tracing::error!(%error, "could not start the installer"),
        }
        #[cfg(not(windows))]
        let _ = (relaunch, log);
    }

    fn start(exe: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        let env = cx.env();
        let settings = env.config.updates.clone();
        let updater = Updater::new(
            cx.global::<Services>().http().clone(),
            env.meta.releases_api.clone(),
            env.meta.installer_suffix.clone(),
        );
        let dir = env.dirs.cache_dir().join("updates");
        let current: Option<Version> = env!("CARGO_PKG_VERSION").parse().ok();
        tracing::info!(exe = %exe.display(), "automatic updates enabled");
        cx.spawn(async move |this, cx| {
            let Some(current) = current else {
                return;
            };
            // Installers of earlier updates are no longer needed.
            let _ = std::fs::remove_dir_all(&dir);
            cx.background_executor()
                .timer(Duration::from_secs(settings.startup_delay_s))
                .await;
            loop {
                let (updater, dir, current) = (updater.clone(), dir.clone(), current.clone());
                let found = cx.update(|cx| {
                    cx.global::<Services>()
                        .spawn(async move { fetch(&updater, &current, &dir).await })
                });
                if let Ok(Some(ready)) = found.await {
                    tracing::info!(version = %ready.version, "update ready to install");
                    this.update(cx, |this, cx| {
                        this.ready = Some(ready);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(
                        settings.check_interval_h.saturating_mul(SECONDS_PER_HOUR),
                    ))
                    .await;
            }
        })
    }
}

/// The executable when this copy should update itself.
fn installed_exe(cx: &App) -> Option<PathBuf> {
    if !cfg!(windows) || !cx.env().config.updates.enabled {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    nimbo_update::is_installed(&exe, &local).then_some(exe)
}

/// Checks for a newer release and downloads it; failures are logged and
/// retried at the next check, so they read as "nothing new".
async fn fetch(updater: &Updater, current: &Version, dir: &std::path::Path) -> Option<ReadyUpdate> {
    let release: Release = match updater.check(current).await {
        Ok(Some(release)) => release,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%error, "could not check for updates");
            return None;
        }
    };
    match updater.download(&release, dir, |_, _| {}).await {
        Ok(installer) => Some(ReadyUpdate {
            version: release.version,
            page: release.page,
            installer,
        }),
        Err(error) => {
            tracing::warn!(%error, version = %release.version, "could not download the update");
            None
        }
    }
}
