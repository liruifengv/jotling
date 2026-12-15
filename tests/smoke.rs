use std::fs;
use std::path::Path;
use std::time::Duration;

use gpui_kit::{
    Bounds, ClipboardItem, Entity, Focusable as _, TestAppContext, VisualTestContext, point, px,
    size,
};
use jotling::actions::register_keybindings;
use jotling::i18n::{Language, LanguagePref, tr};
use jotling::platform::{
    CaptureClipboard, CaptureError, ClipboardSnapshot, DoubleShiftDetector, FocusHandback,
    HotkeyBindings, capture_selection_with, format_hotkey_display, parse_hotkey,
    validate_hotkey_bindings,
};
use jotling::store::{NoteStore, Settings, extract_doc_info};
use jotling::ui::NotesWindow;
use jotling::ui::command_palette::{ActionContext, build_actions, filter_actions};
use jotling::ui::settings::{SettingsChange, settings_footer_text};
use jotling::ui::slash_emoji::Trigger;
use jotling::ui::toast::{ToastKind, toast_bounds, toast_ttl};
use jotling::ui::window::{NoteRef, Overlay};
use markdown_editor::{
    BlockEditorState, BlockKind, BlockPosition, BlockSelection, MarkKind, MarkState,
};
use tempfile::TempDir;

fn boot(cx: &mut TestAppContext) -> (TempDir, Entity<NotesWindow>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        markdown_editor::init(cx);
        register_keybindings(cx);
    });
    let dir = TempDir::new().expect("tempdir");
    let root = dir.path().to_path_buf();
    let store = NoteStore::open(root).expect("open store");
    let (view, cx) =
        cx.add_window_view(move |window, cx| NotesWindow::new(store, false, window, cx));
    view.update_in(cx, |this, window, cx| this.focus_editor(window, cx));
    settle(cx);
    (dir, view, cx)
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.simulate_next_frame(cx);
    });
}

fn source(view: &Entity<NotesWindow>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |this, cx| this.editor.read(cx).source())
}

fn set_caret(
    view: &Entity<NotesWindow>,
    cx: &mut VisualTestContext,
    leaf_ix: usize,
    offset: usize,
) {
    view.update(cx, |this, cx| {
        this.editor.update(cx, |e, cx| {
            let leaf = e.model().document().leaves().nth(leaf_ix).unwrap().id();
            e.set_selection(BlockSelection::caret(BlockPosition::new(leaf, offset)), cx)
                .unwrap();
        });
    });
}

fn select_range(
    view: &Entity<NotesWindow>,
    cx: &mut VisualTestContext,
    leaf_ix: usize,
    start: usize,
    end: usize,
) {
    view.update(cx, |this, cx| {
        this.editor.update(cx, |e, cx| {
            let leaf = e.model().document().leaves().nth(leaf_ix).unwrap().id();
            e.set_selection(
                BlockSelection::Text {
                    anchor: BlockPosition::new(leaf, start),
                    head: BlockPosition::new(leaf, end),
                },
                cx,
            )
            .unwrap();
        });
    });
}

fn press_keys(cx: &mut VisualTestContext, spec: &str) {
    let mapped = if cfg!(target_os = "macos") {
        spec.to_string()
    } else {
        spec.split('-')
            .map(|part| if part == "cmd" { "ctrl" } else { part })
            .collect::<Vec<_>>()
            .join("-")
    };
    cx.simulate_keystrokes(&mapped);
}

fn scroll_down(cx: &mut VisualTestContext, amount: f32) {
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: point(px(200.), px(250.)),
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-amount))),
        modifiers: Default::default(),
        touch_phase: gpui_kit::TouchPhase::Moved,
        source: gpui_kit::ScrollSource::Pointer,
    });
}

fn type_text(text: &str, cx: &mut VisualTestContext) {
    for ch in text.chars() {
        cx.simulate_input(&ch.to_string());
        settle(cx);
    }
}

