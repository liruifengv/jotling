use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use markdown_editor::{
    BlockEditorState, BlockKind, EditorCommand, MarkChange, MarkKind, MarkState,
};

type ClickHandler = Box<dyn Fn(&mut Window, &mut App) + 'static>;

use crate::i18n::{Language, tr};
use crate::ui::theme::{Palette, icon, shortcut_hint, text_tooltip};

#[allow(clippy::too_many_arguments)]
pub fn render_format_bar(
    editor: &Entity<BlockEditorState>,
    readonly: bool,
    lang: Language,
    p: &Palette,
    on_command: impl Fn(EditorCommand, &mut Window, &mut App) + 'static + Clone,
    on_link: impl Fn(&mut Window, &mut App) + 'static + Clone,
    on_image: impl Fn(&mut Window, &mut App) + 'static + Clone,
    cx: &App,
) -> Div {
    let state = editor.read(cx);
    let model = state.model();
    let mark_on = |kind: MarkKind| !readonly && model.mark_state(kind) == MarkState::On;
    let block = state.block_kind_at_caret();

    let mut bar = h_flex()
        .w_full()
        .px_2()
        .py_1()
        .gap_px()
        .items_center()
        .border_t_1()
        .border_color(p.border)
        .bg(p.toolbar_bg);

    let add_btn = |id: &'static str,
                   icon_name: IconName,
                   tooltip: &'static str,
                   active: bool,
                   handler: Option<ClickHandler>,
                   bar: Div| {
        let color = if active { p.accent } else { p.muted };
        let mut btn = div()
            .id(id)
            .size(px(26.))
            .rounded(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(icon_name, color).size(px(14.)));
        if !readonly {
            if active {
                btn = btn.bg(p.kbd_bg);
            }
            if let Some(handler) = handler {
                btn = btn
                    .cursor_pointer()
                    .tooltip(text_tooltip(shortcut_hint(tr(lang, tooltip))))
                    .hover(|s| s.bg(p.surface_hover))
                    .on_click(move |_, window, cx| handler(window, cx));
            }
        } else {
            btn = btn.opacity(0.4);
        }
        bar.child(btn)
    };

    let cmd = |c: EditorCommand| -> Option<ClickHandler> {
        let on_command = on_command.clone();
        Some(Box::new(move |w, cx| on_command(c.clone(), w, cx)))
    };

    bar = add_btn(
        "fmt-para",
        IconName::Type,
        "Normal Text (⌥⌘0)",
        block == Some(BlockKind::Paragraph) && !readonly,
        cmd(EditorCommand::SetBlockKind(BlockKind::Paragraph)),
        bar,
    );
    for level in 1..=3u8 {
        let (id, icon_name, tip) = match level {
            1 => ("fmt-h1", IconName::Heading1, "Heading 1 (⌥⌘1)"),
            2 => ("fmt-h2", IconName::Heading2, "Heading 2 (⌥⌘2)"),
            _ => ("fmt-h3", IconName::Heading3, "Heading 3 (⌥⌘3)"),
        };
        bar = add_btn(
            id,
            icon_name,
            tip,
            block == Some(BlockKind::Heading { level }) && !readonly,
            cmd(EditorCommand::SetBlockKind(BlockKind::Heading { level })),
            bar,
        );
    }

    bar = bar.child(sep(p));

    bar = add_btn(
        "fmt-bold",
        IconName::Bold,
        "Bold (⌘B)",
        mark_on(MarkKind::Bold),
        cmd(EditorCommand::ToggleMark(MarkKind::Bold)),
        bar,
    );
    bar = add_btn(
        "fmt-italic",
        IconName::Italic,
        "Italic (⌘I)",
        mark_on(MarkKind::Italic),
        cmd(EditorCommand::ToggleMark(MarkKind::Italic)),
        bar,
    );
    bar = add_btn(
        "fmt-underline",
        IconName::Underline,
        "Underline (⌘U)",
        mark_on(MarkKind::Underline),
        cmd(EditorCommand::ToggleMark(MarkKind::Underline)),
        bar,
    );
    bar = add_btn(
        "fmt-strike",
        IconName::Strikethrough,
        "Strikethrough (⇧⌘S)",
        mark_on(MarkKind::Strikethrough),
        cmd(EditorCommand::ToggleMark(MarkKind::Strikethrough)),
        bar,
    );
    bar = add_btn(
        "fmt-code",
        IconName::Code,
        "Inline Code (⌘E)",
        mark_on(MarkKind::Code),
        cmd(EditorCommand::ToggleMark(MarkKind::Code)),
        bar,
    );
    bar = add_btn(
        "fmt-highlight",
        IconName::Highlighter,
        "Highlight (⇧⌘H)",
        mark_on(MarkKind::Highlight),
        {
            let on_command = on_command.clone();
            let highlight_on = mark_on(MarkKind::Highlight);
            Some(Box::new(move |w, cx| {
                let change = if highlight_on {
                    MarkChange::new().clear(MarkKind::Highlight)
                } else {
                    MarkChange::new().set(MarkKind::Highlight)
                };
                on_command(EditorCommand::ApplyMark(change), w, cx);
            }))
        },
        bar,
    );
    bar = add_btn(
        "fmt-link",
        IconName::Link,
        "Link (⌘L)",
        mark_on(MarkKind::Link),
        Some(Box::new(move |w, cx| on_link(w, cx))),
        bar,
    );

    bar = bar.child(sep(p));

    bar = add_btn(
        "fmt-ul",
        IconName::List,
        "Bulleted List (⇧⌘8)",
        false,
        cmd(EditorCommand::ToggleList { ordered: false }),
        bar,
    );
    bar = add_btn(
        "fmt-ol",
        IconName::ListOrdered,
        "Numbered List (⇧⌘7)",
        false,
        cmd(EditorCommand::ToggleList { ordered: true }),
        bar,
    );
    bar = add_btn(
        "fmt-task",
        IconName::ListTodo,
        "Task List (⇧⌘9)",
        false,
        cmd(EditorCommand::ToggleTask),
        bar,
    );
    bar = add_btn(
        "fmt-quote",
        IconName::Quote,
        "Blockquote (⇧⌘B)",
        !readonly && model.in_blockquote(),
        cmd(EditorCommand::ToggleBlockquote),
        bar,
    );
    bar = add_btn(
        "fmt-codeblock",
        IconName::SquareCode,
        "Code Block (⌥⌘C)",
        block == Some(BlockKind::CodeBlock) && !readonly,
        cmd(EditorCommand::SetCodeBlock { lang: None }),
        bar,
    );
    bar = add_btn(
        "fmt-hr",
        IconName::Minus,
        "Divider (---)",
        false,
        cmd(EditorCommand::InsertBlock(BlockKind::HorizontalRule)),
        bar,
    );
    bar = add_btn(
        "fmt-image",
        IconName::Image,
        "Add Image…",
        false,
        Some(Box::new(move |w, cx| on_image(w, cx))),
        bar,
    );

    bar
}

fn sep(p: &Palette) -> Div {
    div().w(px(1.)).h(px(16.)).mx_1().bg(p.border)
}
