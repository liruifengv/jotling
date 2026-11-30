# Jotling Agent Protocol 设计方案

> 本文档为内部架构与实现设计稿。面向使用者与 Agent 集成者的使用文档请参阅：
> [Protocol, CLI & Agent Integration (English)](protocol.md) | [协议、CLI 与 Agent 集成文档（简体中文）](protocol.zh-CN.md)

- **协议版本**：`v1`（草案）
- **适用平台**：macOS / Windows
- **目标读者**：Jotling 开发者、AI Agent / Skill / 自动化工具集成者

---

## 1. 背景与目标

Jotling 是一款本地优先（Local-first）、以纯 Markdown 文件存储的轻量悬浮笔记应用。为了让 AI Agent（如 Kimi Code、Claude Code、Cursor、自主脚本等）能够安全、可靠地把 Jotling 当作「随手记忆与剪贴板外的第二大脑」，同时支持用户在浏览器、快捷指令、启动器中快速触发，设计 **Jotling Agent Protocol**。

### 1.1 核心设计原则

1. **静默优先（Silent by Default）**：Agent 在后台读写笔记时，默认不弹出悬浮窗、不抢占键盘焦点；只有显式指定 `open` 时才唤起 UI。
2. **读写闭环（Read + Write）**：不仅支持创建与追加，还支持检索、读取、精准勾选任务，让 Agent 能查阅历史上下文。
3. **结构化与管道友好（Structured & Pipe-friendly）**：CLI 默认输出极简文本（如纯 `note_id` 或原始 Markdown），`--json` 输出完整结构化信封；长文本通过 `stdin` 传入。
4. **幂等与并发安全（Idempotent & Safe）**：支持幂等键 `key` 防止 Agent 重试产生重复笔记；支持版本号 `revision` 乐观锁防止覆盖人类正在编辑的内容。
5. **自描述（Self-Discoverable）**：通过 `capabilities` 暴露协议版本、指令 Schema 与存储路径，Agent 无需硬编码环境信息。
6. **人机协同（Human-in-the-loop）**：Agent 负责记录与整理，人类负责审阅；提供唤起定位与轻提醒能力。

---

## 2. 总体架构

### 2.1 一套内核，两种外部入口

所有外部请求统一解析为内部的 `ProtocolRequest`，由唯一的 `ProtocolExecutor` 执行并返回 `ProtocolResponse`。

```text
                   ┌──────────────────────┐
   AI Agent /      │  CLI: jotling <cmd>  │
   Shell / Skill ─▶ │  (stdin / stdout)    │
                   └──────────┬───────────┘
                              │
             ┌────────────────┴─────────────────┐
             ▼                                  ▼
   ┌──────────────────┐               ┌──────────────────┐
   │ GUI 正在运行     │               │ GUI 未运行       │
   │ 本地 IPC 转发    │               │ Headless 模式    │
   │ (UDS / NamedPipe)│               │ 直接读写 Store   │
   └────────┬─────────┘               └────────┬─────────┘
            │                                  │
            ▼                                  ▼
   ┌───────────────────────────────────────────────────┐
   │              ProtocolExecutor (统一内核)           │
   │  寻址解析 → 幂等/版本校验 → NoteStore 变更 → 响应  │
   └─────────────────────────┬─────────────────────────┘
                             ▲
                   ┌─────────┴──────────┐
 Browser /         │ URL: jotling://... │
 Raycast / 快捷指令 │ (系统协议分发)     │
                   └────────────────────┘
```

### 2.2 两种外部入口的职责划分

| 维度 | CLI 入口（Agent 主力） | URL Scheme 入口（轻量触发 / 人机协同） |
| --- | --- | --- |
| 形式 | `jotling <action> [options]` | `jotling://<action>?<query>` |
| 支持指令 | 全部指令（读 + 写 + 控制） | 写与控制类指令（`create` / `append` / `open` / `toggle` / `notify`） |
| 长文本传输 | `--stdin` 管道（上限 1 MB） | Query 参数 `text`（上限 8 KB） |
| 返回值 | stdout（纯文本 / `--json`）+ 进程退出码 | 默认无返回；可选 `respond=clipboard` 将 JSON 结果写入剪贴板 |
| GUI 未启动 | **无头模式**：直接操作本地 Store，不启动 GUI | 冷启动拉起 App，窗口初始化后消费队列中的 URL |