#[gpui_kit::test]
fn boot_persists_typed_markdown_and_extracts_title(cx: &mut TestAppContext) {
    let (dir, view, cx) = boot(cx);
    type_text("# Meeting Notes", cx);
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("enter");
    type_text("Discussed **roadmap** items.", cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    settle(cx);

    let (note_id, title) = view.update(cx, |this, _| {
        let id = this.current.id.clone();
        let title = this.store.current_title(&id, false);
        (id, title)
    });
    let file = dir.path().join("notes").join(format!("{note_id}.md"));
    let saved = fs::read_to_string(&file).expect("note saved to disk");
    assert_eq!(
        title,
        "Meeting Notes",
        "source={:?} saved={:?}",
        source(&view, cx),
        saved
    );
    assert!(saved.contains("# Meeting Notes"), "{saved}");
    assert!(saved.contains("**roadmap**"), "{saved}");
}

#[gpui_kit::test]
fn markdown_input_rules_and_inline_shortcuts(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    type_text("## Section", cx);
    cx.simulate_input(" ");
    settle(cx);
    assert_eq!(source(&view, cx).trim_end(), "## Section");
    assert_eq!(
        view.read_with(cx, |this, cx| this.editor.read(cx).block_kind_at_caret()),
        Some(BlockKind::Heading { level: 2 })
    );

    cx.simulate_keystrokes("enter");
    settle(cx);
    type_text("bold", cx);
    select_range(&view, cx, 1, 0, 4);
    press_keys(cx, "cmd-b");
    settle(cx);
    assert_eq!(
        source(&view, cx).replace("## Section \n", "## Section\n"),
        "## Section\n\n**bold**"
    );

    press_keys(cx, "cmd-i");
    settle(cx);
    let src = source(&view, cx);
    assert!(
        src.contains("***bold***") || src.contains("* **bold**"),
        "{src}"
    );

    press_keys(cx, "cmd-u");
    settle(cx);
    view.read_with(cx, |this, cx| {
        assert_eq!(
            this.editor.read(cx).model().mark_state(MarkKind::Underline),
            MarkState::On
        );
    });

    press_keys(cx, "shift-cmd-s");
    settle(cx);
    view.read_with(cx, |this, cx| {
        assert_eq!(
            this.editor
                .read(cx)
                .model()
                .mark_state(MarkKind::Strikethrough),
            MarkState::On
        );
    });

    set_caret(&view, cx, 0, 3);
    press_keys(cx, "alt-cmd-1");
    settle(cx);
    assert!(source(&view, cx).starts_with("# Section"));
    press_keys(cx, "alt-cmd-0");
    settle(cx);
    assert!(source(&view, cx).starts_with("Section"));
}

#[gpui_kit::test]
fn slash_menu_filters_navigates_and_applies_without_newline(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    type_text("/h", cx);
    let (open, count) = view.read_with(cx, |this, _| {
        let p = this.inline_popup.as_ref().expect("slash popup open");
        (p.trigger == Trigger::Slash, p.match_count())
    });
    assert!(open);
    assert!(count >= 3, "heading items should match /h");

    cx.simulate_keystrokes("down");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.inline_popup.as_ref().unwrap().selected),
        1
    );
    cx.simulate_keystrokes("enter");
    settle(cx);

    view.read_with(cx, |this, cx| {
        assert!(this.inline_popup.is_none(), "popup closes on enter");
        assert_eq!(
            this.editor.read(cx).block_kind_at_caret(),
            Some(BlockKind::Heading { level: 2 })
        );
    });
    type_text("Chosen via slash", cx);
    assert_eq!(source(&view, cx), "## Chosen via slash");

    cx.simulate_keystrokes("enter");
    settle(cx);
    type_text("/task", cx);
    cx.simulate_keystrokes("enter");
    type_text("Ship it", cx);
    settle(cx);
    assert!(
        source(&view, cx).contains("- [ ] Ship it"),
        "{}",
        source(&view, cx)
    );
}

#[gpui_kit::test]
fn emoji_picker_replaces_shortcode_and_escape_dismisses(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    type_text("Hello :fire", cx);
    let p = view.read_with(cx, |this, _| {
        this.inline_popup.clone().expect("emoji popup")
    });
    assert_eq!(p.trigger, Trigger::Emoji);
    assert_eq!(p.query, "fire");
    assert!(p.match_count() >= 1);

    cx.simulate_keystrokes("enter");
    settle(cx);
    let src = source(&view, cx);
    assert!(src.contains("🔥"), "{src}");
    assert!(!src.contains(":fire"), "{src}");

    type_text(" :smi", cx);
    assert!(view.read_with(cx, |this, _| this.inline_popup.is_some()));
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(view.read_with(cx, |this, _| this.inline_popup.is_none()));
    type_text("le", cx);
    assert_eq!(
        view.read_with(cx, |this, _| this
            .inline_popup
            .as_ref()
            .map(|p| p.query.clone())),
        Some("smile".into())
    );
}

#[gpui_kit::test]
fn chinese_language_bilingual_search_and_slash(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        markdown_editor::init(cx);
        register_keybindings(cx);
    });
    let dir = TempDir::new().expect("tempdir");
    let mut store = NoteStore::open(dir.path().to_path_buf()).expect("open store");
    store.meta.settings.language = LanguagePref::Chinese;
    let (view, cx) =
        cx.add_window_view(move |window, cx| NotesWindow::new(store, false, window, cx));
    view.update_in(cx, |this, window, cx| {
        assert_eq!(this.lang, Language::Zh);
        this.focus_editor(window, cx);
    });
    settle(cx);

    type_text("选中文本", cx);
    select_range(&view, cx, 0, 0, "选中文本".len());
    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("加粗", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(source(&view, cx), "**选中文本**");

    select_range(&view, cx, 0, 0, "选中文本".len());
    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("bold", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(source(&view, cx), "选中文本");

    view.update_in(cx, |this, window, cx| {
        this.editor.update(cx, |e, cx| {
            let _ = e.set_source("", cx);
        });
        this.focus_editor(window, cx);
    });
    settle(cx);
    type_text("/标题", cx);
    let count = view.read_with(cx, |this, _| {
        let p = this
            .inline_popup
            .as_ref()
            .expect("chinese slash popup open");
        assert_eq!(p.query, "标题");
        p.match_count()
    });
    assert_eq!(count, 3);
    cx.simulate_keystrokes("enter");
    settle(cx);
    type_text("中文标题", cx);
    assert_eq!(source(&view, cx), "# 中文标题");
}

#[gpui_kit::test]
fn cmd_l_opens_link_bar_and_applies_url(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    type_text("Example", cx);
    select_range(&view, cx, 0, 0, 7);
    press_keys(cx, "cmd-l");
    settle(cx);

    assert!(view.read_with(cx, |this, _| this.link_open));
    type_text("example.com", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);

    assert!(!view.read_with(cx, |this, _| this.link_open));
    assert_eq!(source(&view, cx), "[Example](https://example.com)");
}

#[gpui_kit::test]
fn cmd_enter_toggles_task_checked_state(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    type_text("- [ ] Buy milk", cx);
    settle(cx);
    assert_eq!(source(&view, cx), "- [ ] Buy milk");
    press_keys(cx, "cmd-enter");
    settle(cx);
    assert_eq!(source(&view, cx), "- [x] Buy milk");
    press_keys(cx, "cmd-enter");
    settle(cx);
    assert_eq!(source(&view, cx), "- [ ] Buy milk");
}

#[gpui_kit::test]
fn multi_note_create_browse_search_pin_and_history(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    type_text("# Alpha Ideas", cx);
    let first_id = view.read_with(cx, |this, _| this.current.id.clone());

    press_keys(cx, "cmd-n");
    settle(cx);
    type_text("# Beta TODOs", cx);
    let second_id = view.read_with(cx, |this, _| this.current.id.clone());
    assert_ne!(first_id, second_id);

    press_keys(cx, "cmd-[");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        first_id
    );
    press_keys(cx, "cmd-]");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        second_id
    );

    press_keys(cx, "shift-cmd-p");
    settle(cx);
    assert!(view.read_with(cx, |this, _| this.store.is_pinned(&this.current.id)));

    press_keys(cx, "cmd-[");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        first_id
    );
    press_keys(cx, "cmd-1");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        second_id
    );

    press_keys(cx, "cmd-p");
    settle(cx);
    assert!(matches!(
        view.read_with(cx, |this, _| this.overlay.clone()),
        Overlay::Browse { .. }
    ));
    type_text("alpha", cx);
    settle(cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        first_id
    );
    assert_eq!(
        view.read_with(cx, |this, _| this.overlay.clone()),
        Overlay::None
    );
}

