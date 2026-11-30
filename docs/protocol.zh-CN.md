# Jotling 协议、CLI 与 Agent 集成文档

<p>
  <a href="protocol.md">English</a> | <strong>简体中文</strong>
</p>

Jotling 提供了一套本地优先、对 Agent 友好的协议，让脚本、启动器和 AI Agent（如 Kimi Code、Claude Code、Cursor 等）能够安全地记录、检索、读取和更新你的 Markdown 笔记，且不会打断你当前的工作。

有两种方式可以与 Jotling 交互：

- **CLI 命令行（`jotling <命令>`）**：AI Agent 和 Shell 脚本的主力入口。支持通过 `stdin` 传入长文本、`--json` 结构化输出、明确的退出码，以及**无头模式**（即使 Jotling 主程序未启动也能直接读写笔记）。
- **URL Scheme（`jotling://<动作>`）**：适合浏览器、macOS 快捷指令、Raycast、Alfred，以及需要唤起界面交还给人类审阅的场景（`open "jotling://create?title=灵感"`）。

> **状态说明**：本文档描述 Jotling Protocol `v1`。标记为 **（Phase 2）** 的指令属于 v1 规范的一部分，将在核心版本之后发布。内部架构与并发设计请参阅 [agent-protocol.md](agent-protocol.md)。

---

## 目录

