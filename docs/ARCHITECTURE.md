# Architecture

See [PLAN.md](PLAN.md) for the full specification. This document summarizes the structure.

## Crates

| Crate | Responsibility |
|---|---|
| `app` | Binary. GPUI window, views, UI state. Only place that depends on the UI stack. |
| `core` | Shared domain types (`FileEntry`, `AccountId`, paths, errors). No I/O. |
| `config` | Loads and validates app metadata, default and user config, themes, accents, i18n catalogs and keymap. |
| `auth` | OAuth 2.0 PKCE with loopback redirect, token refresh, keyring storage, multi-account. |
| `drive-api` | Drive v3 HTTP client (reqwest/serde), retries and backoff. |
| `cache` | Per-account SQLite: schema, migrations, queries, Changes API sync. |
| `transfer` | Queue, resumable uploads, ranged downloads, session persistence. |
| `platform` | OS differences: directories, title bar, opening URLs. |

Dependency direction: `app` depends on everything; `core` depends on nothing internal;
`config`, `drive-api`, `cache`, `transfer`, `auth` depend on `core`; `platform` is used by the
crates that need OS behavior.

## Data flow

```
        commands                      events
  UI  ------------>  services  ------------->  UI
   ^                 (sync, transfer,            |
   |                  actions)                   |
   |   queries            |                      |
   +------ cache <--------+  (writes)            |
             ^                                   |
             |            drive-api <--- network
```

- The UI never calls the network. It reads the cache (instant local queries) and sends
  commands to background services.
- Services call `drive-api`, write results to the cache and publish events; the UI refreshes
  when it receives them.
- Per-account sync: initial paginated `files.list` plus `changes.getStartPageToken`, then
  periodic `changes.list` and a sync on window focus. The open folder is fetched directly
  while the first index is running.
- Actions are optimistic: update the cache, call the API, revert and notify on failure.

## Authentication

Installed-app OAuth 2.0 with PKCE and a `http://127.0.0.1:<random port>` redirect, using the
system browser (no WebView). Scopes: `drive`, `openid`, `email`, `profile`. Refresh tokens are
stored in the OS keyring (one entry per account); the account list (`accounts.toml`) holds no
tokens. An `invalid_grant` response marks the account as expired and prompts for sign-in.
Client credentials resolve from user config, then environment, then compile-time values.

## Transfer engine

A global queue with configurable concurrency. Uploads above a size threshold use Drive's
resumable protocol with chunked `PUT`s (multiples of 256 KiB, double-buffered reads), backoff
with jitter on 5xx/429/network errors, and session URI plus offset persisted in SQLite so they
resume after a restart. MD5 is computed while reading and compared to the server's checksum.
Downloads use `alt=media`, split into parallel range requests for large files, written to a
temporary file and renamed on completion. Native Google files are exported per config. States:
`queued`, `active`, `paused`, `done`, `error`, `canceled`.

## Cache schema

SQLite per account at `<data_dir>/accounts/<id>/cache.db`, with versioned migrations:

- `files`: id, name, mime type, parent, size, md5, times, owner, starred, trashed, shared,
  shortcut target, icon kind; indexes on parent, name (NOCASE), modified time, starred,
  trashed, shared.
- `sync_state`: key/value (`start_page_token`, `initial_sync_done`, `last_sync_at`).
- `transfers`: transfer queue and resumable session state.

## Configuration layering

`assets/default-config.toml` (embedded) is overridden by the user's `config.toml`. Themes
(`assets/themes/*.toml`), accents (`assets/accents.toml`), the keymap and i18n catalogs are
data files embedded in the binary. Code refers to token names only; a test verifies WCAG AA
contrast for every theme and accent pair.

## Internationalization

`assets/i18n/es.toml` (default) and `en.toml`. All visible text is looked up by key. A test
asserts both files have identical keys.

## Platform isolation

OS-specific behavior (paths via `directories`, window controls versus native traffic lights,
opening URLs, shortcut modifier) is confined to the `platform` crate and small `cfg` blocks in
`app`. The code builds on Windows, Ubuntu and macOS in CI.
