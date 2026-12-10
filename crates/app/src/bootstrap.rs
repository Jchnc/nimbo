//! Startup: configuration, directories, logging.

use anyhow::{Context as _, Result};
use nimbo_config::{AppMeta, Catalog, Config, I18n, embedded};
use nimbo_platform::AppDirs;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling;
use tracing_subscriber::EnvFilter;

use crate::theme::Env;

const USER_CONFIG_FILE: &str = "config.toml";
const LOCAL_CONFIG_FILE: &str = "config.local.toml";
const LOG_FILE_PREFIX: &str = "nimbo.log";
const DEFAULT_LOG_FILTER: &str = "info";

/// Everything the app needs before the UI starts.
pub struct Bootstrap {
    pub env: Env,
    /// Flushes buffered log lines on drop; keep it alive for the whole run.
    pub log_guard: WorkerGuard,
}

pub fn load() -> Result<Bootstrap> {
    let meta = embedded::app_meta().context("loading app metadata")?;
    let dirs = AppDirs::new(&meta.qualifier, &meta.organization, &meta.application)
        .context("resolving the standard directories")?;
    dirs.ensure().context("creating the app directories")?;
    let (config, config_error) = load_config(&dirs)?;
    #[cfg(debug_assertions)]
    let config = crate::dev_fixture::themed(config);
    let log_guard = init_logging(&dirs, config.logging.retention_days);
    if let Some(error) = config_error {
        tracing::error!(%error, "invalid configuration, using the defaults");
    }
    let catalog = Catalog::embedded().context("loading themes and accents")?;
    let i18n = load_i18n(&config)?;
    let keymap = embedded::keymap().context("loading the keymap")?;
    log_startup(&meta, &dirs);
    let env = Env::new(meta, dirs, config, catalog, i18n, keymap)?;
    Ok(Bootstrap { env, log_guard })
}

/// User settings over the defaults. An unreadable or invalid user file is
/// ignored so the app still starts; the problem is returned for the caller to
/// report once logging is up (the log setup itself reads the settings).
fn load_config(dirs: &AppDirs) -> Result<(Config, Option<nimbo_config::Error>)> {
    let user = dirs.config_dir().join(USER_CONFIG_FILE);
    let local = dirs.config_dir().join(LOCAL_CONFIG_FILE);
    match Config::load_files(&user, &local) {
        Ok(config) => Ok((config, None)),
        Err(error) => {
            let defaults = Config::defaults().context("loading the default configuration")?;
            Ok((defaults, Some(error)))
        }
    }
}

fn load_i18n(config: &Config) -> Result<I18n> {
    match embedded::i18n(&config.appearance.language) {
        Ok(i18n) => Ok(i18n),
        Err(error) => {
            tracing::error!(%error, "unknown language, using the default");
            let default = embedded::languages()
                .next()
                .context("no language is embedded")?;
            embedded::i18n(default).context("loading the default translations")
        }
    }
}

/// Logs to a daily file under the logs directory, keeping the newest
/// `retention_days` files. When the directory cannot be used the log goes to
/// stderr, so a broken disk never keeps the app from starting.
fn init_logging(dirs: &AppDirs, retention_days: u32) -> WorkerGuard {
    let appender = rolling::Builder::new()
        .rotation(rolling::Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .max_log_files(retention_days as usize)
        .build(dirs.logs_dir());
    let (writer, guard) = match appender {
        Ok(appender) => tracing_appender::non_blocking(appender),
        Err(error) => {
            eprintln!("could not open the log file: {error}");
            tracing_appender::non_blocking(std::io::stderr())
        }
    };
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .init();
    guard
}

fn log_startup(meta: &AppMeta, dirs: &AppDirs) {
    tracing::info!(
        app = %meta.name,
        version = env!("CARGO_PKG_VERSION"),
        config_dir = %dirs.config_dir().display(),
        "starting"
    );
}
