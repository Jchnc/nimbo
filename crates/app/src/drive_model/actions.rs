//! Actions on Drive content: create, rename, move, trash, restore, delete,
//! star, share, copy the link, open in the browser and download.
//!
//! # API for the dialogs
//!
//! Every method is on [`DriveModel`](super::DriveModel) and takes ids, so a
//! dialog needs only its `Entity<DriveModel>`:
//!
//! ```ignore
//! drive.update(cx, |drive, cx| drive.rename(id, name, cx));
//! ```
//!
//! | Method | Does |
//! |---|---|
//! | `create_folder(name)` | A folder in the open folder (My Drive in special views). |
//! | `rename(id, name)` | Ignores a blank or unchanged name. |
//! | `move_to(ids, target)` | Skips the target itself, its ancestors and entries already inside it. |
//! | `trash(ids)` / `restore(ids)` | Moves to and from the trash. |
//! | `delete_forever(ids)` | `files.delete`; the caller confirms first. |
//! | `empty_trash()` | `files.emptyTrash`; the caller confirms first. |
//! | `set_starred(ids, starred)` | Stars or unstars. |
//! | `share_anyone(id, role)` | "Anyone with the link" as `role`. |
//! | `share_with(id, email, role)` | Invites a person. |
//! | `copy_link(id)` | Copies `webViewLink` and shows a notice. |
//! | `open_in_browser(id)` | Opens `webViewLink`. |
//! | `download(ids)` | Queues downloads into the configured folder, or asks for one. |
//! | `run(command)` | Runs a [`Command`] on the current selection (bar, menu, keys). |
//!
//! Dialogs close themselves; the methods never touch the open dialog. Results
//! show as a notice ([`Toast`]) on the model, so a dialog does not wait for
//! the API: the change is on screen at once and is undone if Drive refuses it.
//!
//! # How a change is applied
//!
//! 1. The cache is edited on the services runtime and the previous rows are
//!    kept ([`Step`]).
//! 2. The listing reloads, so the change shows immediately.
//! 3. The request goes to Drive through the retrying client.
//! 4. Rows Drive confirmed are replaced by what it returned; rows it refused
//!    are restored from step 1 ([`rows_to_restore`]). The listing reloads
//!    again and a failure shows a notice with the reason.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::stream;
use gpui_kit::{AppContext as _, ClipboardItem, Context, PathPromptOptions};
use jiff::Timestamp;
use nimbo_cache::{CacheDb, ListOptions};
use nimbo_core::{FOLDER_MIME, FileEntry, FileId, FileKind, View};
use nimbo_drive_api::model::DriveFile;
use nimbo_drive_api::{DriveClient, DriveError, FileUpdate, NewPermission, Role};

use super::{DriveModel, LoadError};
use crate::commands::Command;
use crate::services::Services;
use crate::state::{Dialog, Popover};
use crate::theme::EnvExt;

/// Drive's alias for the My Drive root, for the parent of a new folder.
const ROOT_ALIAS: &str = "root";
/// Requests of one batch in flight at once.
const CONCURRENT_REQUESTS: usize = 4;
/// Id prefix of rows that exist only until Drive answers.
const PENDING_PREFIX: &str = "pending-";

/// How a notice reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
}

/// A short notice about an action; it dismisses itself after
/// `ui.toast_duration_ms`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
}

/// One entry touched by an optimistic edit and the row it had before.
/// `previous` is `None` when the entry is not cached (shared drives).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Step {
    pub id: FileId,
    pub previous: Option<FileEntry>,
}

/// The rows to put back after the entries in `failed` were refused.
pub(super) fn rows_to_restore(steps: &[Step], failed: &HashSet<FileId>) -> Vec<FileEntry> {
    steps
        .iter()
        .filter(|step| failed.contains(&step.id))
        .filter_map(|step| step.previous.clone())
        .collect()
}

/// The ids of `ids` that may move under `target`: not the target itself, nor
/// one of its ancestors (`blocked`).
pub(super) fn movable(ids: Vec<FileId>, target: &FileId, blocked: &[FileId]) -> Vec<FileId> {
    ids.into_iter()
        .filter(|id| id != target && !blocked.contains(id))
        .collect()
}

