use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::base::input::InputEvent;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::{Disableable as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, Div, Entity,
    EntityInputHandler as _, ExternalPaths, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeystrokeEvent, MouseButton, ObjectFit, ParentElement as _, PromptButton,
    PromptLevel, Render, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Subscription, Task, Window, WindowAppearance, div, img, point,
    px,
};
use markdown::ParseOptions;
use markdown::mdast::Node;
use markdown_editor::{
    BlockEditor, BlockEditorEvent, BlockEditorState, BlockKind, BlockSelection, ClipboardPolicy,
    EditorCommand, MarkChange, MarkKind,
};

use crate::actions::*;
use crate::cli;
use crate::i18n::{Language, tr, tr_text, trf};
use crate::ipc::{GuiRequest, WireRequest, WireResponse};
use crate::platform::{
    CaptureError, CaptureFeedback, DoubleShiftListener, GlobalHotkeys, HotkeyBindings,
    HotkeyTrigger, MenuBarController, MenuCommand, capture_selected_text, configure_notes_window,
    confirm_destructive, copy_image_file_to_clipboard, is_accessibility_trusted,
    is_primary_modifier, is_window_active, open_accessibility_settings, open_in_default_app,
    pick_directory, pick_images, prompt_accessibility_permission, read_clipboard_image_png,
    reveal_in_finder, save_file, set_accessory_mode, set_always_on_top, set_window_shown,
};
use crate::protocol::{self, Command};
use crate::store::{AppearancePref, NoteStore, NoteSummary, full_date};
use crate::ui::browse::{BrowseCallbacks, render_browse};
use crate::ui::command_palette::{
    ActionContext, AppCommand, build_actions, filter_actions, render_action_panel,
};
use crate::ui::format_bar::render_format_bar;
use crate::ui::settings::{SettingsChange, render_settings};
use crate::ui::slash_emoji::{InlinePopup, SlashId, Trigger, detect_trigger, render_inline_popup};
use crate::ui::theme::{Palette, footer_hint, icon, kbd, shortcut_hint, toolbar_button};
use crate::updater::{self, ReleaseInfo};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRef {
    pub id: String,
    pub trash: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    Browse { selected: usize, in_trash: bool },
    Actions { selected: usize },
    Settings,
}

pub fn apply_appearance(pref: AppearancePref, window: &Window, cx: &mut App) {
    let mode = match pref {
        AppearancePref::Light => ThemeMode::Light,
        AppearancePref::Dark => ThemeMode::Dark,
        AppearancePref::System => match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
        },
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        if mode == ThemeMode::Dark {
            theme.colors.border = gpui_kit::rgb(0x3f3f46).into();
        } else {
            theme.colors.border = gpui_kit::rgb(0xd8d8df).into();
        }
    });
}

pub struct NotesWindow {
    pub store: NoteStore,
    pub editor: Entity<BlockEditorState>,
    pub current: NoteRef,
    pub overlay: Overlay,
    pub quick_look: Option<PathBuf>,
    pub link_open: bool,
    pub inline_popup: Option<InlinePopup>,
    pub window_visible: bool,
    pub hotkeys: GlobalHotkeys,
    pub lang: Language,

    root_focus: FocusHandle,
    scroll: ScrollHandle,
    browse_scroll: ScrollHandle,
    trash_browse_scroll: ScrollHandle,
    actions_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    history: Vec<NoteRef>,
    history_ix: usize,

    browse_input: Entity<InputState>,
    action_input: Entity<InputState>,
    link_input: Entity<InputState>,
    hotkey_toggle_input: Entity<InputState>,
    hotkey_create_input: Entity<InputState>,
    hotkey_search_input: Entity<InputState>,
    hotkey_capture_input: Entity<InputState>,

    pending_link: Option<SharedString>,
    hovered_url: Option<SharedString>,
    dismissed_popup: Option<(markdown_editor::BlockId, Trigger, usize, usize)>,
    status_message: Option<(SharedString, Instant)>,
    last_saved_source: String,
    save_task: Option<Task<()>>,
    synthetic_paste: Option<String>,
    menu_bar: Option<MenuBarController>,
    hotkey_rx: Option<Receiver<HotkeyTrigger>>,
    hotkey_tx: Option<Sender<HotkeyTrigger>>,
    double_shift: DoubleShiftListener,
    ipc_rx: Option<Receiver<GuiRequest>>,
    url_queue: Option<Arc<Mutex<Vec<String>>>>,
    scroll_restore_seq: u64,
    pending_scroll_restore: Option<(u64, String, f32)>,
    available_update: Option<ReleaseInfo>,
    checking_updates: bool,
    capture_in_flight: bool,
    capture_feedback_seq: u64,
    _subscriptions: Vec<Subscription>,
}

