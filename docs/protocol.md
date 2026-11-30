# Jotling Protocol, CLI & Agent Integration

<p>
  <strong>English</strong> | <a href="protocol.zh-CN.md">简体中文</a>
</p>

Jotling exposes a local, agent-friendly protocol so scripts, launchers, and AI agents (such as Kimi Code, Claude Code, and Cursor) can capture, search, read, and update your Markdown notes without taking over your screen.

There are two ways to talk to Jotling:

- **CLI (`jotling <command>`)**: The primary interface for AI agents and shell scripts. Supports long content via `stdin`, structured `--json` output, meaningful exit codes, and **headless mode** (works even when the Jotling window app is not running).
- **URL Scheme (`jotling://<action>`)**: Ideal for browsers, macOS Shortcuts, Raycast, Alfred, and human-in-the-loop handoffs (`open "jotling://create?title=Idea"`).

> **Status**: This document describes Jotling Protocol `v1`. Commands marked **(Phase 2)** are part of the v1 specification and ship after the core release. For internal architecture and concurrency design, see [agent-protocol.md](agent-protocol.md).

---

## Table of Contents

- [Setup](#setup)
- [How It Works](#how-it-works)
- [Note Addressing (Targets)](#note-addressing-targets)
- [CLI Reference](#cli-reference)
- [URL Scheme Reference](#url-scheme-reference)
- [Output Formats, Exit Codes & Errors](#output-formats-exit-codes--errors)
- [Agent Integration Guide](#agent-integration-guide)
- [Security & Limits](#security--limits)

---

## Setup

### macOS

1. **URL Scheme**: Handled automatically once `Jotling.app` is installed in `/Applications` and launched at least once. Test it from Terminal:
   ```sh
   open "jotling://create?title=Hello&text=First%20note%20from%20URL"
   ```
2. **CLI**: Symlink the bundled binary into your `PATH`:
   ```sh
   /Applications/Jotling.app/Contents/MacOS/jotling install-cli
   ```
   Or create the symlink manually:
   ```sh
   sudo ln -sf /Applications/Jotling.app/Contents/MacOS/jotling /usr/local/bin/jotling
   ```

### Windows

1. **URL Scheme**: Jotling registers `jotling://` under `HKCU\Software\Classes\jotling` automatically on launch (no administrator rights required). If you move `jotling.exe`, use **Settings → Protocol & CLI → Re-register Protocol** to update the path.
2. **CLI**: Add the folder containing `jotling.exe` to your user `PATH`, or invoke `jotling.exe` directly:
   ```powershell
   jotling.exe capabilities --json
   ```

### Storage Location

By default, both the app and CLI use Jotling's data directory:

- **macOS**: `~/Library/Application Support/jotling/`
- **Windows**: `%APPDATA%\jotling\`

You can override this with the `JOTLING_DIR` environment variable or the global `--root <path>` CLI flag.

---

## How It Works

- **Silent by default**: Creating, appending, or editing notes via CLI or URL **does not** pop up the floating window or steal keyboard focus. Pass `--open` (CLI) or `open=true` (URL) only when you want a human to look at the note.
- **When the GUI is running**: CLI commands and URLs are forwarded over a local, user-only IPC channel (Unix Domain Socket on macOS, Named Pipe on Windows). Jotling flushes any unsaved editor changes first, applies your request, updates the UI if needed, and returns the result.
- **When the GUI is closed (Headless mode)**: CLI commands read and write your local `.md` files and `metadata.json` directly under an exclusive lock, then exit in milliseconds without launching any window.
- **Direct file access**: Reading `notes/*.md` directly is always safe. To create or modify notes **while Jotling is running**, use the CLI or URL scheme instead of writing files directly—external changes on disk are only scanned at launch and can be overwritten by the running app's in-memory state.

---

## Note Addressing (Targets)

Commands that operate on an existing note accept a `<target>` in any of these forms:

| Target | Example | Behavior |
| --- | --- | --- |
| `<uuid>` | `f47ac10b-58cc-...` | Exact note ID returned by `create`, `list`, or `search`. Most reliable for agents. |
| `today` | `today` | Today's note titled `YYYY-MM-DD` (local time). Auto-created if missing; survives title renames. |
| `inbox` | `inbox` | A persistent catch-all note titled `Inbox`. Auto-created if missing. |
| `current` | `current` | The note currently open in the Jotling window. |
| `pinned:<n>` | `pinned:1` | The 1st–9th pinned note (same order as `⌘1`–`⌘9` / `Ctrl+1`–`9`). |
| `title:<exact>` | `title:Release Plan` | Exact first-line title match. Fails with `AMBIGUOUS_TARGET` if multiple notes share the title. |

---

## CLI Reference

Global flags available on every command:

- `--json`: Print a structured JSON envelope (see [Output Formats](#output-formats-exit-codes--errors)).
- `--root <path>`: Override the notes directory (equivalent to `JOTLING_DIR`).

### `capabilities`

Discover protocol version, paths, limits, and supported actions.

```sh
jotling capabilities --json
```

### `create`

Create a new Markdown note. Returns the new `note_id` by default.

```sh
# Short note
jotling create --title "Ideas" --text "- Build an agent protocol"

# Long Markdown from a pipe (recommended for agents)
git diff HEAD~1 | jotling create --title "Code Review" --stdin --source kimi-code --json

# Idempotent create: retries with the same --key return the existing note
jotling create --title "Daily Standup" --key "standup:2026-11-30" --pin
```

| Flag | Description |
| --- | --- |
| `--title <str>` | First-line heading (`# ` is added automatically if missing). Max 200 chars. |
| `--text <str>` / `--stdin` | Markdown body, inline or piped via standard input (mutually exclusive). |
| `--source <str>` | Origin tag (e.g. `kimi-code`, `raycast`). Max 64 chars. |
| `--key <str>` | Idempotency key (max 128 chars). Duplicate calls return the existing note with `created: false`. |
| `--pin` | Pin the note on creation. |
| `--open` | Show the floating window focused on the new note. |

### `append`

Append Markdown to the end of a note. Auto-creates `today` and `inbox` targets.

```sh
jotling append today --text "- [ ] Review release notes"
echo "Deployed v0.2.0" | jotling append inbox --stdin
```

| Flag | Description |
| --- | --- |
| `--text <str>` / `--stdin` | Content to append (required). |
| `--separator <str>` | Separator between existing content and appended text (default: `"\n"`). |
| `--source <str>` | Origin tag, recorded if the target note is auto-created. |
| `--open` | Show the note in the floating window afterwards. |

### `read`

Print a note's raw Markdown to stdout, or full metadata + content with `--json`.

```sh
jotling read today
jotling read f47ac10b-58cc-4372-a567-0e02b2c3d479 --json
```

### `list`

List notes ordered by recency.

```sh
jotling list --limit 20
jotling list --pinned --json
```

### `search`

Fuzzy-search note titles and content.

```sh
jotling search "release checklist" --limit 5 --json
```

### `update`

Replace a note's entire Markdown content. To modify a note (including toggling `- [ ]` task items), `read` it first, apply your changes, and write it back with `update`.

```sh
# Simple overwrite
jotling update today --text "# Today\n\n- [x] Shipped v0.2.0"

# Safe read-modify-write with optimistic concurrency control
REV=$(jotling read today --json | jq -r '.data.revision')
jotling update today --stdin --if-revision "$REV" < updated.md
```

If you pass `--if-revision` and the note changed since you read it, Jotling rejects the write with `REVISION_CONFLICT` (exit code `4`) so you never accidentally overwrite human edits.

### `open`

Summon the floating window for human review.

```sh
jotling open f47ac10b-58cc-4372-a567-0e02b2c3d479
jotling open today --line 12        # Phase 2: scroll to line
jotling open --search "roadmap"     # Open search overlay pre-filled
```

### `toggle`

Show or hide the floating window (same as `Alt+Space`).

```sh
jotling toggle
```

### `notify` (Phase 2)

Send a lightweight notification without stealing focus, optionally linked to a note.

```sh
jotling notify --text "Build finished" --note today
```

---

## URL Scheme Reference

Format: `jotling://<action>?<query>`

- All parameter values must be **URL-encoded** (UTF-8 percent-encoding; `%0A` for newlines).
- Boolean parameters accept `true` / `1` and `false` / `0`.
- Add `respond=clipboard` to write the JSON response envelope to the system clipboard.
- Query commands (`read`, `list`, `search` data retrieval, `update`) are CLI-only; `jotling://search` opens the visual search overlay instead.

| URL | Parameters | Effect |
| --- | --- | --- |
| `jotling://create` | `title`, `text`, `source`, `key`, `pin`, `open`, `respond` | Create a note silently (`open=false` by default). |
| `jotling://append` | `target` (required), `text` (required), `separator`, `source`, `open`, `respond` | Append to a note (`today` / `inbox` auto-created). |
| `jotling://open` | `id` or `target`, `line` | Summon the window and open a note. |
| `jotling://search` | `query`, `open=true` | Summon the window with the search overlay pre-filled. |
| `jotling://toggle` | — | Show / hide the floating window. |
| `jotling://notify` *(Phase 2)* | `text` (required), `note` | Show a subtle notification without focus stealing. |

### Examples

**macOS Terminal / Shortcuts:**
```sh
open "jotling://create?title=Reading%20List&text=-%20%5B%20%5D%20GPUI%20docs"
open "jotling://append?target=today&text=-%20%5Bx%5D%20Finished%20protocol%20design"
open "jotling://search?query=roadmap"
```

**Windows PowerShell:**
```powershell
Start-Process "jotling://create?title=Idea&text=Agent-friendly%20notes"
```

---

## Output Formats, Exit Codes & Errors

### Plain Output (Default)

Designed for Unix pipes and shell substitution:

| Command | Stdout |
| --- | --- |
| `create` / `append` | `<note_id>` |
| `read` | Raw Markdown content |
| `list` | `<id>\t<title>\t<updated_at_iso>` per line |
| `search` | `<id>\t<title>\t<snippet>` per line |
| `update` | `<id> <new_revision>` |
| `open` / `toggle` / `notify` | `ok` |

### JSON Envelope (`--json`)

**Success:**
```json
{
  "ok": true,
  "protocol_version": 1,
  "action": "create",
  "data": {
    "id": "f47ac10b-58cc-4372-a567-0e02b2c3d479",
    "revision": 1,
    "uri": "jotling://open?id=f47ac10b-58cc-4372-a567-0e02b2c3d479",
    "path": "/Users/alice/Library/Application Support/jotling/notes/f47ac10b-58cc-4372-a567-0e02b2c3d479.md",
    "created": true
  }
}
```

**Error:**
```json
{
  "ok": false,
  "protocol_version": 1,
  "action": "update",
  "error": {
    "code": "REVISION_CONFLICT",
    "message": "Note was modified (current revision 4, expected 2)",
    "details": { "current_revision": 4, "expected_revision": 2 }
  }
}
```

### Exit Codes

| Code | Error Codes | Meaning |
| --- | --- | --- |
| `0` | — | Success |
| `1` | `INTERNAL_ERROR` | Unexpected internal error |
| `2` | `INVALID_ARGUMENT`, `INVALID_URL`, `UNSUPPORTED_VERSION` | Bad flags, encoding, or unsupported protocol version |
| `3` | `TARGET_NOT_FOUND` | Note not found |
| `4` | `AMBIGUOUS_TARGET`, `REVISION_CONFLICT` | Multiple notes matched or concurrent modification |
| `5` | `STORE_LOCKED`, `IPC_UNAVAILABLE`, `IO_ERROR` | Lock timeout, unresponsive GUI, or disk failure |
| `6` | `PAYLOAD_TOO_LARGE`, `FORBIDDEN_ACTION` | Size limit exceeded or disallowed operation |

---

## Agent Integration Guide

### Recommended Rules for Agents

1. Run `jotling capabilities --json` first to verify availability and limits.
2. Prefer `--stdin` over `--text` for multi-line or large content.
3. Always pass a deterministic `--key` (e.g. `review:<commit-sha>`) when creating notes that might be retried.
4. **Never pass `--open` during background work.** Only call `jotling open <id>` when explicitly handing off to the user.
5. When editing existing notes, `read` the `revision` first and pass `--if-revision` to `update`.

### Drop-in Agent Skill / Prompt Snippet

Add this to your agent's system prompt, `AGENTS.md`, or skill definition:

```markdown
You can use the local `jotling` CLI to manage the user's Markdown notes:
- Discover: `jotling capabilities --json`
- Capture silently (returns note_id):
  `jotling create --title "Title" --stdin [--source "<agent-name>"] [--key "<idempotency-key>"]`
- Append to daily log or inbox: `jotling append today --text "..."` (or `inbox` / `<note_id>`)
- Search & read: `jotling search "query" --json`, `jotling read <note_id>`
- Update a note: `jotling update <note_id> --stdin [--if-revision <n>]`
- Only call `jotling open <note_id>` when the user needs to review the note.
  Never pop up the window during background work.
```

### End-to-End Example: Coding Agent

```sh
#!/usr/bin/env bash
set -euo pipefail

SHA=$(git rev-parse HEAD)
NOTE_ID=$(git diff HEAD~1 | jotling create \
  --title "Review: ${SHA:0:7}" \
  --stdin \
  --source "kimi-code" \
  --key "review:$SHA")

jotling append today --text "- [ ] Review $NOTE_ID"
jotling open "$NOTE_ID"
```

---

## Security & Limits

- **No destructive actions over the protocol**: Permanent deletion, emptying Recently Deleted, changing settings/hotkeys, and arbitrary filesystem access are **not** exposed.
- **Path safety**: UUIDs are strictly validated; `title:` lookups never touch filesystem paths.
- **Size limits**:
  - URL `text`: ≤ **8 KB**
  - CLI `--stdin`: ≤ **1 MB**
  - `title`: ≤ 200 chars · `source`: ≤ 64 chars · `key`: ≤ 128 chars · `notify` text: ≤ 200 chars
- **Local-only IPC**: Socket / Named Pipe access is restricted to the current OS user (`0600` / user SID). No TCP ports are opened.
