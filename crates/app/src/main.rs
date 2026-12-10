//! Nimbo, a native Google Drive file manager.

mod accounts;
mod actions;
mod app;
mod assets;
mod bootstrap;
mod demo;
mod format;
mod state;
mod theme;
mod ui;
mod views;

fn main() -> anyhow::Result<()> {
    app::run()
}
