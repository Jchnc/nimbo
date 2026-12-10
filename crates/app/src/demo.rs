//! Placeholder data and behavior standing in for Google Drive and the auth
//! flow until they are wired in. Everything fake lives in this module.
//!
//! `NIMBO_DEMO` selects the first screen: `welcome`, `waiting`, `missing` or
//! `ready` (the default).

use std::env;

use gpui_kit::{App, Entity};
use nimbo_core::{AccountId, FileId, View};

use crate::accounts::{Account, AccountCommand, AccountsModel};
use crate::state::{FolderNode, Screen, ShellState, Storage, Workspace};

const DEMO_VARIABLE: &str = "NIMBO_DEMO";
const TIB: u64 = 1 << 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Welcome,
    Waiting,
    Missing,
    Ready,
}

impl Mode {
    fn from_env() -> Self {
        match env::var(DEMO_VARIABLE).as_deref() {
            Ok("welcome") => Self::Welcome,
            Ok("waiting") => Self::Waiting,
            Ok("missing") => Self::Missing,
            _ => Self::Ready,
        }
    }
}

/// Seeds the models for the selected demo mode and emulates account commands.
pub fn install(shell: &Entity<ShellState>, accounts: &Entity<AccountsModel>, cx: &mut App) {
    let mode = Mode::from_env();
    let (screen, signed_in) = match mode {
        Mode::Welcome => (Screen::Welcome, Vec::new()),
        Mode::Waiting => (Screen::WaitingForBrowser, Vec::new()),
        Mode::Missing => (Screen::MissingCredentials, Vec::new()),
        Mode::Ready => (Screen::Ready, vec![primary_account()]),
    };
    let first = signed_in.first().map(|account| account.id.clone());
    accounts.update(cx, |accounts, cx| {
        accounts.set(signed_in, first.clone(), cx)
    });
    shell.update(cx, |shell, cx| {
        if let Some(id) = &first {
            shell.load_workspace(workspace(id), cx);
        }
        shell.set_screen(screen, cx);
    });

    let (shell, model) = (shell.clone(), accounts.clone());
    cx.subscribe(&model.clone(), move |_, command: &AccountCommand, cx| {
        emulate(command, &shell, &model, cx);
    })
    .detach();
}

fn emulate(
    command: &AccountCommand,
    shell: &Entity<ShellState>,
    model: &Entity<AccountsModel>,
    cx: &mut App,
) {
    let mut list = model.read(cx).accounts().to_vec();
    match command {
        AccountCommand::Add if list.is_empty() => {
            shell.update(cx, |shell, cx| {
                shell.set_screen(Screen::WaitingForBrowser, cx)
            });
        }
        AccountCommand::Add => {
            let account = secondary_account();
            let id = account.id.clone();
            if !list.iter().any(|existing| existing.id == id) {
                list.push(account);
            }
            activate(list, Some(id), shell, model, cx);
        }
        AccountCommand::CancelSignIn => {
            let screen = if list.is_empty() {
                Screen::Welcome
            } else {
                Screen::Ready
            };
            shell.update(cx, |shell, cx| shell.set_screen(screen, cx));
        }
        AccountCommand::Switch(id) => activate(list, Some(id.clone()), shell, model, cx),
        AccountCommand::SignOut(id) => {
            list.retain(|account| &account.id != id);
            activate(list, None, shell, model, cx);
        }
    }
}

fn activate(
    list: Vec<Account>,
    active: Option<AccountId>,
    shell: &Entity<ShellState>,
    model: &Entity<AccountsModel>,
    cx: &mut App,
) {
    model.update(cx, |model, cx| model.set(list, active, cx));
    let active = model.read(cx).active_id().cloned();
    shell.update(cx, |shell, cx| match active {
        Some(id) => {
            shell.load_workspace(workspace(&id), cx);
            shell.set_screen(Screen::Ready, cx);
        }
        None => shell.set_screen(Screen::Welcome, cx),
    });
}

fn primary_account() -> Account {
    Account {
        id: AccountId::new("demo-primary"),
        name: "Jhon D.".to_owned(),
        email: "jhon@gmail.com".to_owned(),
        avatar_url: None,
    }
}

fn secondary_account() -> Account {
    Account {
        id: AccountId::new("demo-secondary"),
        name: "Ana Torres".to_owned(),
        email: "ana.torres@example.com".to_owned(),
        avatar_url: None,
    }
}

fn folder(id: &str, name: &str, parent: Option<&str>) -> FolderNode {
    FolderNode {
        id: FileId::new(id),
        name: name.to_owned(),
        parent: parent.map(FileId::new),
    }
}

fn workspace(account: &AccountId) -> Workspace {
    if account.as_str() == "demo-secondary" {
        return Workspace {
            folders: vec![
                folder("docs", "Documentos", None),
                folder("photos", "Fotos", None),
                folder("trips", "Viajes", Some("photos")),
            ],
            storage: Some(Storage {
                used: TIB / 10,
                total: TIB / 4,
            }),
            view: View::Folder(FileId::new("trips")),
            item_count: 0,
            pending_transfers: 0,
        };
    }
    Workspace {
        folders: vec![
            folder("assets", "Assets", None),
            folder("builds", "Builds", None),
            folder("projects", "Proyectos", None),
            folder("games", "Juegos", Some("projects")),
            folder("portfolio", "Portafolio", Some("projects")),
            folder("backups", "Respaldos VPS", None),
        ],
        storage: Some(Storage {
            used: TIB * 124 / 100,
            total: TIB * 2,
        }),
        view: View::Folder(FileId::new("games")),
        item_count: 0,
        pending_transfers: 3,
    }
}
