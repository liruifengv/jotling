# Jotling

<p align="center">
  <img src="assets/logo-1024.png" width="128" alt="Jotling icon">
</p>

<p align="center">
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a> | <a href="CHANGELOG.md">Changelog</a>
</p>

A lightweight, always-on-top Markdown notes app for macOS and Windows, built with Rust and [GPUI](https://www.gpui.rs).

*Jotling: a tiny thought, jotted down before it slips away.*

Capture thoughts, meeting notes, and todos in a compact floating window that stays above your workspace and is always one global hotkey away. Notes are saved locally as plain `.md` files, so they work seamlessly with Obsidian, VS Code, or any text editor.

## Download

Grab the latest installer from [GitHub Releases](https://github.com/liruifengv/jotling/releases/latest):

| File | Platform / Architecture |
| --- | --- |
| `jotling-<version>-arm64.dmg` | macOS — Apple Silicon (M1 / M2 / M3 / M4 and newer) |
| `jotling-<version>-x86_64.dmg` | macOS — Intel Macs |
| `jotling-<version>-universal.dmg` | macOS — Universal (both Apple Silicon and Intel) |
| `jotling-<version>-windows-x86_64.zip` | Windows 10 / 11 (x86_64) |

### Install

**macOS**

1. Open the downloaded `.dmg` and drag **Jotling.app** into **Applications**.
2. Launch **Jotling** from Launchpad or Spotlight.

> **First-launch Gatekeeper prompt**: Releases are ad-hoc signed and not yet notarized with an Apple Developer certificate. If macOS says the app cannot be checked for malicious software, **right-click (or Control-click) `Jotling.app` in Finder → Open → Open**, or go to **System Settings → Privacy & Security → Open Anyway**. You can also remove the quarantine flag via Terminal:
>
> ```sh
> xattr -dr com.apple.quarantine /Applications/Jotling.app
> ```

**Windows**

1. Extract `jotling-<version>-windows-x86_64.zip` to a folder of your choice.
2. Run **jotling.exe**. If Windows SmartScreen appears, click **More info → Run anyway** (the binary is not code-signed yet).

## Quick Start

1. **Summon the window**: Press `Alt+Space` (`⌥Space` on macOS) from any app to show or hide the floating notes window. You can also click the menu bar icon on macOS or the system tray icon on Windows (right-click the tray icon for the menu). On Windows, `Ctrl` replaces `⌘` in all shortcuts below.
2. **Write Markdown**: Start typing right away — `#` for headings, `**bold**`, `*italic*`, `- [ ]` for tasks, `>` for quotes, and fenced code blocks are formatted live as you type.
3. **Insert blocks & emojis**: Type `/` for headings, lists, tables, images, or dividers, and `:name` (e.g. `:fire`) to insert emojis.
4. **Find & organize notes**:
   - `⌘N` — Create a new note (`⌥⇧N` works globally)
   - `⌘P` — Search notes (`⌥P` works globally)
   - `⌘K` — Open the command palette
   - `⇧⌘P` — Pin the current note, then jump to it anytime with `⌘1`–`⌘9`
5. **Capture from anywhere**: Select text in any app and press `⌥⇧C` (`Ctrl+Shift+C` on Windows) — or enable **Double-tap Left Shift to Capture** in Settings — to silently add it as a `- [ ]` task in `# Inbox`. Hiding the window returns focus to the app you were using. On macOS, grant **Accessibility** access when prompted so Jotling can read your selection.
6. **Make it yours**: Press `⌘,` to open Settings and adjust the theme (System / Light / Dark), language (English / 简体中文), global hotkeys, or notes folder.

Notes are saved automatically as plain `.md` files in `~/Library/Application Support/jotling/notes/`, and each note remembers its scroll position across launches.

## Features

- **Floating window**: Borderless, translucent, GPU-rendered panel that stays above other windows and across macOS Spaces. Toggle it from anywhere with `⌥Space` or the menu bar icon; hiding it restores focus to your previous app.
- **Global selection capture**: Press `⌥⇧C` (`Ctrl+Shift+C` on Windows) or double-tap `Left Shift` (optional) in any app to capture selected text as a `- [ ]` task in `# Inbox` without switching windows or clobbering your clipboard.
- **WYSIWYG Markdown**: Type standard Markdown syntax (`#`, `**`, `*`, `` ` ``, `~~`, `>`, `- [ ]`, fenced code blocks, tables) and see it formatted instantly as you type.
- **Slash commands & Emoji picker**: Type `/` to insert headings, lists, tasks, quotes, code blocks, tables, dividers, or images. Type `:name` to search and insert emojis inline.
- **Command palette (`⌘K`)**: Fuzzy-search every action — formatting, pinning, duplicating, exporting, image tools, view options, and settings.
- **Fast note search (`⌘P`)**: Full-text fuzzy search across titles and content, with pinned notes grouped at the top and recent notes below.
- **Pinned notes & history**: Pin important notes with `⇧⌘P` and jump to them with `⌘1`–`⌘9`. Navigate previously opened notes with `⌘[` and `⌘]`.
- **Images**: Paste screenshots from the clipboard, drag and drop files from Finder, or pick files via `/image`. Select an image to preview (Quick Look), copy, save, or reveal it in Finder.
- **Formatting toolbar & zoom**: Optional bottom format bar with live active-state highlighting, plus `⌘+` / `⌘-` / `⌘0` text zoom.
- **Recently Deleted**: Deleted notes move to a read-only trash view first, where they can be restored or permanently removed.
- **Themes & bilingual UI**: Follows macOS appearance automatically, or force Light / Dark mode in Settings (`⌘,`). Interface language follows macOS or can be set to English / 简体中文, with bilingual search in `/` and `⌘K`.
- **Per-view scroll memory**: Every note, the notes list, Recently Deleted, and Settings remember their scroll positions.
- **Local-first storage**: Plain Markdown files with a small JSON metadata file — no accounts, no cloud lock-in.
- **Update notifications**: Quietly checks GitHub Releases at most once a day (configurable in Settings) and surfaces new versions in Settings and the menu bar / tray, plus a manual **Check for Updates…** option. Never pops up or steals focus.

## URL Scheme, CLI & Agent Integration

Jotling ships with an agent-friendly local protocol (`v1`) so scripts, launchers, and AI agents can capture, search, and read notes silently without stealing focus:

```sh
# Trigger via URL scheme (macOS)
open "jotling://create?title=Idea&text=Agent-friendly%20notes"

# Capture long Markdown via CLI (returns the new note ID)
git diff HEAD~1 | jotling create --title "Code Review" --stdin --source kimi-code

# Append to today's note, update a note, or search as JSON
jotling append today --text "- [ ] Review release notes"
jotling update today --stdin < updated.md
jotling search "release" --json
```

See the full **[Protocol, CLI & Agent Integration guide](docs/protocol.md)** ([简体中文](docs/protocol.zh-CN.md)) for setup, all commands, error codes, and a drop-in Agent Skill prompt.

## Keyboard Shortcuts

### Window & Notes

| Action | Shortcut |
| --- | --- |
| Show / hide notes window (global) | `⌥Space` |
| Create a new note (in window) | `⌘N` |
| Create a new note (global) | `⌥⇧N` |
| Browse & search notes | `⌘P` |
| Search notes (global) | `⌥P` |
| Capture selection to Inbox (global) | `⌥⇧C` or double-tap `Left Shift` (opt-in) |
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

Global hotkeys can be customized in **Settings → Global Hotkeys**. On Windows, `⌘` maps to `Ctrl` and `⌥` maps to `Alt` (e.g. `⌘K` is `Ctrl+K`).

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

By default, notes are stored in `~/Library/Application Support/jotling/` on macOS and `%APPDATA%\jotling\` on Windows (override with the `JOTLING_DIR` environment variable, or change the folder in Settings):

```text
jotling/
├── metadata.json          # Pinned order, current note, scroll positions, trash index, settings
├── notes/
│   ├── <note-id>.md       # Plain Markdown notes (first line becomes the title)
│   └── assets/<note-id>/  # Images attached to each note
└── trash/                 # Recently Deleted notes and their assets
```

Any `.md` file placed directly inside `notes/` is automatically discovered on launch.

## Build from Source

### Requirements

- macOS (Apple Silicon or Intel) or Windows 10 / 11 (x86_64)
- Rust **1.98+** (the repository includes a `rust-toolchain.toml` targeting `stable`)

### Run

```sh
cargo run
```

### Build a macOS `.app` bundle and `.dmg`

```sh
cargo build --release
./scripts/package.sh
# Output: dist/Jotling.app and dist/jotling-<version>-<arch>.dmg
```

## Development

```sh
# Run the integration smoke tests (real GPUI headless windows & input dispatch)
cargo test

# Lint all targets
cargo clippy --all-targets

# Render PNG previews of all major UI states with the offscreen Metal renderer
cargo run --example preview
# Output: /tmp/jotling-previews/*.png (configurable via JOTLING_PREVIEW_DIR)
```

## Built With

- [GPUI](https://www.gpui.rs) — GPU-accelerated desktop UI framework from Zed
- [gpui-kit / gpui-component](https://github.com/longbridge/gpui-component) — Desktop UI components, themes, and icons
- [gpui-kit-markdown-editor](https://github.com/wabzqem/gpui-kit-markdown-editor) — Block-based WYSIWYG Markdown editor
- [global-hotkey](https://crates.io/crates/global-hotkey) — System-wide hotkey registration
- [arboard](https://crates.io/crates/arboard) — Clipboard text, image, and file access