#[gpui_kit::test]
fn action_panel_cmd_k_filters_and_runs_command(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    type_text("make me bold", cx);
    select_range(&view, cx, 0, 0, 12);

    press_keys(cx, "cmd-k");
    settle(cx);
    assert!(matches!(
        view.read_with(cx, |this, _| this.overlay.clone()),
        Overlay::Actions { .. }
    ));

    type_text("bold", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);

    assert_eq!(source(&view, cx), "**make me bold**");
    assert_eq!(
        view.read_with(cx, |this, _| this.overlay.clone()),
        Overlay::None
    );
    assert!(cx.update(|window, cx| {
        view.read(cx)
            .editor
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }));
}

#[gpui_kit::test]
fn delete_moves_to_trash_readonly_and_restore_recovers(cx: &mut TestAppContext) {
    let (dir, view, cx) = boot(cx);
    type_text("# Doomed Note", cx);
    press_keys(cx, "cmd-n");
    settle(cx);
    type_text("# Survivor", cx);
    press_keys(cx, "cmd-[");
    settle(cx);
    let doomed_id = view.read_with(cx, |this, _| this.current.id.clone());

    view.update_in(cx, |this, window, cx| {
        this.store.flush().unwrap();
        this.switch_to(
            NoteRef {
                id: doomed_id.clone(),
                trash: false,
            },
            false,
            window,
            cx,
        );
    });
    settle(cx);
    cx.simulate_keystrokes("ctrl-shift-backspace");
    settle(cx);

    assert!(
        dir.path()
            .join("trash")
            .join(format!("{doomed_id}.md"))
            .exists()
    );
    assert!(
        !dir.path()
            .join("notes")
            .join(format!("{doomed_id}.md"))
            .exists()
    );
    assert_ne!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        doomed_id
    );

    view.update_in(cx, |this, window, cx| this.open_browse(true, window, cx));
    settle(cx);
    cx.simulate_keystrokes("enter");
    settle(cx);

    view.read_with(cx, |this, cx| {
        assert!(this.current.trash);
        assert_eq!(this.current.id, doomed_id);
        assert!(this.editor.read(cx).is_readonly());
    });
    cx.simulate_input("should not appear");
    settle(cx);
    assert!(!source(&view, cx).contains("should not appear"));

    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("restore", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);

    view.read_with(cx, |this, cx| {
        assert!(!this.current.trash);
        assert_eq!(this.current.id, doomed_id);
        assert!(!this.editor.read(cx).is_readonly());
    });
    assert!(
        dir.path()
            .join("notes")
            .join(format!("{doomed_id}.md"))
            .exists()
    );
}

