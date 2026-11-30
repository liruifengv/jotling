#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use gpui_kit::{
    AppContext as _, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, point, px, size,
};
use jotling::actions::register_keybindings;
use jotling::platform::set_accessory_mode;
use jotling::store::NoteStore;
use jotling::ui::NotesWindow;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            markdown_editor::init(cx);
            register_keybindings(cx);

            cx.on_action(|_: &jotling::actions::QuitApp, cx| cx.quit());

            set_accessory_mode(true);

            let store = match NoteStore::open(NoteStore::default_root()) {
                Ok(store) => store,
                Err(err) => {
                    eprintln!("Failed to open note store: {err:#}");
                    std::process::exit(1);
                }
            };

            let bounds = Bounds::centered(None, size(px(430.), px(700.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Jotling".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(12.), px(12.))),
                }),
                focus: true,
                show: true,
                kind: WindowKind::PopUp,
                is_movable: true,
                app_owns_titlebar_drag: false,
                is_resizable: true,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Blurred,
                window_min_size: Some(size(px(380.), px(280.))),
                ..Default::default()
            };

            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| NotesWindow::new(store, true, window, cx))
            })
            .expect("failed to open notes window");

            cx.activate(true);
        });
}