### 2.3 为什么需要 IPC 与无头双模？

- **GUI 运行时**：编辑器中可能有尚未落盘的输入（300ms 防抖保存）。CLI 请求必须通过本地 IPC 发给主进程，由主进程先 `flush` 当前笔记、执行操作、再局部刷新 UI，保证数据不丢、不错乱。
- **GUI 未运行时**：Agent 在后台批量读写不应拉起 GUI 窗口。无头模式直接加载 `NoteStore` 完成操作并原子落盘，毫秒级退出。

---

## 3. 通用约定

### 3.1 编码与时间

- 所有文本（URL、stdin、stdout、Markdown）统一使用 **UTF-8**。
- 笔记内部换行统一规范为 **LF (`\n`)**。
- 时间字段在 JSON 中同时提供 Unix 秒级时间戳（如 `updated_at`）与本地 ISO 8601 字符串（如 `updated_at_iso`），方便机器计算与人类阅读。

### 3.2 笔记寻址（Target）

涉及已有笔记的参数（`<target>` / `target`）支持以下 6 种形式：

| 形式 | 示例 | 说明 |
| --- | --- | --- |
| `<uuid>` | `f47ac10b-58cc-...` | 笔记内部唯一 ID（最精确，推荐 Agent 使用） |
| `current` | `current` | 用户当前打开的笔记（只读当前态，不建议作为默认写入目标） |
| `today` | `today` | 本地日期今日笔记，标题 `YYYY-MM-DD`；内部绑定幂等键 `daily:YYYY-MM-DD`，重命名标题不影响寻址，不存在时自动创建 |
| `inbox` | `inbox` | 默认收集箱，标题 `Inbox`；内部绑定幂等键 `inbox:default`，不存在时自动创建 |
| `pinned:<n>` | `pinned:1` | 第 1–9 个置顶笔记（对应 `⌘1`–`⌘9`） |
| `title:<精确标题>` | `title:Release Plan` | 按首行标题精确匹配；若匹配多篇则返回 `AMBIGUOUS_TARGET` |

### 3.3 JSON 响应信封

当 CLI 指定 `--json`，或 URL 指定 `respond=clipboard` 时，返回统一信封：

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

### 3.4 退出码与错误码

| 进程退出码 | 错误码 (`error.code`) | 含义 |
| --- | --- | --- |
| `0` | — | 成功 |
| `1` | `INTERNAL_ERROR` | 未预期的内部错误 |
| `2` | `INVALID_ARGUMENT` / `INVALID_URL` / `UNSUPPORTED_VERSION` | 参数缺失、URL 编码错误或协议版本不支持 |
| `3` | `TARGET_NOT_FOUND` | 目标笔记不存在 |
| `4` | `AMBIGUOUS_TARGET` / `REVISION_CONFLICT` | 匹配到多篇笔记，或版本冲突 |
| `5` | `STORE_LOCKED` / `IPC_UNAVAILABLE` / `IO_ERROR` | 存储被锁定、主进程无响应或磁盘读写失败 |
| `6` | `PAYLOAD_TOO_LARGE` / `FORBIDDEN_ACTION` | 超出长度限制或请求了禁止的操作 |

---

## 4. 指令集详细规范（v1）

### 4.1 `capabilities` — 能力探测与握手

Agent 首次接入时调用，获取环境信息与指令清单。