#[gpui_kit::test]
fn trash_permanent_delete_and_empty_trash_switch_to_valid_note(cx: &mut TestAppContext) {
    let (dir, view, cx) = boot(cx);
    type_text("# Trash A", cx);
    let trash_a = view.read_with(cx, |this, _| this.current.id.clone());
    cx.simulate_keystrokes("ctrl-shift-backspace");
    settle(cx);

    type_text("# Trash B", cx);
    let trash_b = view.read_with(cx, |this, _| this.current.id.clone());
    cx.simulate_keystrokes("ctrl-shift-backspace");
    settle(cx);

    type_text("# Trash C", cx);
    let trash_c = view.read_with(cx, |this, _| this.current.id.clone());
    cx.simulate_keystrokes("ctrl-shift-backspace");
    settle(cx);
    assert_eq!(view.read_with(cx, |this, _| this.store.meta.trash.len()), 3);

    view.update_in(cx, |this, window, cx| {
        this.switch_to(
            NoteRef {
                id: trash_a.clone(),
                trash: true,
            },
            true,
            window,
            cx,
        );
    });
    settle(cx);
    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("Delete Permanently", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(cx.has_pending_prompt());
    let (delete_label, cancel_label) = view.read_with(cx, |this, _| {
        (tr(this.lang, "Delete"), tr(this.lang, "Cancel"))
    });
    cx.simulate_prompt_answer(cancel_label);
    settle(cx);
    assert!(
        dir.path()
            .join("trash")
            .join(format!("{trash_a}.md"))
            .exists(),
        "cancelling the prompt keeps the trashed note"
    );

    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("Delete Permanently", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(delete_label);
    settle(cx);
    assert!(
        !dir.path()
            .join("trash")
            .join(format!("{trash_a}.md"))
            .exists()
    );
    view.read_with(cx, |this, _| {
        assert!(!this.current.trash);
        assert_ne!(this.current.id, trash_a);
        assert_eq!(this.store.meta.trash.len(), 2);
    });

    view.update_in(cx, |this, window, cx| this.open_browse(true, window, cx));
    settle(cx);
    cx.simulate_keystrokes("ctrl-backspace");
    settle(cx);
    assert!(cx.has_pending_prompt());
    let delete_label = view.read_with(cx, |this, _| tr(this.lang, "Delete"));
    cx.simulate_prompt_answer(delete_label);
    settle(cx);
    assert_eq!(view.read_with(cx, |this, _| this.store.meta.trash.len()), 1);

    view.update_in(cx, |this, window, cx| {
        let trash_id = this.store.meta.trash[0].id.clone();
        this.switch_to(
            NoteRef {
                id: trash_id.clone(),
                trash: true,
            },
            true,
            window,
            cx,
        );
    });
    settle(cx);
    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("Empty Recently Deleted", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(cx.has_pending_prompt());
    let empty_label = view.read_with(cx, |this, _| tr(this.lang, "Empty"));
    cx.simulate_prompt_answer(empty_label);
    settle(cx);
    assert!(
        !dir.path()
            .join("trash")
            .join(format!("{trash_b}.md"))
            .exists()
    );
    assert!(
        !dir.path()
            .join("trash")
            .join(format!("{trash_c}.md"))
            .exists()
    );
    view.read_with(cx, |this, cx| {
        assert!(this.store.meta.trash.is_empty());
        assert!(!this.current.trash);
        assert!(!this.editor.read(cx).is_readonly());
    });
}

#[gpui_kit::test]
fn scroll_positions_remembered_per_note_and_settings(cx: &mut TestAppContext) {
    let (dir, view, cx) = boot(cx);
    let long_doc = |title: &str| {
        let mut s = format!("# {title}\n\n");
        for i in 0..50 {
            s.push_str(&format!(
                "Paragraph {i} with some content to make the note tall.\n\n"
            ));
        }
        s
    };

    let note_a = view.read_with(cx, |this, _| this.current.id.clone());
    view.update_in(cx, |this, window, cx| {
        let doc = long_doc("Note A");
        this.editor.update(cx, |e, cx| {
            let _ = e.set_source(&doc, cx);
        });
        this.focus_editor(window, cx);
    });
    settle(cx);
    scroll_down(cx, 240.);
    settle(cx);
    let offset_a = view.read_with(cx, |this, cx| {
        this.editor.read(cx).scroll_handle().unwrap().offset().y
    });
    assert!(
        offset_a < px(-100.),
        "note A scrolled down, got {offset_a:?}"
    );

    press_keys(cx, "cmd-n");
    settle(cx);
    let note_b = view.read_with(cx, |this, _| this.current.id.clone());
    view.update_in(cx, |this, window, cx| {
        let doc = long_doc("Note B");
        this.editor.update(cx, |e, cx| {
            let _ = e.set_source(&doc, cx);
        });
        this.focus_editor(window, cx);
    });
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, cx| {
            this.editor.read(cx).scroll_handle().unwrap().offset().y
        }),
        px(0.),
        "new note starts at top"
    );
    scroll_down(cx, 90.);
    settle(cx);
    let offset_b = view.read_with(cx, |this, cx| {
        this.editor.read(cx).scroll_handle().unwrap().offset().y
    });
    assert!(offset_b < px(0.));

    press_keys(cx, "cmd-[");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        note_a
    );
    assert_eq!(
        view.read_with(cx, |this, cx| {
            this.editor.read(cx).scroll_handle().unwrap().offset().y
        }),
        offset_a,
        "note A restores its scroll position"
    );

    press_keys(cx, "cmd-]");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        note_b
    );
    assert_eq!(
        view.read_with(cx, |this, cx| {
            this.editor.read(cx).scroll_handle().unwrap().offset().y
        }),
        offset_b,
        "note B restores its scroll position"
    );

    press_keys(cx, "cmd-,");
    settle(cx);
    scroll_down(cx, 160.);
    settle(cx);
    cx.simulate_keystrokes("escape");
    settle(cx);
    press_keys(cx, "cmd-[");
    settle(cx);

    view.update_in(cx, |this, _, cx| {
        this.save_current_note(cx);
        this.store.flush().unwrap();
    });
    let expected_a: f32 = (-offset_a).into();
    assert_eq!(
        view.read_with(cx, |this, _| this.store.scroll_y(&note_a, false)),
        expected_a
    );
    let reopened = NoteStore::open(dir.path().to_path_buf()).unwrap();
    assert_eq!(reopened.scroll_y(&note_a, false), expected_a);
    assert!(reopened.meta.settings.settings_scroll_y > 0.0);
}

fn settle_frames(cx: &mut VisualTestContext, frames: usize) {
    for _ in 0..frames {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(16));
        settle(cx);
    }
}

