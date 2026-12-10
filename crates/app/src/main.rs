//! Nimbo, a native Google Drive file manager.

// Release builds are GUI programs; debug builds keep a console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account_services;
mod accounts;
mod actions;
mod app;
mod assets;
mod avatars;
mod bootstrap;
mod cleanup;
mod commands;
#[cfg(debug_assertions)]
mod dev_fixture;
mod drag_out;
mod dragging;
mod drive_model;
mod folder_tree;
mod format;
mod geometry;
mod list_nav;
mod listing;
mod loading;
mod lock;
mod navigation;
mod palette;
mod path_bar;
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
mod updates_model;
mod views;

fn main() -> anyhow::Result<()> {
    app::run()
}
