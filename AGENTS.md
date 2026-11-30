# AGENTS.md

Guidelines for AI coding agents and maintainers working on **Jotling**.

## Project Overview

Jotling is a lightweight, always-on-top Markdown floating notes app for macOS and Windows, built with Rust and [GPUI](https://www.gpui.rs) (`gpui-kit`). Notes are stored locally as plain `.md` files with a `metadata.json` index, and an agent-friendly protocol (`v1`) exposes both a `jotling` CLI and a `jotling://` URL scheme.

## Repository Layout

- `src/main.rs` — Binary entry point: dispatches CLI calls, enforces a single GUI instance via IPC, registers the URL scheme, and opens the main window.
- `src/lib.rs` — Library root exposing modules for integration tests and the binary.
- `src/store.rs` — `NoteStore`, `Metadata` / `NoteMeta`, plain `.md` persistence, atomic writes, fuzzy search, and `StoreLock` for headless mode.
- `src/protocol.rs` — Agent Protocol `v1` core: URL parsing, target resolution (`<uuid>`, `today`, `inbox`, `current`, `pinned:<n>`, `title:<exact>`), store execution, error codes, and output formatting.
- `src/cli.rs` — CLI argument parsing, stdin handling, IPC forwarding, headless execution, and `install-cli`.
- `src/ipc.rs` — Local IPC transport (Unix Domain Socket with `0600` permissions on macOS, Named Pipe on Windows).
- `src/platform/` — OS integrations (`macos.rs` for AppKit/menu bar, `windows.rs` for Win32 tray/registry, `mod.rs` for global hotkeys and shared dialogs).
- `src/ui/` — GPUI views (`window.rs`, `browse.rs`, `command_palette.rs`, `settings.rs`, `format_bar.rs`, `slash_emoji.rs`, `theme.rs`).
- `src/i18n.rs` — English / Simplified Chinese translations.
- `src/updater.rs` — Silent update checking via GitHub's `releases.atom` feed using GPUI's `HttpClient`, semantic version comparison, and 24h throttling.
- `assets/` — App icon, SVG logo, and macOS `Info.plist` (includes `CFBundleURLTypes` for `jotling://`).
- `scripts/package.sh` — Packages `Jotling.app` and a `.dmg` on macOS (ad-hoc signed).
- `tests/` — Headless GPUI integration tests (`smoke.rs` for editor/UI, `protocol.rs` for CLI/URL/store/window protocol handling, `updater.rs` for update checks).
- `docs/` — `protocol.md` / `protocol.zh-CN.md` (user & integrator guides) and `agent-protocol.md` (architecture spec).
- `.github/workflows/` — `ci.yml` (format, Clippy, tests on macOS + Windows) and `release.yml` (tag-driven packaging and GitHub Release publishing).

## Development & Verification

- Toolchain: Rust **1.98+** (`stable`, pinned via `rust-toolchain.toml`).
- Before considering a change done, run the checks that cover your change:

  ```sh
  cargo fmt --all -- --check
  cargo clippy --all-targets --locked -- -D warnings
  cargo test --locked
  ```

- When changing Windows-specific code on a macOS host, also run a Windows target check (requires the `x86_64-pc-windows-msvc` target and LLVM `llvm-rc` on `PATH` for resource compilation):

  ```sh
  cargo check --target x86_64-pc-windows-msvc --all-targets
  ```

- For protocol changes, verify both modes with the built binary:
  - **Headless**: `JOTLING_DIR=$(mktemp -d) ./target/release/jotling capabilities --json`
  - **Live IPC**: Run the same command while `Jotling.app` is running (`gui_running: true`). Clean up any temporary test notes afterwards.

## Coding & Commit Conventions

- **Commits**: Write commit messages in **English** using [Conventional Commits](https://www.conventionalcommits.org/) (e.g. `feat: ...`, `fix: ...`, `docs: ...`, `ci: ...`, `chore(release): ...`).
- **History**: Never use `git commit --amend` or force-push (`--force` / `--force-with-lease`). Fix issues with new follow-up commits, and never move or rewrite published tags.
- **Code style**: Match surrounding idioms, avoid unnecessary comments, and do not add backward-compatibility shims unless explicitly requested.
- **Dependencies**: Check `Cargo.toml` and `Cargo.lock` before assuming a crate is available; avoid adding new dependencies when existing ones or `std` suffice.
- **Documentation**: Keep bilingual doc pairs in sync (`README.md` / `README.zh-CN.md`, `docs/protocol.md` / `docs/protocol.zh-CN.md`). User-facing READMEs cover features, installation, and usage; maintainer/release workflows live here in `AGENTS.md`.
- **Protocol safety**: Protocol writes must stay silent by default (never steal focus unless `open` is requested). Do not expose destructive operations (permanent delete, emptying trash, arbitrary file paths) over CLI or URL.

## Changelog & Release Process

1. **During development**: Record user-facing changes under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md), grouped by `### Added`, `### Changed`, `### Fixed`, etc. (Keep a Changelog format).
2. **Prepare a release**:
   - Move the `Unreleased` entries under a new `## [<version>] - YYYY-MM-DD` heading and update the comparison links at the bottom of `CHANGELOG.md`.
   - Bump `version` in `Cargo.toml` and sync `Cargo.lock` (e.g. `cargo check --offline --bin jotling`).
   - Commit with `chore(release): bump version to <version>` and push `main`.
3. **Tag and publish**:

   ```sh
   git tag -a v<version> -m "Release v<version>"
   git push origin v<version>
   ```

4. **What the release workflow does** (`.github/workflows/release.yml`):
   - Verifies the tag matches `Cargo.toml` and that `CHANGELOG.md` contains `## [<version>]` (required for stable releases).
   - Builds macOS `arm64`, `x86_64`, and `universal` `.dmg` installers plus a Windows `x86_64` `.zip`, and generates `SHA256SUMS.txt`.
   - Publishes a GitHub Release using the matching changelog section as release notes, appending the Full Changelog compare link. Prerelease tags (e.g. `v0.3.0-beta.1`) are marked as prereleases and fall back to `Unreleased`.
5. **If a release run fails**: Fix the issue in a new commit on `main` (do not delete or move the tag), then re-dispatch against the existing tag:

   ```sh
   gh workflow run Release --repo liruifengv/jotling --ref main -f tag=v<version>
   ```