#[gpui_kit::test]
fn scroll_position_restored_on_toolbar_nav_and_browse(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    cx.simulate_resize(gpui_kit::size(px(430.), px(700.)));
    settle(cx);

    let note_a = view.read_with(cx, |this, _| this.current.id.clone());
    view.update_in(cx, |this, window, cx| {
        let mut doc = String::from("# Long Note A\n\n");
        for i in 0..220 {
            doc.push_str(&format!(
                "Paragraph {i} with lots of wrapping content so every block is much taller than the cull estimate in the narrow floating window.\n\n"
            ));
        }
        this.editor.update(cx, |e, cx| {
            let _ = e.set_source(&doc, cx);
        });
        this.focus_editor(window, cx);
    });
    settle_frames(cx, 2);
    for _ in 0..5 {
        scroll_down(cx, 2000.);
        settle_frames(cx, 2);
    }
    let offset_a = view.read_with(cx, |this, cx| {
        this.editor.read(cx).scroll_handle().unwrap().offset().y
    });
    assert!(
        offset_a < px(-5000.),
        "scrolled deep into A, got {offset_a:?}"
    );

    press_keys(cx, "cmd-n");
    settle_frames(cx, 2);
    let note_b = view.read_with(cx, |this, _| this.current.id.clone());
    view.update_in(cx, |this, window, cx| {
        let mut doc = String::from("# Note B\n\n");
        for i in 0..60 {
            doc.push_str(&format!(
                "Note B paragraph {i} with enough text to wrap in the window.\n\n"
            ));
        }
        this.editor.update(cx, |e, cx| {
            let _ = e.set_source(&doc, cx);
        });
        this.focus_editor(window, cx);
    });
    settle_frames(cx, 2);
    scroll_down(cx, 900.);
    settle_frames(cx, 2);
    let offset_b = view.read_with(cx, |this, cx| {
        this.editor.read(cx).scroll_handle().unwrap().offset().y
    });
    assert!(offset_b < px(-500.), "scrolled into B, got {offset_b:?}");

    cx.simulate_click(point(px(22.), px(21.)), Default::default());
    settle_frames(cx, 20);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        note_a,
        "toolbar back button returns to note A"
    );
    assert_eq!(
        view.read_with(cx, |this, cx| this
            .editor
            .read(cx)
            .scroll_handle()
            .unwrap()
            .offset()
            .y),
        offset_a,
        "note A scroll restored after toolbar back click"
    );

    cx.simulate_click(point(px(46.), px(21.)), Default::default());
    settle_frames(cx, 20);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        note_b,
        "toolbar forward button returns to note B"
    );
    assert_eq!(
        view.read_with(cx, |this, cx| this
            .editor
            .read(cx)
            .scroll_handle()
            .unwrap()
            .offset()
            .y),
        offset_b,
        "note B scroll restored after toolbar forward click"
    );

    press_keys(cx, "cmd-p");
    settle_frames(cx, 2);
    type_text("Long Note A", cx);
    settle_frames(cx, 2);
    cx.simulate_click(point(px(200.), px(120.)), Default::default());
    settle_frames(cx, 20);
    assert_eq!(
        view.read_with(cx, |this, _| this.current.id.clone()),
        note_a,
        "clicked note A row in browse list"
    );
    assert_eq!(
        view.read_with(cx, |this, cx| this
            .editor
            .read(cx)
            .scroll_handle()
            .unwrap()
            .offset()
            .y),
        offset_a,
        "note A scroll restored after mouse click in browse list"
    );
}

#[gpui_kit::test]
fn scroll_position_restored_with_empty_height_cache(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        markdown_editor::init(cx);
        register_keybindings(cx);
    });
    let dir = TempDir::new().unwrap();
    let mut store = NoteStore::open(dir.path().to_path_buf()).unwrap();
    let mut todo_md = String::from("## TODO\n\n");
    for day in 1..=35 {
        todo_md.push_str(&format!("## 11{day:02}\n\n"));
        for item in 1..=5 {
            todo_md.push_str(&format!(
                "- task item {item} for day {day} with some detail\n"
            ));
            todo_md.push_str("  - nested subtask detail\n");
        }
        todo_md.push('\n');
    }
    let note_a = store
        .create_protocol_note(&todo_md, None, None, false)
        .unwrap()
        .0;
    let note_b = store
        .create_protocol_note("# Short Note\n\nhello\n", None, None, false)
        .unwrap()
        .0;

    {
        let (view, cx) = cx.add_window_view({
            let store = NoteStore::open(dir.path().to_path_buf()).unwrap();
            move |window, cx| NotesWindow::new(store, false, window, cx)
        });
        cx.simulate_resize(gpui_kit::size(px(430.), px(700.)));
        settle(cx);
        view.update_in(cx, |this, window, cx| {
            this.switch_to(
                NoteRef {
                    id: note_a.clone(),
                    trash: false,
                },
                true,
                window,
                cx,
            );
        });
        settle_frames(cx, 20);
        for _ in 0..6 {
            scroll_down(cx, 1500.);
            settle_frames(cx, 2);
        }
        let bottom = view.read_with(cx, |this, cx| {
            this.editor.read(cx).scroll_handle().unwrap().offset().y
        });
        assert!(bottom < px(-2500.), "scrolled near bottom of todo note");
        view.update_in(cx, |this, window, cx| {
            this.switch_to(
                NoteRef {
                    id: note_b.clone(),
                    trash: false,
                },
                true,
                window,
                cx,
            );
            this.save_current_note(cx);
            this.store.flush().unwrap();
        });
    }

    let (view2, cx) = cx.add_window_view({
        let mut store = NoteStore::open(dir.path().to_path_buf()).unwrap();
        store.meta.current_note_id = Some(note_b.clone());
        move |window, cx| NotesWindow::new(store, false, window, cx)
    });
    cx.simulate_resize(gpui_kit::size(px(430.), px(700.)));
    settle_frames(cx, 2);
    let expected_a = view2.read_with(cx, |this, _| this.store.scroll_y(&note_a, false));
    assert!(expected_a > 2500.0);
    view2.update_in(cx, |this, window, cx| {
        this.switch_to(
            NoteRef {
                id: note_a.clone(),
                trash: false,
            },
            true,
            window,
            cx,
        );
    });
    settle_frames(cx, 20);
    assert_eq!(
        view2.read_with(cx, |this, cx| this
            .editor
            .read(cx)
            .scroll_handle()
            .unwrap()
            .offset()
            .y),
        px(-expected_a),
        "restores deep scroll position when block height cache is empty"
    );
}

