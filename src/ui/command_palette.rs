use fuzzy_matcher::FuzzyMatcher as _;
use fuzzy_matcher::skim::SkimMatcherV2;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, ParentElement as _, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

pub type ActionCallback = std::rc::Rc<dyn Fn(AppCommand, &mut Window, &mut App)>;

use crate::i18n::{Language, tr, trf};
use crate::ui::theme::{Palette, empty_state, footer_hint, icon, section_label, shortcuts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppCommand {
    NewNote,
    BrowseNotes,
    TogglePin,
    DuplicateNote,
    CopyMarkdown,
    ExportMarkdown,
    ExportHtml,
    DeleteNote,
    DeleteAllNotes,
    RestoreNote,
    DeletePermanently,
    EmptyTrash,
    Bold,
    Italic,
    Underline,
    Strike,
    InlineCode,
    Highlight,
    EditLink,
    NormalText,
    Heading(u8),
    BulletList,
    OrderedList,
    TaskList,
    Blockquote,
    CodeBlock,
    HorizontalRule,
    InsertTable,
    AddImage,
    MoveItemUp,
    MoveItemDown,
    ToggleFormatBar,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleAlwaysOnTop,
    CycleAppearance,
    QuickLookImage,
    CopyImage,
    SaveImageAs,
    RevealImage,
    OpenSettings,
    OpenFolder,
    Quit,
}

#[derive(Clone, Debug)]
pub struct ActionContext {
    pub in_trash: bool,
    pub trash_empty: bool,
    pub pinned: bool,
    pub format_bar_visible: bool,
    pub always_on_top: bool,
    pub has_image_selected: bool,
    pub note_has_content: bool,
}

#[derive(Clone, Debug)]
pub struct ActionItem {
    pub command: AppCommand,
    pub title: &'static str,
    pub section: &'static str,
    pub keywords: &'static str,
    pub icon: IconName,
    pub keys: &'static [&'static str],
    pub danger: bool,
}

impl ActionItem {
    fn new(
        command: AppCommand,
        title: &'static str,
        section: &'static str,
        keywords: &'static str,
        icon: IconName,
        keys: &'static [&'static str],
    ) -> Self {
        Self {
            command,
            title,
            section,
            keywords,
            icon,
            keys,
            danger: false,
        }
    }

    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

