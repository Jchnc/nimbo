# Nimbo

Nimbo is a fast, native desktop file manager for Google Drive, written in Rust with
[GPUI](https://www.gpui.rs). It focuses on large files, resumable transfers and a clean,
themeable interface.

## Status

Early development (Stage 0: foundations). There is no usable application yet. See
[docs/PLAN.md](docs/PLAN.md) for the roadmap and [CHANGELOG.md](CHANGELOG.md) for progress.

## Planned features

- Multiple Google accounts with an account switcher.
- Browse My Drive, Recent, Starred, Shared with me, Shared drives and Trash.
- Virtualized detail list with sorting, filtering, search and multi-selection.
- Resumable, parallel uploads and downloads with pause/resume, speed, ETA and MD5 verification.
- Drag and drop of files and folders from the operating system.
- Create, rename, move, share, trash, restore and delete.
- Three themes (Dark, Midnight, Light) and seven accent colors.
- Local metadata cache with incremental sync.
- Windows first; Ubuntu and macOS build from day one.

## Building

Requirements: Rust 1.100 or newer (the repository pins the toolchain in
`rust-toolchain.toml`, so `rustup` installs it automatically) and Git.

```sh
cargo build --workspace
cargo test --workspace
```

### Windows

Install the [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with the
"Desktop development with C++" workload and a Windows SDK, then build as above.

The cache is encrypted with SQLCipher, which builds a vendored OpenSSL. That needs a native Windows
Perl on the `PATH` ahead of the one that ships with Git ([Strawberry Perl](https://strawberryperl.com/);
the one in Git's `usr\bin` cannot configure an MSVC build). Install [NASM](https://www.nasm.us/) as well
to get OpenSSL's assembly implementations: without it the build still works but decryption of a large
cache is about twice as slow.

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

Install the Xcode Command Line Tools (`xcode-select --install`), then build as above.

### Windows installer

The installer is built with [WiX Toolset 5](https://wixtoolset.org/), which needs the .NET SDK:

```sh
dotnet tool install --global wix --version 5.0.2
wix extension add -g WixToolset.UI.wixext/5.0.2
cargo xtask msi
```

This writes `target/dist/nimbo-<version>-windows-x64.msi` and its `.sha256`. The installer is
per-user: it installs into `%LOCALAPPDATA%\Programs\Nimbo` without administrator rights, which
is what lets the app update itself. Only that installed copy checks for updates; see
`[updates]` in `assets/default-config.toml`.

`cargo xtask icons` and `cargo xtask installer-art` regenerate the icon and the installer
images from `assets/brand/nimbo.svg` and `LICENSE`; their output is committed.

## Configuration

### Google OAuth credentials

Nimbo needs an OAuth client of type "Desktop app". Create one by following
[docs/GOOGLE_SETUP.md](docs/GOOGLE_SETUP.md). Credentials are resolved in this order:

1. The user config file (`config.toml` or `config.local.toml` in the config directory).
2. The environment variables `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`.
3. Values embedded at compile time (`option_env!`), used for release builds.

For local development, create a `config.local.toml` (ignored by git, never commit it):

```toml
[oauth]
client_id = "your-client-id.apps.googleusercontent.com"
client_secret = "your-client-secret"
```

If none of the three sources provides credentials, the app shows a message pointing here.

### User settings

Defaults live in `assets/default-config.toml`. The user file `config.toml` overrides them, and
changes take effect without recompiling.

### Where files live

Nimbo uses the [`directories`](https://crates.io/crates/directories) crate to follow each
platform's conventions:

- Configuration (`config.toml`, `accounts.toml`, `state.toml`): the per-user config directory
  (for example `%APPDATA%` on Windows, `~/.config` on Linux, `~/Library/Application Support`
  on macOS).
- Data (per-account cache databases, transfer sessions, logs): the per-user data directory.
- Refresh tokens: the operating system keyring, never a file.

Nothing is written to the installation directory.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

Nimbo is released under the [MIT License](LICENSE). Bundled assets keep their own licenses,
included in [assets/licenses](assets/licenses):

- [Geist](https://github.com/vercel/geist-font) and Geist Mono fonts: SIL Open Font License 1.1.
- [Lucide](https://lucide.dev) icons: ISC License.