/// Renames `entry` the way the cache does, so the row sorts and is tagged by
/// its new extension.
pub(super) fn apply_rename(entry: &mut FileEntry, name: &str) {
    name.clone_into(&mut entry.name);
    let mime = entry
        .shortcut_target_mime
        .as_deref()
        .unwrap_or(&entry.mime_type);
    entry.kind = FileKind::classify(name, mime);
}

/// What Drive is asked for an entry, given its row before the edit.
type UpdateFor = Box<dyn Fn(Option<&FileEntry>) -> FileUpdate + Send + Sync>;

/// An edit to entries: how it looks in the cache and what is asked of Drive.
struct Change {
    edit: Box<dyn Fn(&mut FileEntry) + Send + Sync>,
    update: UpdateFor,
    /// The folder entries move into, for a move.
    target: Option<FileId>,
}

type Outcome = (FileId, Result<DriveFile, DriveError>);

/// Edits the cache for `change`, keeping what was there.
fn stage(db: &CacheDb, ids: Vec<FileId>, change: &Change) -> nimbo_cache::Result<Vec<Step>> {
    let ids = match &change.target {
        Some(target) => {
            let mut blocked: Vec<FileId> =
                db.ancestors(target)?.into_iter().map(|f| f.id).collect();
            blocked.push(target.clone());
            let mut keep = Vec::new();
            for id in movable(ids, target, &blocked) {
                let inside = db
                    .get(&id)?
                    .is_some_and(|row| row.parent_id.as_ref() == Some(target));
                if !inside {
                    keep.push(id);
                }
            }
            keep
        }
        None => ids,
    };
    let mut steps = Vec::with_capacity(ids.len());
    for id in ids {
        let previous = db.update_file(&id, |entry| (change.edit)(entry))?;
        steps.push(Step { id, previous });
    }
    Ok(steps)
}

/// Asks Drive to apply `change` to `id`. `cached` is the row before the edit.
async fn request_update(
    client: DriveClient,
    change: Arc<Change>,
    id: FileId,
    cached: Option<FileEntry>,
) -> Outcome {
    let previous = match cached {
        Some(row) => Some(row),
        // A move needs the old parent, which only Drive knows for entries
        // that are not cached.
        None if change.target.is_some() => client.file_get(&id).await.ok().map(FileEntry::from),
        None => None,
    };
    let update = (change.update)(previous.as_ref());
    let result = client.file_update(&id, &update).await;
    (id, result)
}

/// Asks Drive for every step, then makes the cache match the answers.
/// Returns why requests failed.
async fn push(
    client: DriveClient,
    db: CacheDb,
    change: Arc<Change>,
    steps: Vec<Step>,
) -> Vec<LoadError> {
    let mut requests = Vec::with_capacity(steps.len());
    for step in &steps {
        requests.push(request_update(
            client.clone(),
            change.clone(),
            step.id.clone(),
            step.previous.clone(),
        ));
    }
    let outcomes: Vec<Outcome> = stream::iter(requests)
        .buffer_unordered(CONCURRENT_REQUESTS)
        .collect()
        .await;

    let mut failed = HashSet::new();
    let mut reasons = Vec::new();
    let mut confirmed = Vec::new();
    for (id, result) in outcomes {
        match result {
            Ok(file) => confirmed.push(FileEntry::from(file)),
            Err(error) => {
                tracing::warn!(%error, %id, "Drive refused the change");
                reasons.push(LoadError::from(&error));
                failed.insert(id);
            }
        }
    }
    let restore = rows_to_restore(&steps, &failed);
    let saved = db
        .call(move |db| {
            db.upsert_files(&restore)?;
            db.upsert_files(&confirmed)
        })
        .await;
    if let Err(error) = saved {
        tracing::warn!(%error, "could not store the result of the change");
    }
    reasons
}

/// What a removal deletes.
enum Removal {
    Files(Vec<FileId>),
    Trash,
}

