#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::sync::{Arc, Mutex};

use gpui_kit::{
    AppContext as _, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, point, px, size,
};
use jotling::actions::register_keybindings;
use jotling::cli;
use jotling::ipc::{self, ServerStart, WireRequest};
use jotling::platform::{register_url_scheme, set_accessory_mode};
use jotling::store::NoteStore;
use jotling::ui::NotesWindow;

fn main() {
    if let Some(code) = cli::run_if_cli() {
        std::process::exit(code);
    }

    let mut pending_args: Vec<String> = std::env::args().skip(1).collect();
    if pending_args.len() == 1 && pending_args[0].starts_with("-psn_") {
        pending_args.clear();
    }
    if pending_args.len() == 1 && pending_args[0].starts_with("jotling://") {
        pending_args = vec!["--url".into(), pending_args.remove(0)];
    }
    let initial_args = if pending_args.is_empty() {
        None
    } else {
        Some(pending_args)
    };

    let ipc_rx = match ipc::start_server() {
        ServerStart::Started(rx) => rx,
        ServerStart::AlreadyRunning => {
            let args = initial_args.unwrap_or_else(|| vec!["open".into()]);
            if let Some(resp) = ipc::try_send(&WireRequest {
                args,
                stdin_data: None,
            }) {
                if !resp.stdout.is_empty() {
                    print!("{}", resp.stdout);
                }
                if !resp.stderr.is_empty() {
                    eprint!("{}", resp.stderr);
                }
                std::process::exit(resp.exit_code);
            }
            std::process::exit(0);
        }
    };

    if let Err(err) = register_url_scheme() {
        eprintln!("Failed to register jotling:// URL scheme: {err}");
    }
    let url_queue = Arc::new(Mutex::new(Vec::<String>::new()));

    let queue = Arc::clone(&url_queue);
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.on_open_urls(move |urls| {
        let mut slot = queue.lock().unwrap();
        for url in urls {
            if url.starts_with("jotling://") {
                slot.push(url);
            }
        }
    });
    app.run(move |cx| {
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
            cx.new(|cx| {
                let mut view = NotesWindow::new(store, true, window, cx);
                view.attach_protocol(ipc_rx, Arc::clone(&url_queue), initial_args, window, cx);
                view
            })
        })
        .expect("failed to open notes window");

        cx.activate(true);
    });
}