impl NotesWindow {
    pub fn new(
        store: NoteStore,
        with_native_services: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut store = store;
        let initial_id = store
            .meta
            .current_note_id
            .clone()
            .filter(|id| store.meta.notes.iter().any(|n| &n.id == id))
            .or_else(|| store.most_recent_note_id())
            .or_else(|| store.create_note().ok())
            .unwrap_or_default();
        let initial_md = store.open_note(&initial_id, false).unwrap_or_default();
        let settings = store.meta.settings.clone();
        let lang = Language::resolve(settings.language);

        apply_appearance(settings.appearance, window, cx);
        configure_notes_window(window, settings.always_on_top);

        let root_focus = cx.focus_handle();
        let initial_scroll_y = store.scroll_y(&initial_id, false);
        let scroll = ScrollHandle::new();
        scroll.set_offset(point(px(0.), px(-initial_scroll_y)));
        let settings_scroll = ScrollHandle::new();
        settings_scroll.set_offset(point(px(0.), px(-settings.settings_scroll_y)));
        let editor = cx.new(|cx| {
            let mut state = BlockEditorState::new(window, cx)
                .with_source(&initial_md)
                .with_clipboard_policy(ClipboardPolicy::Host);
            state.set_scroll_handle(scroll.clone());
            state
        });

        let browse_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(lang, "Search notes by title or content…"))
        });
        let action_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr(lang, "Search actions…")));
        let link_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com"));
        let hotkey_toggle_input = cx.new(|cx| InputState::new(window, cx).placeholder("alt+space"));
        let hotkey_create_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("alt+shift+n"));
        let hotkey_search_input = cx.new(|cx| InputState::new(window, cx).placeholder("alt+p"));
        let hotkey_capture_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("alt+shift+c"));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe(&editor, Self::on_editor_event));
        for input in [&browse_input, &action_input] {
            subscriptions.push(cx.subscribe(input, |this, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    match &mut this.overlay {
                        Overlay::Browse { selected, .. } | Overlay::Actions { selected } => {
                            *selected = 0;
                        }
                        _ => {}
                    }
                    this.browse_scroll.set_offset(point(px(0.), px(0.)));
                    this.trash_browse_scroll.set_offset(point(px(0.), px(0.)));
                    this.actions_scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }
            }));
        }
        subscriptions.push(
            cx.subscribe(&link_input, |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let url = this.link_input.read(cx).value().to_string();
                    this.apply_link(Some(url), cx);
                }
            }),
        );

        let weak_self = cx.weak_entity();
        subscriptions.push(cx.intercept_keystrokes(move |event, window, cx| {
            let _ = weak_self.update(cx, |this, cx| this.intercept_keys(event, window, cx));
        }));
        subscriptions.push(cx.observe_window_appearance(window, |this, window, cx| {
            if this.store.meta.settings.appearance == AppearancePref::System {
                apply_appearance(AppearancePref::System, window, cx);
                cx.notify();
            }
        }));

        let mut hotkeys = if with_native_services {
            GlobalHotkeys::new()
        } else {
            GlobalHotkeys::default()
        };
        let mut hotkey_rx = None;
        let mut hotkey_tx = None;
        let mut double_shift = DoubleShiftListener::new();
        let mut menu_bar = None;
        if with_native_services {
            for warning in hotkeys.rebind(HotkeyBindings {
                toggle: &settings.toggle_hotkey,
                create: &settings.create_hotkey,
                search: &settings.search_hotkey,
                capture: &settings.capture_hotkey,
            }) {
                eprintln!("{warning}");
            }
            let (rx, tx) = hotkeys.spawn_listener();
            if settings.double_shift_capture
                && let Err(err) = double_shift.set_enabled(true, tx.clone())
            {
                eprintln!("Failed to start double-Shift listener: {err:?}");
            }
            hotkey_rx = Some(rx);
            hotkey_tx = Some(tx);
            menu_bar = MenuBarController::install(lang);
            if let Some(bar) = &menu_bar {
                bar.set_visible(settings.show_menu_bar);
                bar.sync_state(settings.always_on_top, settings.format_bar_visible);
            }
            let window_handle = window.window_handle();
            if settings.auto_check_updates
                && updater::should_check_now(
                    settings.last_update_check_at,
                    chrono::Utc::now().timestamp(),
                )
            {
                let startup_handle = window.window_handle();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    let _ = startup_handle.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.check_for_updates(false, window, cx);
                        });
                    });
                })
                .detach();
            }
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(80))
                        .await;
                    let alive = window_handle
                        .update(cx, |_, window, cx| {
                            this.update(cx, |this, cx| this.poll_external_events(window, cx))
                                .is_ok()
                        })
                        .unwrap_or(false);
                    if !alive {
                        break;
                    }
                }
            })
            .detach();
        }

        let initial_ref = NoteRef {
            id: initial_id.clone(),
            trash: false,
        };

        let mut view = Self {
            store,
            editor,
            current: initial_ref.clone(),
            overlay: Overlay::None,
            quick_look: None,
            link_open: false,
            inline_popup: None,
            window_visible: true,
            hotkeys,
            lang,
            root_focus,
            scroll,
            browse_scroll: ScrollHandle::new(),
            trash_browse_scroll: ScrollHandle::new(),
            actions_scroll: ScrollHandle::new(),
            settings_scroll,
            history: vec![initial_ref],
            history_ix: 0,
            browse_input,
            action_input,
            link_input,
            hotkey_toggle_input,
            hotkey_create_input,
            hotkey_search_input,
            hotkey_capture_input,
            pending_link: None,
            hovered_url: None,
            dismissed_popup: None,
            status_message: None,
            last_saved_source: initial_md,
            save_task: None,
            synthetic_paste: None,
            menu_bar,
            hotkey_rx,
            hotkey_tx,
            double_shift,
            ipc_rx: None,
            url_queue: None,
            scroll_restore_seq: 0,
            pending_scroll_restore: None,
            available_update: None,
            checking_updates: false,
            capture_in_flight: false,
            capture_feedback_seq: 0,
            _subscriptions: subscriptions,
        };
        view.restore_note_scroll(&initial_id, initial_scroll_y, window, cx);
        view
    }

    pub fn attach_protocol(
        &mut self,
        ipc_rx: Receiver<GuiRequest>,
        url_queue: Arc<Mutex<Vec<String>>>,
        initial_args: Option<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ipc_rx = Some(ipc_rx);
        self.url_queue = Some(url_queue);
        if let Some(args) = initial_args {
            self.handle_wire_request(
                WireRequest {
                    args,
                    stdin_data: None,
                },
                window,
                cx,
            );
        }
    }

    pub fn available_update(&self) -> Option<&ReleaseInfo> {
        self.available_update.as_ref()
    }

    pub fn is_checking_updates(&self) -> bool {
        self.checking_updates
    }

    pub fn check_for_updates(&mut self, manual: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking_updates {
            return;
        }
        if !manual {
            let s = &self.store.meta.settings;
            if !s.auto_check_updates
                || !updater::should_check_now(
                    s.last_update_check_at,
                    chrono::Utc::now().timestamp(),
                )
            {
                return;
            }
        }
        self.checking_updates = true;
        cx.notify();

        let http = cx.http_client();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = updater::fetch_latest_stable_release(http).await;
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.checking_updates = false;
                    this.store.meta.settings.last_update_check_at = chrono::Utc::now().timestamp();
                    let _ = this.store.flush();

                    match result {
                        Ok(info)
                            if updater::is_newer_stable(
                                &info.version,
                                env!("CARGO_PKG_VERSION"),
                            ) =>
                        {
                            this.available_update = Some(info.clone());
                            this.sync_menu_state();
                            if manual {
                                this.show_update_available_prompt(info, window, cx);
                            }
                        }
                        Ok(_) => {
                            this.available_update = None;
                            this.sync_menu_state();
                            if manual {
                                let lang = this.lang;
                                let message = trf!(
                                    lang,
                                    format!(
                                        "Jotling v{} is the latest version.",
                                        env!("CARGO_PKG_VERSION")
                                    ),
                                    format!(
                                        "Jotling v{} 已是最新版本。",
                                        env!("CARGO_PKG_VERSION")
                                    )
                                );
                                let answers = [PromptButton::ok(tr(lang, "OK").to_string())];
                                drop(window.prompt(
                                    PromptLevel::Info,
                                    tr(lang, "You're up to date!"),
                                    Some(&message),
                                    &answers,
                                    cx,
                                ));
                            }
                        }
                        Err(err) => {
                            if manual {
                                let lang = this.lang;
                                eprintln!("Update check failed: {err:#}");
                                let answers = [PromptButton::ok(tr(lang, "OK").to_string())];
                                drop(window.prompt(
                                    PromptLevel::Warning,
                                    tr(lang, "Update Check Failed"),
                                    Some(tr(
                                        lang,
                                        "Could not check for updates. Please try again later.",
                                    )),
                                    &answers,
                                    cx,
                                ));
                            }
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn show_update_available_prompt(
        &mut self,
        info: ReleaseInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = self.lang;
        let message = trf!(
            lang,
            format!(
                "Jotling v{} is available (you have v{}).",
                info.version,
                env!("CARGO_PKG_VERSION")
            ),
            format!(
                "发现新版本 Jotling v{}（当前版本 v{}）。",
                info.version,
                env!("CARGO_PKG_VERSION")
            )
        );
        let answers = [
            PromptButton::ok(tr(lang, "Download").to_string()),
            PromptButton::cancel(tr(lang, "Later").to_string()),
        ];
        let rx = window.prompt(
            PromptLevel::Info,
            tr(lang, "Update Available"),
            Some(&message),
            &answers,
            cx,
        );
        self.spawn_prompt(window, cx, rx, move |_, answer, _, _| {
            if answer == 0 {
                let _ = open::that(&info.url);
            }
        });
    }

    pub fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        self.editor.update(cx, |e, cx| e.focus(window, cx));
    }

    pub fn set_status(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status_message = Some((message.into(), Instant::now()));
        cx.notify();
    }

    pub fn active_status_message(&self) -> Option<&str> {
        self.status_message
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(5))
            .map(|(msg, _)| msg.as_ref())
    }

    pub fn capture_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capture_in_flight {
            return;
        }
        self.capture_in_flight = true;
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let outcome = cx
                .background_executor()
                .spawn(async move { capture_selected_text() })
                .await;
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.capture_in_flight = false;
                    this.finish_capture(outcome, window, cx);
                });
            });
        })
        .detach();
    }

    pub fn finish_capture(
        &mut self,
        outcome: Result<String, CaptureError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let feedback = match outcome {
            Ok(text) => match protocol::format_captured_task(&text) {
                Some(task) => {
                    let resp = self.handle_wire_request(
                        WireRequest {
                            args: vec![
                                "append".into(),
                                "inbox".into(),
                                "--text".into(),
                                task,
                                "--source".into(),
                                "capture".into(),
                            ],
                            stdin_data: None,
                        },
                        window,
                        cx,
                    );
                    if resp.exit_code == 0 {
                        CaptureFeedback::Success
                    } else {
                        self.set_status(resp.stderr.trim().to_string(), cx);
                        return;
                    }
                }
                None => CaptureFeedback::NoSelection,
            },
            Err(CaptureError::NoSelection) => CaptureFeedback::NoSelection,
            Err(CaptureError::PermissionDenied) => {
                prompt_accessibility_permission();
                CaptureFeedback::PermissionDenied
            }
            Err(CaptureError::Unavailable) => {
                self.set_status(tr(self.lang, "Clipboard unavailable"), cx);
                return;
            }
        };
        let message = feedback.message(self.lang);
        self.set_status(message, cx);
        self.flash_capture_feedback(feedback, window, cx);
    }

    fn flash_capture_feedback(
        &mut self,
        feedback: CaptureFeedback,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bar) = &self.menu_bar else {
            return;
        };
        self.capture_feedback_seq += 1;
        let seq = self.capture_feedback_seq;
        let lang = self.lang;
        bar.set_capture_feedback(lang, Some(feedback));
        let duration = if feedback == CaptureFeedback::Success {
            Duration::from_millis(1500)
        } else {
            Duration::from_millis(2500)
        };
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            let _ = window_handle.update(cx, |_, _, cx| {
                let _ = this.update(cx, |this, _| {
                    if this.capture_feedback_seq == seq
                        && let Some(bar) = &this.menu_bar
                    {
                        bar.set_capture_feedback(this.lang, None);
                    }
                });
            });
        })
        .detach();
    }

    fn spawn_prompt<R: 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        rx: futures::channel::oneshot::Receiver<R>,
        on_done: impl FnOnce(&mut Self, R, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(result) = rx.await else {
                return;
            };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| on_done(this, result, window, cx));
            });
        })
        .detach();
    }

    fn poll_external_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut menu_cmds = Vec::new();
        if let Some(bar) = &self.menu_bar {
            menu_cmds = bar.drain();
        }
        for cmd in menu_cmds {
            match cmd {
                MenuCommand::ToggleWindow => self.toggle_window(window, cx),
                MenuCommand::NewNote => {
                    self.show_window(window, cx);
                    self.create_new_note(window, cx);
                }
                MenuCommand::SearchNotes => {
                    self.show_window(window, cx);
                    self.open_browse(false, window, cx);
                }
                MenuCommand::ToggleAlwaysOnTop => self.toggle_always_on_top(window, cx),
                MenuCommand::ToggleFormatBar => self.toggle_format_bar(cx),
                MenuCommand::OpenSettings => {
                    self.show_window(window, cx);
                    self.open_settings(window, cx);
                }
                MenuCommand::OpenFolder => open_in_default_app(self.store.root()),
                MenuCommand::CheckUpdates => {
                    self.show_window(window, cx);
                    if let Some(info) = self.available_update.clone() {
                        self.show_update_available_prompt(info, window, cx);
                    } else {
                        self.check_for_updates(true, window, cx);
                    }
                }
                MenuCommand::Quit => self.quit(cx),
            }
        }

        let mut hotkey_triggers = Vec::new();
        if let Some(rx) = &self.hotkey_rx {
            while let Ok(t) = rx.try_recv() {
                hotkey_triggers.push(t);
            }
        }
        for trigger in hotkey_triggers {
            match trigger {
                HotkeyTrigger::Toggle => self.toggle_window(window, cx),
                HotkeyTrigger::Create => {
                    self.show_window(window, cx);
                    self.create_new_note(window, cx);
                }
                HotkeyTrigger::Search => {
                    self.show_window(window, cx);
                    self.open_browse(false, window, cx);
                }
                HotkeyTrigger::Capture => self.capture_selection(window, cx),
            }
        }

        let mut urls = Vec::new();
        if let Some(queue) = &self.url_queue
            && let Ok(mut slot) = queue.lock()
        {
            urls.append(&mut slot);
        }
        for url in urls {
            self.handle_wire_request(
                WireRequest {
                    args: vec!["--url".into(), url],
                    stdin_data: None,
                },
                window,
                cx,
            );
        }

        let mut pending = Vec::new();
        if let Some(rx) = &self.ipc_rx {
            while let Ok(req) = rx.try_recv() {
                pending.push(req);
            }
        }
        for req in pending {
            let resp = self.handle_wire_request(req.wire, window, cx);
            let _ = req.respond.send(resp);
        }
    }

    fn reload_current_from_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current.trash {
            return;
        }
        let Ok(md) = self.store.load_note(&self.current.id) else {
            return;
        };
        let offset = self.scroll.offset();
        self.pending_scroll_restore = None;
        self.last_saved_source = md.clone();
        self.editor.update(cx, |e, cx| {
            let _ = e.set_source(&md, cx);
            if self.window_visible {
                e.focus(window, cx);
            }
        });
        self.scroll.set_offset(offset);
        cx.notify();
    }

    fn restore_note_scroll(
        &mut self,
        note_id: &str,
        scroll_y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_restore_seq += 1;
        let seq = self.scroll_restore_seq;
        self.scroll.set_offset(point(px(0.), px(-scroll_y)));
        if scroll_y <= 0.0 {
            self.pending_scroll_restore = None;
            return;
        }
        self.pending_scroll_restore = Some((seq, note_id.to_string(), scroll_y));
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            for _ in 0..20 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = window_handle
                    .update(cx, |_, window, cx| {
                        this.update(cx, |this, cx| {
                            let matches = this
                                .pending_scroll_restore
                                .as_ref()
                                .is_some_and(|(s, id, _)| *s == seq && id == &this.current.id);
                            if !matches {
                                return false;
                            }
                            let current_y: f32 = (-this.scroll.offset().y).max(px(0.)).into();
                            if (current_y - scroll_y).abs() <= 1.0 {
                                this.pending_scroll_restore = None;
                                return false;
                            }
                            this.scroll.set_offset(point(px(0.), px(-scroll_y)));
                            window.refresh();
                            cx.notify();
                            true
                        })
                        .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if !keep_going {
                    return;
                }
            }
            let _ = window_handle.update(cx, |_, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this
                        .pending_scroll_restore
                        .as_ref()
                        .is_some_and(|(s, ..)| *s == seq)
                    {
                        this.pending_scroll_restore = None;
                        this.save_current_note(cx);
                        let _ = this.store.flush();
                    }
                });
            });
        })
        .detach();
    }

    pub fn handle_wire_request(
        &mut self,
        wire: WireRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> WireResponse {
        let json_hint = wire.args.iter().any(|a| a == "--json");
        let parsed = match cli::parse_cli(&wire.args, wire.stdin_data) {
            Ok(p) => p,
            Err(err) => {
                let req = protocol::Request {
                    command: Command::Capabilities,
                    json: json_hint,
                    respond_clipboard: false,
                };
                return cli::render_result(&req, &Err(err));
            }
        };

        self.save_current_note(cx);
        let _ = self.store.flush();

        let action = parsed.request.command.name();
        let prev_id = self.current.id.clone();
        let result = match &parsed.request.command {
            Command::Toggle => {
                self.toggle_window(window, cx);
                Ok(serde_json::json!({ "visible": self.window_visible }))
            }
            Command::Open { target, search } => {
                let resolved = target
                    .as_ref()
                    .map(|t| {
                        protocol::resolve_target(&mut self.store, t, false, None).map(|(id, _)| id)
                    })
                    .transpose();
                match resolved {
                    Ok(note_id) => {
                        self.show_window(window, cx);
                        if let Some(query) = search {
                            self.open_browse(false, window, cx);
                            if !query.is_empty() {
                                let q = query.clone();
                                self.browse_input
                                    .update(cx, |input, cx| input.set_value(q, window, cx));
                            }
                        } else if let Some(id) = note_id {
                            self.switch_to(NoteRef { id, trash: false }, true, window, cx);
                        }
                        Ok(serde_json::json!({
                            "id": self.current.id,
                            "visible": true,
                        }))
                    }
                    Err(err) => Err(err),
                }
            }
            cmd => {
                let outcome = protocol::execute_on_store(&mut self.store, cmd, true);
                if let Ok(data) = &outcome {
                    if cmd.wants_open() {
                        if let Some(id) = data["id"].as_str() {
                            let note_ref = NoteRef {
                                id: id.to_string(),
                                trash: false,
                            };
                            self.show_window(window, cx);
                            self.switch_to(note_ref, true, window, cx);
                        }
                    } else if data["id"].as_str() == Some(prev_id.as_str())
                        && matches!(cmd, Command::Append { .. } | Command::Update { .. })
                    {
                        self.reload_current_from_store(window, cx);
                    }
                }
                outcome
            }
        };

        if parsed.request.respond_clipboard {
            let envelope = match &result {
                Ok(data) => protocol::success_envelope(action, data.clone()),
                Err(err) => protocol::error_envelope(action, err),
            };
            cx.write_to_clipboard(ClipboardItem::new_string(envelope.to_string()));
        }

        let mut resp = cli::render_result(&parsed.request, &result);
        if resp.exit_code == 0
            && parsed.show_meta
            && !parsed.request.json
            && let Ok(data) = &result
        {
            resp.stderr = format!(
                "id: {}\nrevision: {}\ntitle: {}\npath: {}\n",
                data["id"].as_str().unwrap_or_default(),
                data["revision"].as_u64().unwrap_or(1),
                data["title"].as_str().unwrap_or_default(),
                data["path"].as_str().unwrap_or_default()
            );
        }
        resp
    }

    pub fn show_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_visible = true;
        set_accessory_mode(true);
        set_window_shown(window, true);
        let id = self.current.id.clone();
        let scroll_y = self.store.scroll_y(&id, self.current.trash);
        self.restore_note_scroll(&id, scroll_y, window, cx);
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub fn hide_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_current_note(cx);
        self.pending_scroll_restore = None;
        let _ = self.store.flush();
        self.overlay = Overlay::None;
        self.inline_popup = None;
        self.quick_look = None;
        self.link_open = false;
        self.window_visible = false;
        set_window_shown(window, false);
        cx.notify();
    }

    pub fn toggle_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.window_visible && is_window_active(window) {
            self.hide_window(window, cx);
        } else {
            self.show_window(window, cx);
        }
    }

    fn quit(&mut self, cx: &mut Context<Self>) {
        self.save_current_note(cx);
        let _ = self.store.flush();
        cx.quit();
    }

    fn intercept_keys(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let mods = ks.modifiers;
        let key = ks.key.as_str();

        if self.quick_look.is_some() {
            self.quick_look = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }

        if self.link_open && key == "escape" && !mods.platform && !mods.control {
            self.close_link(None, window, cx);
            cx.stop_propagation();
            return;
        }

        if !matches!(self.overlay, Overlay::None) {
            let primary = is_primary_modifier(mods);
            let other = if cfg!(target_os = "macos") {
                mods.control
            } else {
                mods.platform
            };
            match (key, primary, mods.shift, other, mods.alt) {
                ("escape", false, _, false, false) => {
                    self.close_overlay(window, cx);
                    cx.stop_propagation();
                    return;
                }
                ("down", false, false, false, false) => {
                    self.move_overlay_selection(1, cx);
                    cx.stop_propagation();
                    return;
                }
                ("up", false, false, false, false) => {
                    self.move_overlay_selection(-1, cx);
                    cx.stop_propagation();
                    return;
                }
                ("enter", false, false, false, false) => {
                    if !matches!(self.overlay, Overlay::Settings) {
                        self.confirm_overlay(window, cx);
                        cx.stop_propagation();
                    }
                    return;
                }
                (".", true, false, false, false) => {
                    self.pin_selected_in_browse(cx);
                    cx.stop_propagation();
                    return;
                }
                ("backspace", false, false, true, false) => {
                    self.delete_selected_in_browse(window, cx);
                    cx.stop_propagation();
                    return;
                }
                ("backspace", true, false, false, false) => {
                    self.delete_selected_in_browse(window, cx);
                    cx.stop_propagation();
                    return;
                }
                ("d", true, true, false, false) => {
                    if let Overlay::Browse { in_trash, .. } = self.overlay {
                        self.open_browse(!in_trash, window, cx);
                        cx.stop_propagation();
                    }
                    return;
                }
                ("r", true, true, false, false) => {
                    self.restore_selected_in_browse(window, cx);
                    cx.stop_propagation();
                    return;
                }
                ("k", true, false, false, false)
                    if matches!(self.overlay, Overlay::Actions { .. }) =>
                {
                    self.close_overlay(window, cx);
                    cx.stop_propagation();
                    return;
                }
                ("p", true, false, false, false)
                    if matches!(self.overlay, Overlay::Browse { .. }) =>
                {
                    self.close_overlay(window, cx);
                    cx.stop_propagation();
                    return;
                }
                (",", true, false, false, false) if matches!(self.overlay, Overlay::Settings) => {
                    self.close_overlay(window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => return,
            }
        }

        if let Some(popup) = &self.inline_popup {
            if self.editor.read(cx).is_composing() {
                return;
            }
            if mods.platform || mods.control || mods.alt {
                return;
            }
            let count = popup.match_count();
            match key {
                "down" if count > 0 => {
                    let next = (popup.selected + 1) % count;
                    self.inline_popup.as_mut().unwrap().selected = next;
                    cx.stop_propagation();
                    cx.notify();
                }
                "up" if count > 0 => {
                    let prev = (popup.selected + count - 1) % count;
                    self.inline_popup.as_mut().unwrap().selected = prev;
                    cx.stop_propagation();
                    cx.notify();
                }
                "enter" | "tab" if count > 0 && !mods.shift => {
                    cx.stop_propagation();
                    self.confirm_inline_popup(window, cx);
                }
                "escape" => {
                    self.dismissed_popup = Some((
                        popup.block,
                        popup.trigger,
                        popup.token_start,
                        popup.token_start + popup.token_len,
                    ));
                    self.inline_popup = None;
                    cx.stop_propagation();
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        if is_primary_modifier(mods)
            && !mods.shift
            && !mods.alt
            && !self.link_open
            && (if cfg!(target_os = "macos") {
                !mods.control
            } else {
                !mods.platform
            })
            && let Some(digit) = key
                .chars()
                .next()
                .filter(|c| ('1'..='9').contains(c))
                .and_then(|c| c.to_digit(10))
            && let Some(id) = self.store.note_for_digit(digit as u8)
        {
            cx.stop_propagation();
            self.switch_to(NoteRef { id, trash: false }, true, window, cx);
            return;
        }

        if key == "escape" && !mods.platform && !mods.control && !mods.alt && !mods.shift {
            if self.store.meta.settings.escape_loses_focus {
                window.focus(&self.root_focus, cx);
                cx.notify();
            } else {
                self.hide_window(window, cx);
            }
            cx.stop_propagation();
        }
    }

    fn on_editor_event(
        &mut self,
        editor: Entity<BlockEditorState>,
        event: &BlockEditorEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            BlockEditorEvent::Changed { .. } => {
                self.inline_popup = None;
                self.dismissed_popup = None;
                self.schedule_save(cx);
                cx.notify();
            }
            BlockEditorEvent::SelectionChanged => {
                self.inline_popup = None;
                cx.notify();
            }
            BlockEditorEvent::EditLinkRequested { url } => {
                self.pending_link = Some(url.clone().unwrap_or_default());
                cx.notify();
            }
            BlockEditorEvent::LinkHovered { url } => {
                self.hovered_url = url.clone();
                cx.notify();
            }
            BlockEditorEvent::LinkClicked { url } => {
                if url.starts_with("http://")
                    || url.starts_with("https://")
                    || url.starts_with("mailto:")
                {
                    let _ = open::that(url.as_str());
                } else if let Some(path) =
                    self.store
                        .resolve_asset(&self.current.id, url, self.current.trash)
                {
                    open_in_default_app(&path);
                }
            }
            BlockEditorEvent::PasteRequested { request, item } => {
                if self.current.trash {
                    return;
                }
                if let Some(md) = self.synthetic_paste.take() {
                    editor.update(cx, |e, cx| {
                        e.apply_paste(request, Some(&md), cx);
                    });
                    return;
                }
                match read_clipboard_image_png() {
                    Ok(Some(bytes)) => {
                        match self.store.save_attachment(
                            &self.current.id,
                            Some("pasted-image.png"),
                            &bytes,
                        ) {
                            Ok(rel) => {
                                let md = format!("![image]({rel})");
                                editor.update(cx, |e, cx| {
                                    e.apply_paste(request, Some(&md), cx);
                                });
                            }
                            Err(err) => {
                                self.set_status(
                                    trf!(
                                        self.lang,
                                        format!("Could not save image: {err}"),
                                        format!("无法保存图片：{err}")
                                    ),
                                    cx,
                                );
                                let text = item.text();
                                editor.update(cx, |e, cx| {
                                    e.apply_paste(request, text.as_deref(), cx);
                                });
                            }
                        }
                    }
                    Ok(None) => {
                        let text = item.text();
                        editor.update(cx, |e, cx| {
                            e.apply_paste(request, text.as_deref(), cx);
                        });
                    }
                    Err(err) => {
                        self.set_status(
                            trf!(
                                self.lang,
                                format!("Clipboard image error: {err}"),
                                format!("剪贴板图片错误：{err}")
                            ),
                            cx,
                        );
                        let text = item.text();
                        editor.update(cx, |e, cx| {
                            e.apply_paste(request, text.as_deref(), cx);
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn save_scroll_positions(&mut self) {
        let note_y: f32 = match &self.pending_scroll_restore {
            Some((_, id, target_y)) if id == &self.current.id => *target_y,
            _ => (-self.scroll.offset().y).max(px(0.)).into(),
        };
        self.store
            .set_scroll_y(&self.current.id, self.current.trash, note_y);
        self.store.meta.settings.settings_scroll_y =
            (-self.settings_scroll.offset().y).max(px(0.)).into();
    }

    pub fn save_current_note(&mut self, cx: &mut Context<Self>) {
        self.save_scroll_positions();
        if self.current.trash {
            return;
        }
        let source = self.editor.read(cx).source();
        if source != self.last_saved_source {
            if let Err(err) = self.store.save_note(&self.current.id, &source) {
                self.set_status(
                    trf!(
                        self.lang,
                        format!("Save failed: {err}"),
                        format!("保存失败：{err}")
                    ),
                    cx,
                );
            } else {
                self.last_saved_source = source;
            }
        }
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.save_current_note(cx);
                if let Err(err) = this.store.flush() {
                    this.set_status(
                        trf!(
                            this.lang,
                            format!("Save failed: {err}"),
                            format!("保存失败：{err}")
                        ),
                        cx,
                    );
                }
            });
        }));
    }

    pub fn switch_to(
        &mut self,
        target: NoteRef,
        record_history: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_current_note(cx);
        let _ = self.store.flush();
        let md = match self.store.open_note(&target.id, target.trash) {
            Ok(md) => md,
            Err(err) => {
                self.set_status(
                    trf!(
                        self.lang,
                        format!("Open failed: {err}"),
                        format!("打开失败：{err}")
                    ),
                    cx,
                );
                return;
            }
        };
        self.current = target.clone();
        self.last_saved_source = md.clone();
        self.overlay = Overlay::None;
        self.inline_popup = None;
        self.dismissed_popup = None;
        self.quick_look = None;
        self.link_open = false;
        self.pending_link = None;
        self.hovered_url = None;
        let scroll_y = self.store.scroll_y(&target.id, target.trash);

        self.editor.update(cx, |e, cx| {
            e.set_readonly(target.trash, cx);
            let _ = e.set_source(&md, cx);
            e.focus(window, cx);
        });
        self.restore_note_scroll(&target.id, scroll_y, window, cx);

        if record_history && self.history.get(self.history_ix) != Some(&target) {
            self.history.truncate(self.history_ix + 1);
            if self.history.len() >= 50 {
                self.history.remove(0);
            }
            self.history.push(target);
            self.history_ix = self.history.len() - 1;
        }
        cx.notify();
    }

    pub fn create_new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_current_note(cx);
        match self.store.create_note() {
            Ok(id) => self.switch_to(NoteRef { id, trash: false }, true, window, cx),
            Err(err) => self.set_status(
                trf!(
                    self.lang,
                    format!("Create failed: {err}"),
                    format!("创建失败：{err}")
                ),
                cx,
            ),
        }
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_ix > 0 {
            self.history_ix -= 1;
            let target = self.history[self.history_ix].clone();
            self.switch_to(target, false, window, cx);
        }
    }

    fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_ix + 1 < self.history.len() {
            self.history_ix += 1;
            let target = self.history[self.history_ix].clone();
            self.switch_to(target, false, window, cx);
        }
    }

    pub fn toggle_pin_current(&mut self, cx: &mut Context<Self>) {
        if self.current.trash {
            return;
        }
        match self.store.toggle_pin(&self.current.id) {
            Ok(true) => self.set_status(tr(self.lang, "Pinned note"), cx),
            Ok(false) => self.set_status(tr(self.lang, "Unpinned note"), cx),
            Err(err) => self.set_status(
                trf!(
                    self.lang,
                    format!("Pin failed: {err}"),
                    format!("置顶失败：{err}")
                ),
                cx,
            ),
        }
        self.sync_menu_state();
    }

    fn sync_menu_state(&self) {
        if let Some(bar) = &self.menu_bar {
            let s = &self.store.meta.settings;
            bar.set_visible(s.show_menu_bar);
            bar.sync_state(s.always_on_top, s.format_bar_visible);
            bar.set_available_update(
                self.lang,
                self.available_update.as_ref().map(|u| u.version.clone()),
            );
        }
    }

    fn toggle_always_on_top(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = !self.store.meta.settings.always_on_top;
        self.store.meta.settings.always_on_top = next;
        set_always_on_top(window, next);
        let _ = self.store.flush();
        self.sync_menu_state();
        self.set_status(
            tr(
                self.lang,
                if next {
                    "Always on Top enabled"
                } else {
                    "Always on Top disabled"
                },
            ),
            cx,
        );
    }

    fn toggle_format_bar(&mut self, cx: &mut Context<Self>) {
        self.store.meta.settings.format_bar_visible = !self.store.meta.settings.format_bar_visible;
        let _ = self.store.flush();
        self.sync_menu_state();
        cx.notify();
    }

    fn change_zoom(&mut self, delta: i32, reset: bool, cx: &mut Context<Self>) {
        let next = if reset {
            100
        } else {
            (self.store.meta.settings.zoom_percent as i32 + delta).clamp(60, 240) as u32
        };
        self.store.meta.settings.zoom_percent = next;
        let _ = self.store.flush();
        cx.notify();
    }

    pub fn open_browse(&mut self, in_trash: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.save_current_note(cx);
        self.inline_popup = None;
        self.link_open = false;
        self.quick_look = None;
        self.browse_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let notes = self.store.search("", in_trash);
        let selected = notes
            .iter()
            .position(|n| n.id == self.current.id && n.is_trash == self.current.trash)
            .unwrap_or(0);
        self.overlay = Overlay::Browse { selected, in_trash };
        let focus = self.browse_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn open_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inline_popup = None;
        self.action_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.actions_scroll.set_offset(point(px(0.), px(0.)));
        self.overlay = Overlay::Actions { selected: 0 };
        let focus = self.action_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_current_note(cx);
        let _ = self.store.flush();
        self.inline_popup = None;
        self.link_open = false;
        let s = self.store.meta.settings.clone();
        self.hotkey_toggle_input
            .update(cx, |i, cx| i.set_value(s.toggle_hotkey, window, cx));
        self.hotkey_create_input
            .update(cx, |i, cx| i.set_value(s.create_hotkey, window, cx));
        self.hotkey_search_input
            .update(cx, |i, cx| i.set_value(s.search_hotkey, window, cx));
        self.hotkey_capture_input
            .update(cx, |i, cx| i.set_value(s.capture_hotkey, window, cx));
        self.overlay = Overlay::Settings;
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = Overlay::None;
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn browse_results(&mut self, in_trash: bool, cx: &App) -> Vec<NoteSummary> {
        let q = self.browse_input.read(cx).value().to_string();
        self.store.search(&q, in_trash)
    }

    fn filtered_actions(&self, cx: &App) -> (Vec<crate::ui::command_palette::ActionItem>, usize) {
        let ctx = self.action_context(cx);
        let all = build_actions(&ctx);
        let q = self.action_input.read(cx).value().to_string();
        let count = filter_actions(&all, &q).len();
        (all, count)
    }

    fn move_overlay_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = match &self.overlay {
            Overlay::Browse { in_trash, .. } => self.browse_results(*in_trash, cx).len(),
            Overlay::Actions { .. } => self.filtered_actions(cx).1,
            Overlay::None | Overlay::Settings => 0,
        };
        if len == 0 {
            return;
        }
        match &mut self.overlay {
            Overlay::Browse { selected, .. } | Overlay::Actions { selected } => {
                *selected = (*selected as isize + delta).rem_euclid(len as isize) as usize;
            }
            _ => {}
        }
        cx.notify();
    }

    fn confirm_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.overlay.clone() {
            Overlay::Browse { selected, in_trash } => {
                let notes = self.browse_results(in_trash, cx);
                if let Some(note) = notes.get(selected) {
                    let target = NoteRef {
                        id: note.id.clone(),
                        trash: note.is_trash,
                    };
                    self.switch_to(target, true, window, cx);
                }
            }
            Overlay::Actions { selected } => {
                let (all, _) = self.filtered_actions(cx);
                let q = self.action_input.read(cx).value().to_string();
                let filtered = filter_actions(&all, &q);
                if let Some(item) = filtered.get(selected) {
                    let cmd = item.command;
                    self.run_app_command(cmd, window, cx);
                }
            }
            _ => {}
        }
    }

    fn pin_selected_in_browse(&mut self, cx: &mut Context<Self>) {
        if let Overlay::Browse {
            selected,
            in_trash: false,
        } = self.overlay.clone()
        {
            let notes = self.browse_results(false, cx);
            if let Some(note) = notes.get(selected) {
                let _ = self.store.toggle_pin(&note.id);
                cx.notify();
            }
        }
    }

    fn delete_selected_in_browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Overlay::Browse { selected, in_trash } = self.overlay.clone() {
            let notes = self.browse_results(in_trash, cx);
            if let Some(note) = notes.get(selected) {
                let id = note.id.clone();
                if in_trash {
                    let lang = self.lang;
                    let rx = confirm_destructive(
                        lang,
                        tr(lang, "Delete Note Permanently?"),
                        tr(
                            lang,
                            "This note will be deleted immediately. You cannot undo this action.",
                        ),
                        tr(lang, "Delete"),
                        window,
                        cx,
                    );
                    self.spawn_prompt(window, cx, rx, move |this, answer, window, cx| {
                        if answer != 0 {
                            cx.notify();
                            return;
                        }
                        let _ = this.store.delete_permanently(&id);
                        if this.current.id == id && this.current.trash {
                            let fallback = this
                                .store
                                .most_recent_note_id()
                                .or_else(|| this.store.create_note().ok());
                            if let Some(id) = fallback {
                                this.switch_to(NoteRef { id, trash: false }, true, window, cx);
                                return;
                            }
                        }
                        cx.notify();
                    });
                } else {
                    let _ = self.store.delete_note(&id);
                    if self.current.id == id
                        && !self.current.trash
                        && let Some(next) = self.store.meta.current_note_id.clone()
                    {
                        self.switch_to(
                            NoteRef {
                                id: next,
                                trash: false,
                            },
                            true,
                            window,
                            cx,
                        );
                        return;
                    }
                }
                cx.notify();
            }
        }
    }

    fn restore_selected_in_browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Overlay::Browse {
            selected,
            in_trash: true,
        } = self.overlay.clone()
        {
            let notes = self.browse_results(true, cx);
            if let Some(note) = notes.get(selected) {
                let target = NoteRef {
                    id: note.id.clone(),
                    trash: false,
                };
                if self.store.restore_note(&note.id).is_ok() {
                    self.switch_to(target, true, window, cx);
                }
            }
        }
    }

    pub fn request_link(&mut self, cx: &mut Context<Self>) {
        if self.current.trash {
            return;
        }
        self.editor.update(cx, |e, cx| e.request_link_edit(cx));
    }

    fn apply_link(&mut self, url: Option<String>, cx: &mut Context<Self>) {
        let cleaned = url
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .map(|u| {
                if u.contains("://") || u.starts_with("mailto:") || u.starts_with('#') {
                    u
                } else {
                    format!("https://{u}")
                }
            });
        self.editor.update(cx, |e, cx| {
            e.set_link(cleaned.as_deref(), cx);
        });
        self.link_open = false;
        cx.notify();
    }

    fn close_link(&mut self, url: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(url) = url {
            self.apply_link(Some(url), cx);
        }
        self.link_open = false;
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub fn run_editor_command(
        &mut self,
        command: EditorCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current.trash {
            return;
        }
        self.inline_popup = None;
        self.editor.update(cx, |e, cx| {
            let _ = e.run(command, cx);
            e.focus(window, cx);
        });
        cx.notify();
    }

    fn toggle_task_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current.trash {
            return;
        }
        let checked_state = self.editor.read(cx).model().caret().and_then(|caret| {
            let doc = self.editor.read(cx).model().document();
            let mut cur = doc.block(caret.block);
            while let Some(block) = cur {
                if let BlockKind::ListItem { checked } = block.kind() {
                    return Some(checked);
                }
                cur = block.parent();
            }
            None
        });
        match checked_state {
            Some(Some(on)) => {
                self.run_editor_command(EditorCommand::SetTaskChecked(!on), window, cx)
            }
            Some(None) => self.run_editor_command(EditorCommand::ToggleTask, window, cx),
            None => self.run_editor_command(
                EditorCommand::InsertBlock(BlockKind::Paragraph),
                window,
                cx,
            ),
        }
    }

    fn sync_inline_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current.trash
            || !matches!(self.overlay, Overlay::None)
            || self.link_open
            || self.quick_look.is_some()
        {
            self.inline_popup = None;
            return;
        }
        let editor_focused = self.editor.read(cx).focus_handle(cx).is_focused(window);
        if !editor_focused {
            self.inline_popup = None;
            return;
        }

        let next = self.editor.update(cx, |state, cx| {
            if state.is_composing() || state.is_readonly() {
                return None;
            }
            let model = state.model();
            let caret = model.caret()?;
            if !model.selection().is_collapsed() {
                return None;
            }
            let block_ref = model.document().block(caret.block)?;
            if matches!(
                block_ref.kind(),
                BlockKind::CodeBlock | BlockKind::HorizontalRule
            ) {
                return None;
            }
            let prefix = state.caret_prefix_snapshot()?;
            let (trigger, start_ix, query) = detect_trigger(&prefix)?;
            if self.dismissed_popup == Some((caret.block, trigger, start_ix, caret.offset)) {
                return None;
            }
            if trigger == Trigger::Emoji && model.active_marks().has(MarkKind::Code) {
                return None;
            }
            let anchor = state.bounds_for_range(0..0, Bounds::default(), window, cx)?;
            let mut popup = InlinePopup {
                trigger,
                block: caret.block,
                token_start: start_ix,
                token_len: caret.offset - start_ix,
                query: query.to_string(),
                selected: 0,
                anchor,
            };
            let count = popup.match_count();
            if count == 0 {
                return None;
            }
            let prev_selected = self.inline_popup.as_ref().and_then(|prev| {
                (prev.trigger == trigger
                    && prev.block == caret.block
                    && prev.token_start == start_ix)
                    .then_some(prev.selected)
            });
            popup.selected = prev_selected.unwrap_or(0).min(count - 1);
            Some(popup)
        });
        self.inline_popup = next;
    }

    pub fn confirm_inline_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.inline_popup.take() else {
            return;
        };
        match popup.trigger {
            Trigger::Slash => {
                let matches = popup.slash_matches();
                let Some(item) = matches.get(popup.selected) else {
                    return;
                };
                let id = item.id;
                self.execute_slash(id, popup.token_len, window, cx);
            }
            Trigger::Emoji => {
                let matches = popup.emoji_matches();
                let Some(item) = matches.get(popup.selected) else {
                    return;
                };
                self.insert_emoji(item.glyph, popup.token_len, window, cx);
            }
        }
    }

    fn execute_slash(
        &mut self,
        id: SlashId,
        token_len: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |e, cx| {
            if let Ok(mut cap) = e.capture_suffix(token_len) {
                let _ = e.replace_captured(&mut cap, "", cx);
            }
        });
        let cmd = match id {
            SlashId::Paragraph => EditorCommand::SetBlockKind(BlockKind::Paragraph),
            SlashId::Heading1 => EditorCommand::SetBlockKind(BlockKind::Heading { level: 1 }),
            SlashId::Heading2 => EditorCommand::SetBlockKind(BlockKind::Heading { level: 2 }),
            SlashId::Heading3 => EditorCommand::SetBlockKind(BlockKind::Heading { level: 3 }),
            SlashId::BulletList => EditorCommand::ToggleList { ordered: false },
            SlashId::OrderedList => EditorCommand::ToggleList { ordered: true },
            SlashId::TaskList => EditorCommand::ToggleTask,
            SlashId::Blockquote => EditorCommand::ToggleBlockquote,
            SlashId::CodeBlock => EditorCommand::SetCodeBlock { lang: None },
            SlashId::HorizontalRule => EditorCommand::InsertBlock(BlockKind::HorizontalRule),
            SlashId::Table => EditorCommand::InsertTable { rows: 3, cols: 3 },
            SlashId::Image => {
                let rx = pick_images(self.lang, cx);
                self.spawn_prompt(window, cx, rx, |this, paths, window, cx| {
                    if let Ok(Some(paths)) = paths {
                        this.insert_image_files(paths, window, cx);
                    }
                    this.focus_editor(window, cx);
                });
                return;
            }
        };
        self.run_editor_command(cmd, window, cx);
    }

    fn insert_emoji(
        &mut self,
        glyph: &'static str,
        token_len: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inline_popup = None;
        self.editor.update(cx, |e, cx| {
            if let Ok(mut cap) = e.capture_suffix(token_len) {
                let _ = e.replace_captured(&mut cap, glyph, cx);
            }
            e.focus(window, cx);
        });
        cx.notify();
    }

    pub fn insert_image_markdown(
        &mut self,
        markdown_list: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if markdown_list.is_empty() || self.current.trash {
            return;
        }
        let joined = markdown_list.join("\n\n");
        self.synthetic_paste = Some(joined.clone());
        self.editor.update(cx, |e, cx| {
            e.paste(ClipboardItem::new_string(joined), false, cx);
            e.focus(window, cx);
        });
        cx.notify();
    }

    pub fn insert_image_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current.trash || paths.is_empty() {
            return;
        }
        let mut inserted = Vec::new();
        let mut errors = Vec::new();
        for path in paths {
            match self.store.import_image_file(&self.current.id, &path) {
                Ok(rel) => {
                    let alt = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image")
                        .replace(['[', ']'], "");
                    inserted.push(format!("![{alt}]({rel})"));
                }
                Err(err) => errors.push(format!("{}: {err}", path.display())),
            }
        }
        if !errors.is_empty() {
            self.set_status(
                trf!(
                    self.lang,
                    format!(
                        "Added {} of {} images. Skipped: {}",
                        inserted.len(),
                        inserted.len() + errors.len(),
                        errors.join("; ")
                    ),
                    format!(
                        "已添加 {} / {} 张图片，跳过：{}",
                        inserted.len(),
                        inserted.len() + errors.len(),
                        errors.join("; ")
                    )
                ),
                cx,
            );
        } else if !inserted.is_empty() {
            self.set_status(
                trf!(
                    self.lang,
                    format!("Added {} image(s)", inserted.len()),
                    format!("已添加 {} 张图片", inserted.len())
                ),
                cx,
            );
        }
        self.insert_image_markdown(&inserted, window, cx);
    }

    pub fn selected_image_path(&self, cx: &App) -> Option<PathBuf> {
        let state = self.editor.read(cx);
        let model = state.model();
        let BlockSelection::Text { anchor, head } = model.selection() else {
            return None;
        };
        if anchor.block != head.block {
            return None;
        }
        let (lo, hi) = if anchor.offset <= head.offset {
            (anchor.offset, head.offset)
        } else {
            (head.offset, anchor.offset)
        };
        if hi - lo != '\u{FFFC}'.len_utf8() {
            return None;
        }
        let doc = model.document();
        let leaf = doc.block(anchor.block)?;
        let leaf_text = leaf.text()?;
        if leaf_text.get(lo..hi)? != "\u{FFFC}" {
            return None;
        }
        let mut atom_index = 0;
        for other in doc.leaves() {
            let text = other.text().unwrap_or("");
            if other.id() == anchor.block {
                atom_index += text[..lo].matches('\u{FFFC}').count();
                break;
            }
            atom_index += text.matches('\u{FFFC}').count();
        }
        let source = state.source();
        let urls = extract_image_urls(&source);
        let url = urls.get(atom_index)?;
        self.store
            .resolve_asset(&self.current.id, url, self.current.trash)
    }

    fn action_context(&self, cx: &App) -> ActionContext {
        let source = self.editor.read(cx).source();
        ActionContext {
            in_trash: self.current.trash,
            trash_empty: self.store.meta.trash.is_empty(),
            pinned: !self.current.trash && self.store.is_pinned(&self.current.id),
            format_bar_visible: self.store.meta.settings.format_bar_visible,
            always_on_top: self.store.meta.settings.always_on_top,
            has_image_selected: self.selected_image_path(cx).is_some(),
            note_has_content: !source.trim().is_empty(),
        }
    }

    fn run_app_command(&mut self, cmd: AppCommand, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = Overlay::None;
        use AppCommand::*;
        match cmd {
            NewNote => self.create_new_note(window, cx),
            BrowseNotes => {
                self.open_browse(false, window, cx);
                return;
            }
            TogglePin => self.toggle_pin_current(cx),
            DuplicateNote => {
                self.save_current_note(cx);
                if let Ok(id) = self.store.duplicate_note(&self.current.id) {
                    self.switch_to(NoteRef { id, trash: false }, true, window, cx);
                }
            }
            CopyMarkdown => {
                let md = self.editor.read(cx).source();
                cx.write_to_clipboard(ClipboardItem::new_string(md));
                self.set_status(tr(self.lang, "Copied note as Markdown"), cx);
            }
            ExportMarkdown => {
                let title = self.store.current_title(&self.current.id, false);
                let md = self.editor.read(cx).source();
                let rx = save_file(&format!("{}.md", sanitize_filename(&title)), cx);
                self.spawn_prompt(window, cx, rx, |this, path, window, cx| {
                    if let Ok(Some(path)) = path {
                        match std::fs::write(&path, md) {
                            Ok(()) => this.set_status(
                                trf!(
                                    this.lang,
                                    format!("Exported to {}", path.display()),
                                    format!("已导出到 {}", path.display())
                                ),
                                cx,
                            ),
                            Err(e) => this.set_status(
                                trf!(
                                    this.lang,
                                    format!("Export failed: {e}"),
                                    format!("导出失败：{e}")
                                ),
                                cx,
                            ),
                        }
                    }
                    this.focus_editor(window, cx);
                });
                return;
            }
            ExportHtml => {
                self.save_current_note(cx);
                let title = self.store.current_title(&self.current.id, false);
                let html = self.store.export_html(&self.current.id);
                let rx = save_file(&format!("{}.html", sanitize_filename(&title)), cx);
                self.spawn_prompt(window, cx, rx, |this, path, window, cx| {
                    if let Ok(Some(path)) = path {
                        match html.and_then(|html| {
                            std::fs::write(&path, html).map_err(anyhow::Error::from)
                        }) {
                            Ok(()) => this.set_status(
                                trf!(
                                    this.lang,
                                    format!("Exported to {}", path.display()),
                                    format!("已导出到 {}", path.display())
                                ),
                                cx,
                            ),
                            Err(e) => this.set_status(
                                trf!(
                                    this.lang,
                                    format!("Export failed: {e}"),
                                    format!("导出失败：{e}")
                                ),
                                cx,
                            ),
                        }
                    }
                    this.focus_editor(window, cx);
                });
                return;
            }
            DeleteNote => {
                self.save_current_note(cx);
                if let Err(e) = self.store.delete_note(&self.current.id) {
                    self.set_status(
                        trf!(
                            self.lang,
                            format!("Delete failed: {e}"),
                            format!("删除失败：{e}")
                        ),
                        cx,
                    );
                } else if let Some(next) = self.store.meta.current_note_id.clone() {
                    self.switch_to(
                        NoteRef {
                            id: next,
                            trash: false,
                        },
                        true,
                        window,
                        cx,
                    );
                    self.set_status(tr(self.lang, "Moved note to Recently Deleted"), cx);
                }
                return;
            }
            DeleteAllNotes => {
                let lang = self.lang;
                let rx = confirm_destructive(
                    lang,
                    tr(lang, "Delete All Notes?"),
                    tr(lang, "All notes will be moved to Recently Deleted."),
                    tr(lang, "Delete All"),
                    window,
                    cx,
                );
                self.spawn_prompt(window, cx, rx, |this, answer, window, cx| {
                    if answer == 0 {
                        let _ = this.store.delete_all_notes();
                        if let Some(next) = this.store.meta.current_note_id.clone() {
                            this.switch_to(
                                NoteRef {
                                    id: next,
                                    trash: false,
                                },
                                true,
                                window,
                                cx,
                            );
                            return;
                        }
                    }
                    this.focus_editor(window, cx);
                });
                return;
            }
            RestoreNote => {
                if self.current.trash {
                    let id = self.current.id.clone();
                    if self.store.restore_note(&id).is_ok() {
                        self.switch_to(NoteRef { id, trash: false }, true, window, cx);
                        self.set_status(tr(self.lang, "Note restored"), cx);
                    }
                    return;
                }
            }
            DeletePermanently => {
                let lang = self.lang;
                let rx = confirm_destructive(
                    lang,
                    tr(lang, "Delete Note Permanently?"),
                    tr(
                        lang,
                        "This note will be deleted immediately. You cannot undo this action.",
                    ),
                    tr(lang, "Delete"),
                    window,
                    cx,
                );
                self.spawn_prompt(window, cx, rx, |this, answer, window, cx| {
                    if answer == 0 {
                        let _ = this.store.delete_permanently(&this.current.id);
                        let next = this
                            .store
                            .most_recent_note_id()
                            .or_else(|| this.store.create_note().ok());
                        if let Some(next) = next {
                            this.switch_to(
                                NoteRef {
                                    id: next,
                                    trash: false,
                                },
                                true,
                                window,
                                cx,
                            );
                            return;
                        }
                    }
                    this.focus_editor(window, cx);
                });
                return;
            }
            EmptyTrash => {
                let count = self.store.meta.trash.len();
                if count == 0 {
                    return;
                }
                let lang = self.lang;
                let rx = confirm_destructive(
                    lang,
                    tr(lang, "Empty Recently Deleted?"),
                    &trf!(
                        lang,
                        format!("Permanently delete {count} note(s)? You cannot undo this action."),
                        format!("将永久删除 {count} 篇笔记，此操作无法撤销。")
                    ),
                    tr(lang, "Empty"),
                    window,
                    cx,
                );
                self.spawn_prompt(window, cx, rx, |this, answer, window, cx| {
                    if answer != 0 {
                        this.focus_editor(window, cx);
                        return;
                    }
                    let _ = this.store.empty_trash();
                    if this.current.trash {
                        let next = this
                            .store
                            .most_recent_note_id()
                            .or_else(|| this.store.create_note().ok());
                        if let Some(next) = next {
                            this.switch_to(
                                NoteRef {
                                    id: next,
                                    trash: false,
                                },
                                true,
                                window,
                                cx,
                            );
                            this.set_status(tr(this.lang, "Recently Deleted emptied"), cx);
                            return;
                        }
                    }
                    this.set_status(tr(this.lang, "Recently Deleted emptied"), cx);
                    this.focus_editor(window, cx);
                });
                return;
            }
            Bold => self.run_editor_command(EditorCommand::ToggleMark(MarkKind::Bold), window, cx),
            Italic => {
                self.run_editor_command(EditorCommand::ToggleMark(MarkKind::Italic), window, cx)
            }
            Underline => {
                self.run_editor_command(EditorCommand::ToggleMark(MarkKind::Underline), window, cx)
            }
            Strike => self.run_editor_command(
                EditorCommand::ToggleMark(MarkKind::Strikethrough),
                window,
                cx,
            ),
            InlineCode => {
                self.run_editor_command(EditorCommand::ToggleMark(MarkKind::Code), window, cx)
            }
            Highlight => {
                let on = self.editor.read(cx).model().mark_state(MarkKind::Highlight)
                    == markdown_editor::MarkState::On;
                let change = if on {
                    MarkChange::new().clear(MarkKind::Highlight)
                } else {
                    MarkChange::new().set(MarkKind::Highlight)
                };
                self.run_editor_command(EditorCommand::ApplyMark(change), window, cx);
            }
            EditLink => self.request_link(cx),
            NormalText => self.run_editor_command(
                EditorCommand::SetBlockKind(BlockKind::Paragraph),
                window,
                cx,
            ),
            Heading(level) => self.run_editor_command(
                EditorCommand::SetBlockKind(BlockKind::Heading { level }),
                window,
                cx,
            ),
            BulletList => {
                self.run_editor_command(EditorCommand::ToggleList { ordered: false }, window, cx)
            }
            OrderedList => {
                self.run_editor_command(EditorCommand::ToggleList { ordered: true }, window, cx)
            }
            TaskList => self.run_editor_command(EditorCommand::ToggleTask, window, cx),
            Blockquote => self.run_editor_command(EditorCommand::ToggleBlockquote, window, cx),
            CodeBlock => {
                self.run_editor_command(EditorCommand::SetCodeBlock { lang: None }, window, cx)
            }
            HorizontalRule => self.run_editor_command(
                EditorCommand::InsertBlock(BlockKind::HorizontalRule),
                window,
                cx,
            ),
            InsertTable => {
                self.run_editor_command(EditorCommand::InsertTable { rows: 3, cols: 3 }, window, cx)
            }
            AddImage => {
                let rx = pick_images(self.lang, cx);
                self.spawn_prompt(window, cx, rx, |this, paths, window, cx| {
                    if let Ok(Some(paths)) = paths {
                        this.insert_image_files(paths, window, cx);
                    }
                    this.focus_editor(window, cx);
                });
                return;
            }
            MoveItemUp => {
                self.run_editor_command(EditorCommand::MoveBlocks { down: false }, window, cx)
            }
            MoveItemDown => {
                self.run_editor_command(EditorCommand::MoveBlocks { down: true }, window, cx)
            }
            ToggleFormatBar => self.toggle_format_bar(cx),
            ZoomIn => self.change_zoom(10, false, cx),
            ZoomOut => self.change_zoom(-10, false, cx),
            ZoomReset => self.change_zoom(0, true, cx),
            ToggleAlwaysOnTop => self.toggle_always_on_top(window, cx),
            CycleAppearance => {
                let next = match self.store.meta.settings.appearance {
                    AppearancePref::System => AppearancePref::Dark,
                    AppearancePref::Dark => AppearancePref::Light,
                    AppearancePref::Light => AppearancePref::System,
                };
                self.store.meta.settings.appearance = next;
                apply_appearance(next, window, cx);
                let _ = self.store.flush();
                cx.notify();
            }
            QuickLookImage => {
                if let Some(path) = self.selected_image_path(cx) {
                    self.quick_look = Some(path);
                    cx.notify();
                    return;
                }
            }
            CopyImage => {
                if let Some(path) = self.selected_image_path(cx) {
                    match copy_image_file_to_clipboard(&path) {
                        Ok(()) => self.set_status(tr(self.lang, "Image copied to clipboard"), cx),
                        Err(e) => self.set_status(
                            trf!(
                                self.lang,
                                format!("Copy failed: {e}"),
                                format!("复制失败：{e}")
                            ),
                            cx,
                        ),
                    }
                }
            }
            SaveImageAs => {
                if let Some(path) = self.selected_image_path(cx) {
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image.png")
                        .to_string();
                    let rx = save_file(&name, cx);
                    self.spawn_prompt(window, cx, rx, move |this, dest, window, cx| {
                        if let Ok(Some(dest)) = dest {
                            match std::fs::copy(&path, &dest) {
                                Ok(_) => this.set_status(
                                    trf!(
                                        this.lang,
                                        format!("Saved to {}", dest.display()),
                                        format!("已保存到 {}", dest.display())
                                    ),
                                    cx,
                                ),
                                Err(e) => this.set_status(
                                    trf!(
                                        this.lang,
                                        format!("Save failed: {e}"),
                                        format!("保存失败：{e}")
                                    ),
                                    cx,
                                ),
                            }
                        }
                        this.focus_editor(window, cx);
                    });
                    return;
                }
            }
            RevealImage => {
                if let Some(path) = self.selected_image_path(cx) {
                    reveal_in_finder(&path, cx);
                }
            }
            OpenSettings => {
                self.open_settings(window, cx);
                return;
            }
            OpenFolder => open_in_default_app(self.store.root()),
            Quit => {
                self.quit(cx);
                return;
            }
        }
        if matches!(self.overlay, Overlay::None) {
            self.focus_editor(window, cx);
        }
    }

    pub fn on_settings_change(
        &mut self,
        change: SettingsChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match change {
            SettingsChange::AlwaysOnTop(v) => {
                self.store.meta.settings.always_on_top = v;
                set_always_on_top(window, v);
            }
            SettingsChange::ShowMenuBar(v) => {
                self.store.meta.settings.show_menu_bar = v;
            }
            SettingsChange::EscapeLosesFocus(v) => {
                self.store.meta.settings.escape_loses_focus = v;
            }
            SettingsChange::FormatBar(v) => {
                self.store.meta.settings.format_bar_visible = v;
            }
            SettingsChange::Appearance(pref) => {
                self.store.meta.settings.appearance = pref;
                apply_appearance(pref, window, cx);
            }
            SettingsChange::Language(pref) => {
                self.store.meta.settings.language = pref;
                self.lang = Language::resolve(pref);
                self.status_message = None;
            }
            SettingsChange::Zoom(delta) => {
                self.change_zoom(delta, false, cx);
                return;
            }
            SettingsChange::ApplyHotkeys {
                toggle,
                create,
                search,
                capture,
            } => {
                let warnings = self.hotkeys.rebind(HotkeyBindings {
                    toggle: &toggle,
                    create: &create,
                    search: &search,
                    capture: &capture,
                });
                if warnings.is_empty() {
                    self.store.meta.settings.toggle_hotkey = toggle;
                    self.store.meta.settings.create_hotkey = create;
                    self.store.meta.settings.search_hotkey = search;
                    self.store.meta.settings.capture_hotkey = capture;
                    self.set_status(tr(self.lang, "Global hotkeys updated"), cx);
                } else {
                    self.set_status(warnings.join("; "), cx);
                }
            }
            SettingsChange::DoubleShiftCapture(v) => {
                if v && !is_accessibility_trusted() {
                    prompt_accessibility_permission();
                }
                let Some(tx) = self.hotkey_tx.clone() else {
                    return;
                };
                match self.double_shift.set_enabled(v, tx) {
                    Ok(()) => {
                        self.store.meta.settings.double_shift_capture = v;
                    }
                    Err(CaptureError::PermissionDenied) => {
                        self.set_status(
                            tr(
                                self.lang,
                                "Grant Accessibility access in System Settings to enable double-Shift capture",
                            ),
                            cx,
                        );
                        return;
                    }
                    Err(_) => {
                        self.set_status(tr(self.lang, "Failed to start double-Shift listener"), cx);
                        return;
                    }
                }
            }
            SettingsChange::OpenAccessibilitySettings => {
                open_accessibility_settings();
            }
            SettingsChange::ChooseFolder => {
                let rx = pick_directory(self.lang, cx);
                self.spawn_prompt(window, cx, rx, |this, dir, window, cx| {
                    if let Ok(Some(mut dirs)) = dir
                        && let Some(dir) = dirs.pop()
                    {
                        if let Err(e) = this.store.set_root(dir) {
                            this.set_status(
                                trf!(
                                    this.lang,
                                    format!("Could not open folder: {e}"),
                                    format!("无法打开文件夹：{e}")
                                ),
                                cx,
                            );
                        }
                        if let Some(id) = this.store.meta.current_note_id.clone() {
                            this.switch_to(NoteRef { id, trash: false }, false, window, cx);
                        }
                    }
                    cx.notify();
                });
                return;
            }
            SettingsChange::OpenFolder => open_in_default_app(self.store.root()),
            SettingsChange::OpenTrash => {
                self.open_browse(true, window, cx);
                return;
            }
            SettingsChange::EmptyTrash => {
                self.run_app_command(AppCommand::EmptyTrash, window, cx);
                return;
            }
            SettingsChange::AutoCheckUpdates(v) => {
                self.store.meta.settings.auto_check_updates = v;
                if v {
                    self.check_for_updates(false, window, cx);
                }
            }
            SettingsChange::CheckUpdates => {
                self.check_for_updates(true, window, cx);
                return;
            }
            SettingsChange::DownloadUpdate => {
                if let Some(info) = &self.available_update {
                    let _ = open::that(&info.url);
                }
                return;
            }
            SettingsChange::SetupProtocol => {
                if cfg!(target_os = "macos") {
                    match cli::install_cli_symlink() {
                        Ok(msg) => self.set_status(msg, cx),
                        Err(err) => self.set_status(
                            trf!(
                                self.lang,
                                format!("CLI install failed: {err}"),
                                format!("安装命令行失败：{err}")
                            ),
                            cx,
                        ),
                    }
                } else {
                    match crate::platform::register_url_scheme() {
                        Ok(()) => self.set_status(tr(self.lang, "URL protocol registered"), cx),
                        Err(err) => self.set_status(
                            trf!(
                                self.lang,
                                format!("Registration failed: {err}"),
                                format!("注册协议失败：{err}")
                            ),
                            cx,
                        ),
                    }
                }
            }
        }
        let _ = self.store.flush();
        self.sync_menu_state();
        cx.notify();
    }

    fn render_toolbar(
        &mut self,
        title: &str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let can_back = self.history_ix > 0;
        let can_fwd = self.history_ix + 1 < self.history.len();
        let pinned = !self.current.trash && self.store.is_pinned(&self.current.id);
        let pin_order = self.store.pin_order(&self.current.id);

        h_flex()
            .id("main-toolbar")
            .w_full()
            .h(px(42.))
            .px_2()
            .gap_1()
            .items_center()
            .bg(p.toolbar_bg)
            .border_b_1()
            .border_color(p.border)
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if !window.default_prevented() && event.click_count >= 1 {
                    window.start_window_move();
                }
            })
            .child(
                h_flex()
                    .gap_px()
                    .child(toolbar_button(
                        "nav-back",
                        IconName::ChevronLeft,
                        shortcut_hint(tr(self.lang, "Back (⌘[)")),
                        p,
                        can_back,
                        cx.listener(|this, _, w, cx| this.go_back(w, cx)),
                    ))
                    .child(toolbar_button(
                        "nav-forward",
                        IconName::ChevronRight,
                        shortcut_hint(tr(self.lang, "Forward (⌘])")),
                        p,
                        can_fwd,
                        cx.listener(|this, _, w, cx| this.go_forward(w, cx)),
                    )),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_semibold()
                            .text_color(if self.current.trash { p.muted } else { p.text })
                            .child(tr_text(self.lang, title)),
                    )
                    .when_some(pin_order, |el, order| {
                        if (1..=9).contains(&order) {
                            el.child(kbd(format!("⌘{order}"), p))
                        } else {
                            el
                        }
                    }),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(toolbar_button(
                        "toolbar-browse",
                        IconName::Search,
                        shortcut_hint(tr(self.lang, "Browse Notes (⌘P)")),
                        p,
                        true,
                        cx.listener(|this, _, w, cx| this.open_browse(false, w, cx)),
                    ))
                    .child(
                        Button::new("toolbar-pin")
                            .ghost()
                            .compact()
                            .small()
                            .disabled(self.current.trash)
                            .icon(icon(
                                if pinned {
                                    IconName::PinOff
                                } else {
                                    IconName::Pin
                                },
                                if pinned { p.pin } else { p.muted },
                            ))
                            .tooltip(shortcut_hint(tr(
                                self.lang,
                                if pinned {
                                    "Unpin Note (⇧⌘P)"
                                } else {
                                    "Pin Note (⇧⌘P)"
                                },
                            )))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_pin_current(cx))),
                    )
                    .child(toolbar_button(
                        "toolbar-actions",
                        IconName::Command,
                        shortcut_hint(tr(self.lang, "Action Panel (⌘K)")),
                        p,
                        true,
                        cx.listener(|this, _, w, cx| this.open_actions(w, cx)),
                    ))
                    .child(toolbar_button(
                        "toolbar-new",
                        IconName::Plus,
                        shortcut_hint(tr(self.lang, "New Note (⌘N)")),
                        p,
                        true,
                        cx.listener(|this, _, w, cx| this.create_new_note(w, cx)),
                    )),
            )
    }

    fn render_trash_banner(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let deleted_at = self
            .store
            .meta
            .trash
            .iter()
            .find(|n| n.id == self.current.id)
            .map(|n| full_date(n.deleted_at))
            .unwrap_or_default();
        h_flex()
            .w_full()
            .px_4()
            .py_2()
            .gap_3()
            .items_center()
            .justify_between()
            .bg(p.pin.alpha(0.10))
            .border_b_1()
            .border_color(p.pin.alpha(0.22))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(icon(IconName::Trash, p.pin).size_4())
                    .child(div().truncate().text_xs().text_color(p.text).child(trf!(
                        self.lang,
                        format!("In Recently Deleted · Deleted {deleted_at} · Read-only"),
                        format!("位于最近删除 · 删除于 {deleted_at} · 只读")
                    ))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("trash-restore")
                            .primary()
                            .compact()
                            .xsmall()
                            .label(tr(self.lang, "Restore Note"))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.run_app_command(AppCommand::RestoreNote, w, cx)
                            })),
                    )
                    .child(
                        Button::new("trash-delete-forever")
                            .ghost()
                            .compact()
                            .xsmall()
                            .label(tr(self.lang, "Delete"))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.run_app_command(AppCommand::DeletePermanently, w, cx)
                            })),
                    ),
            )
    }

    fn render_link_bar(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .bg(p.surface)
            .border_b_1()
            .border_color(p.border)
            .child(icon(IconName::Link, p.muted).size_4())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.link_input).small()),
            )
            .child(
                Button::new("link-apply")
                    .primary()
                    .compact()
                    .small()
                    .label(tr(self.lang, "Apply"))
                    .on_click(cx.listener(|this, _, w, cx| {
                        let url = this.link_input.read(cx).value().to_string();
                        this.close_link(Some(url), w, cx);
                    })),
            )
            .child(
                Button::new("link-remove")
                    .ghost()
                    .compact()
                    .small()
                    .label(tr(self.lang, "Remove"))
                    .on_click(
                        cx.listener(|this, _, w, cx| this.close_link(Some(String::new()), w, cx)),
                    ),
            )
            .child(
                Button::new("link-cancel")
                    .ghost()
                    .compact()
                    .small()
                    .label(tr(self.lang, "Cancel"))
                    .on_click(cx.listener(|this, _, w, cx| this.close_link(None, w, cx))),
            )
    }

    fn render_status_bar(&mut self, p: &Palette, cx: &App) -> Div {
        let source = self.editor.read(cx).source();
        let words = source.split_whitespace().count();
        let chars = source.chars().count();
        let mut left = h_flex().min_w_0().gap_2().items_center();

        if let Some((msg, at)) = &self.status_message
            && at.elapsed() < Duration::from_secs(5)
        {
            left = left.child(icon(IconName::Info, p.accent).size_3p5()).child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(p.text)
                    .child(msg.clone()),
            );
        } else if let Some(url) = &self.hovered_url {
            left = left
                .child(icon(IconName::ExternalLink, p.accent).size_3p5())
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(p.accent)
                        .child(shortcut_hint(&trf!(
                            self.lang,
                            format!("{url}  (⌘-click to open)"),
                            format!("{url}  (按住 ⌘ 点击打开)")
                        ))),
                );
        } else {
            left = left.child(div().text_xs().text_color(p.subtle).child(trf!(
                self.lang,
                format!("{words} words · {chars} characters"),
                format!("{words} 词 · {chars} 字")
            )));
        }

        let zoom = self.store.meta.settings.zoom_percent;
        h_flex()
            .w_full()
            .h(px(28.))
            .px_3()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(p.border)
            .bg(p.toolbar_bg)
            .child(left)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_3()
                    .items_center()
                    .when(zoom != 100, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(p.muted)
                                .child(format!("{zoom}%")),
                        )
                    })
                    .child(footer_hint(tr(self.lang, "Actions"), &["⌘", "K"], p))
                    .child(footer_hint(tr(self.lang, "Format"), &["/"], p)),
            )
    }

    fn render_quick_look(&self, path: &Path, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let path_buf = path.to_path_buf();
        let image_src = path.to_string_lossy().to_string();
        v_flex()
            .id("quick-look-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui_kit::rgb(0x000000).alpha(0.82))
            .p_6()
            .gap_3()
            .items_center()
            .justify_center()
            .key_context("QuickLookOverlay")
            .on_click(cx.listener(|this, _, _, cx| {
                this.quick_look = None;
                cx.notify();
            }))
            .child(
                div()
                    .max_w_full()
                    .max_h_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(image_src)
                            .object_fit(ObjectFit::Contain)
                            .max_w_full()
                            .max_h_full()
                            .rounded(px(8.))
                            .shadow_lg(),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(gpui_kit::rgb(0xdddddd))
                            .child(path_buf.display().to_string()),
                    )
                    .child(kbd("esc", p)),
            )
    }

    fn render_editor_view(
        &mut self,
        _window: &mut Window,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let title = self
            .store
            .current_title(&self.current.id, self.current.trash);
        let source_empty = self.editor.read(cx).source().trim().is_empty();
        let zoom_factor = self.store.meta.settings.zoom_percent as f32 / 100.0;
        let base_font = 15.0 * zoom_factor;

        let mut col = v_flex()
            .size_full()
            .child(self.render_toolbar(&title, p, cx));

        if self.current.trash {
            col = col.child(self.render_trash_banner(p, cx));
        }
        if self.link_open {
            col = col.child(self.render_link_bar(p, cx));
        }

        let mut editor_area = div()
            .id("editor-scroll-area")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|this, _, _, _| {
                this.pending_scroll_restore = None;
            }))
            .text_size(px(base_font))
            .can_drop(|value, _, _| value.downcast_ref::<ExternalPaths>().is_some())
            .on_drop(cx.listener(|this, paths: &ExternalPaths, w, cx| {
                this.insert_image_files(paths.paths().to_vec(), w, cx);
            }))
            .child(
                BlockEditor::new(&self.editor)
                    .min_h_full()
                    .w_full()
                    .px_5()
                    .py_4(),
            );

        if source_empty && !self.current.trash {
            editor_area = editor_area.child(
                div()
                    .absolute()
                    .left(px(20.))
                    .top(px(16.))
                    .text_size(px(base_font))
                    .text_color(p.subtle)
                    .child(tr(
                        self.lang,
                        "Start writing… Type “/” for commands or “⌘K” for actions",
                    )),
            );
        }
        col = col.child(editor_area);

        if self.store.meta.settings.format_bar_visible {
            let view_cmd = cx.entity();
            let view_link = cx.entity();
            let view_img = cx.entity();
            let lang = self.lang;
            col = col.child(render_format_bar(
                &self.editor,
                self.current.trash,
                lang,
                p,
                move |cmd, w, cx| {
                    view_cmd.update(cx, |this, cx| this.run_editor_command(cmd, w, cx));
                },
                move |_, cx| {
                    view_link.update(cx, |this, cx| this.request_link(cx));
                },
                move |w, cx| {
                    let rx = pick_images(lang, cx);
                    view_img.update(cx, |this, cx| {
                        this.spawn_prompt(w, cx, rx, |this, paths, w, cx| {
                            if let Ok(Some(paths)) = paths {
                                this.insert_image_files(paths, w, cx);
                            }
                            this.focus_editor(w, cx);
                        });
                    });
                },
                cx,
            ));
        }

        col = col.child(self.render_status_bar(p, cx));
        col
    }
}