impl DriveModel {
    // --- Notices -----------------------------------------------------------

    /// The notice on screen, if any.
    pub fn toast(&self) -> Option<&Toast> {
        self.toast.as_ref()
    }

    /// Shows `text` for the configured time, replacing the current notice.
    pub fn show_toast(&mut self, kind: ToastKind, text: String, cx: &mut Context<Self>) {
        self.toast = Some(Toast { kind, text });
        let duration = Duration::from_millis(cx.env().config.ui.toast_duration_ms);
        self.toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |this, cx| this.dismiss_toast(cx)).ok();
        }));
        cx.notify();
    }

    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toast_timer = None;
        if self.toast.take().is_some() {
            cx.notify();
        }
    }

    fn notice(&mut self, key: &str, cx: &mut Context<Self>) {
        let text = cx.env().t(key);
        self.show_toast(ToastKind::Info, text, cx);
    }

    fn failed(&mut self, reason: &LoadError, cx: &mut Context<Self>) {
        let env = cx.env();
        let reason = match reason {
            LoadError::Network => env.t("error.network"),
            LoadError::Other(reason) => reason.clone(),
        };
        let text = env.t_with("toast.action_failed", &[("reason", &reason)]);
        self.show_toast(ToastKind::Error, text, cx);
        // The cache may have drifted from Drive; let the next sync settle it.
        self.sync_now();
    }

    // --- Commands on the selection -----------------------------------------

    /// Runs `command` on the selected entries. Commands that do not apply to
    /// the selection or the view do nothing.
    pub fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        let selected: Vec<FileEntry> = self.selected().into_iter().cloned().collect();
        let Some(first) = selected.first() else {
            return;
        };
        let ids: Vec<FileId> = selected.iter().map(|e| e.id.clone()).collect();
        let single = selected.len() == 1;
        let in_trash = *self.view() == View::Trash;
        match command {
            Command::Open if single => self.open(first, cx),
            Command::OpenInBrowser if single => self.open_in_browser(first.id.clone(), cx),
            Command::CopyLink if single => self.copy_link(first.id.clone(), cx),
            Command::Download => self.download(ids, cx),
            Command::Move => self.show_dialog(Dialog::Move { ids }, cx),
            Command::Share if single => self.show_dialog(
                Dialog::Share {
                    id: first.id.clone(),
                    name: first.name.clone(),
                },
                cx,
            ),
            Command::Rename if single && !in_trash => self.show_dialog(
                Dialog::Rename {
                    id: first.id.clone(),
                    name: first.name.clone(),
                },
                cx,
            ),
            Command::RenameInline if single && !in_trash => self.begin_rename(cx),
            Command::Trash if !in_trash => self.trash(ids, cx),
            Command::Restore if in_trash => self.restore(ids, cx),
            Command::DeleteForever if in_trash => {
                let name = first.name.clone();
                self.show_dialog(Dialog::ConfirmDelete { ids, name }, cx);
            }
            Command::Star => self.set_starred(ids, true, cx),
            Command::Unstar => self.set_starred(ids, false, cx),
            _ => {}
        }
    }

    fn show_dialog(&self, dialog: Dialog, cx: &mut Context<Self>) {
        self.shell
            .update(cx, |shell, cx| shell.show_dialog(dialog, cx));
    }

    /// Asks to empty the whole trash (the header button).
    pub fn request_empty_trash(&self, cx: &mut Context<Self>) {
        self.show_dialog(Dialog::ConfirmEmptyTrash, cx);
    }

    /// Asks for the name of a new folder (Ctrl+Shift+N, the sidebar button).
    pub fn request_new_folder(&self, cx: &mut Context<Self>) {
        self.show_dialog(Dialog::NewFolder, cx);
    }

    // --- Inline rename -----------------------------------------------------

    /// The entry whose name is being edited in its row.
    pub fn renaming(&self) -> Option<&FileId> {
        self.renaming.as_ref()
    }

    /// F2: edits the name of the single selected entry in place.
    fn begin_rename(&mut self, cx: &mut Context<Self>) {
        let id = match self.selected().as_slice() {
            [entry] => entry.id.clone(),
            _ => return,
        };
        self.renaming = Some(id);
        cx.notify();
    }

    /// Esc: stops editing without renaming. Returns whether one was active.
    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.renaming.take().is_some();
        if was {
            cx.notify();
        }
        was
    }

    /// Enter or losing focus: renames to `name` and stops editing. A no-op
    /// when no edit is active, so a blur that follows Esc changes nothing.
    pub fn finish_rename(&mut self, name: String, cx: &mut Context<Self>) {
        if let Some(id) = self.renaming.take() {
            cx.notify();
            self.rename(id, name, cx);
        }
    }

    // --- Mutations ---------------------------------------------------------

    pub fn create_folder(&mut self, name: String, cx: &mut Context<Self>) {
        let name = name.trim().to_owned();
        let Some(account) = self.account.clone() else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let parent = match self.view() {
            View::Folder(id) => id.clone(),
            _ => FileId::new(ROOT_ALIAS),
        };
        // The row shown until Drive names the folder.
        self.sequence += 1;
        let placeholder_id = FileId::new(format!("{PENDING_PREFIX}{}", self.sequence));
        let cache_parent = match self.view() {
            View::Folder(id) => Some(id.clone()),
            _ => self.snapshot.root_id.clone(),
        }
        .filter(|_| !self.is_remote_view());
        let placeholder = cache_parent.map(|cache_parent| {
            let mut folder = FileEntry::new(placeholder_id.clone(), name.clone(), FOLDER_MIME);
            folder.parent_id = Some(cache_parent);
            folder.modified_time = Timestamp::now();
            folder.owned_by_me = true;
            folder
        });

        let session = self.session;
        let staged = {
            let (db, placeholder) = (account.db().clone(), placeholder);
            cx.global::<Services>().spawn(async move {
                if let Some(folder) = placeholder {
                    db.call(move |db| db.upsert_files(&[folder])).await?;
                }
                Ok::<_, nimbo_cache::CacheError>(())
            })
        };
        cx.spawn(async move |this, cx| {
            let Ok(staged) = staged.await else { return };
            let created = this.update(cx, |this, cx| {
                if session != this.session {
                    return None;
                }
                if let Err(error) = staged {
                    tracing::warn!(%error, "could not stage the new folder");
                }
                this.reload(cx);
                let client = account.client().clone();
                let db = account.db().clone();
                let placeholder_id = placeholder_id.clone();
                Some(cx.global::<Services>().spawn(async move {
                    let result = client.folder_create(&name, &parent).await;
                    let stored = {
                        let result = result.as_ref().map(|f| FileEntry::from(f.clone())).ok();
                        db.call(move |db| {
                            db.delete_file(&placeholder_id)?;
                            match result {
                                Some(folder) => db.upsert_files(&[folder]),
                                None => Ok(()),
                            }
                        })
                        .await
                    };
                    if let Err(error) = stored {
                        tracing::warn!(%error, "could not store the new folder");
                    }
                    result.map(|_| ()).map_err(|error| LoadError::from(&error))
                }))
            });
            let Ok(Some(created)) = created else { return };
            let Ok(result) = created.await else { return };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                this.reload(cx);
                if let Err(reason) = result {
                    this.failed(&reason, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn rename(&mut self, id: FileId, name: String, cx: &mut Context<Self>) {
        let name = name.trim().to_owned();
        let unchanged = self
            .snapshot
            .entries
            .iter()
            .any(|entry| entry.id == id && entry.name == name);
        if name.is_empty() || unchanged {
            return;
        }
        let requested = name.clone();
        self.update_files(
            vec![id],
            Change {
                edit: Box::new(move |entry| apply_rename(entry, &name)),
                update: Box::new(move |_| FileUpdate {
                    name: Some(requested.clone()),
                    ..FileUpdate::default()
                }),
                target: None,
            },
            cx,
        );
    }

    pub fn move_to(&mut self, ids: Vec<FileId>, target: FileId, cx: &mut Context<Self>) {
        let parent = target.clone();
        let destination = target.clone();
        self.update_files(
            ids,
            Change {
                edit: Box::new(move |entry| entry.parent_id = Some(parent.clone())),
                update: Box::new(move |previous| FileUpdate {
                    add_parents: vec![destination.clone()],
                    remove_parents: previous
                        .and_then(|entry| entry.parent_id.clone())
                        .into_iter()
                        .collect(),
                    ..FileUpdate::default()
                }),
                target: Some(target),
            },
            cx,
        );
    }

    pub fn trash(&mut self, ids: Vec<FileId>, cx: &mut Context<Self>) {
        self.set_trashed(ids, true, cx);
    }

    pub fn restore(&mut self, ids: Vec<FileId>, cx: &mut Context<Self>) {
        self.set_trashed(ids, false, cx);
    }

    fn set_trashed(&mut self, ids: Vec<FileId>, trashed: bool, cx: &mut Context<Self>) {
        self.update_files(
            ids,
            Change {
                edit: Box::new(move |entry| entry.trashed = trashed),
                update: Box::new(move |_| FileUpdate {
                    trashed: Some(trashed),
                    ..FileUpdate::default()
                }),
                target: None,
            },
            cx,
        );
    }

    pub fn set_starred(&mut self, ids: Vec<FileId>, starred: bool, cx: &mut Context<Self>) {
        self.update_files(
            ids,
            Change {
                edit: Box::new(move |entry| entry.starred = starred),
                update: Box::new(move |_| FileUpdate {
                    starred: Some(starred),
                    ..FileUpdate::default()
                }),
                target: None,
            },
            cx,
        );
    }

    pub fn delete_forever(&mut self, ids: Vec<FileId>, cx: &mut Context<Self>) {
        self.remove(Removal::Files(ids), cx);
    }

    pub fn empty_trash(&mut self, cx: &mut Context<Self>) {
        self.remove(Removal::Trash, cx);
    }

    /// The shared path of every edit that Drive answers with the new file.
    fn update_files(&mut self, ids: Vec<FileId>, change: Change, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            return;
        };
        if ids.is_empty() {
            return;
        }
        let session = self.session;
        let change = Arc::new(change);
        let staged = {
            let (db, change) = (account.db().clone(), change.clone());
            cx.global::<Services>()
                .spawn(async move { db.call(move |db| stage(db, ids, &change)).await })
        };
        cx.spawn(async move |this, cx| {
            let Ok(staged) = staged.await else { return };
            let steps = match staged {
                Ok(steps) => steps,
                Err(error) => {
                    tracing::warn!(%error, "could not edit the cache");
                    return;
                }
            };
            if steps.is_empty() {
                return;
            }
            let pushed = this.update(cx, |this, cx| {
                if session != this.session {
                    return None;
                }
                this.reload(cx);
                let (client, db) = (account.client().clone(), account.db().clone());
                Some(
                    cx.global::<Services>()
                        .spawn(push(client, db, change, steps)),
                )
            });
            let Ok(Some(pushed)) = pushed else { return };
            let Ok(reasons) = pushed.await else { return };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                this.reload(cx);
                if let Some(reason) = reasons.first() {
                    this.failed(reason, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Deletes entries for good: out of the cache first, back if Drive refuses.
    fn remove(&mut self, removal: Removal, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            return;
        };
        let emptying = matches!(removal, Removal::Trash);
        let session = self.session;
        let staged = {
            let db = account.db().clone();
            cx.global::<Services>().spawn(async move {
                db.call(move |db| {
                    let ids = match removal {
                        Removal::Files(ids) => ids,
                        Removal::Trash => db
                            .list(&View::Trash, &ListOptions::default())?
                            .into_iter()
                            .map(|entry| entry.id)
                            .collect(),
                    };
                    let mut steps = Vec::with_capacity(ids.len());
                    for id in ids {
                        // An edit that changes nothing, to read the raw row.
                        let previous = db.update_file(&id, |_| {})?;
                        db.delete_file(&id)?;
                        steps.push(Step { id, previous });
                    }
                    Ok(steps)
                })
                .await
            })
        };
        cx.spawn(async move |this, cx| {
            let Ok(staged) = staged.await else { return };
            let steps = match staged {
                Ok(steps) => steps,
                Err(error) => {
                    tracing::warn!(%error, "could not edit the cache");
                    return;
                }
            };
            let sent = this.update(cx, |this, cx| {
                if session != this.session {
                    return None;
                }
                this.reload(cx);
                let (client, db) = (account.client().clone(), account.db().clone());
                Some(cx.global::<Services>().spawn(async move {
                    let failures = if emptying {
                        match client.empty_trash().await {
                            Ok(()) => Vec::new(),
                            Err(error) => {
                                tracing::warn!(%error, "could not empty the trash");
                                vec![(None, LoadError::from(&error))]
                            }
                        }
                    } else {
                        delete_each(&client, &steps).await
                    };
                    let failed: HashSet<FileId> = if emptying && !failures.is_empty() {
                        steps.iter().map(|step| step.id.clone()).collect()
                    } else {
                        failures.iter().filter_map(|(id, _)| id.clone()).collect()
                    };
                    let restore = rows_to_restore(&steps, &failed);
                    if let Err(error) = db.call(move |db| db.upsert_files(&restore)).await {
                        tracing::warn!(%error, "could not restore the rows");
                    }
                    failures.into_iter().map(|(_, reason)| reason).collect()
                }))
            });
            let Ok(Some(sent)) = sent else { return };
            let Ok(reasons): Result<Vec<LoadError>, _> = sent.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                this.reload(cx);
                match reasons.first() {
                    Some(reason) => this.failed(reason, cx),
                    None if emptying => this.notice("toast.trash_emptied", cx),
                    None => {}
                }
            })
            .ok();
        })
        .detach();
    }

    // --- Sharing -----------------------------------------------------------

    /// Anyone with the link can open the entry as `role`.
    pub fn share_anyone(&mut self, id: FileId, role: Role, cx: &mut Context<Self>) {
        self.share(id, NewPermission::anyone(role), "toast.shared_link", cx);
    }

    /// Invites the person at `email` to the entry as `role`.
    pub fn share_with(&mut self, id: FileId, email: String, role: Role, cx: &mut Context<Self>) {
        let email = email.trim().to_owned();
        if email.is_empty() {
            return;
        }
        self.share(
            id,
            NewPermission::user(email, role),
            "toast.shared_person",
            cx,
        );
    }

    /// Sharing changes what Drive knows, not what the list shows, so the
    /// only cache edit is the "shared" flag once Drive agrees.
    fn share(
        &mut self,
        id: FileId,
        permission: NewPermission,
        success_key: &'static str,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = self.account.clone() else {
            return;
        };
        let session = self.session;
        let sent = {
            let (client, db) = (account.client().clone(), account.db().clone());
            cx.global::<Services>().spawn(async move {
                client
                    .permission_create(&id, &permission)
                    .await
                    .map_err(|error| LoadError::from(&error))?;
                let marked = db
                    .call(move |db| db.update_file(&id, |entry| entry.shared = true).map(drop))
                    .await;
                if let Err(error) = marked {
                    tracing::warn!(%error, "could not mark the entry as shared");
                }
                Ok(())
            })
        };
        cx.spawn(async move |this, cx| {
            let Ok(result) = sent.await else { return };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                match result {
                    Ok(()) => {
                        this.reload(cx);
                        this.notice(success_key, cx);
                    }
                    Err(reason) => this.failed(&reason, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    // --- Links and the browser ---------------------------------------------

    /// Copies the link of the entry to the clipboard.
    pub fn copy_link(&mut self, id: FileId, cx: &mut Context<Self>) {
        self.with_link(id, cx, |this, url, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(url));
            this.notice("dialog.share.link_copied", cx);
        });
    }

    /// Opens the entry in the browser.
    pub fn open_in_browser(&mut self, id: FileId, cx: &mut Context<Self>) {
        self.with_link(id, cx, |_, url, cx| {
            // Launching the browser is process I/O, so it leaves the UI thread.
            cx.background_spawn(async move {
                if let Err(error) = nimbo_platform::open_url(&url) {
                    tracing::warn!(%error, "could not open the browser");
                }
            })
            .detach();
        });
    }

    /// Calls `then` with the web link of `id`: the listing knows it, and
    /// Drive is asked when the entry is not on screen.
    fn with_link(
        &mut self,
        id: FileId,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, String, &mut Context<Self>) + 'static,
    ) {
        let known = self
            .snapshot
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| entry.web_view_link.clone());
        if let Some(url) = known {
            then(self, url, cx);
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        let session = self.session;
        let fetched = {
            let client = account.client().clone();
            cx.global::<Services>().spawn(async move {
                client
                    .file_get(&id)
                    .await
                    .map(|file| FileEntry::from(file).web_view_link)
                    .map_err(|error| LoadError::from(&error))
            })
        };
        cx.spawn(async move |this, cx| {
            let Ok(result) = fetched.await else { return };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                match result {
                    Ok(Some(url)) => then(this, url, cx),
                    Ok(None) => {}
                    Err(reason) => this.failed(&reason, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    // --- Downloads ---------------------------------------------------------

    /// Queues downloads of the files among `ids` into the configured folder,
    /// or into one the user picks when none is configured. Folders are skipped.
    pub fn download(&mut self, ids: Vec<FileId>, cx: &mut Context<Self>) {
        let (folders, files): (Vec<FileEntry>, Vec<FileEntry>) = self
            .snapshot
            .entries
            .iter()
            .filter(|entry| ids.contains(&entry.id))
            .cloned()
            .partition(FileEntry::is_folder);
        if !folders.is_empty() {
            self.notice("toast.folders_not_downloaded", cx);
        }
        if files.is_empty() {
            return;
        }
        match cx.env().config.transfers.download_dir() {
            Some(dir) => {
                let dir = dir.to_path_buf();
                self.enqueue_downloads(files, dir, cx);
            }
            None => self.choose_download_dir(files, cx),
        }
    }

    fn choose_download_dir(&mut self, files: Vec<FileEntry>, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match chosen.await {
            Ok(Ok(Some(paths))) => {
                if let Some(dir) = paths.into_iter().next() {
                    this.update(cx, |this, cx| this.enqueue_downloads(files, dir, cx))
                        .ok();
                }
            }
            Ok(Ok(None)) | Err(_) => {}
            Ok(Err(error)) => tracing::warn!(%error, "the folder dialog failed"),
        })
        .detach();
    }

    fn enqueue_downloads(&mut self, files: Vec<FileEntry>, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            return;
        };
        let session = self.session;
        let queued = cx.global::<Services>().spawn(async move {
            account
                .transfers()
                .enqueue_downloads(&files, &dir)
                .await
                .map(drop)
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = queued.await else { return };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                match result {
                    Ok(()) => this.shell.update(cx, |shell, cx| {
                        if shell.popover() != Some(Popover::Transfers) {
                            shell.toggle_popover(Popover::Transfers, cx);
                        }
                    }),
                    Err(error) => this.failed(&LoadError::Other(error.to_string()), cx),
                }
            })
            .ok();
        })
        .detach();
    }
}

async fn request_delete(client: DriveClient, id: FileId) -> (FileId, Result<(), DriveError>) {
    let result = client.file_delete(&id).await;
    (id, result)
}

/// Deletes each step's file; returns the ones Drive refused. A file that is
/// already gone counts as deleted.
async fn delete_each(client: &DriveClient, steps: &[Step]) -> Vec<(Option<FileId>, LoadError)> {
    let mut requests = Vec::with_capacity(steps.len());
    for step in steps {
        requests.push(request_delete(client.clone(), step.id.clone()));
    }
    stream::iter(requests)
        .buffer_unordered(CONCURRENT_REQUESTS)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .filter_map(|(id, result)| match result {
            Err(DriveError::NotFound { .. }) | Ok(()) => None,
            Err(error) => {
                tracing::warn!(%error, %id, "could not delete the file");
                Some((Some(id), LoadError::from(&error)))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: &str, name: &str) -> FileEntry {
        FileEntry::new(id, name, "text/plain")
    }

    fn step(id: &str, previous: Option<FileEntry>) -> Step {
        Step {
            id: FileId::new(id),
            previous,
        }
    }

    #[test]
    fn only_refused_entries_are_restored() {
        let steps = [
            step("a", Some(file("a", "old-a.txt"))),
            step("b", Some(file("b", "old-b.txt"))),
            step("c", Some(file("c", "old-c.txt"))),
        ];
        let failed: HashSet<FileId> = [FileId::new("b")].into();
        let rows = rows_to_restore(&steps, &failed);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "old-b.txt");
    }

    #[test]
    fn uncached_entries_have_nothing_to_restore() {
        let steps = [step("a", None)];
        let failed: HashSet<FileId> = [FileId::new("a")].into();
        assert!(rows_to_restore(&steps, &failed).is_empty());
        assert!(rows_to_restore(&steps, &HashSet::new()).is_empty());
    }

    #[test]
    fn a_folder_cannot_move_into_itself_or_below_itself() {
        let ids = vec![FileId::new("a"), FileId::new("b"), FileId::new("c")];
        let target = FileId::new("c");
        let blocked = [FileId::new("a"), FileId::new("c")];
        assert_eq!(movable(ids, &target, &blocked), [FileId::new("b")]);
    }

    #[test]
    fn renaming_reclassifies_by_the_new_extension() {
        let mut entry = FileEntry::new("1", "notes", "application/octet-stream");
        assert_eq!(entry.kind, FileKind::Other);
        apply_rename(&mut entry, "notes.mp4");
        assert_eq!(entry.name, "notes.mp4");
        assert_eq!(entry.kind, FileKind::Video);
    }

    #[test]
    fn staging_edits_the_cache_and_keeps_the_previous_row() {
        let dir = tempfile::tempdir().unwrap();
        let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
        db.upsert_files(&[file("a", "a.txt"), file("b", "b.txt")])
            .unwrap();
        let change = Change {
            edit: Box::new(|entry| entry.starred = true),
            update: Box::new(|_| FileUpdate::default()),
            target: None,
        };
        let steps = stage(&db, vec![FileId::new("a"), FileId::new("gone")], &change).unwrap();
        assert_eq!(steps.len(), 2);
        assert!(!steps[0].previous.as_ref().unwrap().starred);
        assert!(steps[1].previous.is_none());
        assert!(db.get(&FileId::new("a")).unwrap().unwrap().starred);

        // Reverting puts the old row back.
        let failed: HashSet<FileId> = [FileId::new("a")].into();
        db.upsert_files(&rows_to_restore(&steps, &failed)).unwrap();
        assert!(!db.get(&FileId::new("a")).unwrap().unwrap().starred);
    }

    #[test]
    fn staging_a_move_skips_entries_already_inside_and_cycles() {
        let dir = tempfile::tempdir().unwrap();
        let db = CacheDb::open(&dir.path().join("cache.db")).unwrap();
        let folder = |id: &str, parent: Option<&str>| {
            let mut f = FileEntry::new(id, id, FOLDER_MIME);
            f.parent_id = parent.map(FileId::new);
            f
        };
        db.upsert_files(&[
            folder("outer", None),
            folder("inner", Some("outer")),
            folder("other", None),
            folder("child", Some("other")),
        ])
        .unwrap();
        let target = FileId::new("inner");
        let parent = target.clone();
        let change = Change {
            edit: Box::new(move |entry| entry.parent_id = Some(parent.clone())),
            update: Box::new(|_| FileUpdate::default()),
            target: Some(target),
        };
        let ids = ["outer", "inner", "other"].map(FileId::new).to_vec();
        let steps = stage(&db, ids, &change).unwrap();
        let moved: Vec<&str> = steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(moved, ["other"]);
        let child = db.get(&FileId::new("other")).unwrap().unwrap();
        assert_eq!(child.parent_id, Some(FileId::new("inner")));
    }
}
