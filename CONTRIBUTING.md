# Contributing to Nimbo

Read [docs/PLAN.md](docs/PLAN.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first.

## Workflow

- `main` is always stable. Work on a branch named `feat/<name>` (or `fix/<name>`) and open a
  pull request into `main`. Merge only when CI is green on all three platforms.
- Commits are written in English and follow
  [Conventional Commits](https://www.conventionalcommits.org/): `feat`, `fix`, `refactor`,
  `test`, `docs`, `chore`, `ci`, `perf`, `style`, optionally with a scope, for example
  `feat(transfer): resume uploads after restart`.
- Keep commits small and atomic. Each one must compile and pass the tests.
- Do not add `Co-Authored-By` lines, "Generated with" lines or any other tool or AI attribution
  to commits, pull requests or code.
- Pull request descriptions are in English: a short summary and a verification checklist.
- Releases are semantic version tags (`v0.1.0`, `v0.2.0`, ...). Each stage ends with a
  `CHANGELOG.md` entry ([Keep a Changelog](https://keepachangelog.com/) format). Bump
  `version` in `[workspace.package]` before tagging: the tag must match it, because installed
  copies compare the two to decide whether to update. Pushing the tag builds and publishes
  the installer and the portable zip.
- Never commit secrets. `.env`, `*.local.toml` and `target/` are ignored.

## Checks

Run these before pushing; CI runs the same commands:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Code rules

- Errors: `thiserror` in library crates, `anyhow` only in the binary.
- No `unwrap()` or `expect()` outside tests, except for documented invariants.
- Logging uses `tracing`. Never log tokens, cookies or `Authorization` headers.
- Every user-visible string goes through an i18n key (`assets/i18n/*.toml`); `es` and `en`
  must keep identical key sets.
- No hard-coded colors, sizes, intervals, concurrency or shortcuts. Use theme tokens and the
  config files. Only protocol-mandated constants are acceptable in code.
- The UI never calls the network directly; it reads the cache and sends commands to services.
- Platform-specific code lives in the `platform` crate.
- Respect asset licenses; add any new third-party asset to `assets/licenses/`.