- **CLI**：`jotling capabilities [--json]`
- **URL**：不支持
- **参数**：无
- **默认输出**：`jotling <app_version> (protocol v1)`
- **`--json` 返回示例**：
  ```json
  {
    "ok": true,
    "protocol_version": 1,
    "action": "capabilities",
    "data": {
      "app_version": "0.2.0",
      "root": "/Users/alice/Library/Application Support/jotling",
      "gui_running": true,
      "current_note_id": "f47ac10b-...",
      "counts": { "notes": 42, "pinned": 3, "trash": 2 },
      "limits": { "url_text_bytes": 8192, "stdin_bytes": 1048576 },
      "actions": ["capabilities", "create", "append", "read", "list", "search", "update", "open", "toggle", "notify"]
    }
  }
  ```

---

### 4.2 `create` — 创建笔记

新建一篇 Markdown 笔记，支持幂等键防重。

- **CLI**：`jotling create [--title <str>] [--text <str> | --stdin] [--source <str>] [--key <str>] [--pin] [--open] [--json]`
- **URL**：`jotling://create?title=...&text=...&source=...&key=...&pin=true&open=false&respond=clipboard`

| 参数 | 类型 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- | --- |
| `title` | string | 否 | 无 | 笔记标题。自动规范为首行 `# <title>`（若已以 `#` 开头则原样作为首行） |
| `text` / `--stdin` | string | 否 | `""` | Markdown 正文；CLI 指定 `--stdin` 时从标准输入读取（与 `--text` 互斥） |
| `source` | string | 否 | 无 | 来源标识（如 `kimi-code`、`claude-code`、`raycast`），≤ 64 字符 |
| `key` | string | 否 | 无 | 幂等键（≤ 128 字符）。若已存在同 `key` 笔记，不新建，直接返回已有笔记且 `created=false` |
| `pin` | bool | 否 | `false` | 是否置顶该笔记 |
| `open` / `--open` | bool | 否 | `false` | 是否唤起悬浮窗并打开该笔记 |

- **CLI 默认输出**：仅输出 `note_id`（方便 `NOTE_ID=$(jotling create ...)`）。
- **`data` 返回字段**：`id`, `revision`, `title`, `uri`, `path`, `created` (`bool`), `pinned` (`bool`)。

---

### 4.3 `append` — 追加内容

向目标笔记末尾追加 Markdown 内容。若目标为 `today` / `inbox` 且尚不存在，会自动创建。

- **CLI**：`jotling append <target> [--text <str> | --stdin] [--separator <str>] [--source <str>] [--open] [--json]`
- **URL**：`jotling://append?target=today&text=...&separator=%0A&open=false`

