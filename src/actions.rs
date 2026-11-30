use gpui_kit::{App, KeyBinding, actions};

actions!(
    note_rs,
    [
        ToggleWindow,
        HideWindow,
        EscapePressed,
        NewNote,
        BrowseNotes,
        OpenActionPanel,
        OpenSettings,
        GoBack,
        GoForward,
        TogglePin,
        OpenPinned,
        EditLink,
        ToggleTaskAtCaret,
        FormatUnderline,
        FormatStrike,
        FormatHighlight,
        Heading1,
        Heading2,
        Heading3,
        NormalParagraph,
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
        CopyNoteMarkdown,
        DeleteNote,
        ToggleFormatBar,
        ToggleAlwaysOnTop,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        SelectNext,
        SelectPrev,
        ConfirmSelection,
        PinSelected,
        DeleteSelected,
        ToggleTrashView,
        RestoreSelected,
        CloseQuickLook,
        QuitApp,
    ]
);

macro_rules! pk {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
    ($mods:literal, $key:literal) => {
        if cfg!(target_os = "macos") {
            concat!($mods, "-cmd-", $key)
        } else {
            concat!($mods, "-ctrl-", $key)
        }
    };
}

pub fn register_keybindings(cx: &mut App) {
    let editor = Some("BlockEditor");
    let overlay = Some("NoteOverlay");
    let quick_look = Some("QuickLookOverlay");

    let bindings = vec![
        KeyBinding::new("escape", EscapePressed, None),
        KeyBinding::new(pk!("w"), HideWindow, None),
        KeyBinding::new(pk!("n"), NewNote, None),
        KeyBinding::new(pk!("p"), BrowseNotes, None),
        KeyBinding::new(pk!("k"), OpenActionPanel, None),
        KeyBinding::new(pk!(","), OpenSettings, None),
        KeyBinding::new(pk!("["), GoBack, None),
        KeyBinding::new(pk!("]"), GoForward, None),
        KeyBinding::new(pk!("shift", "p"), TogglePin, None),
        KeyBinding::new(pk!("="), ZoomIn, None),
        KeyBinding::new(pk!("+"), ZoomIn, None),
        KeyBinding::new(pk!("-"), ZoomOut, None),
        KeyBinding::new(pk!("0"), ZoomReset, None),
        KeyBinding::new(pk!("shift", "c"), CopyNoteMarkdown, None),
        KeyBinding::new(pk!("q"), QuitApp, None),
        KeyBinding::new(pk!("k"), OpenActionPanel, editor),
        KeyBinding::new(pk!("l"), EditLink, editor),
        KeyBinding::new(pk!("enter"), ToggleTaskAtCaret, editor),
        KeyBinding::new(pk!("u"), FormatUnderline, editor),
        KeyBinding::new(pk!("shift", "s"), FormatStrike, editor),
        KeyBinding::new(pk!("shift", "h"), FormatHighlight, editor),
        KeyBinding::new(pk!("alt", "1"), Heading1, editor),
        KeyBinding::new(pk!("alt", "2"), Heading2, editor),
        KeyBinding::new(pk!("alt", "3"), Heading3, editor),
        KeyBinding::new(pk!("alt", "0"), NormalParagraph, editor),
        KeyBinding::new(pk!("shift", "8"), BulletList, editor),
        KeyBinding::new(pk!("shift", "7"), OrderedList, editor),
        KeyBinding::new(pk!("shift", "9"), TaskList, editor),
        KeyBinding::new(pk!("shift", "b"), Blockquote, editor),
        KeyBinding::new(pk!("alt", "c"), CodeBlock, editor),
        KeyBinding::new("alt-shift-up", MoveItemUp, editor),
        KeyBinding::new("alt-shift-down", MoveItemDown, editor),
        KeyBinding::new("ctrl-shift-backspace", DeleteNote, None),
        KeyBinding::new("down", SelectNext, overlay),
        KeyBinding::new("ctrl-n", SelectNext, overlay),
        KeyBinding::new("up", SelectPrev, overlay),
        KeyBinding::new("ctrl-p", SelectPrev, overlay),
        KeyBinding::new("enter", ConfirmSelection, overlay),
        KeyBinding::new(pk!("."), PinSelected, overlay),
        KeyBinding::new("ctrl-backspace", DeleteSelected, overlay),
        KeyBinding::new(pk!("shift", "d"), ToggleTrashView, overlay),
        KeyBinding::new(pk!("shift", "r"), RestoreSelected, overlay),
        KeyBinding::new("escape", CloseQuickLook, quick_look),
        KeyBinding::new("space", CloseQuickLook, quick_look),
    ];

    cx.bind_keys(bindings);
    #[cfg(target_os = "macos")]
    cx.bind_keys(vec![KeyBinding::new("ctrl-cmd-0", ZoomReset, None)]);
}
