# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.0] - 2026-12-10

File management, packaging and App Lock.

### Added

- View modes: table, compact table and a virtualized grid of cards, chosen with a switcher in the header and remembered in `[layout] view_mode` (`table`, `compact` or `grid`).
- Sorting from the table headers: click a column to sort by it and again to flip the direction; the active column shows an arrow. The grid has a sort button in its toolbar. The header sort button is gone.
- Marquee selection: drag over empty space to select what the rectangle touches (Ctrl or Shift adds to the selection, the list scrolls near its edges). Icon and name remain the handle for dragging entries to a folder.
- Arrow, Home, End and Page keys move the selection in every view mode (Left and Right in the grid); Shift extends it.
- A themed scrollbar on the file list and the sidebar. Themes gain `scrollbar_thumb` and `scrollbar_thumb_hover` colors.
- Nimbo app icon, and executable metadata (product name, version, description, copyright) shown in Explorer and the Task Manager.
- Windows installer (`nimbo-<version>-windows-x64.msi`): per-user, no administrator rights, Start menu shortcut, upgrades in place and uninstalls cleanly. Built with `cargo xtask msi`.
- Automatic updates for the installed copy: it checks the latest GitHub release after launch and every few hours, downloads the installer in the background, verifies its SHA-256 and offers "Restart and update" in the sidebar. Settings live in `[updates]` (`enabled`, `startup_delay_s`, `check_interval_h`); development builds and portable copies never update. The installer log is kept as `installer.log` beside the app logs.
- Nimbo remembers between launches the window position, size and maximized state, the active account, the last folder of each account, the expanded sidebar folders, the sort order and whether the details panel is open (`state.toml` in the config directory).
- Skeleton placeholders for every slow load: the grid view, details values, sidebar subfolders, the move dialog, the people list of the share dialog and the storage card. They appear only after a short delay and stay a minimum time, so fast loads never flash (`[loading] skeleton_delay_ms`, `skeleton_min_ms`).
- `[logging] retention_days` and `[state] save_debounce_ms` settings.
- Editable location bar (Ctrl+L or a click on the path): type a path, with folder suggestions and Tab completion, or paste a Drive link. A folder link opens the folder; a file link opens its folder with the file selected. Paths that cannot be followed show an inline error.
- Command palette (Ctrl+P): jump to any folder by name or path, or run a command (new folder, upload, go to a view, switch account, view mode, theme, accent, empty trash, search all of Drive). Recently used entries come first.
- Advanced search filters: modified date (today, last 7 or 30 days, this year), owner (me or other people) and search inside files, combined with the type filter and shown as removable chips above the list. Settings live in `[navigation]`.
- Drag files and folders from the list to Explorer or the desktop to download them. They stream from Drive while Windows copies them, nothing is staged on disk, and Google Docs, Sheets and Slides are exported in the configured format (`[drag_out]`).
- App Lock: protect each account with a Nimbo password, and Windows Hello or Touch ID where available. A locked account shows nothing of its content (no names, thumbnails or notifications), and its local data is useless without the key: the cache is encrypted with SQLCipher and the Google sign-in is sealed in the system keychain. It is off by default; turn it on from "Seguridad y bloqueo…" in the account menu, or from the offer after a first sign-in.
- It locks when Nimbo opens, after a chosen idle time, when the computer locks or sleeps, optionally when minimized, and on demand from the sidebar, `Ctrl+Shift+L` / `Cmd+Shift+L` or the command palette ("Bloquear todas las cuentas" locks every account). Strict mode also forgets the key and pauses sync until the next unlock.
- Wrong passwords make the next try wait progressively longer, and local data can optionally be erased after a number of failures. A forgotten password is solved by erasing that account's local data and signing in to Google again; nothing on Drive is affected. Settings live in `[lock]`.
- "Liberar espacio" view: the largest files and groups of identical files (same content), with how much each would free, a "select copies" shortcut that keeps the oldest of each group, and a confirmation before moving them to the trash. It opens from the sidebar, the command palette and a link under the storage card (`[cleanup]`).

### Fixed

- The selection bar no longer panics when a selection disables one of its actions.
- Deep paths no longer overflow the header: the breadcrumb measures its room and folds the folders farthest from the open one behind a "…" menu, and names too long for it are cut short. The search box narrows before the path does.
- Size and Modified keep a minimum width in narrow windows; Name and Type give up room instead.
- A divider separates the sidebar tree from the storage and account footer.
- The window controls stay in place in narrow windows: the toolbar gives up room instead, and the search box narrows before the title is cut short.
- The selected sidebar item is no longer clipped at the edges of the scrolling area.
- The selection bar fits narrow lists: when its labels do not fit, buttons become icons with tooltips, and as a last resort the count drops its noun.
- Dialog backdrops no longer cover the window controls.
- Logs no longer include local file paths or file names when a transfer fails.
- A saved window that no longer fits any display, a folder deleted since the last launch or a corrupt state file falls back to the defaults instead of failing.

### Changed

- Log files rotate daily and only the newest `retention_days` are kept.
- The filter menu has two columns and stays open while filters are combined.
- Building on Windows needs a native Perl (Strawberry Perl) for the vendored OpenSSL behind SQLCipher; NASM is optional and makes the encrypted cache faster. Release builds install both.
- The cache gains two indexes (migration 002) for the largest and duplicate file queries. Earlier versions of Nimbo cannot open a cache upgraded by this one.
- Escape or closing a dialog returns the keyboard to the file list.
- Opening a folder keeps the previous listing until the new one arrives, or until its skeleton is due, instead of flashing an empty list.
- Releases publish the installer and its `.sha256` next to the portable zip, which is now named after the version without the `v` (`nimbo-0.3.0-windows-x64.zip`). The release workflow fails when the tag does not match the workspace version.
- "Empty trash" moves from the header to a notice above a non-empty trash that also says how long items stay there.
- The storage card shows the amount used out of the quota with its percentage, the bar, the categories from largest to smallest and the free space apart.
- File-type icons replace the extension tags: a tinted page with a Lucide glyph per type (PDF, spreadsheet, presentation, code, executable, font, design, 3D, archive, media and more), a users glyph on shared folders and an arrow badge on shortcuts. Themes gain `pdf`, `sheet`, `slides`, `code`, `exec`, `font` and `design` file-type colors.

## [0.2.0] - 2026-12-10

Stage 2: navigation and cache.

### Added

- Per-account services: SQLite metadata cache, initial indexing and incremental sync through
  the Drive Changes API, polled periodically and on window focus or F5.
- Virtualized file table with folders first, type labels, relative dates and sizes.
- Navigation: sidebar folder tree, breadcrumb, back and forward history per account (also
  Alt+Left/Right and mouse side buttons), Backspace to the parent folder.
- Views: My Drive, Recent, Starred, Shared with me, Shared drives and Trash.
- Sorting, type filters with counts, instant search in the current folder and drive-wide
  search on Enter.
- Selection with click, Ctrl, Shift and Ctrl+A; details panel for none, one or several items.
- Empty, loading and error states; real storage quota in the sidebar.
- Transfers popover, drag-and-drop overlay and native upload dialog, backed by the transfer
  engine with persisted sessions.

### Fixed

- The storage quota is recovered when sync events are missed during the first indexing.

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

[Unreleased]: https://github.com/Jchnc/nimbo/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/Jchnc/nimbo/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Jchnc/nimbo/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Jchnc/nimbo/compare/v0.0.1...v0.1.0
[0.0.1]: https://github.com/Jchnc/nimbo/releases/tag/v0.0.1
