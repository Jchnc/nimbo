use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FontWeight, Window, div};

use crate::accounts::AccountsModel;
use crate::assets::IconName;
use crate::lock::LockModel;
use crate::state::{Dialog, ShellState};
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
        let lock = LockModel::global(cx);
        let lock = lock.read(cx);
        let lock_available = lock.available();

        let rows = accounts.accounts().iter().map(|account| {
            let is_active = active.as_ref() == Some(&account.id);
            let is_locked = lock.is_locked(&account.id);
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
                .when(is_locked, |item| {
                    item.child(
                        div()
                            .flex_none()
                            .text_color(colors.text3)
                            .child(Icon::new(IconName::Lock).size(metrics::ICON_SIZE_CHECK)),
                    )
                })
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

        // Only accounts that can be protected are offered the lock entries.
        let security = lock_available
            .then(|| active.clone())
            .flatten()
            .map(|account| {
                let shell = self.shell.clone();
                MenuItem::new("account-security")
                    .height(metrics::ACCOUNT_ACTION_HEIGHT)
                    .child(icon_slot(IconName::ShieldCheck))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(env.t("account.security")),
                    )
                    .on_click(move |_, _, cx| {
                        shell.update(cx, |shell, cx| {
                            shell.close_popovers(cx);
                            shell.show_dialog(
                                Dialog::Security {
                                    account: account.clone(),
                                },
                                cx,
                            );
                        });
                    })
            });
        let lock_all = (lock_available && lock.any_enabled()).then(|| {
            let (shell, lock) = (self.shell.clone(), LockModel::global(cx));
            MenuItem::new("account-lock-all")
                .height(metrics::ACCOUNT_ACTION_HEIGHT)
                .child(icon_slot(IconName::Lock))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(env.t("account.lock_all")),
                )
                .on_click(move |_, _, cx| {
                    shell.update(cx, |shell, cx| shell.close_popovers(cx));
                    lock.update(cx, |lock, cx| lock.lock_all(cx));
                })
        });

        Menu::new()
            .w(metrics::ACCOUNT_MENU_WIDTH)
            .flex_none()
            .child(MenuTitle::new(env.t("account.switcher")))
            .children(rows)
            .child(MenuSeparator)
            .child(add)
            .children(security)
            .children(lock_all)
            .children(sign_out)
    }
}
