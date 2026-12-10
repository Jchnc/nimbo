//! "Share": who has access, general (link) access, invitations by email and
//! the link to copy. The dialog reads the current permissions when it opens
//! and again whenever a change finishes; everything else goes through the
//! drive model, which owns the API calls.

use gpui_kit::AppContext as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, Context, Entity, FontWeight, IntoElement, Window, div};
use nimbo_core::FileId;
use nimbo_drive_api::Role;
use nimbo_drive_api::model::Permission;

use super::dialog::{DialogHost, actions, caption, panel};
use super::skeleton::people_skeleton;
use crate::assets::IconName;
use crate::drive_model::{DriveModel, LoadError};
use crate::loading::{Loader, Phase};
use crate::state::ShellState;
use crate::theme::EnvExt;
use crate::ui::components::{Avatar, Button, Icon, Segmented, TextField};
use crate::ui::metrics;

/// Roles that can be granted to anyone with the link.
const LINK_ROLES: [(Role, &str); 2] = [
    (Role::Reader, "dialog.share.viewer"),
    (Role::Writer, "dialog.share.editor"),
];

/// Roles that can be granted to a person.
const INVITE_ROLES: [(Role, &str); 3] = [
    (Role::Reader, "dialog.share.viewer"),
    (Role::Commenter, "dialog.share.commenter"),
    (Role::Writer, "dialog.share.editor"),
];

/// Someone who has access, as the list shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Person {
    name: String,
    email: Option<String>,
    /// i18n key of the role.
    role_key: &'static str,
    is_owner: bool,
}

/// General access and the people, from the permissions of a file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Access {
    /// Role of anyone with the link; `None` while restricted.
    anyone: Option<Role>,
    people: Vec<Person>,
}

fn role_label_key(role: &str) -> &'static str {
    match role {
        "owner" => "dialog.share.owner",
        "organizer" | "fileOrganizer" => "dialog.share.organizer",
        "writer" => "dialog.share.editor",
        "commenter" => "dialog.share.commenter",
        _ => "dialog.share.viewer",
    }
}

/// Splits the permissions of a file into general access and people, owner
/// first.
fn access_from(permissions: &[Permission]) -> Access {
    let anyone = permissions
        .iter()
        .find(|permission| permission.is_anyone())
        .map(|permission| permission.granted_role().unwrap_or(Role::Reader));
    let mut people: Vec<Person> = permissions
        .iter()
        .filter(|permission| !permission.is_anyone())
        .map(|permission| {
            let name = permission
                .display_name
                .clone()
                .or_else(|| permission.email_address.clone())
                .unwrap_or_default();
            let email = permission
                .email_address
                .clone()
                .filter(|email| *email != name);
            Person {
                name,
                email,
                role_key: role_label_key(&permission.role),
                is_owner: permission.role == "owner",
            }
        })
        .collect();
    people.sort_by_key(|person| !person.is_owner);
    Access { anyone, people }
}

/// Where the reading of the permissions stands.
enum Loaded {
    Loading,
    Ready,
    Failed,
}

struct ShareDialog {
    id: FileId,
    name: String,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    email: Entity<InputState>,
    access: Access,
    loaded: Loaded,
    invite_role: Role,
    link_copied: bool,
    /// The last sharing change the dialog has seen finish.
    revision: u64,
    /// Skeleton timing of the first reading of the permissions.
    loader: Loader,
}

