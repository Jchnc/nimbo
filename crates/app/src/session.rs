//! Connects the account model and the shell to authentication: restores the
//! saved accounts at startup and performs sign-in, switch and sign-out.
//! All network, keychain and disk work runs on the services runtime.

use gpui_kit::{Context, Entity, Subscription};
use nimbo_auth::{Account as AuthAccount, AuthError, AuthManager, CancellationToken};
use nimbo_core::AccountId;
use std::time::Duration;

use crate::accounts::{Account, AccountCommand, AccountsModel};
use crate::placeholder;
use crate::services::Services;
use crate::state::{Dialog, Screen, ShellState, SignInFailure};
use crate::theme::EnvExt;

pub struct Session {
    shell: Entity<ShellState>,
    accounts: Entity<AccountsModel>,
    auth: Option<AuthManager>,
    /// Cancels the sign-in that waits for the browser, if any.
    sign_in: Option<CancellationToken>,
    _commands: Subscription,
}

impl Session {
    pub fn new(
        shell: Entity<ShellState>,
        accounts: Entity<AccountsModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let auth = cx.global::<Services>().auth().cloned();
        let commands = cx.subscribe(&accounts, |this, _, command: &AccountCommand, cx| {
            this.handle(command, cx);
        });
        let mut session = Self {
            shell,
            accounts,
            auth,
            sign_in: None,
            _commands: commands,
        };
        session.start(cx);
        session
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.auth.is_none() {
            self.shell.update(cx, |shell, cx| {
                shell.set_screen(Screen::MissingCredentials, cx)
            });
            return;
        }
        self.sync_accounts(cx);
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
    }

    /// Shows the active account's workspace, or the welcome screen when no
    /// account is signed in, and checks the account's session.
    fn show_active(&mut self, cx: &mut Context<Self>) {
        let active = self.accounts.read(cx).active_id().cloned();
        self.shell.update(cx, |shell, cx| match &active {
            Some(_) => {
                shell.load_workspace(placeholder::workspace(), cx);
                shell.set_screen(Screen::Ready, cx);
            }
            None => shell.set_screen(Screen::Welcome, cx),
        });
        if let Some(id) = active {
            self.check_session(id, cx);
        }
    }

    /// Asks for a token so a revoked or expired session is noticed now rather
    /// than on the first Drive request.
    fn check_session(&mut self, id: AccountId, cx: &mut Context<Self>) {
        let Some(auth) = self.auth.clone() else {
            return;
        };
        let account = id.clone();
        let result = cx
            .global::<Services>()
            .spawn(async move { auth.access_token(&account).await.map(|_| ()) });
        cx.spawn(async move |this, cx| {
            let Ok(result) = result.await else { return };
            this.update(cx, |this, cx| match result {
                Err(AuthError::SessionExpired { .. }) => this.show_expired(&id, cx),
                Err(error) => tracing::warn!(%error, "could not verify the session"),
                Ok(()) => {}
            })
            .ok();
        })
        .detach();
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
        let Some(auth) = self.auth.clone() else {
            return;
        };
        // Switch in the UI right away; persisting the choice happens behind it.
        let accounts = self.accounts.read(cx).accounts().to_vec();
        self.accounts
            .update(cx, |model, cx| model.set(accounts, Some(id.clone()), cx));
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
        self.show_active(cx);
        let target = id;
        let saved = cx
            .global::<Services>()
            .spawn(async move { auth.set_active(&target) });
        cx.spawn(async move |_, _| {
            if let Ok(Err(error)) = saved.await {
                tracing::warn!(%error, "could not remember the active account");
            }
        })
        .detach();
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
        self.sync_accounts(cx);
        self.show_active(cx);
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
