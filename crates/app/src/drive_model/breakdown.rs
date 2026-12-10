//! The storage bar's breakdown: bytes of the owned files per kind, read from
//! the cache on the services runtime whenever the synced content changes.

use std::collections::HashMap;

use gpui_kit::Context;
use nimbo_core::FileKind;

use super::DriveModel;
use crate::services::Services;
use crate::storage::{self, Segment};

/// The last reading, and whether one is under way.
#[derive(Debug, Default)]
pub(super) struct Breakdown {
    by_kind: HashMap<FileKind, u64>,
    reading: bool,
    /// Content changed while a reading was under way.
    stale: bool,
}

impl DriveModel {
    /// The slices of the storage bar for the current quota.
    pub fn storage_segments(&self) -> Vec<Segment> {
        match self.quota {
            Some(storage) => storage::segments(&self.breakdown.by_kind, storage),
            None => Vec::new(),
        }
    }

    /// Reads the breakdown again; changes that arrive meanwhile are folded
    /// into one more reading, so bursts of sync events cost two at most.
    pub(super) fn refresh_breakdown(&mut self, cx: &mut Context<Self>) {
        if self.breakdown.reading {
            self.breakdown.stale = true;
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        self.breakdown.reading = true;
        self.breakdown.stale = false;
        let session = self.session;
        let db = account.db().clone();
        let read = cx
            .global::<Services>()
            .spawn(async move { db.call(|db| db.storage_by_kind()).await });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                this.breakdown.reading = false;
                match result {
                    Ok(Ok(by_kind)) => {
                        if this.breakdown.by_kind != by_kind {
                            this.breakdown.by_kind = by_kind;
                            cx.notify();
                        }
                    }
                    Ok(Err(error)) => {
                        tracing::warn!(%error, "could not read the storage breakdown")
                    }
                    Err(_) => {}
                }
                if this.breakdown.stale {
                    this.refresh_breakdown(cx);
                }
            })
            .ok();
        })
        .detach();
    }
}
