//! Going where the user typed: a path or a Drive link in the path bar.
//!
//! Paths are followed in the cache. Links to something the cache has not
//! seen yet are looked up in Drive, and what they lead through is cached so
//! the destination can be listed like any other folder.

use std::sync::Arc;

use gpui_kit::{Context, Task};
use nimbo_core::{DriveLink, FileEntry, FileId};
use nimbo_drive_api::DriveError;

use super::{DriveEvent, DriveModel};
use crate::account_services::AccountServices;
use crate::navigation::open_target;
use crate::path_bar::{self, Destination, LocateError, PathLabels, Suggestion};
use crate::services::Services;
use crate::theme::EnvExt;

impl DriveModel {
    /// Works out where `text` leads without moving yet. The text is a Drive
    /// link when it looks like one, a path otherwise.
    pub fn locate(
        &self,
        text: String,
        labels: PathLabels,
        cx: &mut Context<Self>,
    ) -> Task<Result<Destination, LocateError>> {
        let Some(account) = self.account.clone() else {
            return Task::ready(Err(LocateError::Failed("no account is open".into())));
        };
        let depth = cx.env().config.navigation.link_fetch_depth as usize;
        let running = cx.global::<Services>().spawn(async move {
            match DriveLink::parse(&text) {
                Some(link) => locate_link(&account, link, depth).await,
                None => account
                    .db()
                    .call(move |db| Ok(path_bar::resolve_path(db, &labels, &text)))
                    .await
                    .map_err(LocateError::from)
                    .and_then(|found| found),
            }
        });
        cx.spawn(async move |_, _| {
            running
                .await
                .unwrap_or_else(|_| Err(LocateError::Failed("the lookup was interrupted".into())))
        })
    }

    /// The folders that can follow the path typed so far.
    pub fn suggest_folders(
        &self,
        text: String,
        labels: PathLabels,
        cx: &mut Context<Self>,
    ) -> Task<Vec<Suggestion>> {
        let Some(account) = self.account.clone() else {
            return Task::ready(Vec::new());
        };
        let limit = cx.env().config.navigation.path_suggestions as usize;
        let running = cx.global::<Services>().spawn(async move {
            account
                .db()
                .call(move |db| Ok(path_bar::suggest(db, &labels, &text, limit)))
                .await
        });
        cx.spawn(async move |_, _| match running.await {
            Ok(Ok(Ok(suggestions))) => suggestions,
            _ => Vec::new(),
        })
    }

    /// Opens `destination`, with its entry selected and scrolled into view
    /// once the listing arrives.
    pub fn go_to(&mut self, destination: Destination, cx: &mut Context<Self>) {
        self.navigate(destination.view, cx);
        self.reveal = destination.select;
    }

    /// Selects the entry a link pointed at as soon as it is listed.
    pub(super) fn apply_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.reveal.clone() else {
            return;
        };
        let position = self
            .snapshot
            .entries
            .iter()
            .position(|entry| entry.id == id);
        match position {
            Some(index) => {
                self.reveal = None;
                self.selection.click(
                    &self.snapshot.entries,
                    index,
                    crate::selection::ClickMode::Replace,
                );
                cx.emit(DriveEvent::Revealed(index));
            }
            // Still being fetched; every other outcome means it will not show up.
            None if self.fetching.is_some() => {}
            None => self.reveal = None,
        }
    }
}

async fn locate_link(
    account: &Arc<AccountServices>,
    link: DriveLink,
    depth: usize,
) -> Result<Destination, LocateError> {
    let cached = {
        let link = link.clone();
        account
            .db()
            .call(move |db| path_bar::resolve_link(db, &link))
            .await?
    };
    if let Some(found) = cached {
        return Ok(found);
    }
    let (DriveLink::Folder(id) | DriveLink::File(id) | DriveLink::Item(id)) = link else {
        return Err(LocateError::UnknownLink);
    };
    if !account.is_synced() {
        return Err(LocateError::UnknownLink);
    }
    let entry = fetch_into_cache(account, &id, depth).await?;
    account
        .db()
        .call(move |db| path_bar::destination_of(db, &entry))
        .await
        .map_err(LocateError::from)
}

fn drive_error(error: &DriveError) -> LocateError {
    match error {
        DriveError::NotFound { .. } => LocateError::UnknownLink,
        DriveError::Network(_) => LocateError::Offline,
        other => LocateError::Failed(other.to_string()),
    }
}

/// Reads `id` from Drive and caches it with the folders above it (at most
/// `depth` of them) and the folder that lists it, so it can be shown.
async fn fetch_into_cache(
    account: &AccountServices,
    id: &FileId,
    depth: usize,
) -> Result<FileEntry, LocateError> {
    let client = account.client();
    let entry = FileEntry::from(client.file_get(id).await.map_err(|e| drive_error(&e))?);
    let listed = if entry.is_folder() {
        Some(open_target(&entry))
    } else {
        entry.parent_id.clone()
    };
    let mut fetched = vec![entry.clone()];
    let mut next = entry.parent_id.clone();
    for _ in 0..depth {
        let Some(parent) = next.take() else { break };
        let known = {
            let parent = parent.clone();
            account
                .db()
                .call(move |db| db.get(&parent))
                .await?
                .is_some()
        };
        if known {
            break;
        }
        let folder = FileEntry::from(
            client
                .file_get(&parent)
                .await
                .map_err(|e| drive_error(&e))?,
        );
        next = folder.parent_id.clone();
        fetched.push(folder);
    }
    account
        .db()
        .call(move |db| db.upsert_files(&fetched))
        .await?;
    if let Some(folder) = listed {
        account
            .fetch_folder_now(&folder)
            .await
            .map_err(|error| LocateError::Failed(error.to_string()))?;
    }
    Ok(entry)
}
