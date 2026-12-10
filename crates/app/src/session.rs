//! Connects the account model and the shell to authentication: restores the
//! saved accounts at startup and performs sign-in, switch and sign-out.
//! All network, keychain and disk work runs on the services runtime.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{Context, Entity, Subscription, Task};
use nimbo_auth::{Account as AuthAccount, AuthError, AuthManager, CancellationToken};
use nimbo_core::AccountId;
use tokio::sync::mpsc;

use crate::account_services::{AccountServices, ActiveAccount, OpenError, OpenParams, Source};
use crate::accounts::{Account, AccountCommand, AccountsModel};
use crate::drive_model::DriveModel;
use crate::lock::{LockEvent, LockModel};
use crate::services::Services;
use crate::state::{Dialog, Screen, ShellState, SignInFailure};
use crate::state_store::StateStore;
use crate::theme::EnvExt;
use crate::transfers_model::TransfersModel;

pub struct Session {
    shell: Entity<ShellState>,
    accounts: Entity<AccountsModel>,
    drive: Entity<DriveModel>,
    lock: Entity<LockModel>,
    auth: Option<AuthManager>,
    /// Cancels the sign-in that waits for the browser, if any.
    sign_in: Option<CancellationToken>,
    /// The account whose services are open or being opened.
    current: Option<AccountId>,
    /// Bumped whenever services are opened or torn down; a finished opening
    /// for an older value is dropped.
    opening: u64,
    /// Accounts the user was already told have an expired session.
    notified_expired: HashSet<AccountId>,
    /// Lets the token adapters of the services report an expired session.
    expired_tx: mpsc::UnboundedSender<AccountId>,
    /// The database a fixture run serves every account from.
    #[cfg(debug_assertions)]
    fixture: Option<std::path::PathBuf>,
    _commands: Subscription,
    _lock_events: Subscription,
    _expired: Task<()>,
}

