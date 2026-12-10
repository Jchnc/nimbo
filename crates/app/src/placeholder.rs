//! Placeholder Drive content shown until the Drive API is wired in.

use nimbo_core::{FileId, View};

use crate::state::{FolderNode, Storage, Workspace};

const TIB: u64 = 1 << 40;

fn folder(id: &str, name: &str, parent: Option<&str>) -> FolderNode {
    FolderNode {
        id: FileId::new(id),
        name: name.to_owned(),
        parent: parent.map(FileId::new),
    }
}

/// A fixed folder tree and quota standing in for the active account's Drive.
pub fn workspace() -> Workspace {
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
        pending_transfers: 0,
    }
}
