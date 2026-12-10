//! "Share": link access for anyone, invitations by email and a link to copy.
//! Only basic permissions are offered; everything goes through the drive
//! model, which owns the API calls.

use gpui_kit::AppContext as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, Context, Entity, FontWeight, IntoElement, Window, div};
use nimbo_core::FileId;
use nimbo_drive_api::Role;

use super::dialog::{DialogHost, actions, caption, panel};
use crate::assets::IconName;
use crate::drive_model::DriveModel;
use crate::state::ShellState;
use crate::theme::EnvExt;
use crate::ui::components::{Button, Icon, Segmented, TextField};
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

struct ShareDialog {
    id: FileId,
    name: String,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    email: Entity<InputState>,
    /// The role given to anyone with the link in this dialog; `None` while
    /// the file is restricted as far as this dialog knows.
    anyone: Option<Role>,
    invite_role: Role,
    link_copied: bool,
}

pub fn open(
    id: FileId,
    name: String,
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    cx.new(|cx| {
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
        ShareDialog {
            id,
            name,
            shell,
            drive,
            email,
            anyone: None,
            invite_role: Role::Reader,
            link_copied: false,
        }
    })
    .into()
}

impl ShareDialog {
    fn address(&self, cx: &gpui_kit::App) -> Option<String> {
        valid_email(self.email.read(cx).value().as_ref())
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

    fn share_anyone(&mut self, role: Role, cx: &mut Context<Self>) {
        self.anyone = Some(role);
        let id = self.id.clone();
        self.drive
            .update(cx, |drive, cx| drive.share_anyone(id, role, cx));
        cx.notify();
    }

    fn copy_link(&mut self, cx: &mut Context<Self>) {
        let id = self.id.clone();
        self.drive.update(cx, |drive, cx| drive.copy_link(id, cx));
        self.link_copied = true;
        cx.notify();
    }

    fn close(&self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
    }

    fn link_access(&self, cx: &Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let state = match self.anyone {
            Some(role) => env.t(role_key(role)),
            None => env.t("dialog.share.restricted"),
        };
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
                    .rounded(metrics::RADIUS_CONTROL)
                    .bg(colors.accent_soft)
                    .text_color(colors.accent_text)
                    .child(Icon::new(IconName::Link).size(metrics::ICON_SIZE_SMALL)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(env.t("dialog.share.anyone_with_link")),
                    )
                    .child(
                        div()
                            .text_size(metrics::FONT_SIZE_SMALL)
                            .text_color(colors.text2)
                            .child(state),
                    ),
            )
            .child(LINK_ROLES.iter().fold(
                Segmented::new("share-anyone"),
                |segmented, &(role, key)| {
                    segmented.segment(
                        env.t(key),
                        self.anyone == Some(role),
                        cx.listener(move |this, _, _, cx| this.share_anyone(role, cx)),
                    )
                },
            ))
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
            .child(
                div()
                    .mt(-metrics::DIALOG_SECTION_GAP)
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(colors.text2)
                    .child(self.name.clone()),
            )
            .child(self.link_access(cx))
            .child(self.invitation(cx))
            .child(actions([
                Button::outline("share-copy-link", copy_label)
                    .icon(IconName::Link, metrics::ICON_STROKE)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_link(cx))),
                Button::primary("share-done", env.t("dialog.share.done"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            ]))
    }
}

fn role_key(role: Role) -> &'static str {
    match role {
        Role::Reader => "dialog.share.viewer",
        Role::Commenter => "dialog.share.commenter",
        Role::Writer => "dialog.share.editor",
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