#[gpui_kit::test]
fn zoom_shortcuts_and_format_bar_setting(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    press_keys(cx, "cmd-=");
    press_keys(cx, "cmd-=");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.store.meta.settings.zoom_percent),
        120
    );
    press_keys(cx, "cmd--");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.store.meta.settings.zoom_percent),
        110
    );
    press_keys(cx, "cmd-0");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.store.meta.settings.zoom_percent),
        100
    );

    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("format bar", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(view.read_with(cx, |this, _| this.store.meta.settings.format_bar_visible));
}

#[gpui_kit::test]
fn image_drop_copies_asset_and_exposes_image_actions(cx: &mut TestAppContext) {
    let (dir, view, cx) = boot(cx);
    let src_png = dir.path().join("screenshot.png");
    let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 128, 255]));
    img.save(&src_png).unwrap();

    view.update_in(cx, |this, window, cx| {
        this.insert_image_files(vec![src_png.clone()], window, cx);
    });
    settle(cx);

    let md = source(&view, cx);
    assert!(md.contains("![screenshot](assets/"), "{md}");

    let leaf_len = view.read_with(cx, |this, cx| {
        this.editor
            .read(cx)
            .model()
            .document()
            .leaves()
            .next()
            .unwrap()
            .text()
            .unwrap()
            .len()
    });
    assert_eq!(leaf_len, '\u{FFFC}'.len_utf8());
    select_range(&view, cx, 0, 0, '\u{FFFC}'.len_utf8());
    settle(cx);

    let selected = view.read_with(cx, |this, cx| this.selected_image_path(cx));
    let selected = selected.expect("selected image resolves to asset path");
    assert!(selected.exists());
    assert!(selected.starts_with(dir.path().join("notes/assets")));

    press_keys(cx, "cmd-k");
    settle(cx);
    type_text("quick look", cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |this, _| this.quick_look.clone()),
        Some(selected)
    );
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(view.read_with(cx, |this, _| this.quick_look.is_none()));

    let bad_file = dir.path().join("notes.txt");
    fs::write(&bad_file, "not an image").unwrap();
    view.update_in(cx, |this, window, cx| {
        this.insert_image_files(vec![bad_file.clone()], window, cx);
    });
    settle(cx);
    assert!(!source(&view, cx).contains("notes.txt"));
}

#[gpui_kit::test]
fn paste_plain_text_goes_through_host_clipboard_policy(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.editor.update(cx, |e: &mut BlockEditorState, cx| {
                e.paste(
                    ClipboardItem::new_string("# Pasted Title\n\nPasted body".to_string()),
                    false,
                    cx,
                );
                e.focus(window, cx);
            });
        });
    });
    settle(cx);
    assert_eq!(source(&view, cx), "# Pasted Title\n\nPasted body");
}

#[gpui_kit::test]
fn store_reopen_discovers_external_markdown_and_keeps_pins(cx: &mut TestAppContext) {
    let (dir, view, cx) = boot(cx);
    type_text("# Persistent Note", cx);
    press_keys(cx, "shift-cmd-p");
    settle(cx);
    view.update(cx, |this, cx| {
        this.save_current_note(cx);
        this.store.flush().unwrap();
    });

    let external = dir.path().join("notes").join("obsidian-note.md");
    fs::write(&external, "# From Obsidian\n\nEdited outside jotling.").unwrap();

    let mut reopened = NoteStore::open(dir.path().to_path_buf()).unwrap();
    let results = reopened.search("obsidian", false);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "From Obsidian");

    let pinned = reopened.search("", false);
    assert!(pinned[0].pinned);
    assert_eq!(pinned[0].title, "Persistent Note");
    assert_eq!(reopened.note_for_digit(1), Some(pinned[0].id.clone()));
}

#[test]
fn hotkey_parser_and_doc_info_edge_cases() {
    let hk = parse_hotkey("alt+n").expect("valid hotkey");
    let alt_label = if cfg!(target_os = "macos") {
        "⌥"
    } else {
        "Alt"
    };
    assert!(format_hotkey_display("alt+shift+n").contains(alt_label));
    assert!(parse_hotkey("alt+").is_err());
    assert!(parse_hotkey("alt+unknown").is_err());
    let _ = hk;

    assert_eq!(Settings::default().toggle_hotkey, "alt+space");
    assert!(parse_hotkey("alt+space").is_ok());
    let expected_hotkey = if cfg!(target_os = "macos") {
        "⌥ Space"
    } else {
        "Alt+Space"
    };
    assert_eq!(format_hotkey_display("alt+space"), expected_hotkey);

    assert_eq!(Settings::default().language, LanguagePref::System);
    assert_eq!(tr(Language::Zh, "Settings"), "设置");
    assert_eq!(tr(Language::En, "Settings"), "Settings");
    assert_eq!(tr(Language::Zh, "Unmapped"), "Unmapped");
    let actions = build_actions(&ActionContext {
        in_trash: false,
        trash_empty: true,
        pinned: false,
        format_bar_visible: false,
        always_on_top: true,
        has_image_selected: false,
        note_has_content: true,
    });
    assert!(!filter_actions(&actions, "置顶").is_empty());
    assert!(!filter_actions(&actions, "pin").is_empty());

    let empty = extract_doc_info("");
    assert_eq!(empty.title, "New Note");
    assert_eq!(empty.snippet, "No additional text");

    let formatted = extract_doc_info("## **Hello** `World`\n\n- first\n- second");
    assert_eq!(formatted.title, "Hello World");
    assert!(formatted.snippet.contains("first"));
    assert!(!Path::new("/tmp").is_file());
}

