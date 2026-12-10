//! The command palette (Ctrl+P): one input that finds the folders of the
//! account by name and path and runs commands, with what was used lately
//! first.
//!
//! The folders are read from the cache once, when the palette opens, and
//! matched on the background executor after a short quiet time, so typing
//! stays smooth with tens of thousands of them.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{IndentInline, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, IntoElement, MouseButton, ScrollHandle,
    Task, Window, div,
};
use nimbo_cache::CacheDb;
use nimbo_config::ViewMode;
use nimbo_core::View;
use nimbo_platform::shortcut_label;

use super::dialog::DialogHost;
use super::transfers::choose_and_upload;
use crate::account_services::ActiveAccount;
use crate::accounts::AccountsModel;
use crate::assets::IconName;
use crate::drive_model::DriveModel;
use crate::lock::LockModel;
use crate::palette::{
    FolderHit, FolderIndex, Hit, Labeled, PaletteCommand, RecentKey, Recents, rank,
};
use crate::services::Services;
use crate::state::{Dialog, ShellState};
use crate::theme::{Env, EnvExt, apply_appearance, save_view_mode};
use crate::ui::components::{Icon, Kbd, Menu, folder_glyph};
use crate::ui::metrics;

/// The cache key under which each account keeps what the palette last opened.
const RECENTS_KEY: &str = "palette_recent";

/// The views offered as "Go to …", with the key of their name.
const PLACES: [(View, &str); 7] = [
    (View::MyDriveRoot, "sidebar.my_drive"),
    (View::Recent, "sidebar.recent"),
    (View::Starred, "sidebar.starred"),
    (View::SharedWithMe, "sidebar.shared_with_me"),
    (View::SharedDrives, "sidebar.shared_drives"),
    (View::Trash, "sidebar.trash"),
    (View::Cleanup, "cleanup.title"),
];

const VIEW_MODES: [(ViewMode, &str); 3] = [
    (ViewMode::Table, "palette.view_table"),
    (ViewMode::Compact, "palette.view_compact"),
    (ViewMode::Grid, "palette.view_grid"),
];

/// What the cache tells the palette when it opens.
struct Loaded {
    index: FolderIndex,
    recents: Recents,
}

struct CommandPalette {
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    accounts: Entity<AccountsModel>,
    /// Where the keyboard goes when the palette closes.
    list_focus: FocusHandle,
    input: Entity<InputState>,
    commands: Vec<Labeled>,
    /// `None` until the cache has been read.
    index: Option<Arc<FolderIndex>>,
    recents: Recents,
    /// The folders matching the query, as the background search found them.
    folders: Vec<FolderHit>,
    hits: Vec<Hit>,
    selected: usize,
    scroll: ScrollHandle,
    /// The debounced folder search in flight; dropping it abandons it.
    search: Option<Task<()>>,
}

pub fn open(
    shell: Entity<ShellState>,
    drive: Entity<DriveModel>,
    accounts: Entity<AccountsModel>,
    list_focus: FocusHandle,
    window: &mut Window,
    cx: &mut Context<DialogHost>,
) -> AnyView {
    cx.new(|cx| CommandPalette::new(shell, drive, accounts, list_focus, window, cx))
        .into()
}

