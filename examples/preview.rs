use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, HeadlessAppContext, Window,
    WindowBounds, WindowOptions, assets::AllAssets, px, size,
};
use note_rs::actions::register_keybindings;
use note_rs::store::NoteStore;
use note_rs::ui::NotesWindow;

fn seed_store(root: &std::path::Path) -> NoteStore {
    let mut store = NoteStore::open(root.to_path_buf()).expect("open store");
    store.meta.settings.appearance = note_rs::store::AppearancePref::Dark;
    let welcome = store.meta.current_note_id.clone().unwrap();
    store
        .save_note(
            &welcome,
            "# Product Launch Plan 🚀\n\nEverything you need for the **Q4 release**, kept *floating* right where you work. Type `/` for blocks or press `⌘K` for actions.\n\n## Key Highlights\n- **Markdown WYSIWYG** with *italic*, ~~strikethrough~~, and `inline code`\n- Global hotkey `⌥Space` to toggle from anywhere\n- Saved locally as plain `.md` files — works with [Obsidian](https://obsidian.md)\n\n### Release Checklist\n- [x] Design floating window & toolbar\n- [x] Implement block editor & slash menu\n- [ ] Record launch demo video\n\n> \"Simplicity is the ultimate sophistication.\" — Leonardo da Vinci\n\n```rust\nfn main() {\n    println!(\"Hello from note-rs on GPUI!\");\n}\n```\n",
        )
        .unwrap();
    let m1 = store.create_note().unwrap();
    store
        .save_note(&m1, "# 1:1 with Alex\n\n- Discuss hiring pipeline\n- Review Q4 OKRs\n\nNext sync on Friday at 14:00.")
        .unwrap();
    let m2 = store.create_note().unwrap();
    store
        .save_note(&m2, "# Rust Snippets\n\n```rust\nlet notes = store.search(\"rust\", false);\n```\n\nUseful queries for fuzzy matching.")
        .unwrap();
    let trash = store.create_note().unwrap();
    store
        .save_note(
            &trash,
            "# Old Draft\n\nThis note was moved to Recently Deleted.",
        )
        .unwrap();
    store.delete_note(&trash).unwrap();
    let _ = store.toggle_pin(&welcome);
    let _ = store.toggle_pin(&m1);
    let _ = store.open_note(&welcome, false);
    store.flush().unwrap();
    store
}

fn step(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<NotesWindow>,
    f: impl FnOnce(&mut Window, &mut App, &Entity<NotesWindow>),
) {
    cx.update_window(handle, |_, window, cx| {
        f(window, cx, view);
        window.render_frame(cx);
        window.simulate_next_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn render(
    name: &str,
    out_dir: &std::path::Path,
    drive: impl FnOnce(&mut HeadlessAppContext, AnyWindowHandle, &Entity<NotesWindow>),
) {
    let dir = tempfile::tempdir().unwrap();
    let store = seed_store(dir.path());
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(AllAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        markdown_editor::init(cx);
        register_keybindings(cx);
    });
    let (handle, view) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(600.), px(560.)),
                    })),
                    focus: true,
                    show: false,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| NotesWindow::new(store, false, window, cx)),
            )
        })
        .unwrap();

    step(&mut cx, handle, &view, |window, cx, view| {
        view.update(cx, |this, cx| this.focus_editor(window, cx));
    });
    drive(&mut cx, handle, &view);
    step(&mut cx, handle, &view, |_, _, _| {});

    let image = cx.capture_screenshot(handle).expect("capture screenshot");
    let path = out_dir.join(format!("{name}.png"));
    image.save(&path).expect("save png");
    println!("Saved {}", path.display());
}

fn main() {
    let out_dir = PathBuf::from(
        std::env::var("NOTE_RS_PREVIEW_DIR").unwrap_or_else(|_| "/tmp/note-rs-previews".into()),
    );
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    render("01-editor-dark", &out_dir, |_, _, _| {});

    render("02-browse-notes", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |window, cx, _| window.press("cmd-p", cx));
    });

    render("03-action-panel", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |window, cx, _| window.press("cmd-k", cx));
    });

    render("04-slash-menu", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |window, cx, view| {
            view.update(cx, |this, cx| {
                this.editor.update(cx, |e, cx| {
                    let _ = e.set_source("", cx);
                });
                this.focus_editor(window, cx);
            });
        });
        step(cx, handle, view, |window, cx, _| window.input("/", cx));
    });

    render("05-emoji-picker", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |window, cx, view| {
            view.update(cx, |this, cx| {
                this.editor.update(cx, |e, cx| {
                    let _ = e.set_source("Feeling lucky ", cx);
                    e.select_end(cx).unwrap();
                });
                this.focus_editor(window, cx);
            });
        });
        step(cx, handle, view, |window, cx, _| window.input(":smi", cx));
    });

    render("06-format-bar-light", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |window, cx, view| {
            view.update(cx, |this, cx| {
                this.store.meta.settings.appearance = note_rs::store::AppearancePref::Light;
                this.store.meta.settings.format_bar_visible = true;
                note_rs::ui::apply_appearance(note_rs::store::AppearancePref::Light, window, cx);
                cx.notify();
            });
        });
    });

    render("07-settings", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |window, cx, _| window.press("cmd-,", cx));
    });

    render("08-trash-readonly", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |window, cx, view| {
            let trash_id = view.read(cx).store.meta.trash[0].id.clone();
            view.update(cx, |this, cx| {
                this.switch_to(
                    note_rs::ui::window::NoteRef {
                        id: trash_id,
                        trash: true,
                    },
                    true,
                    window,
                    cx,
                );
            });
        });
    });

    render("09-link-bar", &out_dir, |cx, handle, view| {
        step(cx, handle, view, |_, cx, view| {
            view.update(cx, |this, cx| {
                this.editor.update(cx, |e, cx| {
                    e.run(markdown_editor::EditorCommand::SelectAll, cx)
                        .unwrap();
                });
            });
        });
        step(cx, handle, view, |window, cx, _| window.press("cmd-l", cx));
        step(cx, handle, view, |window, cx, _| {
            window.input("https://example.com", cx)
        });
    });
}
