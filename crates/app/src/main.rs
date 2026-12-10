//! Nimbo, a native Google Drive file manager.

mod account_services;
mod accounts;
mod actions;
mod app;
mod assets;
mod avatars;
mod bootstrap;
#[cfg(debug_assertions)]
mod dev_fixture;
mod drive_model;
mod format;
mod listing;
mod navigation;
mod selection;
mod services;
mod session;
mod shared_drives;
mod snapshot;
mod state;
mod theme;
mod transfer_text;
mod transfers_model;
mod ui;
mod views;

fn main() -> anyhow::Result<()> {
    app::run()
}