pub fn build_actions(ctx: &ActionContext) -> Vec<ActionItem> {
    use AppCommand::*;
    let mut items = Vec::new();

    if ctx.has_image_selected && !ctx.in_trash {
        items.push(ActionItem::new(
            QuickLookImage,
            "Quick Look",
            "Image",
            "preview image space",
            IconName::Eye,
            &["Space"],
        ));
        items.push(ActionItem::new(
            CopyImage,
            "Copy Image",
            "Image",
            "copy image clipboard",
            IconName::Copy,
            &[],
        ));
        items.push(ActionItem::new(
            SaveImageAs,
            "Save Image As…",
            "Image",
            "export save image file",
            IconName::ImageDown,
            &[],
        ));
        items.push(ActionItem::new(
            RevealImage,
            if cfg!(target_os = "macos") {
                "Reveal in Finder"
            } else {
                "Reveal in Explorer"
            },
            "Image",
            "finder explorer reveal file image",
            IconName::FolderOpen,
            &[],
        ));
    }

    if ctx.in_trash {
        items.push(ActionItem::new(
            RestoreNote,
            "Restore Note",
            "Recently Deleted",
            "restore undelete recover trash",
            IconName::RotateCcw,
            &["⇧", "⌘", "R"],
        ));
        items.push(
            ActionItem::new(
                DeletePermanently,
                "Delete Permanently",
                "Recently Deleted",
                "delete forever remove trash",
                IconName::Trash,
                &["⌃", "⇧", "⌫"],
            )
            .danger(),
        );
        if !ctx.trash_empty {
            items.push(
                ActionItem::new(
                    EmptyTrash,
                    "Empty Recently Deleted…",
                    "Recently Deleted",
                    "empty trash clear all deleted",
                    IconName::Trash,
                    &[],
                )
                .danger(),
            );
        }
        items.push(ActionItem::new(
            BrowseNotes,
            "Browse Notes",
            "Navigation",
            "search browse notes list",
            IconName::Search,
            &["⌘", "P"],
        ));
    } else {
        items.push(ActionItem::new(
            NewNote,
            "New Note",
            "Note",
            "create new note add",
            IconName::Plus,
            &["⌘", "N"],
        ));
        items.push(ActionItem::new(
            BrowseNotes,
            "Browse Notes",
            "Note",
            "search browse notes list",
            IconName::Search,
            &["⌘", "P"],
        ));
        items.push(ActionItem::new(
            TogglePin,
            if ctx.pinned { "Unpin Note" } else { "Pin Note" },
            "Note",
            "pin unpin favorite star",
            if ctx.pinned {
                IconName::PinOff
            } else {
                IconName::Pin
            },
            &["⇧", "⌘", "P"],
        ));
        items.push(ActionItem::new(
            DuplicateNote,
            "Duplicate Note",
            "Note",
            "duplicate copy clone note",
            IconName::Copy,
            &[],
        ));
        if ctx.note_has_content {
            items.push(ActionItem::new(
                CopyMarkdown,
                "Copy as Markdown",
                "Note",
                "copy markdown clipboard source",
                IconName::Clipboard,
                &["⇧", "⌘", "C"],
            ));
            items.push(ActionItem::new(
                ExportMarkdown,
                "Export as Markdown…",
                "Note",
                "export save markdown md file",
                IconName::FileDown,
                &[],
            ));
            items.push(ActionItem::new(
                ExportHtml,
                "Export as HTML…",
                "Note",
                "export save html web page",
                IconName::FileCode,
                &[],
            ));
        }
        items.push(
            ActionItem::new(
                DeleteNote,
                "Delete Note",
                "Note",
                "delete move to trash remove note",
                IconName::Trash,
                &["⌃", "⇧", "⌫"],
            )
            .danger(),
        );
        items.push(
            ActionItem::new(
                DeleteAllNotes,
                "Delete All Notes…",
                "Note",
                "delete all clear everything trash",
                IconName::Trash,
                &[],
            )
            .danger(),
        );

        items.push(ActionItem::new(
            Bold,
            "Bold",
            "Format",
            "format bold strong",
            IconName::Bold,
            &["⌘", "B"],
        ));
        items.push(ActionItem::new(
            Italic,
            "Italic",
            "Format",
            "format italic emphasis",
            IconName::Italic,
            &["⌘", "I"],
        ));
        items.push(ActionItem::new(
            Underline,
            "Underline",
            "Format",
            "format underline u",
            IconName::Underline,
            &["⌘", "U"],
        ));
        items.push(ActionItem::new(
            Strike,
            "Strikethrough",
            "Format",
            "format strike strikethrough delete",
            IconName::Strikethrough,
            &["⇧", "⌘", "S"],
        ));
        items.push(ActionItem::new(
            InlineCode,
            "Inline Code",
            "Format",
            "format inline code mono",
            IconName::Code,
            &["⌘", "E"],
        ));
        items.push(ActionItem::new(
            Highlight,
            "Highlight",
            "Format",
            "format highlight mark yellow",
            IconName::Highlighter,
            &["⇧", "⌘", "H"],
        ));
        items.push(ActionItem::new(
            EditLink,
            "Add or Edit Link…",
            "Format",
            "format link url href",
            IconName::Link,
            &["⌘", "L"],
        ));
        items.push(ActionItem::new(
            NormalText,
            "Normal Text",
            "Paragraph",
            "paragraph normal text clear heading",
            IconName::Type,
            &["⌥", "⌘", "0"],
        ));
        items.push(ActionItem::new(
            Heading(1),
            "Heading 1",
            "Paragraph",
            "heading h1 title",
            IconName::Heading1,
            &["⌥", "⌘", "1"],
        ));
        items.push(ActionItem::new(
            Heading(2),
            "Heading 2",
            "Paragraph",
            "heading h2 subtitle",
            IconName::Heading2,
            &["⌥", "⌘", "2"],
        ));
        items.push(ActionItem::new(
            Heading(3),
            "Heading 3",
            "Paragraph",
            "heading h3",
            IconName::Heading3,
            &["⌥", "⌘", "3"],
        ));
        items.push(ActionItem::new(
            BulletList,
            "Bulleted List",
            "Paragraph",
            "bullet unordered list ul",
            IconName::List,
            &["⇧", "⌘", "8"],
        ));
        items.push(ActionItem::new(
            OrderedList,
            "Ordered List",
            "Paragraph",
            "ordered numbered list ol",
            IconName::ListOrdered,
            &["⇧", "⌘", "7"],
        ));
        items.push(ActionItem::new(
            TaskList,
            "Task List",
            "Paragraph",
            "task todo checkbox list",
            IconName::ListTodo,
            &["⇧", "⌘", "9"],
        ));
        items.push(ActionItem::new(
            Blockquote,
            "Blockquote",
            "Paragraph",
            "quote blockquote",
            IconName::Quote,
            &["⇧", "⌘", "B"],
        ));
        items.push(ActionItem::new(
            CodeBlock,
            "Code Block",
            "Paragraph",
            "code block fence pre",
            IconName::SquareCode,
            &["⌥", "⌘", "C"],
        ));
        items.push(ActionItem::new(
            HorizontalRule,
            "Insert Horizontal Rule",
            "Paragraph",
            "divider rule separator hr",
            IconName::Minus,
            &[],
        ));
        items.push(ActionItem::new(
            InsertTable,
            "Insert Table",
            "Paragraph",
            "table grid rows columns",
            IconName::Table,
            &[],
        ));
        items.push(ActionItem::new(
            AddImage,
            "Add Image…",
            "Paragraph",
            "add insert image photo upload",
            IconName::Image,
            &[],
        ));
        items.push(ActionItem::new(
            MoveItemUp,
            "Move List Item Up",
            "Paragraph",
            "reorder list item move up",
            IconName::ArrowUp,
            &["⌥", "⇧", "↑"],
        ));
        items.push(ActionItem::new(
            MoveItemDown,
            "Move List Item Down",
            "Paragraph",
            "reorder list item move down",
            IconName::ArrowDown,
            &["⌥", "⇧", "↓"],
        ));
    }

    items.push(ActionItem::new(
        ToggleFormatBar,
        if ctx.format_bar_visible {
            "Hide Format Bar"
        } else {
            "Show Format Bar"
        },
        "View",
        "format bar toolbar toggle",
        IconName::PanelBottom,
        &[],
    ));
    items.push(ActionItem::new(
        ZoomIn,
        "Zoom In",
        "View",
        "zoom in bigger text size",
        IconName::ZoomIn,
        &["⌘", "+"],
    ));
    items.push(ActionItem::new(
        ZoomOut,
        "Zoom Out",
        "View",
        "zoom out smaller text size",
        IconName::ZoomOut,
        &["⌘", "-"],
    ));
    items.push(ActionItem::new(
        ZoomReset,
        "Reset Zoom to 100%",
        "View",
        "zoom reset actual size 100",
        IconName::RotateCcw,
        &["⌘", "0"],
    ));
    items.push(ActionItem::new(
        ToggleAlwaysOnTop,
        if ctx.always_on_top {
            "Turn Off Always on Top"
        } else {
            "Keep Window Always on Top"
        },
        "View",
        "float top pin window level",
        IconName::Pin,
        &[],
    ));
    items.push(ActionItem::new(
        CycleAppearance,
        "Switch Appearance (System / Light / Dark)",
        "View",
        "theme dark light mode appearance",
        IconName::SunMoon,
        &[],
    ));
    items.push(ActionItem::new(
        OpenSettings,
        "Open Settings…",
        "Application",
        "settings preferences hotkey shortcut",
        IconName::Settings,
        &["⌘", ","],
    ));
    items.push(ActionItem::new(
        OpenFolder,
        if cfg!(target_os = "macos") {
            "Open Notes Folder in Finder"
        } else {
            "Open Notes Folder"
        },
        "Application",
        "open folder directory finder explorer markdown obsidian",
        IconName::FolderOpen,
        &[],
    ));
    items.push(ActionItem::new(
        Quit,
        "Quit note-rs",
        "Application",
        "quit exit close application",
        IconName::Power,
        &["⌘", "Q"],
    ));

    items
}

