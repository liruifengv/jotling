# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.0] - 2026-12-15

### Added

- **Global selection capture**: Press `⌥⇧C` (`Ctrl+Shift+C` on Windows) in any app — or optionally double-tap `Left Shift` (Settings → Selection Capture) — to silently append the selected text as a `- [ ]` task in `# Inbox`, with a branded, non-activating floating toast at the bottom of the active screen and clipboard restoration. Includes an Accessibility access indicator and System Settings shortcut on macOS.

### Changed

- Hiding the floating notes window (`Esc`, `⌘W` / `Ctrl+W`, global toggle, or menu bar / tray) now returns keyboard focus to the previously active app on macOS and Windows.

### Fixed

- Settings now displays status messages (such as invalid or conflicting global hotkeys) directly in the Settings footer instead of only in the hidden editor status bar.

## [0.3.0] - 2026-12-01

### Added

- **Update check & notifications**: Automatically checks GitHub Releases in the background (at most once every 24 hours, configurable in Settings) without stealing focus, plus a manual **Check for Updates…** action in Settings and the menu bar / system tray. Stable releases only; opens the release page in your browser to download.

## [0.2.1] - 2026-11-30

### Fixed

- Preserve each note's exact scroll position when navigating with the toolbar back/forward buttons, opening from the browse list, or showing the window, even when off-screen block heights have not been measured yet (previously clamped to a smaller offset).
- Prevent toolbar button clicks from also starting a window drag.

## [0.2.0] - 2026-11-30

### Changed

- Renamed the project, app bundle, CLI binary, storage directory, and release artifacts from `note-rs` to **Jotling** (`Jotling.app` on macOS, `jotling.exe` on Windows). Existing notes placed in `notes/` continue to be discovered on launch.

### Added

- **Agent Protocol v1** with two entry points sharing one execution core:
  - **CLI (`jotling`)**: `capabilities`, `create`, `append`, `read`, `list`, `search`, `update`, `open`, and `toggle`, with `--stdin` piping, `--json` envelopes, and standard exit codes.
  - **URL Scheme (`jotling://`)**: `create`, `append`, `open`, `search`, and `toggle`, plus `respond=clipboard` to copy the JSON result to the clipboard.
- **Silent-by-default writes**: Background CLI and URL calls never pop up the floating window or steal focus unless `open` is explicitly requested.
- **Local IPC & single-instance forwarding**: Unix Domain Socket (`0600`) on macOS and Named Pipe on Windows keep the running GUI and CLI in sync, flushing pending editor changes before applying protocol writes.
- **Headless mode**: When the GUI is not running, CLI commands operate directly on local Markdown files under an exclusive store lock.
- **Flexible note addressing**: Address notes by `<uuid>`, `today`, `inbox`, `current`, `pinned:<1-9>`, or `title:<exact-title>`.
- **Idempotency & optimistic concurrency**: `create --key` prevents duplicate notes on retries; `update --if-revision` rejects writes that would overwrite concurrent edits.
- **Protocol setup UI & docs**: Added a **Protocol & CLI** section in Settings (`install-cli` on macOS, protocol re-registration on Windows) and bilingual integration guides in `docs/protocol.md` and `docs/protocol.zh-CN.md`.

## [0.1.1] - 2026-11-30

### Added

- **Windows 10 / 11 (x86_64) support**: System tray controller with bilingual context menu, Win32 floating window show/hide and always-on-top handling, GDI tray icon, and system locale detection.
- **Cross-platform shortcuts & fonts**: `Ctrl`-based keybindings on Windows (matching `⌘` on macOS), platform-aware shortcut hints, and Segoe UI font support.
- **Bilingual documentation**: Added `README.zh-CN.md` alongside `README.md`, covering downloads, installation, Gatekeeper / SmartScreen first-launch steps, quick start, and shortcuts.
- **Windows release packaging**: Automated `.zip` builds and SHA256 checksums in the GitHub Release workflow.

### Fixed

- Replaced blocking modal dialogs with asynchronous GPUI prompts so destructive actions (such as emptying Recently Deleted) no longer crash from re-entrant event loops.
- Fixed atomic file replacement on Windows when the target file already exists.

## [0.1.0] - 2026-11-30

### Added

- Initial macOS release (Apple Silicon, Intel, and Universal `.dmg`).
- Borderless, translucent, always-on-top floating Markdown notes window (`430 × 700`) that works across macOS Spaces.
- Global hotkeys (`⌥Space` to show/hide, `⌥⇧N` to create, `⌥P` to search) and menu bar quick access.
- WYSIWYG Markdown editing with slash commands (`/`), inline emoji picker (`:`), and live formatting toolbar.
- Command palette (`⌘K`), fuzzy full-text search (`⌘P`), pinned notes (`⌘1`–`⌘9`), and back/forward history.
- Image paste, drag-and-drop, Quick Look preview, and asset management.
- Recently Deleted trash with restore and permanent delete.
- System / Light / Dark themes and English / Simplified Chinese UI with bilingual command search.
- Per-note and per-view scroll position memory.
- Local-first plain `.md` storage compatible with Obsidian and VS Code.
- GitHub Actions CI and automated macOS release workflow.

[Unreleased]: https://github.com/liruifengv/jotling/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/liruifengv/jotling/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/liruifengv/jotling/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/liruifengv/jotling/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/liruifengv/jotling/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/liruifengv/jotling/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/liruifengv/jotling/releases/tag/v0.1.0
