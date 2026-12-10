# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-10

Stage 1: window and authentication.

### Added

- GPUI window with a custom title bar on Windows and Linux and native window controls on
  macOS, including drag regions and maximize on double click.
- Sidebar, header and content panel following the approved design in the Oscuro, Medianoche
  and Claro themes.
- Appearance popover with three themes and seven accents, applied instantly and saved to
  `config.toml`.
- Google sign-in with OAuth 2.0 PKCE and a loopback redirect; refresh tokens stored in the OS
  keychain.
- Multiple accounts: add, switch and sign out from the account menu; sessions persist across
  restarts; session-expired dialog.
- Account avatars loaded from Google.
- Drive v3 client with retries and backoff, per-account SQLite cache with incremental sync, and
  the transfer engine, as groundwork for the next stages.

## [0.0.1] - 2026-12-10

Stage 0: foundations.

### Added

- Cargo workspace with crates for app, core, config, auth, drive-api, cache, transfer and
  platform, with shared dependency versions and lints.
- `core` crate: file entries, kind classification, filters, sorting, views and formatting helpers.
- `platform` crate: per-OS directories, shortcut labels and URL opening.
- `config` crate: loading and validation of default and user configuration, themes, accents,
  i18n catalogs (es, en) and keymap, with tests including a WCAG AA contrast check for every
  theme and accent combination.
- Bundled Geist and Geist Mono fonts, Lucide icons and window-control glyphs, with their
  licenses.
- GitHub Actions: CI on Windows, Ubuntu and macOS (format, clippy, tests, release build),
  cargo-deny, and a tag-triggered Windows release workflow.
- `rustfmt`, `clippy` and `cargo-deny` configuration.
- Documentation: README, CONTRIBUTING, architecture notes and Google Cloud setup guide.
- MIT license.

[Unreleased]: https://github.com/Jchnc/nimbo/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Jchnc/nimbo/compare/v0.0.1...v0.1.0
[0.0.1]: https://github.com/Jchnc/nimbo/releases/tag/v0.0.1
