//! Sharing: who has access, public link access and invitations.
//!
//! | Method | Does |
//! |---|---|
//! | `list_permissions(id, then)` | Reads everyone with access and hands it to `then`. |
//! | `share_anyone(id, role)` | "Anyone with the link" as `role`, replacing other link access. |
//! | `unshare_anyone(id)` | Back to restricted: removes link access. |
//! | `copy_public_link(id)` | Makes the entry public as viewer (unless it already is public) and copies the link. |
//! | `share_with(id, email, role)` | Invites a person. |
//!
//! Sharing changes what Drive knows, not what the list shows, so the only
//! cache edit is the "shared" flag once Drive agrees.

use gpui_kit::{ClipboardItem, Context};
use nimbo_core::FileId;
use nimbo_drive_api::model::Permission;
use nimbo_drive_api::{DriveClient, DriveError, NewPermission, Role};

use super::{DriveModel, LoadError};
use crate::services::Services;

/// What to do to the link access of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LinkChange {
    /// Anyone with the link, as exactly this role.
    Set(Role),
    /// Restricted again.
    Remove,
    /// Public, keeping the access it already has when it is public.
    EnsurePublic,
}

/// The calls that bring the permissions to a [`LinkChange`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Plan {
    /// Ids of "anyone" permissions to delete.
    pub delete: Vec<String>,
    pub create: Option<Role>,
}

/// Works out what `change` takes given the `current` permissions.
pub(super) fn plan(current: &[Permission], change: LinkChange) -> Plan {
    let links: Vec<&Permission> = current.iter().filter(|p| p.is_anyone()).collect();
    let all: Vec<String> = links.iter().map(|p| p.id.clone()).collect();
    match change {
        LinkChange::Remove => Plan {
            delete: all,
            create: None,
        },
        LinkChange::EnsurePublic if !links.is_empty() => Plan::default(),
        LinkChange::EnsurePublic => Plan {
            delete: Vec::new(),
            create: Some(Role::Reader),
        },
        LinkChange::Set(role) => {
            let exact = links.len() == 1 && links[0].granted_role() == Some(role);
            if exact {
                Plan::default()
            } else {
                Plan {
                    delete: all,
                    create: Some(role),
                }
            }
        }
    }
}

async fn apply(client: &DriveClient, id: &FileId, change: LinkChange) -> Result<(), DriveError> {
    let current = client.permissions_list(id).await?;
    let plan = plan(&current, change);
    for permission in &plan.delete {
        client.permission_delete(id, permission).await?;
    }
    if let Some(role) = plan.create {
        client
            .permission_create(id, &NewPermission::anyone(role))
            .await?;
    }
    Ok(())
}

/// What happens once Drive accepted the change.
#[derive(Clone, Copy)]
enum Done {
    Notice(&'static str),
    CopyLink,
}

impl DriveModel {
    /// Counts the sharing changes that have finished, successful or not.
    pub fn sharing_revision(&self) -> u64 {
        self.sharing_revision
    }