pub fn open(
    id: FileId,
    name: String,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    let dialog = cx.new(|cx| {
        let placeholder = cx.env().t("dialog.share.invite_placeholder");
        let email = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        email.update(cx, |email, cx| email.focus(window, cx));
        cx.subscribe_in(
            &email,
            window,
            |this: &mut ShareDialog, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.invite(window, cx),
                InputEvent::Change | InputEvent::Focus | InputEvent::Blur => cx.notify(),
            },
        )
        .detach();
        // A finished change (this dialog's or the model's own) means the
        // permissions may differ from what is shown.
        cx.observe(&drive, |this: &mut ShareDialog, drive, cx| {
            let revision = drive.read(cx).sharing_revision();
            if revision != this.revision {
                this.revision = revision;
                this.reload(cx);
            }
        })
        .detach();
        let revision = drive.read(cx).sharing_revision();
        ShareDialog {
            id,
            name,
            shell,
            drive,
            email,
            access: Access::default(),
            loaded: Loaded::Loading,
            invite_role: Role::Reader,
            link_copied: false,
            revision,
            loader: Loader::new(&cx.env().config.loading),
        }
    });
    dialog.update(cx, |dialog, cx| {
        dialog.loader.begin(cx);
        dialog.reload(cx);
    });
    dialog.into()
}

impl ShareDialog {
    fn address(&self, cx: &gpui_kit::App) -> Option<String> {
        valid_email(self.email.read(cx).value().as_ref())
    }

    /// Reads the permissions of the file again.
    fn reload(&mut self, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let dialog = cx.entity().downgrade();
        self.drive.update(cx, |drive, cx| {
            drive.list_permissions(
                id,
                move |_, result, cx| {
                    dialog
                        .update(cx, |this, cx| this.permissions_read(result, cx))
                        .ok();
                },
                cx,
            );
        });
    }

