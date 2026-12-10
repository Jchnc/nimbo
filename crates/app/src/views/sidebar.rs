use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, MouseButton, Pixels, ScrollHandle, SharedString,
    Window, deferred, div, px, relative,
};
use nimbo_core::{FileId, View};
use nimbo_platform::Os;

use super::account_menu::AccountMenu;
use super::appearance::AppearancePopover;
use super::close_on_outside_press;
use super::skeleton::tree_skeleton;
use super::storage_bar::storage_block;
use super::transfers::choose_and_upload;
use super::update_card::update_card;
use super::window_controls::drag_region;
use crate::accounts::AccountsModel;
use crate::assets::IconName;
use crate::dragging::{DraggedEntries, sidebar_ancestors};
use crate::drive_model::DriveModel;
use crate::loading::Phase;
use crate::lock::LockModel;
use crate::sidebar_tree::SidebarFolder;
use crate::state::{Popover, ShellState, view_title_key};
use crate::theme::{Colors, Env, EnvExt};
use crate::ui::components::{Avatar, Button, Icon, IconButton, ring};
use crate::ui::metrics;
use crate::updates_model::UpdatesModel;

/// Navigation, quick actions, storage and the account row.
pub struct Sidebar {
    shell: Entity<ShellState>,
    accounts: Entity<AccountsModel>,
    drive: Entity<DriveModel>,
    scroll: ScrollHandle,
}

impl Sidebar {
    pub fn new(
        shell: Entity<ShellState>,
        accounts: Entity<AccountsModel>,
        drive: Entity<DriveModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        cx.observe(&accounts, |_, _, cx| cx.notify()).detach();
        cx.observe(&drive, |_, _, cx| cx.notify()).detach();
        cx.observe(&UpdatesModel::global(cx), |_, _, cx| cx.notify())
            .detach();
        Self {
            shell,
            accounts,
            drive,
            scroll: ScrollHandle::new(),
        }
    }

