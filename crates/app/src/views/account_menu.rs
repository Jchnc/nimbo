use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, FontWeight, Window, div, px};

use crate::accounts::AccountsModel;
use crate::assets::IconName;
use crate::state::ShellState;
use crate::theme::EnvExt;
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

impl RenderOnce for AccountMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors();
        let width =
            env.config.layout.sidebar_width as f32 - 2. * f32::from(metrics::SIDEBAR_PADDING_X);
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
                .height(metrics::ACCOUNT_ITEM_HEIGHT)
                .child(
                    Avatar::new(account.name.clone())
                        .photo(account.avatar_url.as_deref())
                        .small(),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(account.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(metrics::FONT_SIZE_CAPTION)
                                .text_color(colors.text2)
                                .truncate()
                                .child(account.email.clone()),
                        ),
                )
                .when(is_active, |row| {
                    row.child(
                        div().flex_none().text_color(colors.accent_text).child(
                            Icon::new(IconName::Check)
                                .size(metrics::ICON_SIZE_CHECK)
                                .stroke(metrics::ICON_STROKE_CHECK),
                        ),
                    )
                })
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| model.request_switch(id.clone(), cx));
                    shell.update(cx, |shell, cx| shell.close_popovers(cx));
                })
        });

        let add = {
            let (shell, model) = (self.shell.clone(), self.accounts.clone());
            MenuItem::new("account-add")
                .icon(IconName::UserPlus)
                .child(env.t("account.add"))
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| model.request_add(cx));
                    shell.update(cx, |shell, cx| shell.close_popovers(cx));
                })
        };
        let sign_out = sign_out_target.map(|account| {
            let (shell, model) = (self.shell.clone(), self.accounts.clone());
            MenuItem::new("account-sign-out")
                .icon(IconName::LogOut)
                .danger()
                .child(env.t_with("account.sign_out", &[("email", &account.email)]))
                .on_click(move |_, _, cx| {
                    model.update(cx, |model, cx| {
                        model.request_sign_out(account.id.clone(), cx)
                    });
                    shell.update(cx, |shell, cx| shell.close_popovers(cx));
                })
        });

        Menu::new()
            .min_w(px(width))
            .flex_none()
            .child(MenuTitle::new(env.t("account.switcher")))
            .children(rows)
            .child(MenuSeparator)
            .child(add)
            .children(sign_out)
    }
}