impl CommandPalette {
    fn new(
        shell: Entity<ShellState>,
        drive: Entity<DriveModel>,
        accounts: Entity<AccountsModel>,
        list_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = cx.env().t("palette.placeholder");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.typed(cx),
                InputEvent::PressEnter { .. } => this.activate(this.selected, window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            },
        )
        .detach();
        // The field is only drawn once this frame is done, and a field that is
        // not on screen cannot take the focus.
        let field = input.clone();
        window.on_next_frame(move |window, cx| {
            field.update(cx, |input, cx| input.focus(window, cx));
        });
        let lock_available = LockModel::global(cx).read(cx).available();
        let commands = commands(cx.env(), accounts.read(cx), lock_available);
        let mut palette = Self {
            shell,
            drive,
            accounts,
            list_focus,
            input,
            commands,
            index: None,
            recents: Recents::default(),
            folders: Vec::new(),
            hits: Vec::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            search: None,
        };
        palette.refresh_hits(cx);
        palette.load(cx);
        palette
    }

    /// Reads the folders and what was used lately from the cache.
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(db) = active_db(cx) else { return };
        let root_label = cx.env().t("sidebar.my_drive");
        let limit = self.recent_limit(cx);
        let read = cx.global::<Services>().spawn(async move {
            db.call(move |db| {
                Ok((
                    db.folder_rows()?,
                    db.root_id()?,
                    db.state(RECENTS_KEY)?.unwrap_or_default(),
                ))
            })
            .await
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok((rows, root, recents))) = read.await else {
                return;
            };
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    Loaded {
                        index: FolderIndex::build(rows, root.as_ref(), &root_label),
                        recents: Recents::from_text(&recents, limit),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.index = Some(Arc::new(loaded.index));
                this.recents = loaded.recents;
                this.typed(cx);
            })
            .ok();
        })
        .detach();
    }

    fn recent_limit(&self, cx: &App) -> usize {
        cx.env().config.navigation.palette_recent as usize
    }

    fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The text changed: rank what is known now and, after a quiet moment,
    /// look the folders up.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.selected = 0;
        let query = self.query(cx);
        self.search = None;
        if query.trim().is_empty() {
            self.folders.clear();
            self.refresh_hits(cx);
            return;
        }
        self.refresh_hits(cx);
        let Some(index) = self.index.clone() else {
            return;
        };
        let navigation = &cx.env().config.navigation;
        let debounce = Duration::from_millis(navigation.palette_debounce_ms);
        let limit = navigation.palette_results as usize;
        self.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(debounce).await;
            let found = cx
                .background_executor()
                .spawn(async move { index.search(&query, limit) })
                .await;
            this.update(cx, |this, cx| {
                this.folders = found;
                this.selected = 0;
                this.refresh_hits(cx);
            })
            .ok();
        }));
    }

    fn refresh_hits(&mut self, cx: &mut Context<Self>) {
        let limit = cx.env().config.navigation.palette_results as usize;
        let query = self.query(cx);
        let folders = if query.trim().is_empty() {
            Vec::new()
        } else {
            self.folders.clone()
        };
        self.hits = rank(
            &self.commands,
            folders,
            self.index.as_deref(),
            &self.recents,
            &query,
            limit,
        );
        self.selected = self.selected.min(self.hits.len().saturating_sub(1));
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.hits.len();
        if count == 0 {
            return;
        }
        self.selected = if forward {
            (self.selected + 1) % count
        } else {
            (self.selected + count - 1) % count
        };
        self.scroll
            .scroll_to_item(self.child_position(self.selected));
        cx.notify();
    }

    /// Where the hit at `index` sits among the children of the list, which
    /// has a caption before each group when there is no query.
    fn child_position(&self, index: usize) -> usize {
        let captions = self
            .sections()
            .iter()
            .filter(|(first, _)| *first <= index)
            .count();
        index + captions
    }

    /// The index of the first hit of each group, with its caption key. Only
    /// the empty query has groups.
    fn sections(&self) -> Vec<(usize, &'static str)> {
        let Some(first) = self.hits.first() else {
            return Vec::new();
        };
        if !matches!(first, Hit::Command { .. } | Hit::Folder { .. })
            || self
                .hits
                .iter()
                .any(|hit| matches!(hit, Hit::SearchEverywhere(_)))
        {
            return Vec::new();
        }
        let mut sections = Vec::new();
        if first.is_recent() {
            sections.push((0, "palette.recent"));
        }
        if let Some(index) = self.hits.iter().position(|hit| !hit.is_recent()) {
            sections.push((index, "palette.commands"));
        }
        sections
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.close_dialog(cx));
        window.focus(&self.list_focus, cx);
    }

    /// Runs the hit at `index` and closes the palette.
    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(index).cloned() else {
            return;
        };
        self.close(window, cx);
        match hit {
            Hit::Command { index, .. } => {
                let command = self.commands[index].command.clone();
                self.remember(RecentKey::Command(command.id()), cx);
                self.run(command, cx);
            }
            Hit::Folder { hit, .. } => {
                self.remember(RecentKey::Folder(hit.id.clone()), cx);
                self.drive
                    .update(cx, |drive, cx| drive.navigate(View::Folder(hit.id), cx));
            }
            Hit::SearchEverywhere(query) => {
                self.drive
                    .update(cx, |drive, cx| drive.search_for(query, cx));
            }
        }
    }

    fn run(&self, command: PaletteCommand, cx: &mut Context<Self>) {
        let (shell, drive) = (self.shell.clone(), self.drive.clone());
        match command {
            PaletteCommand::NewFolder => drive.update(cx, |drive, cx| drive.request_new_folder(cx)),
            PaletteCommand::UploadFiles => choose_and_upload(shell, false, cx),
            PaletteCommand::UploadFolder => choose_and_upload(shell, true, cx),
            PaletteCommand::Go(view) => drive.update(cx, |drive, cx| drive.navigate(view, cx)),
            PaletteCommand::SwitchAccount(id) => self
                .accounts
                .update(cx, |accounts, cx| accounts.request_switch(id, cx)),
            PaletteCommand::ToggleDetails => {
                shell.update(cx, |shell, cx| shell.toggle_details(cx));
            }
            PaletteCommand::ViewMode(mode) => {
                shell.update(cx, |shell, cx| shell.set_view_mode(mode, cx));
                save_view_mode(mode, cx);
            }
            PaletteCommand::Theme(theme) => {
                let accent = cx.env().palette().accent_id.clone();
                apply_appearance(&theme, &accent, cx);
            }
            PaletteCommand::Accent(accent) => {
                let theme = cx.env().palette().theme_id.clone();
                apply_appearance(&theme, &accent, cx);
            }
            PaletteCommand::EmptyTrash => {
                drive.update(cx, |drive, cx| drive.request_empty_trash(cx));
            }
            PaletteCommand::LockNow => {
                let lock = LockModel::global(cx);
                lock.update(cx, |lock, cx| lock.lock_now(&shell, cx));
            }
            PaletteCommand::LockAll => {
                LockModel::global(cx).update(cx, |lock, cx| lock.lock_all(cx));
            }
            PaletteCommand::Security => {
                let Some(account) = self.accounts.read(cx).active_id().cloned() else {
                    return;
                };
                shell.update(cx, |shell, cx| {
                    shell.show_dialog(Dialog::Security { account }, cx);
                });
            }
        }
    }

    /// Puts `key` first among the recents and saves them with the account.
    fn remember(&mut self, key: RecentKey, cx: &mut Context<Self>) {
        let limit = self.recent_limit(cx);
        self.recents.touch(key, limit);
        let Some(db) = active_db(cx) else { return };
        let text = self.recents.to_text();
        // Saving is not awaited: nothing depends on it.
        drop(cx.global::<Services>().spawn(async move {
            if let Err(error) = db.call(move |db| db.set_state(RECENTS_KEY, &text)).await {
                tracing::warn!(%error, "could not save the palette's recent entries");
            }
        }));
    }

    fn row(&self, index: usize, hit: &Hit, cx: &mut Context<Self>) -> AnyElement {
        let env = cx.env();
        let colors = env.colors();
        let selected = index == self.selected;
        let (icon, title, detail, shortcut) = match hit {
            Hit::Command { index, .. } => {
                let labeled = &self.commands[*index];
                (
                    Glyph::Icon(icon_of(&labeled.command)),
                    labeled.label.clone(),
                    None,
                    shortcut_of(env, &labeled.command),
                )
            }
            Hit::Folder { hit, .. } => (
                Glyph::Folder,
                hit.name.clone(),
                Some(hit.parent_path.clone()),
                None,
            ),
            Hit::SearchEverywhere(query) => (
                Glyph::Icon(IconName::Search),
                env.t_with("palette.search_everywhere", &[("query", query)]),
                None,
                None,
            ),
        };
        div()
            .id(("palette-row", index))
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::PALETTE_ROW_GAP)
            .w_full()
            .h(metrics::PALETTE_ROW_HEIGHT)
            .px(metrics::PALETTE_ROW_PADDING_X)
            .rounded(metrics::RADIUS_MENU_ITEM)
            .cursor_pointer()
            .when(selected, |row| row.bg(colors.accent_soft))
            .when(!selected, |row| row.hover(|style| style.bg(colors.hover)))
            // The field keeps the keyboard focus while a row is clicked.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, window, cx| this.activate(index, window, cx)))
            .child(match icon {
                Glyph::Folder => folder_glyph(
                    colors,
                    metrics::FOLDER_GLYPH_HEIGHT,
                    metrics::ICON_STROKE_ROW_FOLDER,
                )
                .into_any_element(),
                Glyph::Icon(icon) => Icon::new(icon)
                    .size(metrics::ICON_SIZE_SMALL)
                    .color(if selected {
                        colors.accent_text
                    } else {
                        colors.text2
                    })
                    .into_any_element(),
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(metrics::PALETTE_ROW_GAP)
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(selected, |title| title.text_color(colors.accent_text))
                            .child(title),
                    )
                    .children(detail.map(|path| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(metrics::FONT_SIZE_SMALL)
                            .text_color(colors.text3)
                            .child(path)
                    })),
            )
            .children(shortcut.map(Kbd::new))
            .into_any_element()
    }

    fn caption(key: &str, first: bool, env: &Env) -> AnyElement {
        div()
            .flex_none()
            .px(metrics::PALETTE_ROW_PADDING_X)
            .pt(if first {
                metrics::MENU_TITLE_PADDING_TOP
            } else {
                metrics::PALETTE_SECTION_PADDING_TOP
            })
            .pb(metrics::MENU_TITLE_PADDING_BOTTOM)
            .text_size(metrics::FONT_SIZE_CAPTION)
            .text_color(env.colors().text2)
            .child(env.t(key))
            .into_any_element()
    }

    fn footer(env: &Env) -> impl IntoElement {
        let colors = env.colors();
        let hint = |keys: &'static str, label: String| {
            div()
                .flex()
                .items_center()
                .gap(metrics::SEARCH_GAP)
                .child(Kbd::new(keys))
                .child(label)
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::PALETTE_FOOTER_GAP)
            .h(metrics::PALETTE_FOOTER_HEIGHT)
            .px(metrics::PALETTE_INPUT_PADDING_X)
            .border_t_1()
            .border_color(colors.border)
            .text_size(metrics::FONT_SIZE_CAPTION)
            .text_color(colors.text3)
            .child(hint("↑↓", env.t("palette.hint_navigate")))
            .child(hint("↵", env.t("palette.hint_open")))
            .child(hint("Esc", env.t("palette.hint_close")))
    }
}

