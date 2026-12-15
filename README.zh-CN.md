# Jotling

<p align="center">
  <img src="assets/logo-1024.png" width="128" alt="Jotling 图标">
</p>

<p align="center">
  <a href="README.md">English</a> | <strong>简体中文</strong> | <a href="CHANGELOG.md">更新日志</a>
</p>

一款轻量、始终置顶的 macOS / Windows Markdown 悬浮笔记应用，使用 Rust 与 [GPUI](https://www.gpui.rs) 构建。

*Jotling：在念头溜走之前，随手把它记下来。*

用一个紧凑的悬浮窗口随时记录灵感、会议纪要和待办事项，一键全局唤起。笔记以纯 `.md` 文件保存在本地，可与 Obsidian、VS Code 或任意文本编辑器无缝配合使用。

## 下载

前往 [GitHub Releases](https://github.com/liruifengv/jotling/releases/latest) 下载最新安装包：

| 文件 | 平台 / 适用机型 |
| --- | --- |
| `jotling-<version>-arm64.dmg` | macOS — Apple Silicon（M1 / M2 / M3 / M4 及更新机型） |
| `jotling-<version>-x86_64.dmg` | macOS — Intel 芯片 Mac |
| `jotling-<version>-universal.dmg` | macOS — 通用版本（同时支持 Apple Silicon 和 Intel） |
| `jotling-<version>-windows-x86_64.zip` | Windows 10 / 11（x86_64） |

### 安装

**macOS**

1. 打开下载的 `.dmg` 镜像，将 **Jotling.app** 拖入 **应用程序（Applications）**。
2. 从启动台或聚焦搜索中打开 **Jotling**。

> **首次打开的安全提示**：当前发布版本使用本地 ad-hoc 签名，尚未进行 Apple 开发者证书公证。如果 macOS 提示“无法检查是否包含恶意软件”，请在访达中**右键（或按住 Control 点击）`Jotling.app` → 打开 → 打开**，或前往 **系统设置 → 隐私与安全性 → 仍要打开**。也可以在终端中执行以下命令移除隔离属性：
>
> ```sh
> xattr -dr com.apple.quarantine /Applications/Jotling.app
> ```

**Windows**

1. 将 `jotling-<version>-windows-x86_64.zip` 解压到任意目录。
2. 双击运行 **jotling.exe**。如果弹出 Windows SmartScreen 提示，点击 **“更多信息” → “仍要运行”**（当前程序尚未购买代码签名证书）。

## 快速上手

1. **唤起窗口**：在任意应用中按 `Alt+Space`（macOS 为 `⌥Space`）即可显示或隐藏悬浮笔记窗口，也可以点击 macOS 菜单栏图标或 Windows 右下角系统托盘图标（右键托盘图标可打开菜单）。在 Windows 上，下文所有 `⌘` 快捷键均对应 `Ctrl` 键。
2. **直接输入 Markdown**：输入 `#` 标题、`**加粗**`、`*斜体*`、`- [ ]` 待办、`>` 引用或代码块，格式会随输入实时渲染。
3. **插入区块与表情**：输入 `/` 可插入标题、列表、表格、图片或分割线（中文界面下支持 `/标题`、`/表格` 等中文搜索）；输入 `:名称`（如 `:fire`）可插入 Emoji。
4. **查找与整理笔记**：
   - `⌘N` — 新建笔记（全局快捷键为 `⌥⇧N`）
   - `⌘P` — 搜索笔记（全局快捷键为 `⌥P`）
   - `⌘K` — 打开命令面板（支持中英文混合搜索）
   - `⇧⌘P` — 置顶当前笔记，之后可随时用 `⌘1`–`⌘9` 快速跳转
5. **全局选区捕获**：在任意应用中选中文字按 `⌥⇧C`（Windows 为 `Ctrl+Shift+C`），或在设置中开启「双击左 Shift 捕获」，即可不打断当前窗口，将选中文本作为 `- [ ]` 待办静默追加到 `# Inbox`。隐藏笔记窗口时，焦点会自动回到之前的应用。macOS 上请在弹窗或设置页中授予「辅助功能」权限以读取选中文本。
6. **个性化设置**：按 `⌘,` 打开设置，可切换主题（跟随系统 / 浅色 / 深色）、界面语言（English / 简体中文）、全局快捷键以及笔记存储目录。

笔记会自动以纯 `.md` 文件保存在 `~/Library/Application Support/jotling/notes/`，每篇笔记和各页面的滚动位置都会被记住，重启后自动恢复。

## 功能特性

- **悬浮窗口**：无边框、半透明、GPU 渲染面板，始终悬浮在其他窗口之上并跨所有 macOS 桌面空间显示，支持 `⌥Space` 或菜单栏图标全局唤起；隐藏窗口时自动将焦点交还给之前的应用。
- **全局选区捕获**：在任意应用中按 `⌥⇧C`（Windows 为 `Ctrl+Shift+C`）或可选双击左 `Shift`，无需切换窗口即可将选中文本作为 `- [ ]` 待办收入 `# Inbox`，自动保留并恢复原剪贴板内容。
- **所见即所得 Markdown**：输入标准 Markdown 语法（`#`、`**`、`*`、`` ` ``、`~~`、`>`、`- [ ]`、代码块、表格）即可实时看到排版效果。
- **斜杠命令与 Emoji 选择器**：输入 `/` 插入标题、列表、任务、引用、代码块、表格、分割线或图片；输入 `:name` 搜索并插入 Emoji。
- **命令面板（`⌘K`）**：模糊搜索所有操作——格式化、置顶、创建副本、导出、图片工具、视图选项和设置。
- **快速笔记搜索（`⌘P`）**：对标题和全文进行模糊搜索，置顶笔记排在最前，最近笔记紧随其后。
- **置顶笔记与历史导航**：用 `⇧⌘P` 置顶重要笔记，用 `⌘1`–`⌘9` 一键直达，用 `⌘[` / `⌘]` 在打开过的笔记间前进后退。
- **图片支持**：支持剪贴板截图粘贴、从访达拖拽文件，或通过 `/image` 选择图片；选中图片可快速预览（Quick Look）、复制、另存为或在访达中显示。
- **格式化工具栏与缩放**：可选的底部格式栏实时高亮当前格式状态，支持 `⌘+` / `⌘-` / `⌘0` 文字缩放。
- **最近删除**：删除的笔记会先进入只读回收站，可随时恢复或彻底删除。
- **主题与中英双语界面**：自动跟随 macOS 深浅色外观，也可在设置中强制浅色或深色；界面语言跟随系统或手动切换 English / 简体中文。
- **滚动位置记忆**：每篇笔记、笔记列表、最近删除和设置页都会记住各自的滚动位置。
- **本地优先存储**：纯 Markdown 文件加一个小型 JSON 元数据文件，无需注册账号，不被云端绑定。
- **更新检查与提醒**：每天最多在后台静默检查一次 GitHub Releases（可在设置中关闭），发现新版本时在设置页和菜单栏 / 托盘中提示，也支持手动「检查更新…」。绝不弹窗抢占焦点。

## 协议、CLI 与 Agent 集成

Jotling 内置对 Agent 友好的本地协议（`v1`），支持脚本、启动器和 AI Agent 在后台静默记录、搜索和读取笔记，不抢占焦点：

```sh
# 通过 URL Scheme 唤起（macOS）
open "jotling://create?title=灵感&text=对%20Agent%20友好的笔记"

# 通过 CLI 管道保存长文本（返回新笔记 ID）
git diff HEAD~1 | jotling create --title "代码审查" --stdin --source kimi-code

# 追加到今日笔记、整体更新笔记，或以 JSON 格式搜索
jotling append today --text "- [ ] 审阅发版说明"
jotling update today --stdin < updated.md
jotling search "发版" --json
```

完整的安装配置、指令参考、错误码以及可直接复用的 Agent Skill 提示词，请参阅 **[协议、CLI 与 Agent 集成文档](docs/protocol.zh-CN.md)**（[English](docs/protocol.md)）。

## 快捷键

### 窗口与笔记

| 操作 | 快捷键 |
| --- | --- |
| 显示 / 隐藏笔记窗口（全局） | `⌥Space` |
| 新建笔记（窗口内） | `⌘N` |
| 新建笔记（全局） | `⌥⇧N` |
| 浏览与搜索笔记 | `⌘P` |
| 搜索笔记（全局） | `⌥P` |
| 捕获选中文本到收集箱（全局） | `⌥⇧C` 或双击左 `Shift`（需在设置开启） |
| 打开命令面板 | `⌘K` |
| 置顶 / 取消置顶当前笔记 | `⇧⌘P` |
| 跳转到置顶笔记 1–9 | `⌘1` – `⌘9` |
| 置顶选中的笔记（搜索列表中） | `⌘.` |
| 后退 / 前进 | `⌘[` / `⌘]` |
| 移至最近删除 | `⌃⇧⌫` |
| 打开最近删除（搜索列表中） | `⇧⌘D` |
| 复制笔记为 Markdown | `⇧⌘C` |
| 放大 / 缩小 / 重置缩放 | `⌘+` / `⌘-` / `⌘0` |
| 设置 | `⌘,` |
| 隐藏窗口 / 关闭面板 | `Esc` 或 `⌘W` |

全局快捷键可在 **设置 → 全局快捷键** 中自定义。在 Windows 上，`⌘` 对应 `Ctrl`，`⌥` 对应 `Alt`（例如 `⌘K` 即 `Ctrl+K`）。

### 编辑与格式化

| 操作 | 快捷键 |
| --- | --- |
| 斜杠命令菜单 | `/` |
| 行内 Emoji 选择器 | `:` + 至少 2 个字母 |
| 加粗 / 斜体 / 下划线 | `⌘B` / `⌘I` / `⌘U` |
| 删除线 / 高亮 | `⇧⌘S` / `⇧⌘H` |
| 行内代码 | `⌘E` |
| 添加或编辑链接 | `⌘L` |
| 正文 | `⌥⌘0` |
| 一级 / 二级 / 三级标题 | `⌥⌘1` / `⌥⌘2` / `⌥⌘3` |
| 有序 / 无序 / 任务列表 | `⇧⌘7` / `⇧⌘8` / `⇧⌘9` |
| 勾选 / 取消勾选任务 | `⌘Enter` |
| 引用 / 代码块 | `⇧⌘B` / `⌥⌘C` |
| 增加 / 减少列表缩进 | `Tab` / `⇧Tab` |
| 上移 / 下移列表项 | `⌥⇧↑` / `⌥⇧↓` |
| 撤销 / 重做 | `⌘Z` / `⇧⌘Z` |

## 数据存储

默认情况下，macOS 下笔记保存在 `~/Library/Application Support/jotling/`，Windows 下保存在 `%APPDATA%\jotling\`（可通过 `JOTLING_DIR` 环境变量覆盖，或在设置中更改目录）：

```text
jotling/
├── metadata.json          # 置顶顺序、当前笔记、滚动位置、回收站索引、设置
├── notes/
│   ├── <note-id>.md       # 纯 Markdown 笔记（首行作为标题）
│   └── assets/<note-id>/  # 每篇笔记关联的图片资源
└── trash/                 # 最近删除的笔记及其资源
```

直接放入 `notes/` 目录下的任意 `.md` 文件都会在启动时自动识别。

## 从源码构建

### 环境要求

- macOS（Apple Silicon 或 Intel）或 Windows 10 / 11（x86_64）
- Rust **1.98+**（仓库自带 `rust-toolchain.toml`，使用 `stable` 工具链）

### 运行

```sh
cargo run
```

### 打包 macOS `.app` 与 `.dmg`

```sh
cargo build --release
./scripts/package.sh
# 输出：dist/Jotling.app 和 dist/jotling-<version>-<arch>.dmg
```

## 开发

```sh
# 运行集成冒烟测试（真实 GPUI 无头窗口与输入分发）
cargo test

# 对所有目标运行 Lint
cargo clippy --all-targets

# 使用离屏 Metal 渲染器输出主要界面状态的 PNG 预览图
cargo run --example preview
# 输出：/tmp/jotling-previews/*.png（可通过 JOTLING_PREVIEW_DIR 自定义目录）
```

## 技术栈

- [GPUI](https://www.gpui.rs) — Zed 出品的 GPU 加速桌面 UI 框架
- [gpui-kit / gpui-component](https://github.com/longbridge/gpui-component) — 桌面 UI 组件、主题与图标
- [gpui-kit-markdown-editor](https://github.com/wabzqem/gpui-kit-markdown-editor) — 基于区块的所见即所得 Markdown 编辑器
- [global-hotkey](https://crates.io/crates/global-hotkey) — 系统级全局快捷键注册
- [arboard](https://crates.io/crates/arboard) — 剪贴板文本、图片与文件访问
