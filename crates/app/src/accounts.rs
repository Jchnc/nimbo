//! The signed-in accounts as the UI sees them. Views request changes through
//! the `request_*` methods, which emit [`AccountCommand`]s; whoever owns
//! authentication performs them and reports back with [`AccountsModel::set`].

use gpui_kit::{Context, EventEmitter};
use nimbo_core::AccountId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    pub name: String,
    pub email: String,
    pub avatar_url: Option<String>,
}

/// A user intent on the account list, handled outside the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountCommand {
    /// Start the sign-in flow for another account.
    Add,
    /// Abandon a sign-in that waits for the browser.
    CancelSignIn,
    Switch(AccountId),
    SignOut(AccountId),
}

#[derive(Debug, Default)]
pub struct AccountsModel {
    accounts: Vec<Account>,
    active: Option<AccountId>,
}

impl EventEmitter<AccountCommand> for AccountsModel {}

impl AccountsModel {
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn active_id(&self) -> Option<&AccountId> {
        self.active.as_ref()
    }

    pub fn active(&self) -> Option<&Account> {
        let id = self.active.as_ref()?;
        self.accounts.iter().find(|account| &account.id == id)
    }

    /// Replaces the list; `active` falls back to the first account when it
    /// is absent from `accounts`.
    pub fn set(
        &mut self,
        accounts: Vec<Account>,
        active: Option<AccountId>,
        cx: &mut Context<Self>,
    ) {
        self.active = active
            .filter(|id| accounts.iter().any(|account| &account.id == id))
            .or_else(|| accounts.first().map(|account| account.id.clone()));
        self.accounts = accounts;
        cx.notify();
    }

    pub fn request_add(&mut self, cx: &mut Context<Self>) {
        cx.emit(AccountCommand::Add);
    }

    pub fn request_cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(AccountCommand::CancelSignIn);
    }

    pub fn request_switch(&mut self, id: AccountId, cx: &mut Context<Self>) {
        cx.emit(AccountCommand::Switch(id));
    }

    pub fn request_sign_out(&mut self, id: AccountId, cx: &mut Context<Self>) {
        cx.emit(AccountCommand::SignOut(id));
    }
}