    fn logo(&self, env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let inset = if env.os == Os::MacOs {
            metrics::TRAFFIC_LIGHTS_WIDTH
        } else {
            px(0.)
        };
        drag_region()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::LOGO_GAP)
            .h(metrics::HEADER_HEIGHT)
            .px(metrics::LOGO_PADDING_X)
            .pl(metrics::LOGO_PADDING_X + inset)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(metrics::LOGO_SIZE)
                    .rounded(metrics::LOGO_RADIUS)
                    .bg(colors.accent)
                    .text_color(colors.on_accent)
                    .child(
                        Icon::new(IconName::Cloud)
                            .size(metrics::LOGO_ICON_SIZE)
                            .stroke(metrics::ICON_STROKE_LOGO),
                    ),
            )
            .child(
                div()
                    .text_size(metrics::FONT_SIZE_NAME)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(env.meta.name.clone()),
            )
    }

    fn actions(&self, env: &Env) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .gap(metrics::ACTIONS_GAP)
            .mb(metrics::ACTIONS_MARGIN_BOTTOM)
            .child(
                Button::primary("upload", env.t("sidebar.upload"))
                    .icon(IconName::Upload, metrics::ICON_STROKE_UPLOAD)
                    .grow()
                    .on_click({
                        let shell = self.shell.clone();
                        move |event, _, cx| {
                            choose_and_upload(shell.clone(), event.modifiers().shift, cx);
                        }
                    }),
            )
            .child(
                IconButton::new("new-folder", IconName::FolderPlus)
                    .stroke(metrics::ICON_STROKE)
                    .bordered()
                    .on_click({
                        let drive = self.drive.clone();
                        move |_, _, cx| drive.update(cx, |drive, cx| drive.request_new_folder(cx))
                    }),
            )
    }

    fn nav_item(
        &self,
        id: impl Into<SharedString>,
        icon: IconName,
        label: String,
        view: View,
        indent: Option<Pixels>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let colors = cx.env().colors().clone();
        let active = *self.drive.read(cx).view() == view;
        div()
            .id(id.into())
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::NAV_ITEM_GAP)
            .w_full()
            .h(metrics::NAV_ITEM_HEIGHT)
            .px(metrics::NAV_ITEM_PADDING_X)
            .when_some(indent, |item, indent| item.pl(indent))
            .rounded(metrics::RADIUS_CONTROL)
            .text_size(metrics::FONT_SIZE_BASE)
            .text_color(colors.text2)
            .cursor_pointer()
            .when(active, |item| {
                item.bg(colors.panel)
                    .text_color(colors.text)
                    .font_weight(FontWeight::MEDIUM)
                    .shadow(ring(metrics::RING_WIDTH, colors.border))
            })
            .when(!active, |item| {
                item.hover(|style| style.bg(colors.hover).text_color(colors.text))
            })
            .child(Icon::new(icon).stroke(metrics::ICON_STROKE))
            .child(div().min_w_0().truncate().child(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.navigate(view.clone(), cx));
            }))
    }

    fn section_title(label: String, colors: &Colors) -> impl IntoElement {
        div()
            .flex_none()
            .pt(metrics::SECTION_TITLE_PADDING_TOP)
            .px(metrics::SECTION_TITLE_PADDING_X)
            .pb(metrics::SECTION_TITLE_PADDING_BOTTOM)
            .text_size(metrics::FONT_SIZE_CAPTION)
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.text2)
            .child(label)
    }

    /// The title of the My Drive section; pressing it folds the tree.
    fn collapsible_title(&self, open: bool, label: String, colors: &Colors) -> impl IntoElement {
        let drive = self.drive.clone();
        let hover = colors.text;
        div()
            .id("section-my-drive")
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::SIDEBAR_SECTION_GAP)
            .mt(metrics::SECTION_TITLE_PADDING_TOP)
            .mx(metrics::SECTION_TITLE_PADDING_X)
            .mb(metrics::SECTION_TITLE_PADDING_BOTTOM)
            .cursor_pointer()
            .text_size(metrics::FONT_SIZE_CAPTION)
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.text2)
            .hover(move |style| style.text_color(hover))
            .child(label)
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(metrics::SIDEBAR_CHEVRON_ICON_SIZE)
                .stroke(metrics::ICON_STROKE_CHEVRON),
            )
            .on_click(move |_, _, cx| {
                drive.update(cx, |drive, cx| drive.toggle_sidebar_section(cx));
            })
    }

    fn nav_list(children: Vec<AnyElement>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(metrics::NAV_LIST_GAP)
            .children(children)
    }

    fn view_item(&self, icon: IconName, view: View, cx: &mut Context<Self>) -> AnyElement {
        let key = view_title_key(&view).unwrap_or_default();
        let label = cx.env().t(key);
        self.nav_item(key.to_owned(), icon, label, view, None, cx)
            .into_any_element()
    }

    fn folder_items(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let folders = self.drive.read(cx).sidebar();
        let view = self.drive.read(cx).view().clone();
        let colors = cx.env().colors().clone();
        let tree_phase = self.drive.read(cx).tree_phase();
        let listing_phase = self.drive.read(cx).listing_phase();
        let tree_open = self.drive.read(cx).sidebar_open();
        if folders.is_empty() && tree_open && listing_phase == Phase::Skeleton {
            return vec![
                tree_skeleton(
                    &colors,
                    "skeleton-tree-roots",
                    metrics::SKELETON_TREE_ROOT_ROWS,
                    metrics::NAV_ITEM_HEIGHT,
                    metrics::SIDEBAR_TREE_PADDING_LEFT + metrics::SIDEBAR_CHEVRON_SIZE,
                )
                .into_any_element(),
            ];
        }
        (0..folders.len())
            .flat_map(|index| {
                let ancestors: Vec<FileId> = sidebar_ancestors(&folders, index)
                    .into_iter()
                    .cloned()
                    .collect();
                let folder = folders[index].clone();
                let placeholder = (folder.loading && tree_phase == Phase::Skeleton).then(|| {
                    let indent = metrics::SIDEBAR_TREE_PADDING_LEFT
                        + metrics::SIDEBAR_TREE_INDENT * (folder.depth + 1) as f32
                        + metrics::SIDEBAR_CHEVRON_SIZE;
                    tree_skeleton(
                        &colors,
                        "skeleton-tree-children",
                        metrics::SKELETON_TREE_ROWS,
                        metrics::NAV_ITEM_HEIGHT,
                        indent,
                    )
                    .into_any_element()
                });
                let target = folder.id.clone();
                let active = view == View::Folder(folder.id.clone());
                let (drive, to) = (self.drive.clone(), target.clone());
                let (soft, outline) = (colors.accent_soft, colors.accent_border);
                let row = self
                    .folder_row(folder, active, &colors, cx)
                    .can_drop(move |value, _, _| {
                        value
                            .downcast_ref::<DraggedEntries>()
                            .is_some_and(|dragged| {
                                let above: Vec<&FileId> = ancestors.iter().collect();
                                dragged.may_drop_on(&target, &above)
                            })
                    })
                    .drag_over::<DraggedEntries>(move |style, _, _, _| {
                        style.bg(soft).border_1().border_color(outline)
                    })
                    .on_drop::<DraggedEntries>(move |dragged, _, cx| {
                        drive.update(cx, |drive, cx| {
                            drive.move_to(dragged.ids.clone(), to.clone(), cx);
                        });
                    })
                    .into_any_element();
                std::iter::once(row).chain(placeholder)
            })
            .collect()
    }

    /// One folder of the tree: chevron, icon and name. The chevron only
    /// expands or collapses; the rest of the row opens the folder.
    fn folder_row(
        &self,
        folder: SidebarFolder,
        active: bool,
        colors: &Colors,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let indent =
            metrics::SIDEBAR_TREE_PADDING_LEFT + metrics::SIDEBAR_TREE_INDENT * folder.depth as f32;
        let view = View::Folder(folder.id.clone());
        let chevron_hover = colors.border;
        let chevron = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(metrics::SIDEBAR_CHEVRON_SIZE)
            .rounded(metrics::SIDEBAR_CHEVRON_RADIUS);
        let chevron = if folder.expandable {
            let id = folder.id.clone();
            chevron
                .id(format!("chevron-{}", folder.id))
                .text_color(colors.text2)
                .hover(move |style| style.bg(chevron_hover))
                .child(
                    Icon::new(if folder.expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(metrics::SIDEBAR_CHEVRON_ICON_SIZE)
                    .stroke(metrics::ICON_STROKE_CHEVRON),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let id = id.clone();
                    this.drive
                        .update(cx, |drive, cx| drive.toggle_sidebar_folder(id, cx));
                }))
                .into_any_element()
        } else {
            chevron.into_any_element()
        };
        div()
            .id(format!("folder-{}", folder.id))
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(metrics::NAV_ITEM_HEIGHT)
            .pl(indent)
            .pr(metrics::NAV_ITEM_PADDING_X)
            .rounded(metrics::RADIUS_CONTROL)
            .text_size(metrics::FONT_SIZE_BASE)
            .text_color(colors.text2)
            .cursor_pointer()
            .when(active, |item| {
                let (panel, text, border) = (colors.panel, colors.text, colors.border);
                item.bg(panel)
                    .text_color(text)
                    .font_weight(FontWeight::MEDIUM)
                    .shadow(ring(metrics::RING_WIDTH, border))
            })
            .when(!active, |item| {
                let (hover, text) = (colors.hover, colors.text);
                item.hover(move |style| style.bg(hover).text_color(text))
            })
            .child(chevron)
            .child(
                div()
                    .flex_none()
                    .ml(metrics::SIDEBAR_CHEVRON_GAP)
                    .child(Icon::new(IconName::Folder).stroke(metrics::ICON_STROKE)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(metrics::NAV_ITEM_GAP)
                    .truncate()
                    .child(folder.name),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.drive
                    .update(cx, |drive, cx| drive.navigate(view.clone(), cx));
            }))
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let colors = env.colors().clone();
        let popover = self.shell.read(cx).popover();
        let storage = storage_block(&self.drive, cx);
        let account = self.accounts.read(cx).active().cloned();
        let (name, email, photo) = account
            .map(|a| (a.name, a.email, a.avatar_url))
            .unwrap_or_default();

        let shell = self.shell.clone();
        let toggle_account = {
            let shell = shell.clone();
            move |_: &_, _: &mut Window, cx: &mut gpui_kit::App| {
                shell.update(cx, |shell, cx| shell.toggle_popover(Popover::Account, cx));
            }
        };
        let toggle_appearance = {
            let shell = shell.clone();
            move |_: &_, _: &mut Window, cx: &mut gpui_kit::App| {
                shell.update(cx, |shell, cx| {
                    shell.toggle_popover(Popover::Appearance, cx);
                });
            }
        };

        let lock_button = LockModel::global(cx).read(cx).available().then(|| {
            let (shell, lock) = (shell.clone(), LockModel::global(cx));
            IconButton::new("lock-now", IconName::Lock)
                .stroke(metrics::ICON_STROKE)
                .icon_size(metrics::ICON_SIZE_FOOTER_LOCK)
                .on_press(move |_: &_, _: &mut Window, cx: &mut gpui_kit::App| {
                    lock.update(cx, |lock, cx| lock.lock_now(&shell, cx));
                })
        });

        let hover = colors.hover;
        let account_row = div()
            .relative()
            .flex()
            .items_center()
            .gap(metrics::ACCOUNT_ROW_GAP)
            .pt(metrics::ACCOUNT_ROW_PADDING_TOP)
            .border_t_1()
            .border_color(colors.border)
            .child(
                div()
                    .id("account-switcher")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(metrics::ACCOUNT_BUTTON_GAP)
                    .p(metrics::ACCOUNT_BUTTON_PADDING)
                    .rounded(metrics::RADIUS_CONTROL)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        toggle_account(event, window, cx);
                    })
                    .child(Avatar::new(name.clone()).photo(photo.as_deref()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(metrics::FONT_SIZE_BASE)
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(metrics::FONT_SIZE_CAPTION)
                                    .text_color(colors.text2)
                                    .truncate()
                                    .child(email),
                            ),
                    ),
            )
            .children(lock_button)
            .child(
                IconButton::new("appearance", IconName::Palette)
                    .stroke(metrics::ICON_STROKE)
                    .selected(popover == Some(Popover::Appearance))
                    .on_press(toggle_appearance),
            )
            .when(popover == Some(Popover::Account), |row| {
                row.child(upward_popover(
                    self.shell.clone(),
                    Popover::Account,
                    AccountMenu::new(self.shell.clone(), self.accounts.clone()),
                ))
            })
            .when(popover == Some(Popover::Appearance), |row| {
                row.child(upward_popover(
                    self.shell.clone(),
                    Popover::Appearance,
                    AppearancePopover,
                ))
            });

        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(metrics::FOOTER_GAP)
            .pt(metrics::FOOTER_PADDING_TOP)
            .border_t_1()
            .border_color(colors.border)
            .children(update_card(cx))
            .children(storage)
            .child(account_row)
    }
}