#[test]
fn focus_handback_restores_previous_app_once_and_ignores_reshow_while_active() {
    let mut handback = FocusHandback::new();
    assert_eq!(handback.on_hide(), None);

    handback.on_show(false, Some("editor"));
    handback.on_show(true, Some("jotling"));
    handback.on_show(true, None);
    assert_eq!(handback.on_hide(), Some("editor"));
    assert_eq!(handback.on_hide(), None);

    handback.on_show(false, None);
    assert_eq!(handback.on_hide(), None);

    handback.on_show(false, Some("browser"));
    handback.on_show(false, Some("terminal"));
    assert_eq!(handback.on_hide(), Some("terminal"));
}

struct FakeClipboard {
    shared: std::rc::Rc<std::cell::RefCell<ClipboardSnapshot>>,
    restores: Vec<ClipboardSnapshot>,
}

impl FakeClipboard {
    fn new(
        initial: ClipboardSnapshot,
    ) -> (Self, std::rc::Rc<std::cell::RefCell<ClipboardSnapshot>>) {
        let shared = std::rc::Rc::new(std::cell::RefCell::new(initial));
        (
            Self {
                shared: std::rc::Rc::clone(&shared),
                restores: Vec::new(),
            },
            shared,
        )
    }
}

impl CaptureClipboard for FakeClipboard {
    fn snapshot(&mut self) -> ClipboardSnapshot {
        self.shared.borrow().clone()
    }

    fn read_text(&mut self) -> Option<String> {
        match &*self.shared.borrow() {
            ClipboardSnapshot::Text(text) => Some(text.clone()),
            _ => None,
        }
    }

    fn restore(&mut self, snapshot: ClipboardSnapshot) {
        *self.shared.borrow_mut() = snapshot.clone();
        self.restores.push(snapshot);
    }
}

#[test]
fn capture_selection_restores_clipboard_and_leaves_it_untouched_without_selection() {
    let (mut cb, shared) = FakeClipboard::new(ClipboardSnapshot::Text("keep my draft".into()));
    let outcome = capture_selection_with(&mut cb, || 7, || {}, || {});
    assert_eq!(outcome, Err(CaptureError::NoSelection));
    assert!(cb.restores.is_empty());
    assert_eq!(
        *shared.borrow(),
        ClipboardSnapshot::Text("keep my draft".into())
    );

    let seq = std::cell::Cell::new(10u64);
    let target_shared = std::rc::Rc::clone(&shared);
    let outcome = capture_selection_with(
        &mut cb,
        || seq.get(),
        || {
            seq.set(11);
            *target_shared.borrow_mut() = ClipboardSnapshot::Text("captured answer".into());
        },
        || {},
    );
    assert_eq!(outcome.as_deref(), Ok("captured answer"));
    assert_eq!(
        *shared.borrow(),
        ClipboardSnapshot::Text("keep my draft".into())
    );
    assert_eq!(cb.restores.len(), 1);

    let image = ClipboardSnapshot::Image {
        width: 1,
        height: 1,
        bytes: vec![255, 0, 0, 255],
    };
    let (mut cb, shared) = FakeClipboard::new(image.clone());
    let target_shared = std::rc::Rc::clone(&shared);
    let outcome = capture_selection_with(
        &mut cb,
        || seq.get(),
        || {
            seq.set(12);
            *target_shared.borrow_mut() = ClipboardSnapshot::Text("   \n".into());
        },
        || {},
    );
    assert_eq!(outcome, Err(CaptureError::NoSelection));
    assert_eq!(*shared.borrow(), image);
}

#[test]
fn settings_upgrade_defaults_capture_hotkey_and_rebind_rejects_conflicts() {
    let legacy: Settings = serde_json::from_str(
        r#"{"toggle_hotkey":"alt+space","create_hotkey":"alt+shift+n","search_hotkey":"alt+p"}"#,
    )
    .expect("legacy settings deserialize");
    assert_eq!(legacy.capture_hotkey, "alt+shift+c");
    assert!(!legacy.double_shift_capture);
    assert!(!Settings::default().double_shift_capture);
    assert!(parse_hotkey(&legacy.capture_hotkey).is_ok());

    let duplicate = validate_hotkey_bindings(&HotkeyBindings {
        toggle: "alt+space",
        create: "alt+shift+n",
        search: "alt+p",
        capture: "alt+space",
    });
    assert!(
        duplicate
            .iter()
            .any(|w| w.contains("Duplicate hotkey alt+space")),
        "{duplicate:?}"
    );

    let invalid = validate_hotkey_bindings(&HotkeyBindings {
        toggle: "alt+space",
        create: "alt+shift+n",
        search: "alt+p",
        capture: "alt+",
    });
    assert!(
        invalid.iter().any(|w| w.contains("Invalid hotkey alt+")),
        "{invalid:?}"
    );
}