impl Render for NotesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::from_cx(cx);

        if let Some(url) = self.pending_link.take() {
            self.link_input
                .update(cx, |input, cx| input.set_value(url, window, cx));
            self.link_open = true;
            self.overlay = Overlay::None;
            self.inline_popup = None;
            let focus = self.link_input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }

        self.sync_inline_popup(window, cx);

        let overlay_snapshot = self.overlay.clone();
        let content: AnyElement = match overlay_snapshot {
            Overlay::None => self.render_editor_view(window, &p, cx).into_any_element(),
            Overlay::Browse { selected, in_trash } => {
                let notes = self.browse_results(in_trash, cx);
                let trash_count = self.store.meta.trash.len();
                let sel = selected.min(notes.len().saturating_sub(1));
                let view_open = cx.entity();
                let view_trash = cx.entity();
                let list_scroll = if in_trash {
                    &self.trash_browse_scroll
                } else {
                    &self.browse_scroll
                };
                render_browse(
                    &self.browse_input,
                    &notes,
                    sel,
                    in_trash,
                    trash_count,
                    list_scroll,
                    self.lang,
                    &p,
                    BrowseCallbacks {
                        on_open: std::rc::Rc::new(
                            move |id: String, w: &mut Window, cx: &mut App| {
                                view_open.update(cx, |this, cx| {
                                    let trash = this.store.is_trash(&id);
                                    this.switch_to(NoteRef { id, trash }, true, w, cx);
                                });
                            },
                        ),
                        on_toggle_trash: std::rc::Rc::new(move |w: &mut Window, cx: &mut App| {
                            view_trash.update(cx, |this, cx| {
                                let next = if let Overlay::Browse { in_trash, .. } = this.overlay {
                                    !in_trash
                                } else {
                                    true
                                };
                                this.open_browse(next, w, cx);
                            });
                        }),
                    },
                    cx,
                )
                .into_any_element()
            }
            Overlay::Actions { selected } => {
                let (all, _) = self.filtered_actions(cx);
                let q = self.action_input.read(cx).value().to_string();
                let filtered = filter_actions(&all, &q);
                let sel = selected.min(filtered.len().saturating_sub(1));
                let view_run = cx.entity();
                let on_run: crate::ui::command_palette::ActionCallback =
                    std::rc::Rc::new(move |cmd: AppCommand, w: &mut Window, cx: &mut App| {
                        view_run.update(cx, |this, cx| this.run_app_command(cmd, w, cx));
                    });
                render_action_panel(
                    &self.action_input,
                    &filtered,
                    sel,
                    &self.actions_scroll,
                    self.lang,
                    &p,
                    on_run,
                    cx,
                )
                .into_any_element()
            }
            Overlay::Settings => {
                let settings = self.store.meta.settings.clone();
                let folder = self.store.root().display().to_string();
                let trash_count = self.store.meta.trash.len();
                let view_set = cx.entity();
                let on_change: crate::ui::settings::SettingsCallback = std::rc::Rc::new(
                    move |change: SettingsChange, w: &mut Window, cx: &mut App| {
                        view_set.update(cx, |this, cx| this.on_settings_change(change, w, cx));
                    },
                );
                render_settings(
                    &settings,
                    &self.hotkey_toggle_input,
                    &self.hotkey_create_input,
                    &self.hotkey_search_input,
                    &self.hotkey_capture_input,
                    is_accessibility_trusted(),
                    self.active_status_message(),
                    &folder,
                    trash_count,
                    self.available_update.as_ref().map(|u| u.version.as_str()),
                    self.checking_updates,
                    &self.settings_scroll,
                    self.lang,
                    &p,
                    on_change,
                    cx,
                )
                .into_any_element()
            }
        };

        let overlay_open = !matches!(self.overlay, Overlay::None);
        let mut root = div()
            .id("notes-window-root")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(p.window_bg)
            .border_1()
            .border_color(p.border)
            .text_color(p.text)
            .font_family(if cfg!(target_os = "macos") {
                ".SystemUIFont"
            } else {
                "Segoe UI"
            })
            .track_focus(&self.root_focus)
            .when(overlay_open, |el| el.key_context("NoteOverlay"))
            .on_action(cx.listener(|this, _: &NewNote, w, cx| this.create_new_note(w, cx)))
            .on_action(cx.listener(|this, _: &HideWindow, w, cx| this.hide_window(w, cx)))
            .on_action(cx.listener(|this, _: &BrowseNotes, w, cx| this.open_browse(false, w, cx)))
            .on_action(cx.listener(|this, _: &OpenActionPanel, w, cx| this.open_actions(w, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, w, cx| this.open_settings(w, cx)))
            .on_action(cx.listener(|this, _: &GoBack, w, cx| this.go_back(w, cx)))
            .on_action(cx.listener(|this, _: &GoForward, w, cx| this.go_forward(w, cx)))
            .on_action(cx.listener(|this, _: &TogglePin, _, cx| this.toggle_pin_current(cx)))
            .on_action(cx.listener(|this, _: &EditLink, _, cx| this.request_link(cx)))
            .on_action(
                cx.listener(|this, _: &ToggleTaskAtCaret, w, cx| this.toggle_task_at_caret(w, cx)),
            )
            .on_action(cx.listener(|this, _: &FormatUnderline, w, cx| {
                this.run_editor_command(EditorCommand::ToggleMark(MarkKind::Underline), w, cx)
            }))
            .on_action(cx.listener(|this, _: &FormatStrike, w, cx| {
                this.run_editor_command(EditorCommand::ToggleMark(MarkKind::Strikethrough), w, cx)
            }))
            .on_action(cx.listener(|this, _: &FormatHighlight, w, cx| {
                this.run_app_command(AppCommand::Highlight, w, cx)
            }))
            .on_action(cx.listener(|this, _: &Heading1, w, cx| {
                this.run_editor_command(
                    EditorCommand::SetBlockKind(BlockKind::Heading { level: 1 }),
                    w,
                    cx,
                )
            }))
            .on_action(cx.listener(|this, _: &Heading2, w, cx| {
                this.run_editor_command(
                    EditorCommand::SetBlockKind(BlockKind::Heading { level: 2 }),
                    w,
                    cx,
                )
            }))
            .on_action(cx.listener(|this, _: &Heading3, w, cx| {
                this.run_editor_command(
                    EditorCommand::SetBlockKind(BlockKind::Heading { level: 3 }),
                    w,
                    cx,
                )
            }))
            .on_action(cx.listener(|this, _: &NormalParagraph, w, cx| {
                this.run_editor_command(EditorCommand::SetBlockKind(BlockKind::Paragraph), w, cx)
            }))
            .on_action(cx.listener(|this, _: &BulletList, w, cx| {
                this.run_editor_command(EditorCommand::ToggleList { ordered: false }, w, cx)
            }))
            .on_action(cx.listener(|this, _: &OrderedList, w, cx| {
                this.run_editor_command(EditorCommand::ToggleList { ordered: true }, w, cx)
            }))
            .on_action(cx.listener(|this, _: &TaskList, w, cx| {
                this.run_editor_command(EditorCommand::ToggleTask, w, cx)
            }))
            .on_action(cx.listener(|this, _: &Blockquote, w, cx| {
                this.run_editor_command(EditorCommand::ToggleBlockquote, w, cx)
            }))
            .on_action(cx.listener(|this, _: &CodeBlock, w, cx| {
                this.run_editor_command(EditorCommand::SetCodeBlock { lang: None }, w, cx)
            }))
            .on_action(cx.listener(|this, _: &HorizontalRule, w, cx| {
                this.run_editor_command(
                    EditorCommand::InsertBlock(BlockKind::HorizontalRule),
                    w,
                    cx,
                )
            }))
            .on_action(cx.listener(|this, _: &InsertTable, w, cx| {
                this.run_editor_command(EditorCommand::InsertTable { rows: 3, cols: 3 }, w, cx)
            }))
            .on_action(cx.listener(|this, _: &AddImage, w, cx| {
                this.run_app_command(AppCommand::AddImage, w, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveItemUp, w, cx| {
                this.run_editor_command(EditorCommand::MoveBlocks { down: false }, w, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveItemDown, w, cx| {
                this.run_editor_command(EditorCommand::MoveBlocks { down: true }, w, cx)
            }))
            .on_action(cx.listener(|this, _: &CopyNoteMarkdown, w, cx| {
                this.run_app_command(AppCommand::CopyMarkdown, w, cx)
            }))
            .on_action(cx.listener(|this, _: &DeleteNote, w, cx| {
                this.run_app_command(AppCommand::DeleteNote, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleFormatBar, _, cx| this.toggle_format_bar(cx)))
            .on_action(
                cx.listener(|this, _: &ToggleAlwaysOnTop, w, cx| this.toggle_always_on_top(w, cx)),
            )
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.change_zoom(10, false, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.change_zoom(-10, false, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| this.change_zoom(0, true, cx)))
            .on_action(
                cx.listener(|this, _: &SelectNext, _, cx| this.move_overlay_selection(1, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectPrev, _, cx| this.move_overlay_selection(-1, cx)),
            )
            .on_action(cx.listener(|this, _: &ConfirmSelection, w, cx| this.confirm_overlay(w, cx)))
            .on_action(cx.listener(|this, _: &EscapePressed, w, cx| {
                if !matches!(this.overlay, Overlay::None) {
                    this.close_overlay(w, cx);
                } else if this.store.meta.settings.escape_loses_focus {
                    w.focus(&this.root_focus, cx);
                    cx.notify();
                } else {
                    this.hide_window(w, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| this.quit(cx)))
            .child(content);

        if let Some(popup) = &self.inline_popup {
            let view_slash = cx.entity();
            let view_emoji = cx.entity();
            let token_len = popup.token_len;
            root = root.child(render_inline_popup(
                popup,
                self.lang,
                &p,
                move |id, w, cx| {
                    view_slash.update(cx, |this, cx| {
                        this.inline_popup = None;
                        this.execute_slash(id, token_len, w, cx);
                    });
                },
                move |glyph, w, cx| {
                    view_emoji.update(cx, |this, cx| this.insert_emoji(glyph, token_len, w, cx));
                },
            ));
        }

        if let Some(path) = self.quick_look.clone() {
            root = root.child(self.render_quick_look(&path, &p, cx));
        }

        root
    }
}

pub fn extract_image_urls(markdown_src: &str) -> Vec<String> {
    let mut urls = Vec::new();
    if let Ok(root) = markdown::to_mdast(markdown_src, &ParseOptions::gfm()) {
        collect_image_urls(&root, &mut urls);
    }
    urls
}

fn collect_image_urls(node: &Node, out: &mut Vec<String>) {
    if let Node::Image(img) = node {
        out.push(img.url.clone());
    }
    if let Some(children) = node.children() {
        for c in children {
            collect_image_urls(c, out);
        }
    }
}

fn sanitize_filename(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "note".into()
    } else {
        trimmed.chars().take(60).collect()
    }
}