enum Glyph {
    Folder,
    Icon(IconName),
}

impl Render for CommandPalette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.env().colors().clone();
        let sections = self.sections();
        let mut rows = Vec::with_capacity(self.hits.len() + sections.len());
        let hits = self.hits.clone();
        for (index, hit) in hits.iter().enumerate() {
            if let Some((position, key)) = sections.iter().find(|(first, _)| *first == index) {
                rows.push(Self::caption(key, *position == 0, cx.env()));
            }
            rows.push(self.row(index, hit, cx));
        }
        let field = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(metrics::PALETTE_INPUT_GAP)
            .h(metrics::PALETTE_INPUT_HEIGHT)
            .px(metrics::PALETTE_INPUT_PADDING_X)
            .border_b_1()
            .border_color(colors.border)
            // The text input lets these bindings through, since a single line
            // has no use for them; here they move through the results.
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &IndentInline, _, cx| this.step(true, cx)))
            .child(
                Icon::new(IconName::Search)
                    .size(metrics::ICON_SIZE_SMALL)
                    .stroke(metrics::ICON_STROKE_HEADER)
                    .color(colors.text3),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .p_0()
                        .text_size(metrics::FONT_SIZE_BASE),
                ),
            );
        Menu::new()
            .w(metrics::PALETTE_WIDTH)
            .max_w_full()
            .p_0()
            .rounded(metrics::RADIUS_PANEL)
            .child(field)
            .child(
                div()
                    .id("palette-results")
                    .flex()
                    .flex_col()
                    .max_h(metrics::PALETTE_LIST_MAX_HEIGHT)
                    .p(metrics::PALETTE_LIST_PADDING)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .child(Self::footer(cx.env()))
    }
}

