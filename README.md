<div align="center">

<img src="assets/brand/nimbo-256.png" alt="Nimbo" width="96" height="96">

# Nimbo

**A fast, native desktop client for Google Drive.**

[![CI](https://github.com/Jchnc/nimbo/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Jchnc/nimbo/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Jchnc/nimbo?label=release)](https://github.com/Jchnc/nimbo/releases/latest)
[![License: MIT](https://img.shields.io/github/license/Jchnc/nimbo)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-informational)
![Rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange?logo=rust)

<img src="docs/images/screenshot.png" alt="Nimbo showing a Google Drive folder, with the sidebar tree, the file list and the details panel" width="900">

</div>

Nimbo is a desktop file manager for Google Drive, written in Rust with
[GPUI](https://www.gpui.rs). It browses Drive like a local disk and handles large files with
resumable, verified transfers. App Lock can keep each account private on a shared computer.

## Download

Get the latest version from the [releases page](https://github.com/Jchnc/nimbo/releases/latest).

| File | Use it for |
| --- | --- |
| `nimbo-<version>-windows-x64.msi` | The recommended install on Windows. Per-user, no administrator rights, and it updates itself. |
| `nimbo-<version>-windows-x64.zip` | A portable copy. Unzip and run `nimbo.exe`; it never updates itself. |
| `nimbo-<version>-windows-x64.msi.sha256` | The installer's SHA-256, to check the download. |

The builds are not code-signed yet, so Windows SmartScreen may ask for confirmation the first
time. On Linux and macOS, [build from source](#building-from-source).

## Features

**Browse**

- My Drive, Recent, Starred, Shared with me, Shared drives and Trash, with a folder tree.
- Table, compact and grid views. Sort by any column, filter by type, date and owner, and search
  the current folder or all of Drive.
- Location bar that takes a path or a pasted Drive link, and a command palette (`Ctrl+P`) for
  folders and commands.
- Multiple Google accounts with a quick switcher.

**Transfer**

- Parallel uploads and downloads that resume after a lost connection or a restart, with speed,
  time left and an MD5 check.
- Drop files and folders on the window to upload them. Drag them out to Explorer or the
  desktop to download them.
- Google Docs, Sheets and Slides export in the format you choose.

**Organize**

- Create, rename, move, share, trash, restore and delete.
- **Free up space** finds the largest files and identical copies, and shows how much each one
  frees.

**Privacy**

- **App Lock**, off by default. It protects an account with a password, plus Windows Hello or
  Touch ID where available. While locked, nothing of the account is shown, and its local cache
  stays encrypted with SQLCipher.
- Sign-in tokens live in the operating system's keychain, never in a file.
- Nimbo talks only to Google's APIs. The installed Windows copy also checks GitHub for
  updates. There is no telemetry.

**Look and feel**

- Dark, Midnight and Light themes and seven accent colors.
- Spanish and English interface.
- Remembers the window, the open folder and the layout between launches.

## Keyboard shortcuts

| Action | Shortcut |
| --- | --- |
| Command palette | `Ctrl+P` |
| Search | `Ctrl+K` |
| Edit the location | `Ctrl+L` |
| New folder | `Ctrl+Shift+N` |
| Details panel | `Ctrl+I` |
| Back / forward | `Alt+Left` / `Alt+Right` |
| Parent folder | `Backspace` |
| Rename / trash | `F2` / `Delete` |
| Refresh | `F5` |
| Lock the account | `Ctrl+Shift+L` |

On macOS, `Cmd` replaces `Ctrl`. The full list is in [`assets/keymap.toml`](assets/keymap.toml).

## Configuration

Defaults live in [`assets/default-config.toml`](assets/default-config.toml). A `config.toml`
in the config directory overrides any of them, with no need to recompile. For example, to use
the English interface:

```toml
[appearance]
language = "en"
```

Nimbo follows each platform's conventions for where it keeps files:

- **Configuration** (`config.toml`, `accounts.toml`, `state.toml`): `%APPDATA%` on Windows,
  `~/.config` on Linux, `~/Library/Application Support` on macOS.
- **Data** (per-account caches, transfer sessions, logs): the per-user data directory.
- **Refresh tokens**: the operating system keyring.

Nothing is written to the installation directory.

## Building from source

Requirements: Rust 1.100 or newer and Git. The repository pins the toolchain in
`rust-toolchain.toml`, so `rustup` installs it automatically.

```sh
cargo build --workspace
cargo test --workspace
cargo run -p nimbo
```

### Google OAuth credentials

Nimbo needs an OAuth client of type "Desktop app"; [docs/GOOGLE_SETUP.md](docs/GOOGLE_SETUP.md)
explains how to create one. Credentials are read from, in order:

1. `config.toml` or `config.local.toml` in the config directory.
2. The `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` environment variables.
3. Values embedded at compile time, which release builds use.

For local development, put them in `config.local.toml`. Git ignores this file; never commit
it.

```toml
[oauth]
client_id = "your-client-id.apps.googleusercontent.com"
client_secret = "your-client-secret"
```

### Windows

Install the [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with the
"Desktop development with C++" workload and a Windows SDK.

The encrypted cache uses SQLCipher, which builds a bundled OpenSSL. That build needs a native
Windows Perl, such as [Strawberry Perl](https://strawberryperl.com/), on the `PATH` ahead of
the Perl that ships with Git. Install [NASM](https://www.nasm.us/) too: the build works
without it, but decrypting a large cache is about twice as slow.

### Ubuntu

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential pkg-config clang \
  libfontconfig-dev libwayland-dev libxkbcommon-x11-dev \
  libx11-xcb-dev libxcb1-dev libzstd-dev libasound2-dev \
  libvulkan1 mesa-vulkan-drivers libsecret-1-dev
```

### macOS

Install the Xcode Command Line Tools (`xcode-select --install`).

### Windows installer

The installer is built with [WiX Toolset 5](https://wixtoolset.org/), which needs the .NET SDK:

```sh
dotnet tool install --global wix --version 5.0.2
wix extension add -g WixToolset.UI.wixext/5.0.2
cargo xtask msi
```

This writes `target/dist/nimbo-<version>-windows-x64.msi` and its `.sha256`. The app installs
into `%LOCALAPPDATA%\Programs\Nimbo`, and only a copy installed there updates itself (see
`[updates]` in the configuration). `cargo xtask icons` and `cargo xtask installer-art`
regenerate the icon and the installer images, which are committed.

### Running without a Google account

A development build can open a generated sample Drive, which is how the screenshot above was
made:

```sh
cargo run -p nimbo --example make_fixture -- target/fixture/cache.db
NIMBO_FIXTURE_DB=target/fixture/cache.db cargo run -p nimbo
```

`NIMBO_FIXTURE_THEME`, `NIMBO_FIXTURE_ACCENT` and `NIMBO_FIXTURE_LANGUAGE` pick the appearance
of such a run without touching your settings.

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for the workflow and
conventions, [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how the code is organized, and
[CHANGELOG.md](CHANGELOG.md) for what changed in each release.

## License

Nimbo is released under the [MIT License](LICENSE). Bundled assets keep their own licenses,
included in [assets/licenses](assets/licenses):

- [Geist](https://github.com/vercel/geist-font) and Geist Mono fonts: SIL Open Font License 1.1.
- [Lucide](https://lucide.dev) icons: ISC License.

Nimbo is not affiliated with or endorsed by Google. Google Drive is a trademark of Google LLC.
