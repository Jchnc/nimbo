//! Nimbo, a native Google Drive file manager.

mod accounts;
mod actions;
mod app;
mod assets;
mod avatars;
mod bootstrap;
mod format;
mod placeholder;
mod services;
mod session;
mod state;
mod theme;
mod ui;
mod views;

fn main() -> anyhow::Result<()> {
    app::run()
}