fn active_db(cx: &App) -> Option<CacheDb> {
    cx.try_global::<ActiveAccount>()
        .map(|account| account.services.db().clone())
}

/// Every command the palette offers for the current account and settings.
fn commands(env: &Env, accounts: &AccountsModel, lock_available: bool) -> Vec<Labeled> {
    let mut commands = vec![
        Labeled::new(PaletteCommand::NewFolder, env.t("palette.new_folder")),
        Labeled::new(PaletteCommand::UploadFiles, env.t("palette.upload_files")),
        Labeled::new(PaletteCommand::UploadFolder, env.t("palette.upload_folder")),
    ];
    for (view, key) in PLACES {
        let label = env.t_with("palette.go_to", &[("place", &env.t(key))]);
        commands.push(Labeled::new(PaletteCommand::Go(view), label));
    }
    let active = accounts.active_id();
    for account in accounts.accounts() {
        if Some(&account.id) != active {
            let label = env.t_with("palette.switch_account", &[("email", &account.email)]);
            commands.push(Labeled::new(
                PaletteCommand::SwitchAccount(account.id.clone()),
                label,
            ));
        }
    }
    commands.push(Labeled::new(
        PaletteCommand::ToggleDetails,
        env.t("palette.toggle_details"),
    ));
    for (mode, key) in VIEW_MODES {
        commands.push(Labeled::new(PaletteCommand::ViewMode(mode), env.t(key)));
    }
    let palette = env.palette();
    for theme in env
        .catalog
        .themes()
        .iter()
        .filter(|t| t.id != palette.theme_id)
    {
        let label = env.t_with("palette.theme", &[("name", &env.t(&theme.name_key))]);
        commands.push(Labeled::new(PaletteCommand::Theme(theme.id.clone()), label));
    }
    for accent in env
        .catalog
        .accents()
        .iter()
        .filter(|a| a.id != palette.accent_id)
    {
        let label = env.t_with("palette.accent", &[("name", &env.t(&accent.name_key))]);
        commands.push(Labeled::new(
            PaletteCommand::Accent(accent.id.clone()),
            label,
        ));
    }
    commands.push(Labeled::new(
        PaletteCommand::EmptyTrash,
        env.t("palette.empty_trash"),
    ));
    if lock_available {
        commands.push(Labeled::new(
            PaletteCommand::LockNow,
            env.t("palette.lock_now"),
        ));
        commands.push(Labeled::new(
            PaletteCommand::LockAll,
            env.t("palette.lock_all"),
        ));
        commands.push(Labeled::new(
            PaletteCommand::Security,
            env.t("palette.security"),
        ));
    }
    commands
}