#[test]
fn double_shift_detector_fires_only_on_second_quick_release() {
    let ms = Duration::from_millis;
    let mut d = DoubleShiftDetector::new();

    assert!(!d.on_left_shift(true, ms(0)));
    assert!(!d.on_left_shift(false, ms(80)));
    assert!(
        !d.on_left_shift(true, ms(200)),
        "must not fire while Shift is still held"
    );
    assert!(d.on_left_shift(false, ms(260)));
    assert!(!d.on_left_shift(false, ms(270)));

    assert!(!d.on_left_shift(true, ms(1000)));
    assert!(!d.on_left_shift(false, ms(1080)));
    assert!(!d.on_left_shift(true, ms(1500)), "gap > 300ms restarts");
    assert!(!d.on_left_shift(false, ms(1560)));
    assert!(!d.on_left_shift(true, ms(1680)));
    assert!(d.on_left_shift(false, ms(1730)));

    assert!(!d.on_left_shift(true, ms(2000)));
    assert!(
        !d.on_left_shift(false, ms(2300)),
        "long press > 250ms ignored"
    );
    assert!(!d.on_left_shift(true, ms(2400)));
    assert!(!d.on_left_shift(false, ms(2450)));

    assert!(!d.on_left_shift(true, ms(3000)));
    assert!(!d.on_left_shift(false, ms(3080)));
    d.reset();
    assert!(!d.on_left_shift(true, ms(3150)));
    assert!(!d.on_left_shift(false, ms(3200)));

    assert!(!d.on_left_shift(true, ms(4000)));
    assert!(
        !d.on_left_shift(true, ms(4050)),
        "auto-repeat keydown ignored"
    );
    assert!(!d.on_left_shift(false, ms(4150)));
    assert!(!d.on_left_shift(true, ms(4250)));
    assert!(!d.on_left_shift(true, ms(4300)));
    assert!(d.on_left_shift(false, ms(4380)));
}

#[gpui_kit::test]
fn settings_hotkey_conflict_shows_error_in_settings_footer(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    view.update_in(cx, |this, window, cx| {
        this.open_settings(window, cx);
        this.on_settings_change(
            SettingsChange::ApplyHotkeys {
                toggle: "alt+space".into(),
                create: "alt+shift+n".into(),
                search: "alt+p".into(),
                capture: "alt+space".into(),
            },
            window,
            cx,
        );
        assert_eq!(this.store.meta.settings.capture_hotkey, "alt+shift+c");
        assert!(matches!(this.overlay, Overlay::Settings));
        let footer = settings_footer_text(this.active_status_message());
        assert!(
            footer.contains("Duplicate hotkey alt+space"),
            "settings footer must surface hotkey conflict, got: {footer}"
        );
    });
}

#[test]
fn toast_bounds_centers_bottom_within_visible_area() {
    let toast_size = size(px(320.), px(44.));
    let primary = toast_bounds(
        Bounds {
            origin: point(px(0.), px(25.)),
            size: size(px(1512.), px(920.)),
        },
        toast_size,
        px(48.),
    );
    assert_eq!(primary.origin, point(px(596.), px(853.)));
    assert_eq!(primary.size, toast_size);

    let secondary = toast_bounds(
        Bounds {
            origin: point(px(1920.), px(0.)),
            size: size(px(1920.), px(1040.)),
        },
        toast_size,
        px(48.),
    );
    assert_eq!(secondary.origin, point(px(2720.), px(948.)));

    let clamped = toast_bounds(
        Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(200.), px(30.)),
        },
        toast_size,
        px(48.),
    );
    assert_eq!(clamped.origin, point(px(0.), px(0.)));
    assert_eq!(clamped.size, size(px(200.), px(30.)));

    assert_eq!(toast_ttl(ToastKind::Success), Duration::from_millis(1600));
    assert_eq!(toast_ttl(ToastKind::Warning), Duration::from_millis(2500));
}

#[gpui_kit::test]
fn capture_shows_reusable_global_toast_and_auto_dismisses(cx: &mut TestAppContext) {
    let (_dir, view, cx) = boot(cx);
    let first_handle = view.update_in(cx, |this, window, cx| {
        this.hide_window(window, cx);
        this.finish_capture(Ok("Toast capture item".into()), window, cx);
        this.toast_window.expect("toast window opened")
    });
    settle(cx);

    let (kind, msg) = view.update(cx, |this, cx| {
        let root = first_handle.root(cx).expect("toast root");
        let t = root.read(cx);
        assert_eq!(this.toast_window.as_ref(), Some(&first_handle));
        (t.kind, t.message.to_string())
    });
    assert_eq!(kind, ToastKind::Success);
    assert!(!msg.is_empty());

    view.update_in(cx, |this, window, cx| {
        this.finish_capture(Err(CaptureError::NoSelection), window, cx);
        assert_eq!(
            this.toast_window.as_ref(),
            Some(&first_handle),
            "consecutive captures must reuse the same toast window"
        );
    });
    settle(cx);
    view.update(cx, |_, cx| {
        let root = first_handle
            .root(cx)
            .expect("toast still open after refresh");
        assert_eq!(root.read(cx).kind, ToastKind::Warning);
    });

    cx.executor().advance_clock(Duration::from_millis(2600));
    settle(cx);
    view.update(cx, |_, cx| {
        assert!(
            first_handle.root(cx).is_err(),
            "toast must auto-dismiss after its refreshed TTL"
        );
    });
}
