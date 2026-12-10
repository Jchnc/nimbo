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
| `cache` | Per-account SQLite (SQLCipher when the App Lock is on): schema, migrations, queries, Changes API sync. |
| `vault` | App Lock keys: password-wrapped account key, Argon2id, unlock throttling. No UI, no I/O beyond `vault.toml`. |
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

## Session state

`<config_dir>/state.toml` remembers what the user would expect to find again: window bounds and
maximized flag, the active account, the last view or folder and the unfolded sidebar folders of each
account, the details panel and the sort order. It holds identifiers and layout only, never
credentials. The view mode stays in `config.toml`.

The model, validation and atomic writing live in `nimbo-config` (`session_state`); the app keeps the
in-memory copy in `state_store`, writes it debounced (`[state] save_debounce_ms`) on a background
thread and flushes it on quit. A missing or corrupt file means defaults and a warning. Window bounds
that no longer fit a display or the minimum size, an account that is gone, and a folder the cache no
longer knows (or that is in the trash) fall back to the defaults, My Drive for the folder.

Debug builds run against a fixture with a separate `state.fixture.toml`, so development never
touches the state of real accounts.

## Loading placeholders

Every asynchronous load has a skeleton in the style of `views/skeleton.rs`, sized like the content
that replaces it. `loading::Gate` decides when it shows: only after the load has run for
`[loading] skeleton_delay_ms`, and then for at least `skeleton_min_ms`, so fast loads never flash
and shown skeletons never blink. Where there is something to keep on screen (navigating to a cached
folder) it stays until the new content arrives or the skeleton is due; where there is nothing (an
account switch) the skeleton shows at once.

In debug builds `NIMBO_DEBUG_LATENCY_MS` delays every job of the services runtime, which makes these
states easy to look at against the fixture.

## App Lock

An account can be protected by the App Lock (opt-in, per account, off by default). A protected
account shows nothing (file names, folders, thumbnails) until the user enters the Nimbo password or
uses the platform's biometrics. The `vault` crate manages the keys; `cache` and `auth` use them.

### Key hierarchy

```
  password ──Argon2id(salt, m/t/p)──> password key ──┐
                                                     ├─ XChaCha20-Poly1305 ──> wrapped account key
  platform biometrics (opaque blob, Windows Hello /  │                          (vault.toml)
  Touch ID, provided by `platform`) ─────────────────┘
                                                account key (32 random bytes)
                                                        │ HKDF-SHA-256, one label per use
                                  ┌─────────────────────┼─────────────────────┐
                              "cache"               "token"               "files"
                       SQLCipher raw key      sealed refresh token     reserved (thumbnails,
                       of cache.db            in the OS keychain       avatars)
```

- The **account key** is random and never derived from the password, so changing the password
  re-wraps 32 bytes instead of re-encrypting the cache. It exists unwrapped only in memory
  (`AccountKey`, wiped on drop, never printed or logged) while the account is unlocked.
- `<data_dir>/accounts/<id>/vault.toml` holds the format version, the Argon2id parameters and salt,
  the wrapped key (XChaCha20-Poly1305, random 192-bit nonce, associated data binding format version,
  slot and account id), a key check value, the optional biometric blob and the failed-attempt state.
  It is written atomically (temp file and rename). Nothing in it helps without the password.
- Argon2id defaults are 256 MiB, 3 passes and 1 lane, about 0.4 s on a current desktop CPU (the
  `kdf_calibrate` example measures it). The parameters are stored in the file, so they can be raised
  later; values read from disk are bounded so a tampered file cannot demand gigabytes.
- The cache is an **SQLCipher 4** database (AES-256-CBC with an HMAC-SHA-512 per page). The key is
  passed as a raw key (`PRAGMA key = "x'<hex>'"`) on both the writer and the reader connection, so
  SQLCipher skips its own PBKDF2. The WAL is encrypted too. Enabling the lock converts the file with
  `sqlcipher_export` into a temporary file and renames it over the original; the original stays valid
  until the rename, so an interruption never loses the cache. Disabling converts it back.
- The Google **refresh token** is stored in the keychain as `nimbo-sealed:v1:<base64(nonce|ciphertext)>`,
  bound to its keychain entry. While the account is locked there is no key in memory, reading the
  token fails with `AuthError::Locked` and writing it refuses to fall back to plain text.
- The biometric slot stores only the opaque blob the platform returns for the account key. How well it
  resists extraction is the platform's property (Windows Hello, Touch ID), not this crate's.
- A forgotten password has no recovery: the account's local data is wiped and the user signs in to
  Google again. The cache is only a copy of Drive metadata, so nothing on Drive is lost.

### Wrong passwords

Each try is counted on disk before the password is checked. The first three failures are free, then
unlocking is refused for 30 s, 1 min, 5 min and 15 min (the cap). The counter survives restarts. This
throttles someone typing guesses into the application. It does not limit an attacker who copies the
files and runs Argon2id offline: that is bounded only by the password's strength and the Argon2id
cost, so the UI enforces a minimum password length.

### Threat model

The lock protects against:

- someone who uses the unlocked operating system session while the user is away, as long as the
  account is locked (the cache and the refresh token are unreadable without the key);
- someone who copies the account directory, a backup or the keychain entry to another machine.

It does **not** protect against:

- malware or a debugger running as the same user while the account is unlocked: the key and the
  decrypted data are in the process memory, and such code could also capture the password as it is
  typed;
- memory that was written to disk while the account was unlocked (swap, a crash dump, a hibernation
  file): a strict lock wipes the key and the decrypted state held by the application, but cannot recall
  copies the operating system already made;
- weak passwords, since the offline guessing rate is whatever Argon2id allows the attacker's hardware;
- what the operating system records on its own (recent files, thumbnails of downloaded files, jump
  lists), and files the user downloads to a folder of their choice.

### What stays on disk in the clear

| Location | Contents | Decision |
|---|---|---|
| `accounts.toml` (config dir) | account id (Google `sub`), email, display name, avatar URL | Identifies who uses the app, not what they store. Kept readable so the account picker works before unlocking. |
| `state.toml` (config dir) | window bounds, active account id, per-account view kind, folder ids, unfolded folder ids, sort order | Opaque Drive ids, no names. Acceptable; ids are useless without the cache. |
| `vault.toml` | see above | Contains no secret that works without the password. |
| `logs/*.log` | events by id | Never contain file names, local paths or emails (`TransferError::redacted`). |
| `*.part` files | partial downloads | Written next to the user's chosen destination, outside Nimbo's directories. |
| `cache/updates` | downloaded installers | Not account data. |

Avatars are downloaded into memory only; there is no thumbnail cache on disk.
