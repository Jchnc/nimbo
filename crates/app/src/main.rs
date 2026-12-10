//! Nimbo, a native Google Drive file manager.

mod account_services;
mod accounts;
mod actions;
mod app;
mod assets;
mod avatars;
mod bootstrap;
mod commands;
#[cfg(debug_assertions)]
mod dev_fixture;
mod dragging;
mod drive_model;
mod folder_tree;
mod format;
mod geometry;
mod list_nav;
mod listing;
mod loading;
mod navigation;
mod selection;
mod services;
mod session;
mod shared_drives;
mod sidebar_tree;
mod snapshot;
mod state;
mod state_map;
mod state_store;
mod storage;
mod theme;
mod transfer_text;
mod transfers_model;
mod ui;
mod views;

fn main() -> anyhow::Result<()> {
    app::run()
}
