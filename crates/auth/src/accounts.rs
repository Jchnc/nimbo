use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use nimbo_core::AccountId;
use serde::{Deserialize, Serialize};

use crate::error::{AuthError, Result};

/// A signed-in Google account. Contains no secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Google `sub` claim, stable across email changes.
    pub id: AccountId,
    pub email: String,
    pub name: String,
    pub avatar_url: Option<String>,
    /// Position in the account list, ascending.
    pub order: u32,
}

/// Contents of `accounts.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AccountList {
    #[serde(default)]
    pub active: Option<AccountId>,
    #[serde(default)]
    pub accounts: Vec<Account>,
}

impl AccountList {
    /// Reads the list; a missing file yields an empty list.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(storage_error(path, error)),
        };
        toml::from_str(&text).map_err(|error| storage_error(path, error))
    }

    /// Writes the list atomically: a sibling temp file is flushed, then renamed over `path`.
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self).map_err(|error| storage_error(path, error))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| storage_error(path, error))?;
        }
        let temp = path.with_extension("toml.tmp");
        let write = || -> std::io::Result<()> {
            let mut file = File::create(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temp, path)
        };
        write().map_err(|error| {
            let _ = fs::remove_file(&temp);
            storage_error(path, error)
        })
    }

    pub fn get(&self, id: &AccountId) -> Option<&Account> {
        self.accounts.iter().find(|account| &account.id == id)
    }

    /// Inserts the account or updates it in place, keeping its position, and makes it
    /// active. Returns the previous email when it changed.
    pub fn upsert(&mut self, mut account: Account) -> Option<String> {
        let previous_email = match self.accounts.iter_mut().find(|a| a.id == account.id) {
            Some(existing) => {
                account.order = existing.order;
                let changed = (existing.email != account.email).then(|| existing.email.clone());
                *existing = account.clone();
                changed
            }
            None => {
                account.order = self.accounts.iter().map(|a| a.order + 1).max().unwrap_or(0);
                self.accounts.push(account.clone());
                None
            }
        };
        self.active = Some(account.id);
        previous_email
    }

    /// Removes the account; if it was active, the first remaining one becomes active.
    pub fn remove(&mut self, id: &AccountId) -> Option<Account> {
        let index = self.accounts.iter().position(|a| &a.id == id)?;
        let removed = self.accounts.remove(index);
        if self.active.as_ref() == Some(id) {
            self.active = self.sorted().first().map(|a| a.id.clone());
        }
        Some(removed)
    }

    /// Accounts in display order.
    pub fn sorted(&self) -> Vec<Account> {
        let mut accounts = self.accounts.clone();
        accounts.sort_by_key(|a| a.order);
        accounts
    }
}

fn storage_error(path: &Path, error: impl std::fmt::Display) -> AuthError {
    AuthError::Storage(format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, email: &str) -> Account {
        Account {
            id: id.into(),
            email: email.into(),
            name: "Name".into(),
            avatar_url: None,
            order: 0,
        }
    }

    #[test]
    fn missing_file_loads_empty() {
        let dir = tempfile::tempdir().unwrap();
        let list = AccountList::load(&dir.path().join("accounts.toml")).unwrap();
        assert_eq!(list, AccountList::default());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("accounts.toml");
        let mut list = AccountList::default();
        list.upsert(account("1", "a@x.com"));
        let mut second = account("2", "b@x.com");
        second.avatar_url = Some("https://example.com/b.png".into());
        list.upsert(second);

        list.save(&path).unwrap();
        assert_eq!(AccountList::load(&path).unwrap(), list);
        assert!(!path.with_extension("toml.tmp").exists());

        list.remove(&"2".into());
        list.save(&path).unwrap();
        assert_eq!(AccountList::load(&path).unwrap(), list);
    }

    #[test]
    fn malformed_file_is_a_storage_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts.toml");
        fs::write(&path, "accounts = 3").unwrap();
        assert!(matches!(
            AccountList::load(&path),
            Err(AuthError::Storage(_))
        ));
    }

    #[test]
    fn upsert_keeps_order_and_reports_email_change() {
        let mut list = AccountList::default();
        list.upsert(account("1", "a@x.com"));
        list.upsert(account("2", "b@x.com"));
        let previous = list.upsert(account("1", "new@x.com"));
        assert_eq!(previous.as_deref(), Some("a@x.com"));
        assert_eq!(list.get(&"1".into()).unwrap().order, 0);
        assert_eq!(list.get(&"2".into()).unwrap().order, 1);
        assert_eq!(list.active, Some("1".into()));
    }

    #[test]
    fn removing_active_account_picks_another() {
        let mut list = AccountList::default();
        list.upsert(account("1", "a@x.com"));
        list.upsert(account("2", "b@x.com"));
        list.remove(&"2".into());
        assert_eq!(list.active, Some("1".into()));
        list.remove(&"1".into());
        assert_eq!(list.active, None);
    }
}