    fn permissions_read(
        &mut self,
        result: Result<Vec<Permission>, LoadError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(permissions) => {
                self.access = access_from(&permissions);
                self.loaded = Loaded::Ready;
            }
            Err(_) => self.loaded = Loaded::Failed,
        }
        self.loader.end(cx);
        cx.notify();
    }

    fn invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(address) = self.address(cx) else {
            return;
        };
        let (id, role) = (self.id.clone(), self.invite_role);
        self.drive
            .update(cx, |drive, cx| drive.share_with(id, address, role, cx));
        self.email
            .update(cx, |email, cx| email.set_value("", window, cx));
    }

    /// Switches general access; the dialog shows the new state at once and
    /// reads the real one when Drive has answered.
    fn set_link_access(&mut self, role: Option<Role>, cx: &mut Context<Self>) {
        if self.access.anyone == role {
            return;
        }
        self.access.anyone = role;
        let id = self.id.clone();
        self.drive.update(cx, |drive, cx| match role {
            Some(role) => drive.share_anyone(id, role, cx),
            None => drive.unshare_anyone(id, cx),
        });
        cx.notify();
    }

    fn copy_link(&mut self, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let key = if self.access.anyone.is_some() {
            "dialog.share.link_public_copied"
        } else {
            "dialog.share.link_copied"
        };
        self.drive
            .update(cx, |drive, cx| drive.copy_link_with_notice(id, key, cx));
        self.link_copied = true;
        cx.notify();
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
    }

    fn invitation(&self, cx: &Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let can_invite = self.address(cx).is_some();
        div()
            .flex()
            .flex_col()
            .gap(metrics::DIALOG_SECTION_GAP)
            .child(caption(env.t("dialog.share.invite_label"), cx))
            .child(TextField::new(&self.email))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(INVITE_ROLES.iter().fold(
                        Segmented::new("share-invite"),
                        |segmented, &(role, key)| {
                            segmented.segment(
                                env.t(key),
                                self.invite_role == role,
                                cx.listener(move |this, _, _, cx| {
                                    this.invite_role = role;
                                    cx.notify();
                                }),
                            )
                        },
                    ))
                    .child(
                        Button::primary("share-invite-send", env.t("dialog.share.invite"))
                            .disabled(!can_invite)
                            .on_click(cx.listener(|this, _, window, cx| this.invite(window, cx))),
                    ),
            )
    }

    fn person(person: &Person, cx: &Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        div()
            .flex()
            .items_center()
            .gap(metrics::SHARE_PERSON_GAP)
            .flex_none()
            .h(metrics::SHARE_PERSON_HEIGHT)
            .px(metrics::SHARE_ACCESS_PADDING)
            .child(Avatar::new(person.name.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(person.name.clone()),
                    )
                    .children(person.email.clone().map(|email| {
                        div()
                            .truncate()
                            .text_size(metrics::FONT_SIZE_CAPTION)
                            .text_color(colors.text2)
                            .child(email)
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(metrics::FONT_SIZE_SMALL)
                    .text_color(colors.text2)
                    .child(env.t(person.role_key)),
            )
    }

    fn people(&self, cx: &Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let note = |text: String| {
            div()
                .px(metrics::SHARE_ACCESS_PADDING)
                .py(metrics::SHARE_ACCESS_PADDING)
                .text_size(metrics::FONT_SIZE_SMALL)
                .text_color(colors.text2)
                .child(text)
                .into_any_element()
        };
        let skeleton = self.loader.phase() == Phase::Skeleton;
        let body = match self.loaded {
            _ if skeleton => people_skeleton(colors).into_any_element(),
            // Not due yet: keep the room the rows will take.
            Loaded::Loading => div()
                .h(metrics::SHARE_PERSON_HEIGHT * metrics::SKELETON_PERSON_ROWS as f32)
                .into_any_element(),
            Loaded::Failed => note(env.t("dialog.share.people_error")),
            Loaded::Ready => div()
                .id("share-people")
                .flex()
                .flex_col()
                .max_h(metrics::SHARE_PEOPLE_MAX_HEIGHT)
                .overflow_y_scroll()
                .children(
                    self.access
                        .people
                        .iter()
                        .map(|person| Self::person(person, cx)),
                )
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(metrics::DIALOG_SECTION_GAP)
            .child(caption(env.t("dialog.share.people"), cx))
            .child(
                div()
                    .border_1()
                    .border_color(colors.border)
                    .rounded(metrics::RADIUS_CONTROL)
                    .overflow_hidden()
                    .child(body),
            )
    }

    fn general_access(&self, cx: &Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let (icon, title, hint) = match self.access.anyone {
            None => (
                IconName::Lock,
                "dialog.share.restricted",
                "dialog.share.restricted_hint",
            ),
            Some(Role::Writer) => (
                IconName::Globe,
                "dialog.share.anyone_with_link",
                "dialog.share.anyone_hint_writer",
            ),
            Some(Role::Commenter) => (
                IconName::Globe,
                "dialog.share.anyone_with_link",
                "dialog.share.anyone_hint_commenter",
            ),
            Some(Role::Reader) => (
                IconName::Globe,
                "dialog.share.anyone_with_link",
                "dialog.share.anyone_hint_reader",
            ),
        };
        let public = self.access.anyone.is_some();
        let (tint, glyph) = if public {
            (colors.accent_soft, colors.accent_text)
        } else {
            (colors.hover, colors.text2)
        };
        div()
            .flex()
            .flex_col()
            .gap(metrics::DIALOG_SECTION_GAP)
            .child(caption(env.t("dialog.share.general_access"), cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(metrics::SHARE_ROW_GAP)
                    .p(metrics::SHARE_ACCESS_PADDING)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(metrics::RADIUS_CONTROL)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(metrics::SHARE_ROW_GAP)
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(metrics::SHARE_ICON_SIZE)
                                    .rounded(metrics::RADIUS_FULL)
                                    .bg(tint)
                                    .text_color(glyph)
                                    .child(Icon::new(icon).size(metrics::ICON_SIZE_SMALL)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(env.t(title)),
                                    )
                                    .child(
                                        div()
                                            .text_size(metrics::FONT_SIZE_SMALL)
                                            .text_color(colors.text2)
                                            .child(env.t(hint)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                Segmented::new("share-access")
                                    .segment(
                                        env.t("dialog.share.restricted"),
                                        !public,
                                        cx.listener(|this, _, _, cx| {
                                            this.set_link_access(None, cx);
                                        }),
                                    )
                                    .segment(
                                        env.t("dialog.share.anyone_with_link"),
                                        public,
                                        cx.listener(|this, _, _, cx| {
                                            this.set_link_access(Some(Role::Reader), cx);
                                        }),
                                    ),
                            )
                            .children(public.then(|| {
                                LINK_ROLES.iter().fold(
                                    Segmented::new("share-anyone"),
                                    |segmented, &(role, key)| {
                                        segmented.segment(
                                            env.t(key),
                                            self.access.anyone == Some(role),
                                            cx.listener(move |this, _, _, cx| {
                                                this.set_link_access(Some(role), cx);
                                            }),
                                        )
                                    },
                                )
                            })),
                    ),
            )
    }
}

impl Render for ShareDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let copy_label = if self.link_copied {
            env.t("dialog.share.link_copied")
        } else {
            env.t("dialog.share.copy_link")
        };
        panel(env.t("dialog.share.title"))
            .w(metrics::SHARE_WIDTH)
            .gap(metrics::SHARE_SECTION_GAP)
            .child(
                div()
                    .mt(-metrics::SHARE_SECTION_GAP + metrics::DIALOG_SECTION_GAP)
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(colors.text2)
                    .child(self.name.clone()),
            )
            .child(self.invitation(cx))
            .child(self.people(cx))
            .child(self.general_access(cx))
            .child(actions([
                Button::outline("share-done", env.t("dialog.share.done"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                Button::primary("share-copy-link", copy_label)
                    .icon(IconName::Link, metrics::ICON_STROKE)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_link(cx))),
            ]))
    }
}

/// The address to invite, trimmed, when it looks like one: a local part, one
/// `@` and a domain with a dot that has text on both sides. Drive is the one
/// that decides whether the account exists.
pub fn valid_email(text: &str) -> Option<String> {
    let address = text.trim();
    if address.chars().any(char::is_whitespace) {
        return None;
    }
    let (local, domain) = address.split_once('@')?;
    let (host, tld) = domain.rsplit_once('.')?;
    let ok = !local.is_empty() && !host.is_empty() && !tld.is_empty() && !domain.contains('@');
    ok.then(|| address.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permission(id: &str, kind: &str, role: &str, name: Option<&str>) -> Permission {
        Permission {
            id: id.to_owned(),
            kind: kind.to_owned(),
            role: role.to_owned(),
            email_address: Some(format!("{id}@example.com")),
            display_name: name.map(str::to_owned),
        }
    }

    #[test]
    fn splits_permissions_into_link_access_and_people_owner_first() {
        let access = access_from(&[
            permission("bob", "user", "writer", Some("Bob")),
            permission("link", "anyone", "reader", None),
            permission("me", "user", "owner", Some("Me")),
        ]);
        assert_eq!(access.anyone, Some(Role::Reader));
        let names: Vec<_> = access.people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Me", "Bob"]);
        assert_eq!(access.people[1].role_key, "dialog.share.editor");
        assert_eq!(access.people[1].email.as_deref(), Some("bob@example.com"));
    }

    #[test]
    fn a_file_without_link_permission_is_restricted() {
        let access = access_from(&[permission("me", "user", "owner", None)]);
        assert_eq!(access.anyone, None);
        assert_eq!(access.people[0].name, "me@example.com");
        assert_eq!(access.people[0].email, None);
    }

    #[test]
    fn accepts_ordinary_addresses() {
        assert_eq!(
            valid_email("ana@example.com").as_deref(),
            Some("ana@example.com")
        );
        assert_eq!(
            valid_email("  a.b+c@mail.example.org ").as_deref(),
            Some("a.b+c@mail.example.org")
        );
    }

    #[test]
    fn rejects_addresses_without_a_domain_dot() {
        assert_eq!(valid_email("ana@example"), None);
        assert_eq!(valid_email("ana@.com"), None);
        assert_eq!(valid_email("ana@example."), None);
    }

    #[test]
    fn rejects_missing_or_repeated_at_signs() {
        assert_eq!(valid_email(""), None);
        assert_eq!(valid_email("example.com"), None);
        assert_eq!(valid_email("@example.com"), None);
        assert_eq!(valid_email("a@b@example.com"), None);
    }

    #[test]
    fn rejects_inner_whitespace() {
        assert_eq!(valid_email("a na@example.com"), None);
    }
}