| 参数 | 类型 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- | --- |
| `target` | Target | 是 | — | 见 [3.2 笔记寻址](#32-笔记寻址target) |
| `text` / `--stdin` | string | 是 | — | 追加的 Markdown 内容 |
| `separator` | string | 否 | `"\n"` | 正文与追加内容之间的分隔符（自动保证笔记末尾不残留多余空行） |
| `source` | string | 否 | 无 | 来源标识（首次自动创建 `today`/`inbox` 时记录） |
| `open` | bool | 否 | `false` | 是否唤起窗口展示该笔记 |

- **CLI 默认输出**：`note_id`
- **`data` 返回字段**：`id`, `revision`, `created_target` (`bool`, 是否新建了目标笔记), `appended_bytes` (`usize`)。

---

### 4.4 `read` — 读取笔记

读取单篇笔记的完整内容与元数据。

- **CLI**：`jotling read <target> [--meta] [--json]`
- **URL**：不支持

| 参数 | 类型 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- | --- |
| `target` | Target | 是 | — | 笔记寻址 |
| `--meta` | flag | 否 | `false` | 仅在非 JSON 模式下生效：向 stderr 输出元数据，stdout 保持纯净 Markdown |

- **CLI 默认输出**：原始 Markdown 全文（可直接管道给下一个工具）。
- **`--json` 返回示例**：
  ```json
  {
    "ok": true,
    "protocol_version": 1,
    "action": "read",
    "data": {
      "id": "f47ac10b-...",
      "revision": 3,
      "title": "Release Plan",
      "markdown": "# Release Plan\n\n- [ ] 打包\n",
      "pinned": false,
      "source": "kimi-code",
      "created_at": 1764500000,
      "updated_at": 1764501200,
      "path": "/Users/alice/Library/Application Support/jotling/notes/f47ac10b-....md"
    }
  }
  ```

---

### 4.5 `list` — 列出笔记

按最近打开/更新时间列出笔记摘要。

- **CLI**：`jotling list [--pinned] [--limit <n>] [--json]`
- **URL**：不支持

| 参数 | 类型 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- | --- |
| `--pinned` | bool | 否 | `false` | 仅列出置顶笔记 |
| `--limit` | usize | 否 | `50` | 最大返回条数（1–500） |

- **CLI 默认输出**：每行一条 `<id>\t<title>\t<updated_at_iso>`。
- **`--json` 返回 `data`**：
  ```json
  {
    "total": 42,
    "notes": [
      { "id": "f47ac10b-...", "title": "Release Plan", "snippet": "打包并打 tag…", "pinned": true, "pin_order": 1, "updated_at": 1764501200 }
    ]
  }
  ```

---

### 4.6 `search` — 全文检索

复用 Jotling 内置的模糊搜索引擎（标题 + 全文），返回结构化结果。

- **CLI**：`jotling search <query> [--limit <n>] [--json]`
- **URL**：`jotling://search?query=<关键词>&open=true`（*URL 模式下仅用于唤起 UI 搜索面板*）

| 参数 | 类型 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- | --- |
| `query` | string | 是 | — | 搜索关键词 |
| `--limit` | usize | 否 | `20` | 最大返回条数（1–100） |

- **CLI 默认输出**：每行一条 `<id>\t<title>\t<snippet>`。
- **`--json` 返回 `data`**：`{ "query": "...", "notes": [NoteSummary...] }`。

---

### 4.7 `update` — 全量更新（带乐观锁）

全量替换指定笔记的 Markdown 内容。为防止覆盖人类刚刚修改的内容，**强烈建议 Agent 先 `read` 获取 `revision`，再携带 `--if-revision` 提交**。

- **CLI**：`jotling update <target> [--text <str> | --stdin] [--if-revision <n>] [--json]`
- **URL**：不提供（避免网页误触发覆盖整篇笔记）

| 参数 | 类型 | 必填 | 默认值 | 说明 |
| --- | --- | --- | --- | --- |
| `target` | Target | 是 | — | 笔记寻址（不允许 `today`/`inbox` 自动创建） |
| `text` / `--stdin` | string | 是 | — | 新的完整 Markdown 内容 |
| `--if-revision` | u64 | 否 | 无 | 乐观锁：仅当当前 `revision` 等于该值时才执行，否则返回 `REVISION_CONFLICT` |

- **CLI 默认输出**：`<id> <new_revision>`
- **`data` 返回字段**：`id`, `revision` (更新后的新版本号), `updated_at`。

---

### 4.8 `open` — 唤起窗口审阅（Human-in-the-loop）

唤起悬浮窗并展示指定笔记，将上下文交还给人类。

- **CLI**：`jotling open [<target>] [--line <n>] [--search <query>]`
- **URL**：`jotling://open?id=<uuid>&line=12` 或 `jotling://open?target=today`

| 参数 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `target` / `id` | Target | 否 | 不传时仅唤起主窗口展示当前笔记 |
| `line` | usize | 否 | 滚动定位到指定行（1-based） |
| `search` | string | 否 | 唤起窗口并打开搜索面板预填关键词（等价于 `jotling://search?query=...`） |

- **行为**：激活 Jotling、跨桌面置顶显示悬浮窗、聚焦编辑器。
- **CLI 默认输出**：`ok`

---

### 4.9 `toggle` — 显隐主窗口

- **CLI**：`jotling toggle`
- **URL**：`jotling://toggle`
- **行为**：等同于按下全局快捷键 `Alt+Space`。

---

### 4.10 `notify` — 轻量状态提醒

在不弹出主窗口、不抢焦点的前提下向用户传递一条短消息（例如 Agent 长任务执行完毕）。

- **CLI**：`jotling notify --text <str> [--note <target>]`
- **URL**：`jotling://notify?text=构建已完成&note=<uuid>`

| 参数 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `text` | string | 是 | 提示内容（≤ 200 字符） |
| `note` | Target | 否 | 关联笔记。在菜单栏/托盘中短暂显示提示，点击可打开该笔记 |

- **行为**：若主窗口当前可见，在底部状态栏展示；若隐藏，通过系统通知（或托盘气泡）提示。

---

## 5. 数据模型扩展与并发控制

### 5.1 `NoteMeta` 扩展

在现有 `src/store.rs` 的 `NoteMeta` 中新增三个可选/带默认值字段（兼容既有 `metadata.json` 反序列化）：

```rust
pub struct NoteMeta {
    // ... 现有字段 ...
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
    #[serde(default = "default_revision")]
    pub revision: u64, // 初始为 1，每次内容变更 +1
}
```

- `idempotency_key` 同时服务于外部 Agent 的 `key` 与内部保留键（`daily:YYYY-MM-DD`、`inbox:default`）。
- 外部 `key` 统一加前缀存储为 `ext:<key>`，避免与内部保留键冲突。

### 5.2 并发与一致性规则

1. **GUI 在线时**：所有协议写操作由主线程串行执行：
   - 先保存当前编辑器脏数据并 `store.flush()`。
   - 执行协议变更，`revision + 1`，原子写盘。
   - 若被修改的是当前打开的笔记且窗口可见：若编辑器未聚焦/无未保存改动，平滑更新内容并尽量保持滚动位置；若用户正在输入，合并前已完成 flush，按新内容重新加载并保留光标行。
2. **GUI 离线（Headless）时**：
   - 在 `root/.lock` 获取排他文件锁（超时 3 秒，超时返回 `STORE_LOCKED`）。
   - 重新从磁盘加载最新 `metadata.json` 和目标 `.md`，执行修改后原子写回，释放锁。
   - 绝不缓存跨进程的内存态。

---

## 6. 平台接入方案

### 6.1 macOS

- **URL 注册**：在 `assets/Info.plist` 增加：
  ```xml
  <key>CFBundleURLTypes</key>
  <array>
      <dict>
          <key>CFBundleURLName</key>
          <string>com.jotling.app.url</string>
          <key>CFBundleURLSchemes</key>
          <array>
              <string>jotling</string>
          </array>
      </dict>
  </array>
  ```
- **URL 接收**：使用 GPUI 自带的 `cx.on_open_urls(...)`。冷启动时先存入 `pending_urls`，待 `NotesWindow` 创建完成后消费。
- **本地 IPC**：Unix Domain Socket，路径 `${TMPDIR}/jotling-${UID}.sock`，文件权限 `0600`。协议采用单行 JSON（NDJSON）请求/响应。
- **CLI 分发**：提供 `jotling install-cli`（及设置页按钮），将 `/Applications/Jotling.app/Contents/MacOS/jotling` 软链到 `/usr/local/bin/jotling`。

### 6.2 Windows

- **URL 注册**：首次启动时写入当前用户注册表（免管理员权限）：
  - `HKCU\Software\Classes\jotling` → 默认 `URL:Jotling Protocol`，空字符串值 `URL Protocol`
  - `HKCU\Software\Classes\jotling\DefaultIcon` → `"<exe_path>",0`
  - `HKCU\Software\Classes\jotling\shell\open\command` → `"<exe_path>" --url "%1"`
  - 设置页提供「重新注册协议」按钮，应对用户移动 `jotling.exe` 的情况。
- **单实例与转发**：主进程监听 Named Pipe `\\.\pipe\com.jotling.app.ipc`（仅限当前用户 SID 访问）。次进程检测到 `--url` 或 CLI 子命令时，连接管道转发请求，将主进程返回的 stdout/stderr/退出码原样回传后退出。

---

## 7. 安全与限制

1. **能力最小化**：协议不暴露「彻底删除」「清空回收站」「修改设置/快捷键」「读取任意文件路径」等高危操作。
2. **防路径穿越**：`<uuid>` 严格校验 UUID v4 格式；`title:` 仅匹配内存索引，绝不直接拼接文件路径。
3. **大小限制**：
   - URL 单次 `text` ≤ **8 KB**（超出返回 `PAYLOAD_TOO_LARGE`）。
   - CLI `--stdin` 单次 ≤ **1 MB**。
   - `title` ≤ 200 字符，`source` ≤ 64 字符，`key` ≤ 128 字符。
4. **本机隔离**：IPC Socket / Pipe 仅允许当前操作系统用户访问，不监听任何 TCP 端口。
5. **URL 脱敏**：不在日志中完整打印含正文的 URL；历史命令记录建议优先使用 `--stdin` 而非命令行明文。

---

## 8. Agent 集成实战

### 8.1 场景一：Coding Agent 自动记录与请人类审阅

```bash
# 1. 环境探测
jotling capabilities --json

# 2. 将代码审查结果静默保存为笔记（幂等键防重试重复创建）
NOTE_ID=$(git diff HEAD~1 | jotling create \
  --title "Review: $(git rev-parse --short HEAD)" \
  --stdin \
  --source "kimi-code" \
  --key "review:$(git rev-parse HEAD)")

# 3. 在今日笔记添加待办
jotling append today --text "- [ ] 审阅 $NOTE_ID 的变更建议"

# 4. 唤起悬浮窗请人类过目
jotling open "$NOTE_ID"
```

### 8.2 场景二：读取记忆 → 修改 → 乐观锁写回

```bash
# 1. 搜索相关笔记
jotling search "发版 checklist" --json

# 2. 读取笔记与版本号
RESP=$(jotling read "title:Release Checklist" --json)
REV=$(echo "$RESP" | jq -r '.data.revision')

# 3. 修改后携带版本号写回，冲突时重新读取合并
jotling update "title:Release Checklist" --stdin --if-revision "$REV" < updated.md
```

### 8.3 给 Agent 的 Skill / Prompt 片段（可直接复用）

```markdown
你可以使用本机已安装的 `jotling` CLI 管理用户的本地 Markdown 笔记：
- 探测环境：`jotling capabilities --json`
- 静默记笔记：`jotling create --title "标题" --stdin [--source "<你的名字>"] [--key "<幂等键>"]`，返回 note_id
- 追加日志：`jotling append today --text "内容"`（或目标 `inbox` / `<note_id>`）
- 搜索/读取：`jotling search "关键词" --json`、`jotling read <note_id>`
- 更新笔记：`jotling update <note_id> --stdin [--if-revision <版本号>]`
- 仅在需要用户查看时调用 `jotling open <note_id>`；后台读写严禁弹窗打扰用户。
```

---

## 9. 实施路线图

### Phase 1：核心闭环（MVP）
- `src/protocol.rs`：请求/响应模型、URL 与参数解析、错误码、单元测试。
- `src/store.rs`：`NoteMeta` 扩展（`source` / `idempotency_key` / `revision`）、Headless 文件锁与原子操作。
- `src/cli.rs` + `src/ipc.rs`：CLI 入口、无头模式、macOS UDS / Windows Named Pipe 转发。
- 支持指令：`capabilities`、`create`、`append`、`read`、`list`、`search`、`update`、`open`、`toggle`。
- 平台注册：macOS `Info.plist` + `cx.on_open_urls` + `jotling install-cli` 软链；Windows 注册表 + 单实例管道 + 设置页「修复协议注册」。
- 冒烟测试与双语 README 文档。

### Phase 2：体验增强
- `notify`（系统/托盘提醒）。
- `open --line <n>` 精确滚动定位。

### Phase 3：深度人机协同
- `jotling ask --prompt "是否继续发版？"`：弹出悬浮输入框，阻塞等待人类输入并返回给 Agent（带超时）。
- 可选 MCP Server 包装（`jotling mcp`），基于同一 `ProtocolExecutor` 暴露给 MCP 客户端。