impl Session {
    pub fn new(
        shell: Entity<ShellState>,
        accounts: Entity<AccountsModel>,
        drive: Entity<DriveModel>,
        lock: Entity<LockModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let auth = cx.global::<Services>().auth().cloned();
        let commands = cx.subscribe(&accounts, |this, _, command: &AccountCommand, cx| {
            this.handle(command, cx);
        });
        let lock_events = cx.subscribe(&lock, |this, _, event: &LockEvent, cx| {
            this.lock_event(event, cx)
        });
        let (expired_tx, mut expired_rx) = mpsc::unbounded_channel();
        let expired = cx.spawn(async move |this, cx| {
            while let Some(id) = expired_rx.recv().await {
                if this
                    .update(cx, |this, cx| this.session_expired(&id, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut session = Self {
            shell,
            accounts,
            drive,
            lock,
            auth,
            sign_in: None,
            current: None,
            opening: 0,
            notified_expired: HashSet::new(),
            expired_tx,
            #[cfg(debug_assertions)]
            fixture: None,
            _commands: commands,
            _lock_events: lock_events,
            _expired: expired,
        };
        session.start(cx);
        session
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if let Some(path) = crate::dev_fixture::db_path() {
            self.start_fixture(path, cx);
            return;
        }
        if self.auth.is_none() {
            self.shell.update(cx, |shell, cx| {
                shell.set_screen(Screen::MissingCredentials, cx)
            });
            return;
        }
        self.sync_accounts(cx);
        self.apply_saved_active(cx);
        self.show_active(cx);
    }

    fn handle(&mut self, command: &AccountCommand, cx: &mut Context<Self>) {
        match command {
            AccountCommand::Add => self.sign_in(cx),
            AccountCommand::CancelSignIn => {
                if let Some(token) = &self.sign_in {
                    token.cancel();
                }
            }
            AccountCommand::Switch(id) => self.switch(id.clone(), cx),
            AccountCommand::SignOut(id) => self.sign_out(id.clone(), cx),
        }
    }

    /// Copies the manager's account list into the UI model.
    fn sync_accounts(&mut self, cx: &mut Context<Self>) {
        let Some(auth) = &self.auth else { return };
        let accounts = auth.accounts().into_iter().map(to_ui).collect();
        let active = auth.active();
        self.accounts
            .update(cx, |model, cx| model.set(accounts, active, cx));
        let known: Vec<String> = self
            .accounts
            .read(cx)
            .accounts()
            .iter()
            .map(|account| account.id.as_str().to_owned())
            .collect();
        StateStore::update(cx, |state| {
            state.retain_accounts(&known.iter().map(String::as_str).collect::<Vec<_>>());
        });
    }

    /// At startup, the account that was active when the app last ran takes
    /// precedence over the manager's own record, as long as it is still signed in.
    fn apply_saved_active(&mut self, cx: &mut Context<Self>) {
        let accounts = self.accounts.read(cx).accounts().to_vec();
        let known: Vec<&str> = accounts.iter().map(|account| account.id.as_str()).collect();
        let Some(saved) = StateStore::get(cx)
            .resolve_active(&known)
            .map(AccountId::new)
        else {
            return;
        };
        if self.accounts.read(cx).active_id() == Some(&saved) {
            return;
        }
        self.accounts
            .update(cx, |model, cx| model.set(accounts, Some(saved.clone()), cx));
        self.remember_active(saved, cx);
    }

    /// Has the account manager keep `id` as the active account across runs.
    fn remember_active(&mut self, id: AccountId, cx: &mut Context<Self>) {
        let Some(auth) = self.auth.clone() else {
            return;
        };
        let saved = cx
            .global::<Services>()
            .spawn(async move { auth.set_active(&id) });
        cx.spawn(async move |_, _| {
            if let Ok(Err(error)) = saved.await {
                tracing::warn!(%error, "could not remember the active account");
            }
        })
        .detach();
    }

    /// Shows the active account's content, or the welcome screen when no
    /// account is signed in. Opening the services of an account that is
    /// already open is skipped.
    fn show_active(&mut self, cx: &mut Context<Self>) {
        let active = self.accounts.read(cx).active_id().cloned();
        let remembered = active.as_ref().map(|id| id.as_str().to_owned());
        StateStore::update(cx, |state| state.active_account = remembered);
        self.shell.update(cx, |shell, cx| {
            let screen = if active.is_some() {
                Screen::Ready
            } else {
                Screen::Welcome
            };
            shell.set_screen(screen, cx);
        });
        self.reconcile(cx);
    }

    /// Opens the services of the active account when it may be read and
    /// closes them when it may not: while its lock screen is up without a key,
    /// or while its cache is being rewritten.
    fn reconcile(&mut self, cx: &mut Context<Self>) {
        let wanted = self
            .accounts
            .read(cx)
            .active_id()
            .filter(|id| self.lock.read(cx).allows_services(id))
            .cloned();
        if self.current == wanted {
            return;
        }
        self.teardown(cx);
        if let Some(id) = wanted {
            self.activate(id, cx);
        }
    }

    /// Follows what the lock model decides about the accounts' services.
    fn lock_event(&mut self, event: &LockEvent, cx: &mut Context<Self>) {
        match event {
            LockEvent::Changed(_) => self.reconcile(cx),
            LockEvent::Locked(_) => {}
            LockEvent::Reset(id) => {
                // Its local data is gone: sign it out, then ask to sign in again.
                self.sign_out(id.clone(), cx);
                self.shell
                    .update(cx, |shell, cx| shell.show_dialog(Dialog::LockWiped, cx));
            }
        }
    }

    /// Closes the services of the current account and empties the content.
    /// Dropping the last handles stops the account's sync.
    fn teardown(&mut self, cx: &mut Context<Self>) {
        self.opening += 1;
        self.current = None;
        if cx.has_global::<ActiveAccount>() {
            let closed = cx.remove_global::<ActiveAccount>();
            tracing::debug!(account = %closed.services.id(), "closing the account services");
        }
        TransfersModel::global(cx).update(cx, |transfers, cx| transfers.detach(cx));
        self.drive.update(cx, |drive, cx| drive.detach(cx));
    }

    /// Starts the services of a signed-in account on the runtime.
    fn activate(&mut self, id: AccountId, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if let Some(path) = self.fixture.clone() {
            self.activate_fixture(id, path, cx);
            return;
        }
        let Some(auth) = self.auth.clone() else {
            return;
        };
        let env = cx.env();
        let key = cx
            .global::<Services>()
            .lock()
            .and_then(|lock| lock.key(&id));
        let params = OpenParams {
            cache_path: env.dirs.account_dir(id.as_str()).join("cache.db"),
            key,
            config: env.config.clone(),
            user_agent: format!("{}/{}", env.meta.name, env!("CARGO_PKG_VERSION")),
            source: Source::Live {
                auth,
                expired: self.expired_tx.clone(),
            },
            account: id.clone(),
        };
        self.current = Some(id);
        self.open_services(params, cx);
    }

    fn open_services(&mut self, params: OpenParams, cx: &mut Context<Self>) {
        let ticket = self.opening;
        let opened = cx.global::<Services>().spawn(AccountServices::open(params));
        cx.spawn(async move |this, cx| {
            let Ok(result) = opened.await else { return };
            this.update(cx, |this, cx| this.opened(ticket, result, cx))
                .ok();
        })
        .detach();
    }

    fn opened(
        &mut self,
        ticket: u64,
        result: Result<AccountServices, OpenError>,
        cx: &mut Context<Self>,
    ) {
        // The user switched or signed out while the services were starting.
        if ticket != self.opening {
            return;
        }
        match result {
            Ok(services) => {
                let services = Arc::new(services);
                cx.set_global(ActiveAccount {
                    services: services.clone(),
                });
                let transfers = services.transfers().clone();
                TransfersModel::global(cx).update(cx, |model, cx| model.attach(transfers, cx));
                self.drive
                    .update(cx, |drive, cx| drive.attach(services, cx));
            }
            Err(error) => {
                tracing::error!(%error, "could not open the account");
                self.drive
                    .update(cx, |drive, cx| drive.open_failed(error.to_string(), cx));
            }
        }
    }

    /// Opens the cache at `path` as a signed-in account, for development.
    #[cfg(debug_assertions)]
    fn start_fixture(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let accounts = crate::dev_fixture::accounts();
        let Some(id) = accounts.first().map(|account| account.id.clone()) else {
            return;
        };
        self.accounts
            .update(cx, |model, cx| model.set(accounts, Some(id.clone()), cx));
        self.shell
            .update(cx, |shell, cx| shell.set_screen(Screen::Ready, cx));
        self.fixture = Some(path);
        self.reconcile(cx);
        if crate::dev_fixture::offers_protection() {
            self.offer_protection(id, cx);
        }
    }

    /// Opens the fixture database as account `id`.
    #[cfg(debug_assertions)]
    fn activate_fixture(
        &mut self,
        id: AccountId,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let env = cx.env();
        let params = OpenParams {
            cache_path: path,
            key: None,
            config: env.config.clone(),
            user_agent: env.meta.name.clone(),
            source: Source::Fixture {
                quota: Some(crate::dev_fixture::quota()),
            },
            account: id.clone(),
        };
        self.current = Some(id);
        self.open_services(params, cx);
    }

    /// An account's session was rejected. Tells the user once per account
    /// until they sign in again.
    fn session_expired(&mut self, id: &AccountId, cx: &mut Context<Self>) {
        if self.notified_expired.insert(id.clone()) {
            self.show_expired(id, cx);
        }
    }

    fn show_expired(&mut self, id: &AccountId, cx: &mut Context<Self>) {
        let model = self.accounts.read(cx);
        // The user may have moved on while the check was running.
        if model.active_id() != Some(id) {
            return;
        }
        let Some(email) = model.active().map(|account| account.email.clone()) else {
            return;
        };
        self.shell.update(cx, |shell, cx| {
            shell.show_dialog(Dialog::SessionExpired { email }, cx)
        });
    }

    fn switch(&mut self, id: AccountId, cx: &mut Context<Self>) {
        // Switch in the UI right away; persisting the choice happens behind it.
        let accounts = self.accounts.read(cx).accounts().to_vec();
        self.accounts
            .update(cx, |model, cx| model.set(accounts, Some(id.clone()), cx));
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
        self.show_active(cx);
        self.remember_active(id, cx);
    }

    fn sign_out(&mut self, id: AccountId, cx: &mut Context<Self>) {
        let Some(auth) = self.auth.clone() else {
            return;
        };
        let done = cx
            .global::<Services>()
            .spawn(async move { auth.sign_out(&id).await });
        cx.spawn(async move |this, cx| {
            let Ok(result) = done.await else { return };
            this.update(cx, |this, cx| {
                if let Err(error) = result {
                    tracing::warn!(%error, "sign-out failed");
                }
                this.shell.update(cx, |shell, cx| shell.close_dialog(cx));
                this.sync_accounts(cx);
                this.show_active(cx);
            })
            .ok();
        })
        .detach();
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(auth) = self.auth.clone() else {
            return;
        };
        if self.sign_in.is_some() {
            return;
        }
        let token = CancellationToken::new();
        self.sign_in = Some(token.clone());
        let timeout = Duration::from_secs(cx.env().config.auth.sign_in_timeout_s);
        self.shell.update(cx, |shell, cx| {
            shell.close_dialog(cx);
            shell.set_screen(Screen::WaitingForBrowser, cx);
        });
        let result = cx.global::<Services>().spawn(async move {
            auth.sign_in(nimbo_platform::open_url, timeout, &token)
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = result.await;
            this.update(cx, |this, cx| {
                this.sign_in = None;
                match result {
                    Ok(Ok(_)) => this.signed_in(cx),
                    Ok(Err(error)) => this.sign_in_failed(&error, cx),
                    Err(_) => this.sign_in_failed(&AuthError::Cancelled, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn signed_in(&mut self, cx: &mut Context<Self>) {
        tracing::info!("signed in");
        self.notified_expired.clear();
        let before: HashSet<AccountId> = self
            .accounts
            .read(cx)
            .accounts()
            .iter()
            .map(|account| account.id.clone())
            .collect();
        self.sync_accounts(cx);
        self.show_active(cx);
        let added = self
            .accounts
            .read(cx)
            .accounts()
            .iter()
            .find(|account| !before.contains(&account.id))
            .map(|account| account.id.clone());
        if let Some(id) = added {
            self.offer_protection(id, cx);
        }
    }

    /// After a first sign-in, offers once to protect the account with App
    /// Lock. A dialog already on screen is not replaced, and an answer is
    /// remembered so the offer never comes back.
    fn offer_protection(&mut self, id: AccountId, cx: &mut Context<Self>) {
        let lock = self.lock.read(cx);
        let dismissed = StateStore::get(cx)
            .lock
            .get(id.as_str())
            .is_some_and(|prefs| prefs.offer_dismissed);
        if !lock.available() || lock.is_enabled(&id) || dismissed {
            return;
        }
        self.shell.update(cx, |shell, cx| {
            if shell.dialog().is_none() {
                shell.show_dialog(Dialog::ProtectOffer { account: id }, cx);
            }
        });
    }

    fn sign_in_failed(&mut self, error: &AuthError, cx: &mut Context<Self>) {
        let failure = match error {
            AuthError::Cancelled => None,
            AuthError::AccessDenied => Some(SignInFailure::Denied),
            AuthError::TimedOut => Some(SignInFailure::TimedOut),
            other => {
                tracing::warn!(error = %other, "sign-in failed");
                Some(SignInFailure::Other)
            }
        };
        let screen = if self.accounts.read(cx).accounts().is_empty() {
            Screen::Welcome
        } else {
            Screen::Ready
        };
        self.shell
            .update(cx, |shell, cx| shell.set_screen(screen, cx));
        if let Some(failure) = failure {
            self.shell.update(cx, |shell, cx| {
                shell.show_dialog(Dialog::SignInFailed(failure), cx)
            });
        }
    }
}

fn to_ui(account: AuthAccount) -> Account {
    Account {
        id: account.id,
        name: account.name,
        email: account.email,
        avatar_url: account.avatar_url,
    }
}