fn icon_of(command: &PaletteCommand) -> IconName {
    match command {
        PaletteCommand::NewFolder => IconName::FolderPlus,
        PaletteCommand::UploadFiles | PaletteCommand::UploadFolder => IconName::Upload,
        PaletteCommand::Go(view) => match view {
            View::Recent => IconName::Clock,
            View::Starred => IconName::Star,
            View::SharedWithMe => IconName::Users,
            View::SharedDrives => IconName::HardDrive,
            View::Trash => IconName::Trash,
            View::Cleanup => IconName::Sparkles,
            View::MyDriveRoot | View::Folder(_) => IconName::Cloud,
        },
        PaletteCommand::SwitchAccount(_) => IconName::UserPlus,
        PaletteCommand::ToggleDetails => IconName::PanelRight,
        PaletteCommand::ViewMode(ViewMode::Table) => IconName::List,
        PaletteCommand::ViewMode(ViewMode::Compact) => IconName::AlignJustify,
        PaletteCommand::ViewMode(ViewMode::Grid) => IconName::LayoutGrid,
        PaletteCommand::Theme(_) | PaletteCommand::Accent(_) => IconName::Palette,
        PaletteCommand::EmptyTrash => IconName::Trash,
        PaletteCommand::LockNow | PaletteCommand::LockAll => IconName::Lock,
        PaletteCommand::Security => IconName::ShieldCheck,
    }
}

/// The key binding to show beside a command that has one.
fn shortcut_of(env: &Env, command: &PaletteCommand) -> Option<String> {
    let action = match command {
        PaletteCommand::NewFolder => "new_folder",
        PaletteCommand::ToggleDetails => "toggle_details",
        PaletteCommand::LockNow => "lock_now",
        _ => return None,
    };
    let keystroke = env.keymap.keystrokes(action)?.first()?;
    Some(shortcut_label(env.os, keystroke))
}