pub fn filter_actions<'a>(items: &'a [ActionItem], query: &str) -> Vec<&'a ActionItem> {
    let query = query.trim();
    if query.is_empty() {
        return items.iter().collect();
    }
    let matcher = SkimMatcherV2::default();
    let mut scored: Vec<(i64, &'a ActionItem)> = items
        .iter()
        .filter_map(|item| {
            let title_score = matcher
                .fuzzy_match(item.title, query)
                .into_iter()
                .chain(matcher.fuzzy_match(tr(Language::Zh, item.title), query))
                .max()
                .map(|s| s * 2);
            let s = title_score
                .or_else(|| matcher.fuzzy_match(item.keywords, query))
                .or_else(|| matcher.fuzzy_match(item.section, query))
                .or_else(|| matcher.fuzzy_match(tr(Language::Zh, item.section), query))?;
            Some((s, item))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, item)| item).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn render_action_panel(
    input: &Entity<InputState>,
    actions: &[&ActionItem],
    selected: usize,
    scroll: &ScrollHandle,
    lang: Language,
    p: &Palette,
    on_run: ActionCallback,
    cx: &App,
) -> Div {
    let query = input.read(cx).value().to_string();
    let mut list = v_flex()
        .id("actions-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .p_1();

    if actions.is_empty() {
        list = list.child(empty_state(
            IconName::SearchX,
            tr(lang, "No Actions Found"),
            tr(lang, "Try searching for format, pin, export, or settings."),
            p,
        ));
    } else {
        let mut last_section = "";
        for (ix, action) in actions.iter().enumerate() {
            if query.trim().is_empty() && action.section != last_section {
                list = list.child(section_label(tr(lang, action.section), p));
                last_section = action.section;
            } else if !query.trim().is_empty() && ix == 0 {
                list = list.child(section_label(
                    trf!(
                        lang,
                        format!("Actions ({})", actions.len()),
                        format!("操作 ({})", actions.len())
                    ),
                    p,
                ));
            }

            let active = ix == selected;
            let cmd = action.command;
            let on_run_row = on_run.clone();
            let mut row = h_flex()
                .id(("action-row", ix))
                .w_full()
                .px_3()
                .py_2()
                .gap_3()
                .items_center()
                .rounded(px(7.))
                .cursor_pointer()
                .on_click(move |_, window, cx| on_run_row(cmd, window, cx));
            if active {
                row = row.bg(p.surface_active);
            } else {
                row = row.hover(|s| s.bg(p.surface_hover));
            }
            let color = if action.danger { p.danger } else { p.muted };
            let title_color = if action.danger { p.danger } else { p.text };

            row = row
                .child(icon(action.icon, color).size_4().flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_medium()
                        .text_color(title_color)
                        .child(tr(lang, action.title)),
                )
                .when(!action.keys.is_empty(), |el| {
                    el.child(shortcuts(action.keys, p))
                });
            list = list.child(row);
        }
    }

    let header = h_flex()
        .w_full()
        .px_3()
        .py_2()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.border)
        .child(icon(IconName::Command, p.muted).size_4())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(input).appearance(false).text_sm()),
        )
        .child(shortcuts(&["⌘", "K"], p));

    let selected_title = actions
        .get(selected)
        .map(|a| tr(lang, a.title))
        .unwrap_or_else(|| tr(lang, "Action Panel"));

    let footer = h_flex()
        .w_full()
        .px_3()
        .py_1p5()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(p.border)
        .bg(p.toolbar_bg)
        .child(
            h_flex()
                .min_w_0()
                .gap_2()
                .items_center()
                .child(icon(IconName::Command, p.muted).size_3p5())
                .child(
                    div()
                        .max_w(px(220.))
                        .truncate()
                        .text_xs()
                        .font_medium()
                        .text_color(p.text)
                        .child(selected_title),
                ),
        )
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(footer_hint(tr(lang, "Run Action"), &["↵"], p))
                .child(footer_hint(tr(lang, "Close"), &["esc"], p)),
        );

    v_flex()
        .size_full()
        .bg(p.window_bg)
        .child(header)
        .child(list)
        .child(footer)
}
