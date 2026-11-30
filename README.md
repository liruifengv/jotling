# note-rs

<p align="center">
  <img src="assets/logo-1024.png" width="128" alt="note-rs icon">
</p>

A lightweight, always-on-top Markdown notes app for macOS, built with Rust and [GPUI](https://www.gpui.rs).

Capture thoughts, meeting notes, and todos in a compact floating window that stays above your workspace and is always one global hotkey away. Notes are saved locally as plain `.md` files, so they work seamlessly with Obsidian, VS Code, or any text editor.

## Features

- **Floating window**: Borderless, translucent, GPU-rendered panel that stays above other windows and across macOS Spaces. Toggle it from anywhere with `⌥Space` or the menu bar icon.
- **WYSIWYG Markdown**: Type standard Markdown syntax (`#`, `**`, `*`, `` ` ``, `~~`, `>`, `- [ ]`, fenced code blocks, tables) and see it formatted instantly as you type.
- **Slash commands & Emoji picker**: Type `/` to insert headings, lists, tasks, quotes, code blocks, tables, dividers, or images. Type `:name` to search and insert emojis inline.
- **Command palette (`⌘K`)**: Fuzzy-search every action — formatting, pinning, duplicating, exporting, image tools, view options, and settings.
- **Fast note search (`⌘P`)**: Full-text fuzzy search across titles and content, with pinned notes grouped at the top and recent notes below.
- **Pinned notes & history**: Pin important notes with `⇧⌘P` and jump to them with `⌘1`–`⌘9`. Navigate previously opened notes with `⌘[` and `⌘]`.
- **Images**: Paste screenshots from the clipboard, drag and drop files from Finder, or pick files via `/image`. Select an image to preview (Quick Look), copy, save, or reveal it in Finder.
- **Formatting toolbar & zoom**: Optional bottom format bar with live active-state highlighting, plus `⌘+` / `⌘-` / `⌘0` text zoom.
- **Recently Deleted**: Deleted notes move to a read-only trash view first, where they can be restored or permanently removed.
- **Themes & bilingual UI**: Follows macOS appearance automatically, or force Light / Dark mode in Settings (`⌘,`). Interface language follows macOS or can be set to English / 简体中文, with bilingual search in `/` and `⌘K`.
- **Local-first storage**: Plain Markdown files with a small JSON metadata file — no accounts, no cloud lock-in.

## Getting Started

### Requirements

- macOS (Apple Silicon or Intel)
- Rust **1.98+** (the repository includes a `rust-toolchain.toml` targeting `stable`)

### Run

```sh
cargo run
```

### Build an optimized binary

```sh
cargo build --release
./target/release/note-rs
```

### Build a macOS `.app` bundle and `.dmg`

```sh
cargo build --release
./scripts/package.sh
# Output: dist/note-rs.app and dist/note-rs-<version>-<arch>.dmg
```

The app runs as a menu bar utility (no Dock icon). Press `⌥Space` to show or hide the window, or use the `note.text` icon in the macOS menu bar.

## Keyboard Shortcuts

### Window & Notes

| Action | Shortcut |
| --- | --- |
| Show / hide notes window (global) | `⌥Space` |
| Create a new note (in window) | `⌘N` |
| Create a new note (global) | `⌥⇧N` |
| Browse & search notes | `⌘P` |
| Search notes (global) | `⌥P` |
| Open command palette | `⌘K` |
| Pin / unpin current note | `⇧⌘P` |
| Jump to pinned note 1–9 | `⌘1` – `⌘9` |
| Pin selected note (in search) | `⌘.` |
| Navigate back / forward | `⌘[` / `⌘]` |
| Move note to Recently Deleted | `⌃⇧⌫` |
| Open Recently Deleted (in search) | `⇧⌘D` |
| Copy note as Markdown | `⇧⌘C` |
| Zoom in / out / reset | `⌘+` / `⌘-` / `⌘0` |
| Settings | `⌘,` |
| Hide window / close panel | `Esc` or `⌘W` |

Global hotkeys can be customized in **Settings → Global Hotkeys**.

### Editing & Formatting

| Action | Shortcut |
| --- | --- |
| Slash command menu | `/` |
| Inline emoji picker | `:` + at least 2 letters |
| Bold / Italic / Underline | `⌘B` / `⌘I` / `⌘U` |
| Strikethrough / Highlight | `⇧⌘S` / `⇧⌘H` |
| Inline code | `⌘E` |
| Add or edit link | `⌘L` |
| Normal paragraph | `⌥⌘0` |
| Heading 1 / 2 / 3 | `⌥⌘1` / `⌥⌘2` / `⌥⌘3` |
| Ordered / Bulleted / Task list | `⇧⌘7` / `⇧⌘8` / `⇧⌘9` |
| Toggle task checkbox | `⌘Enter` |
| Blockquote / Code block | `⇧⌘B` / `⌥⌘C` |
| Indent / outdent list item | `Tab` / `⇧Tab` |
| Move list item up / down | `⌥⇧↑` / `⌥⇧↓` |
| Undo / Redo | `⌘Z` / `⇧⌘Z` |

## Data Storage

By default, notes are stored in `~/Library/Application Support/note-rs/` (override with the `NOTE_RS_DIR` environment variable, or change the folder in Settings):

```text
note-rs/
├── metadata.json          # Pinned order, current note, scroll positions, trash index, settings
├── notes/
│   ├── <note-id>.md       # Plain Markdown notes (first line becomes the title)
│   └── assets/<note-id>/  # Images attached to each note
└── trash/                 # Recently Deleted notes and their assets
```

Any `.md` file placed directly inside `notes/` is automatically discovered on launch.

## Development

```sh
# Run the integration smoke tests (real GPUI headless windows & input dispatch)
cargo test

# Lint all targets
cargo clippy --all-targets

# Render PNG previews of all major UI states with the offscreen Metal renderer
cargo run --example preview
# Output: /tmp/note-rs-previews/*.png (configurable via NOTE_RS_PREVIEW_DIR)
```

### CI & Releases

- **CI**: Pushes to `main` and pull requests run `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo test --locked` on macOS.
- **Release**: Bump `version` in `Cargo.toml`, commit, and push a matching tag:

  ```sh
  git tag v0.1.0
  git push origin v0.1.0
  ```

  The release workflow builds `arm64`, `x86_64`, and `universal` `.dmg` installers, generates `SHA256SUMS.txt`, and publishes a GitHub Release automatically. Tags with a prerelease suffix (e.g. `v0.2.0-beta.1`) are marked as prereleases.

## Built With

- [GPUI](https://www.gpui.rs) — GPU-accelerated desktop UI framework from Zed
- [gpui-kit / gpui-component](https://github.com/longbridge/gpui-component) — Desktop UI components, themes, and icons
- [gpui-kit-markdown-editor](https://github.com/wabzqem/gpui-kit-markdown-editor) — Block-based WYSIWYG Markdown editor
- [global-hotkey](https://crates.io/crates/global-hotkey) — System-wide hotkey registration
- [arboard](https://crates.io/crates/arboard) — Clipboard text, image, and file access