    /// Reads who has access to `id`. `then` runs on the model with the result.
    pub fn list_permissions(
        &mut self,
        id: FileId,
        then: impl FnOnce(&mut Self, Result<Vec<Permission>, LoadError>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = self.account.clone() else {
            return;
        };
        let session = self.session;
        let client = account.client().clone();
        let read = cx.global::<Services>().spawn(async move {
            client
                .permissions_list(&id)
                .await
                .map_err(|error| LoadError::from(&error))
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = read.await else { return };
            this.update(cx, |this, cx| {
                if session == this.session {
                    then(this, result, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Anyone with the link can open the entry as `role`.
    pub fn share_anyone(&mut self, id: FileId, role: Role, cx: &mut Context<Self>) {
        self.change_link(
            id,
            LinkChange::Set(role),
            Done::Notice("toast.shared_link"),
            cx,
        );
    }

    /// Only the people with access can open the entry again.
    pub fn unshare_anyone(&mut self, id: FileId, cx: &mut Context<Self>) {
        self.change_link(
            id,
            LinkChange::Remove,
            Done::Notice("toast.unshared_link"),
            cx,
        );
    }

    /// Makes the entry public to anyone with the link (as viewer unless it is
    /// already public) and copies the link, in one step.
    pub fn copy_public_link(&mut self, id: FileId, cx: &mut Context<Self>) {
        self.change_link(id, LinkChange::EnsurePublic, Done::CopyLink, cx);
    }

    /// Invites the person at `email` to the entry as `role`.
    pub fn share_with(&mut self, id: FileId, email: String, role: Role, cx: &mut Context<Self>) {
        let email = email.trim().to_owned();
        if email.is_empty() {
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        let session = self.session;
        let client = account.client().clone();
        let sent = cx.global::<Services>().spawn(async move {
            client
                .permission_create(&id, &NewPermission::user(email, role))
                .await
                .map(drop)
                .map_err(|error| LoadError::from(&error))
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = sent.await else { return };
            this.update(cx, |this, cx| {
                if session != this.session {
                    return;
                }
                this.sharing_revision += 1;
                match result {
                    Ok(()) => this.notice("toast.shared_person", cx),
                    Err(reason) => this.failed(&reason, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn change_link(&mut self, id: FileId, change: LinkChange, done: Done, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone() else {
            return;
        };
        let session = self.session;
        let target = id.clone();
        let sent = {
            let (client, db) = (account.client().clone(), account.db().clone());
            cx.global::<Services>().spawn(async move {
                apply(&client, &id, change)
                    .await
                    .map_err(|error| LoadError::from(&error))?;
                if change != LinkChange::Remove {
                    let marked = db
                        .call(move |db| db.update_file(&id, |entry| entry.shared = true).map(drop))
                        .await;
                    if let Err(error) = marked {
                        tracing::warn!(%error, "could not mark the entry as shared");
                    }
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
                this.sharing_revision += 1;
                match result {
                    Ok(()) => {
                        this.reload(cx);
                        match done {
                            Done::Notice(key) => this.notice(key, cx),
                            Done::CopyLink => this.with_link(target, cx, |this, url, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url));
                                this.notice("toast.public_link_copied", cx);
                            }),
                        }
                    }
                    Err(reason) => this.failed(&reason, cx),
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permission(id: &str, kind: &str, role: &str) -> Permission {
        Permission {
            id: id.to_owned(),
            kind: kind.to_owned(),
            role: role.to_owned(),
            email_address: None,
            display_name: None,
        }
    }

    fn owner() -> Permission {
        permission("me", "user", "owner")
    }

    #[test]
    fn making_a_restricted_file_public_creates_one_permission() {
        let plan = plan(&[owner()], LinkChange::Set(Role::Reader));
        assert_eq!(
            plan,
            Plan {
                delete: Vec::new(),
                create: Some(Role::Reader)
            }
        );
    }

    #[test]
    fn the_same_link_role_is_left_alone() {
        let current = [owner(), permission("link", "anyone", "reader")];
        assert_eq!(
            plan(&current, LinkChange::Set(Role::Reader)),
            Plan::default()
        );
    }

    #[test]
    fn changing_the_link_role_replaces_the_permission() {
        let current = [owner(), permission("link", "anyone", "reader")];
        assert_eq!(
            plan(&current, LinkChange::Set(Role::Writer)),
            Plan {
                delete: vec!["link".to_owned()],
                create: Some(Role::Writer)
            }
        );
    }

    #[test]
    fn turning_the_link_off_deletes_only_link_access() {
        let current = [
            owner(),
            permission("bob", "user", "writer"),
            permission("link", "anyone", "reader"),
        ];
        assert_eq!(
            plan(&current, LinkChange::Remove),
            Plan {
                delete: vec!["link".to_owned()],
                create: None
            }
        );
        assert_eq!(plan(&[owner()], LinkChange::Remove), Plan::default());
    }

    #[test]
    fn copying_a_public_link_never_downgrades_existing_access() {
        let editor = [owner(), permission("link", "anyone", "writer")];
        assert_eq!(plan(&editor, LinkChange::EnsurePublic), Plan::default());
        assert_eq!(
            plan(&[owner()], LinkChange::EnsurePublic).create,
            Some(Role::Reader)
        );
    }
}
