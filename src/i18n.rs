use chrono::{Datelike as _, Local, TimeZone as _, Utc};
#[cfg(target_os = "macos")]
use objc2_foundation::NSLocale;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePref {
    #[default]
    System,
    English,
    Chinese,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    Zh,
}

impl Language {
    pub fn resolve(pref: LanguagePref) -> Self {
        match pref {
            LanguagePref::English => Self::En,
            LanguagePref::Chinese => Self::Zh,
            LanguagePref::System => Self::system(),
        }
    }

    #[cfg(target_os = "macos")]
    fn system() -> Self {
        let languages = NSLocale::preferredLanguages();
        for lang in languages.iter() {
            let code = lang.to_string().to_ascii_lowercase();
            if code.starts_with("zh") {
                return Self::Zh;
            }
            if code.starts_with("en") {
                return Self::En;
            }
        }
        Self::En
    }

    #[cfg(target_os = "windows")]
    fn system() -> Self {
        match crate::platform::system_locale() {
            Some(locale) if locale.to_ascii_lowercase().starts_with("zh") => Self::Zh,
            _ => Self::En,
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn system() -> Self {
        match std::env::var("LANG") {
            Ok(lang) if lang.to_ascii_lowercase().starts_with("zh") => Self::Zh,
            _ => Self::En,
        }
    }
}

#[macro_export]
macro_rules! trf {
    ($lang:expr, $en:expr, $zh:expr) => {
        match $lang {
            $crate::i18n::Language::En => $en,
            $crate::i18n::Language::Zh => $zh,
        }
    };
}

pub use crate::trf;

pub fn tr(lang: Language, key: &'static str) -> &'static str {
    match lang {
        Language::En => key,
        Language::Zh => zh(key),
    }
}

pub fn tr_text(lang: Language, text: &str) -> String {
    match lang {
        Language::En => text.to_string(),
        Language::Zh => match text {
            "New Note" => "新建笔记".into(),
            "No additional text" => "无额外内容".into(),
            other => other.to_string(),
        },
    }
}

pub fn relative_time(lang: Language, ts: i64, deleted: bool) -> String {
    let prefix = if deleted { "Deleted " } else { "" };
    if lang == Language::En {
        return crate::store::relative_time(ts, prefix);
    }
    let now = Utc::now().timestamp();
    let diff = (now - ts).max(0);
    if diff < 45 {
        return if deleted {
            "刚刚删除".into()
        } else {
            "刚刚".into()
        };
    }
    if diff < 3600 {
        let m = diff / 60;
        return if deleted {
            format!("{m} 分钟前删除")
        } else {
            format!("{m} 分钟前")
        };
    }
    let Some(dt) = Local.timestamp_opt(ts, 0).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let date = dt.date_naive();
    if date == today {
        let hm = dt.format("%H:%M");
        return if deleted {
            format!("删除于 {hm}")
        } else {
            hm.to_string()
        };
    }
    let days = (today - date).num_days();
    if days == 1 {
        return if deleted {
            "昨天删除".into()
        } else {
            "昨天".into()
        };
    }
    if days < 7 {
        return if deleted {
            format!("{days} 天前删除")
        } else {
            format!("{days} 天前")
        };
    }
    let md = format!("{}月{}日", date.month(), date.day());
    if date.year() == today.year() {
        if deleted {
            format!("删除于 {md}")
        } else {
            md
        }
    } else {
        let ymd = format!("{}年{}", date.year(), md);
        if deleted {
            format!("删除于 {ymd}")
        } else {
            ymd
        }
    }
}

fn zh(key: &'static str) -> &'static str {
    match key {
        "Settings" => "设置",
        "Global Hotkeys" => "全局快捷键",
        "Toggle Notes Window" => "唤起 / 隐藏窗口",
        "Create New Note" => "新建笔记",
        "Search Notes" => "搜索笔记",
        "Capture Selection to Inbox" => "捕获选中文本到收集箱",
        "Saved to Inbox" => "已保存到收集箱",
        "Select text to save first" => "请先选中要保存的文字",
        "Accessibility access required" => "请开启辅助功能权限",
        "Couldn't read selection" => "读取选区失败，请重试",
        "Selection Capture" => "选区捕获",
        "Double-tap Left Shift to Capture" => "双击左 Shift 捕获",
        "Capture selected text by quickly pressing Left Shift twice" => {
            "快速连按两次左 Shift 捕获当前选中的文本"
        }
        "Accessibility Access" => "辅助功能权限",
        "Granted — selection capture is ready" => "已授权，可以捕获选中文本",
        "Required to read selected text and detect double-Shift" => {
            "读取其他应用选中文本和检测双击 Shift 需要此权限"
        }
        "Open System Settings" => "打开系统设置",
        "Grant Accessibility access in System Settings to enable double-Shift capture" => {
            "请在系统设置中授予辅助功能权限后再开启双击 Shift 捕获"
        }
        "Failed to start double-Shift listener" => "启动双击 Shift 监听失败",
        "Save Hotkeys" => "保存快捷键",
        "Notes Window" => "笔记窗口",
        "Always on Top" => "窗口置顶",
        "Float above other windows and across all Spaces" => {
            "悬浮在其他窗口之上，并跨所有桌面空间显示"
        }
        "Show Toggle Button in Menu Bar" => "在菜单栏显示切换按钮",
        "Quickly show or hide Notes from the macOS menu bar" => "从 macOS 菜单栏快速显示或隐藏笔记",
        "Escape Key Loses Focus" => "Esc 键取消焦点",
        "Pressing Esc unfocuses the window instead of hiding it" => {
            "按 Esc 取消窗口焦点，而不是隐藏窗口"
        }
        "Show Format Bar" => "显示格式栏",
        "Display formatting controls at the bottom of the window" => "在窗口底部显示格式化工具栏",
        "Appearance" => "外观",
        "Theme" => "主题",
        "Follow macOS or force light / dark" => "跟随 macOS 系统，或强制浅色 / 深色",
        "System" => "跟随系统",
        "Light" => "浅色",
        "Dark" => "深色",
        "Language" => "语言",
        "Follow macOS or choose a language" => "跟随 macOS 系统，或手动选择语言",
        "Zoom" => "缩放",
        "Adjust note text size (⌘+ / ⌘-)" => "调整笔记文字大小 (⌘+ / ⌘-)",
        "Storage" => "存储",
        "Notes Folder" => "笔记文件夹",
        "Reveal" => "显示",
        "Change…" => "更改…",
        "Saved locally as plain .md files. Fully compatible with Obsidian." => {
            "以纯 .md 文件保存在本地，完全兼容 Obsidian。"
        }
        "Recently Deleted" => "最近删除",
        "Notes in Recently Deleted can be restored" => "最近删除中的笔记可以随时恢复",
        "Browse" => "浏览",
        "Empty…" => "清空…",
        "Done" => "完成",

        "Recently Deleted is Empty" => "最近删除为空",
        "Deleted notes will appear here before being removed permanently." => {
            "删除的笔记会先移到这里，之后才会被永久移除。"
        }
        "No Notes Found" => "未找到笔记",
        "Try a different title or keyword, or press ⌘N to create a note." => {
            "换个标题或关键词试试，或按 ⌘N 新建笔记。"
        }
        "No Notes Yet" => "还没有笔记",
        "Press ⌘N to capture your first thought." => "按 ⌘N 记录你的第一个想法。",
        "Pinned" => "已置顶",
        "Recent" => "最近",
        "Notes" => "笔记",
        "Viewing Trash" => "正在查看最近删除",
        "Open Note" => "打开笔记",
        "Restore" => "恢复",
        "Delete Forever" => "彻底删除",
        "Pin" => "置顶",
        "Delete" => "删除",
        "Close" => "关闭",

        "Normal Text (⌥⌘0)" => "正文 (⌥⌘0)",
        "Heading 1 (⌥⌘1)" => "一级标题 (⌥⌘1)",
        "Heading 2 (⌥⌘2)" => "二级标题 (⌥⌘2)",
        "Heading 3 (⌥⌘3)" => "三级标题 (⌥⌘3)",
        "Bold (⌘B)" => "加粗 (⌘B)",
        "Italic (⌘I)" => "斜体 (⌘I)",
        "Underline (⌘U)" => "下划线 (⌘U)",
        "Strikethrough (⇧⌘S)" => "删除线 (⇧⌘S)",
        "Inline Code (⌘E)" => "行内代码 (⌘E)",
        "Highlight (⇧⌘H)" => "高亮 (⇧⌘H)",
        "Link (⌘L)" => "链接 (⌘L)",
        "Bulleted List (⇧⌘8)" => "无序列表 (⇧⌘8)",
        "Numbered List (⇧⌘7)" => "有序列表 (⇧⌘7)",
        "Task List (⇧⌘9)" => "任务列表 (⇧⌘9)",
        "Blockquote (⇧⌘B)" => "引用 (⇧⌘B)",
        "Code Block (⌥⌘C)" => "代码块 (⌥⌘C)",
        "Divider (---)" => "分割线 (---)",
        "Add Image…" => "添加图片…",

        "Image" => "图片",
        "Navigation" => "导航",
        "Note" => "笔记",
        "Format" => "格式",
        "Paragraph" => "段落",
        "View" => "视图",
        "Application" => "应用",
        "Quick Look" => "快速查看",
        "Copy Image" => "复制图片",
        "Save Image As…" => "图片另存为…",
        "Reveal in Finder" => "在访达中显示",
        "Restore Note" => "恢复笔记",
        "Delete Permanently" => "永久删除",
        "Empty Recently Deleted…" => "清空最近删除…",
        "Browse Notes" => "浏览笔记",
        "New Note" => "新建笔记",
        "Unpin Note" => "取消置顶",
        "Pin Note" => "置顶笔记",
        "Duplicate Note" => "创建副本",
        "Copy as Markdown" => "复制为 Markdown",
        "Export as Markdown…" => "导出为 Markdown…",
        "Export as HTML…" => "导出为 HTML…",
        "Delete Note" => "删除笔记",
        "Delete All Notes…" => "删除所有笔记…",
        "Bold" => "加粗",
        "Italic" => "斜体",
        "Underline" => "下划线",
        "Strikethrough" => "删除线",
        "Inline Code" => "行内代码",
        "Highlight" => "高亮",
        "Add or Edit Link…" => "添加或编辑链接…",
        "Normal Text" => "正文",
        "Heading 1" => "一级标题",
        "Heading 2" => "二级标题",
        "Heading 3" => "三级标题",
        "Bulleted List" => "无序列表",
        "Ordered List" => "有序列表",
        "Task List" => "任务列表",
        "Blockquote" => "引用块",
        "Code Block" => "代码块",
        "Insert Horizontal Rule" => "插入分割线",
        "Insert Table" => "插入表格",
        "Move List Item Up" => "上移列表项",
        "Move List Item Down" => "下移列表项",
        "Hide Format Bar" => "隐藏格式栏",
        "Zoom In" => "放大",
        "Zoom Out" => "缩小",
        "Reset Zoom to 100%" => "重置缩放为 100%",
        "Turn Off Always on Top" => "关闭窗口置顶",
        "Keep Window Always on Top" => "保持窗口置顶",
        "Switch Appearance (System / Light / Dark)" => "切换外观（跟随系统 / 浅色 / 深色）",
        "Open Settings…" => "打开设置…",
        "Open Notes Folder in Finder" => "在访达中打开笔记文件夹",
        "Open Notes Folder" => "打开笔记文件夹",
        "Reveal in Explorer" => "在资源管理器中显示",
        "Quit Jotling" => "退出 Jotling",
        "No Actions Found" => "未找到匹配的操作",
        "Try searching for format, pin, export, or settings." => "试试搜索格式、置顶、导出或设置。",
        "Action Panel" => "命令面板",
        "Run Action" => "执行",

        "Text" => "正文",
        "Plain paragraph text" => "普通段落文本",
        "Large section heading" => "大号章节标题",
        "Medium section heading" => "中号章节标题",
        "Small section heading" => "小号章节标题",
        "Simple unordered list" => "简单的项目符号列表",
        "Numbered List" => "有序列表",
        "Ordered list with numbers" => "带数字编号的列表",
        "Track todos with checkboxes" => "用复选框跟踪待办事项",
        "Quote" => "引用",
        "Capture a quotation" => "记录一段引文",
        "Fenced code with highlighting" => "带语法高亮的代码块",
        "Divider" => "分割线",
        "Horizontal separator line" => "水平分隔线",
        "Insert an image from your Mac" => "从你的 Mac 插入图片",
        "Table" => "表格",
        "Insert a 3 × 3 table" => "插入 3 × 3 表格",
        "Insert or format block" => "插入或格式化区块",
        "No matching blocks" => "没有匹配的区块",
        "No matching emoji" => "没有匹配的表情",
        "Navigate" => "切换",
        "Insert" => "插入",

        "Search notes by title or content…" => "按标题或内容搜索笔记…",
        "Search actions…" => "搜索操作…",
        "Pinned note" => "已置顶笔记",
        "Unpinned note" => "已取消置顶",
        "Always on Top enabled" => "已开启窗口置顶",
        "Always on Top disabled" => "已关闭窗口置顶",
        "Delete Note Permanently?" => "永久删除这篇笔记？",
        "This note will be deleted immediately. You cannot undo this action." => {
            "此笔记将被立即删除，且无法撤销。"
        }
        "Copied note as Markdown" => "已复制为 Markdown",
        "Moved note to Recently Deleted" => "已移至最近删除",
        "Delete All Notes?" => "删除所有笔记？",
        "All notes will be moved to Recently Deleted." => "所有笔记都将移至最近删除。",
        "Delete All" => "全部删除",
        "Note restored" => "笔记已恢复",
        "Empty Recently Deleted?" => "清空最近删除？",
        "Empty" => "清空",
        "Recently Deleted emptied" => "最近删除已清空",
        "Image copied to clipboard" => "图片已复制到剪贴板",
        "Global hotkeys updated" => "全局快捷键已更新",
        "Back (⌘[)" => "后退 (⌘[)",
        "Forward (⌘])" => "前进 (⌘])",
        "Browse Notes (⌘P)" => "浏览笔记 (⌘P)",
        "Unpin Note (⇧⌘P)" => "取消置顶 (⇧⌘P)",
        "Pin Note (⇧⌘P)" => "置顶笔记 (⇧⌘P)",
        "Action Panel (⌘K)" => "命令面板 (⌘K)",
        "New Note (⌘N)" => "新建笔记 (⌘N)",
        "Apply" => "应用",
        "Remove" => "移除",
        "Cancel" => "取消",
        "Actions" => "操作",
        "Start writing… Type “/” for commands or “⌘K” for actions" => {
            "开始输入… 输入 “/” 插入区块，按 “⌘K” 打开命令面板"
        }
        "No additional text" => "无额外内容",

        "Jotling — Floating Markdown notes" => "Jotling — 悬浮 Markdown 笔记",
        "Protocol & CLI" => "协议与命令行",
        "Software Update" => "软件更新",
        "Check GitHub Releases for new versions" => "从 GitHub Releases 获取新版本",
        "Check once a day in the background" => "每天后台静默检查一次",
        "Check for Updates…" => "检查更新…",
        "Automatically check for updates" => "自动检查更新",
        "Check Now" => "立即检查",
        "Checking…" => "正在检查…",
        "Update Available" => "发现新版本",
        "Download" => "前往下载",
        "Later" => "稍后",
        "You're up to date!" => "当前已是最新版本",
        "Update Check Failed" => "检查更新失败",
        "Could not check for updates. Please try again later." => "无法检查更新，请稍后重试。",
        "OK" => "好",
        "Let scripts and AI agents capture notes silently" => {
            "让脚本和 AI Agent 在后台静默记录笔记"
        }
        "Install CLI" => "安装命令行工具",
        "Re-register Protocol" => "重新注册协议",
        "URL protocol registered" => "URL 协议已注册",
        "Toggle Notes" => "显示 / 隐藏笔记",
        "Select Images" => "选择图片",
        "Choose Notes Folder" => "选择笔记文件夹",
        _ => key,
    }
}