/// Places `menu` above its anchor, left-aligned with it, and closes it on an
/// outside press.
fn upward_popover(
    shell: Entity<ShellState>,
    popover: Popover,
    menu: impl IntoElement,
) -> impl IntoElement {
    deferred(
        div()
            .absolute()
            .left_0()
            .bottom(relative(1.))
            .pb(metrics::POPOVER_GAP)
            .on_mouse_down_out(close_on_outside_press(shell, popover))
            .child(menu),
    )
}

impl Render for Sidebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env = cx.env();
        let width = env.config.layout.sidebar_width;
        let colors = env.colors().clone();
        let primary = vec![
            self.view_item(IconName::Clock, View::Recent, cx),
            self.view_item(IconName::Star, View::Starred, cx),
            self.view_item(IconName::Users, View::SharedWithMe, cx),
        ];
        let tree_open = self.drive.read(cx).sidebar_open();
        let folders = self.folder_items(cx);
        let more = vec![
            self.view_item(IconName::HardDrive, View::SharedDrives, cx),
            self.view_item(IconName::Trash, View::Trash, cx),
            self.view_item(IconName::Sparkles, View::Cleanup, cx),
        ];
        let env = cx.env();
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width as f32))
            .h_full()
            .px(metrics::SIDEBAR_PADDING_X)
            .pb(metrics::SIDEBAR_PADDING_BOTTOM)
            .child(self.logo(env))
            .child(self.actions(env))
            // Everything between the actions and the footer scrolls when the
            // tree is taller than the window; the footer stays in place.
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    // Spans the full sidebar width so the ring of the selected
                    // item is not clipped at the scroll edges.
                    .mx(-metrics::SIDEBAR_PADDING_X)
                    .child(
                        div()
                            .id("sidebar-scroll")
                            .flex()
                            .flex_col()
                            .size_full()
                            .px(metrics::SIDEBAR_PADDING_X)
                            .py(metrics::RING_WIDTH)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(Self::nav_list(primary))
                            .child(self.collapsible_title(
                                tree_open,
                                env.t("sidebar.my_drive"),
                                &colors,
                            ))
                            .child(Self::nav_list(folders))
                            .child(Self::section_title(env.t("sidebar.more"), &colors))
                            .child(Self::nav_list(more)),
                    )
                    .child(Scrollbar::vertical(&self.scroll)),
            )
            .child(self.footer(cx))
    }
}
