# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

[Unreleased]: https://github.com/Jchnc/nimbo/compare/v0.0.1...HEAD
[0.0.1]: https://github.com/Jchnc/nimbo/releases/tag/v0.0.1
