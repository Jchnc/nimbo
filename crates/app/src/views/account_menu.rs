use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FontWeight, Window, div};

use crate::accounts::AccountsModel;
use crate::assets::IconName;
use crate::state::ShellState;
use crate::theme::{Colors, EnvExt};
use crate::ui::components::{Avatar, Icon, Menu, MenuItem, MenuSeparator, MenuTitle};
use crate::ui::metrics;

/// The account switcher: every signed-in account, plus add and sign out.
#[derive(IntoElement)]
pub struct AccountMenu {
    shell: Entity<ShellState>,
    accounts: Entity<AccountsModel>,
}

impl AccountMenu {
    pub fn new(shell: Entity<ShellState>, accounts: Entity<AccountsModel>) -> Self {
        Self { shell, accounts }
    }
}

/// A name above a secondary line, both ellipsized.
fn two_lines(
    primary: String,
    secondary: String,
    primary_color: gpui_kit::Hsla,
    colors: &Colors,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(primary_color)
                .child(primary),
        )
        .child(
            div()
                .truncate()
                .text_size(metrics::FONT_SIZE_CAPTION)
                .text_color(colors.text2)
                .child(secondary),
        )
}

/// The leading slot of the action rows: as wide as an avatar, so the labels
/// line up with the account names.
fn icon_slot(icon: IconName) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(metrics::AVATAR_SIZE_MENU)
        .child(Icon::new(icon).size(metrics::ICON_SIZE_SMALL))
}

impl RenderOnce for AccountMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let accounts = self.accounts.read(cx);
        let active = accounts.active_id().cloned();
        let sign_out_target = accounts.active().cloned();

        let rows = accounts.accounts().iter().map(|account| {
            let is_active = active.as_ref() == Some(&account.id);
            let (shell, model, id) = (
                self.shell.clone(),
                self.accounts.clone(),
                account.id.clone(),
            );
            MenuItem::new(ElementId::from(format!("account-{}", account.id)))
                .height(metrics::ACCOUNT_MENU_ITEM_HEIGHT)
                .child(
                    Avatar::new(account.name.clone())
                        .photo(account.avatar_url.as_deref())
                        .menu(),
                )
                .child(two_lines(
                    account.name.clone(),
                    account.email.clone(),
                    colors.text,
                    colors,
                ))
                .child(
                    // The check column is always there, so names never shift.
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .w(metrics::MENU_CHECK_WIDTH)
                        .text_color(colors.accent_text)
                        .when(is_active, |slot| {
                            slot.child(
                                Icon::new(IconName::Check)
                                    .size(metrics::ICON_SIZE_CHECK)
                                    .stroke(metrics::ICON_STROKE_CHECK),
                            )
                        }),
                )
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| model.request_switch(id.clone(), cx));
                    shell.update(cx, |shell, cx| shell.close_popovers(cx));
                })
        });

        let add = {
            let (shell, model) = (self.shell.clone(), self.accounts.clone());
            MenuItem::new("account-add")
                .height(metrics::ACCOUNT_ACTION_HEIGHT)
                .child(icon_slot(IconName::UserPlus))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(env.t("account.add")),
                )
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| model.request_add(cx));
                    shell.update(cx, |shell, cx| shell.close_popovers(cx));
                })
        };
        let sign_out = sign_out_target.map(|account| {
            let (shell, model) = (self.shell.clone(), self.accounts.clone());
            MenuItem::new("account-sign-out")
                .height(metrics::ACCOUNT_MENU_ITEM_HEIGHT)
                .danger()
                .child(icon_slot(IconName::LogOut))
                .child(two_lines(
                    env.t("account.sign_out"),
                    account.email.clone(),
                    colors.danger,
                    colors,
                ))
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.request_sign_out(account.id.clone(), cx)
                    });
                    shell.update(cx, |shell, cx| shell.close_popovers(cx));
                })
        });

        Menu::new()
            .w(metrics::ACCOUNT_MENU_WIDTH)
            .flex_none()
            .child(MenuTitle::new(env.t("account.switcher")))
            .children(rows)
            .child(MenuSeparator)
            .child(add)
            .children(sign_out)
    }
}