- [安装与配置](#安装与配置)
- [工作原理](#工作原理)
- [笔记寻址（Target）](#笔记寻址target)
- [CLI 命令参考](#cli-命令参考)
- [URL Scheme 参考](#url-scheme-参考)
- [输出格式、退出码与错误码](#输出格式退出码与错误码)
- [Agent 集成指南](#agent-集成指南)
- [安全与限制](#安全与限制)

---

## 安装与配置

### macOS

1. **URL Scheme**：将 `Jotling.app` 放入 `/Applications` 并至少启动一次后，系统会自动识别协议。可在终端测试：
   ```sh
   open "jotling://create?title=Hello&text=来自%20URL%20的第一篇笔记"
   ```
2. **CLI**：将应用内置的可执行文件软链到你的 `PATH` 中：
   ```sh
   /Applications/Jotling.app/Contents/MacOS/jotling install-cli
   ```
   或者手动创建软链：
   ```sh
   sudo ln -sf /Applications/Jotling.app/Contents/MacOS/jotling /usr/local/bin/jotling
   ```

### Windows

1. **URL Scheme**：Jotling 启动时会自动在当前用户注册表（`HKCU\Software\Classes\jotling`）中注册协议，**无需管理员权限**。如果你移动了 `jotling.exe` 的位置，可在 **设置 → 协议与命令行 → 重新注册协议** 中一键修复路径。
2. **CLI**：将 `jotling.exe` 所在目录加入用户 `PATH`，或直接调用完整路径：
   ```powershell
   jotling.exe capabilities --json
   ```

### 存储位置

默认情况下，主程序和 CLI 共用同一数据目录：

- **macOS**：`~/Library/Application Support/jotling/`
- **Windows**：`%APPDATA%\jotling\`

可通过环境变量 `JOTLING_DIR` 或 CLI 全局参数 `--root <路径>` 覆盖。

---

## 工作原理

- **默认静默**：通过 CLI 或 URL 新建、追加、修改笔记时，**不会**弹出悬浮窗，也**不会**抢占键盘焦点。只有显式传入 `--open`（CLI）或 `open=true`（URL）时才会唤起界面。
- **GUI 正在运行时**：CLI 请求和 URL 会通过仅限当前用户访问的本地 IPC 通道（macOS 为 Unix Domain Socket，Windows 为 Named Pipe）转发给主进程。主进程会先保存编辑器中尚未落盘的内容，执行请求，按需刷新界面，然后返回结果。
- **GUI 未启动时（无头模式）**：CLI 会在排他文件锁保护下直接读写本地 `.md` 文件和 `metadata.json`，毫秒级完成后退出，不会拉起任何窗口。
- **直接读写文件说明**：直接读取 `notes/*.md` 永远是安全的。但在 Jotling **运行期间**，请通过 CLI 或 URL 协议创建和修改笔记，不要直接写入目录文件——外部新增或修改的文件仅在下次启动时扫描，且运行中的应用可能用内存状态覆盖外部修改。

---

## 笔记寻址（Target）

操作已有笔记的命令支持以下 6 种 `<target>` 形式：

| 形式 | 示例 | 行为 |
| --- | --- | --- |
| `<uuid>` | `f47ac10b-58cc-...` | `create`、`list`、`search` 返回的笔记唯一 ID，最可靠，推荐 Agent 使用 |
| `today` | `today` | 本地日期今日笔记，标题为 `YYYY-MM-DD`。不存在时自动创建；重命名标题不影响寻址 |
| `inbox` | `inbox` | 默认收集箱，标题为 `Inbox`。不存在时自动创建 |
| `current` | `current` | 悬浮窗当前打开的笔记 |
| `pinned:<n>` | `pinned:1` | 第 1–9 个置顶笔记（顺序同 `⌘1`–`⌘9` / `Ctrl+1`–`9`） |
| `title:<精确标题>` | `title:发版计划` | 按首行标题精确匹配；若有多篇同名笔记则返回 `AMBIGUOUS_TARGET` |

---

## CLI 命令参考

所有命令均支持以下全局参数：

- `--json`：输出结构化 JSON 信封（见[输出格式](#输出格式退出码与错误码)）。
- `--root <路径>`：覆盖默认笔记存储目录（等价于 `JOTLING_DIR`）。

### `capabilities`

探测协议版本、存储路径、限制和支持的指令列表。

```sh
jotling capabilities --json
```

### `create`

新建 Markdown 笔记，默认仅输出 `note_id`。

```sh
# 短文本
jotling create --title "灵感" --text "- 设计一套 Agent 协议"

# 通过管道传入长文本（推荐 Agent 使用）
git diff HEAD~1 | jotling create --title "代码审查" --stdin --source kimi-code --json

# 幂等创建：相同 --key 重复调用会返回已有笔记，不会重复创建
jotling create --title "每日站会" --key "standup:2026-11-30" --pin
```

| 参数 | 说明 |
| --- | --- |
| `--title <文本>` | 首行标题（未带 `#` 时自动补全 `# `），≤ 200 字符 |
| `--text <文本>` / `--stdin` | Markdown 正文，直接传入或从标准输入读取（二者互斥） |
| `--source <标识>` | 来源标记（如 `kimi-code`、`raycast`），≤ 64 字符 |
| `--key <键>` | 幂等键（≤ 128 字符）。重复调用返回原笔记且 `created: false` |
| `--pin` | 创建后置顶该笔记 |
| `--open` | 唤起悬浮窗并打开新笔记 |

### `append`

向目标笔记末尾追加 Markdown 内容。当目标为 `today` 或 `inbox` 且不存在时自动创建。

```sh
jotling append today --text "- [ ] 审阅发版说明"
echo "v0.2.0 部署完成" | jotling append inbox --stdin
```

| 参数 | 说明 |
| --- | --- |
| `--text <文本>` / `--stdin` | 要追加的内容（必填） |
| `--separator <文本>` | 原内容与追加内容之间的分隔符（默认 `"\n"`） |
| `--source <标识>` | 来源标记（自动创建目标笔记时记录） |
| `--open` | 追加完成后唤起悬浮窗展示该笔记 |

### `read`

读取笔记。默认向 stdout 输出原始 Markdown，加 `--json` 输出完整内容与元数据。

```sh
jotling read today
jotling read f47ac10b-58cc-4372-a567-0e02b2c3d479 --json
```

### `list`

按最近时间列出笔记。

```sh
jotling list --limit 20
jotling list --pinned --json
```

### `search`

对标题和全文进行模糊搜索。

```sh
jotling search "发版 checklist" --limit 5 --json
```

### `update`

全量替换笔记的 Markdown 内容。需要修改笔记时（包括勾选 `- [ ]` 待办项），先 `read` 读取内容，修改后通过 `update` 整体写回。

```sh
# 直接覆盖更新
jotling update today --text "# 今日\n\n- [x] 发布 v0.2.0"

# 携带版本号的安全「读取-修改-写回」
REV=$(jotling read today --json | jq -r '.data.revision')
jotling update today --stdin --if-revision "$REV" < updated.md
```

如果传入了 `--if-revision` 且笔记在你读取后被修改过，Jotling 会拒绝写入并返回 `REVISION_CONFLICT`（退出码 `4`），防止覆盖人类编辑的内容。

### `open`

唤起悬浮窗，交给人类审阅。

```sh
jotling open f47ac10b-58cc-4372-a567-0e02b2c3d479
jotling open today --line 12        # Phase 2：滚动定位到指定行
jotling open --search "路线图"      # 唤起并预填搜索面板
```

### `toggle`

显示或隐藏悬浮窗（等同于 `Alt+Space`）。

```sh
jotling toggle
```

### `notify`（Phase 2）

发送不抢焦点的轻量提醒，可关联到指定笔记。

```sh
jotling notify --text "构建已完成" --note today
```

---

## URL Scheme 参考

格式：`jotling://<动作>?<参数>`

- 所有参数值必须进行 **URL 编码**（UTF-8 百分号编码，换行用 `%0A`）。
- 布尔参数支持 `true` / `1` 与 `false` / `0`。
- 添加 `respond=clipboard` 可将执行结果的 JSON 信封复制到系统剪贴板。
- 数据查询与全量覆写（`read`、`list`、`update` 等）仅通过 CLI 提供；`jotling://search` 用于唤起可视化搜索面板。

| URL | 参数 | 作用 |
| --- | --- | --- |
| `jotling://create` | `title`, `text`, `source`, `key`, `pin`, `open`, `respond` | 静默新建笔记（默认 `open=false`） |
| `jotling://append` | `target`（必填）, `text`（必填）, `separator`, `source`, `open`, `respond` | 追加内容（`today` / `inbox` 自动创建） |
| `jotling://open` | `id` 或 `target`, `line` | 唤起悬浮窗并打开指定笔记 |
| `jotling://search` | `query`, `open=true` | 唤起悬浮窗并预填搜索关键词 |
| `jotling://toggle` | — | 显示 / 隐藏悬浮窗 |
| `jotling://notify`（Phase 2） | `text`（必填）, `note` | 发送不抢焦点的轻提醒 |

### 调用示例

**macOS 终端 / 快捷指令：**
```sh
open "jotling://create?title=阅读清单&text=-%20%5B%20%5D%20GPUI%20文档"
open "jotling://append?target=today&text=-%20%5Bx%5D%20完成协议设计"
open "jotling://search?query=路线图"
```

**Windows PowerShell：**
```powershell
Start-Process "jotling://create?title=灵感&text=对%20Agent%20友好的笔记"
```

---

## 输出格式、退出码与错误码

### 默认纯文本输出

专为 Unix 管道与命令替换设计：

| 命令 | stdout 输出 |
| --- | --- |
| `create` / `append` | `<note_id>` |
| `read` | 原始 Markdown 全文 |
| `list` | 每行 `<id>\t<title>\t<updated_at_iso>` |
| `search` | 每行 `<id>\t<title>\t<snippet>` |
| `update` | `<id> <new_revision>` |
| `open` / `toggle` / `notify` | `ok` |

### JSON 信封（`--json`）

**成功：**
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

**失败：**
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

### 退出码

| 退出码 | 错误码 | 含义 |
| --- | --- | --- |
| `0` | — | 成功 |
| `1` | `INTERNAL_ERROR` | 未预期的内部错误 |
| `2` | `INVALID_ARGUMENT`, `INVALID_URL`, `UNSUPPORTED_VERSION` | 参数、编码错误或协议版本不支持 |
| `3` | `TARGET_NOT_FOUND` | 目标笔记不存在 |
| `4` | `AMBIGUOUS_TARGET`, `REVISION_CONFLICT` | 匹配到多篇笔记或并发修改冲突 |
| `5` | `STORE_LOCKED`, `IPC_UNAVAILABLE`, `IO_ERROR` | 文件锁超时、主进程无响应或磁盘读写失败 |
| `6` | `PAYLOAD_TOO_LARGE`, `FORBIDDEN_ACTION` | 超出大小限制或请求了禁止的操作 |

---

## Agent 集成指南

### 给 Agent 的建议规则

1. 首次使用时先运行 `jotling capabilities --json` 确认可用性与大小限制。
2. 多行或大段内容优先使用 `--stdin` 管道，避免命令行转义与长度问题。
3. 创建可能重试的笔记时，始终传入确定性的 `--key`（例如 `review:<commit-sha>`）。
4. **后台读写时严禁加 `--open`**，只有在明确需要用户查看时才调用 `jotling open <id>`。
5. 修改已有笔记时，先 `read` 获取 `revision`，再用 `--if-revision` 调用 `update`。

### 可直接复用的 Agent Skill / Prompt 片段

将以下内容加入 Agent 的系统提示词、`AGENTS.md` 或 Skill 定义中：

```markdown
你可以使用本机已安装的 `jotling` CLI 管理用户的本地 Markdown 笔记：
- 探测环境：`jotling capabilities --json`
- 静默记笔记：`jotling create --title "标题" --stdin [--source "<你的名字>"] [--key "<幂等键>"]`，返回 note_id
- 追加日志：`jotling append today --text "内容"`（或目标 `inbox` / `<note_id>`）
- 搜索/读取：`jotling search "关键词" --json`、`jotling read <note_id>`
- 更新笔记：`jotling update <note_id> --stdin [--if-revision <版本号>]`
- 仅在需要用户查看时调用 `jotling open <note_id>`；后台读写严禁弹窗打扰用户。
```

### 完整示例：Coding Agent 工作流

```sh
#!/usr/bin/env bash
set -euo pipefail

SHA=$(git rev-parse HEAD)
NOTE_ID=$(git diff HEAD~1 | jotling create \
  --title "Review: ${SHA:0:7}" \
  --stdin \
  --source "kimi-code" \
  --key "review:$SHA")

jotling append today --text "- [ ] 审阅 $NOTE_ID"
jotling open "$NOTE_ID"
```

---

## 安全与限制

- **不暴露破坏性操作**：协议不提供彻底删除、清空回收站、修改设置/快捷键、任意文件路径访问等高危能力。
- **路径安全**：严格校验 UUID 格式；`title:` 仅在内存索引中匹配，绝不拼接文件路径。
- **大小限制**：
  - URL `text`：≤ **8 KB**
  - CLI `--stdin`：≤ **1 MB**
  - `title` ≤ 200 字符 · `source` ≤ 64 字符 · `key` ≤ 128 字符 · `notify` 文本 ≤ 200 字符
- **纯本地 IPC**：Socket / Named Pipe 仅允许当前操作系统用户访问（`0600` / 用户 SID），不开放任何 TCP 端口。
