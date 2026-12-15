use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use futures::channel::oneshot;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::{
    App, Modifiers as GpuiModifiers, PathPromptOptions, PromptButton, PromptLevel, Window,
};

use crate::i18n::{Language, tr, trf};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::{
    DoubleShiftListener, MenuBarController, capture_selected_text, configure_notes_window,
    is_accessibility_trusted, is_window_active, open_accessibility_settings,
    prompt_accessibility_permission, register_url_scheme, set_accessory_mode, set_always_on_top,
    set_window_shown,
};
#[cfg(target_os = "windows")]
pub use windows::{
    DoubleShiftListener, TrayController as MenuBarController, capture_selected_text,
    configure_notes_window, is_accessibility_trusted, is_window_active,
    open_accessibility_settings, prompt_accessibility_permission, register_url_scheme,
    set_accessory_mode, set_always_on_top, set_window_shown, system_locale,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ShiftTapPhase {
    #[default]
    Idle,
    FirstPressed {
        down_at: Duration,
    },
    OneTap {
        up_at: Duration,
    },
    SecondPressed {
        down_at: Duration,
    },
}

#[derive(Debug, Default)]
pub struct DoubleShiftDetector {
    phase: ShiftTapPhase,
}

impl DoubleShiftDetector {
    const MAX_HOLD: Duration = Duration::from_millis(250);
    const MAX_GAP: Duration = Duration::from_millis(300);

    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.phase = ShiftTapPhase::Idle;
    }

    pub fn on_left_shift(&mut self, pressed: bool, now: Duration) -> bool {
        match (self.phase, pressed) {
            (ShiftTapPhase::Idle, true) => {
                self.phase = ShiftTapPhase::FirstPressed { down_at: now };
                false
            }
            (ShiftTapPhase::OneTap { up_at }, true) => {
                if now.saturating_sub(up_at) <= Self::MAX_GAP {
                    self.phase = ShiftTapPhase::SecondPressed { down_at: now };
                } else {
                    self.phase = ShiftTapPhase::FirstPressed { down_at: now };
                }
                false
            }
            (ShiftTapPhase::FirstPressed { down_at }, false) => {
                if now.saturating_sub(down_at) <= Self::MAX_HOLD {
                    self.phase = ShiftTapPhase::OneTap { up_at: now };
                } else {
                    self.phase = ShiftTapPhase::Idle;
                }
                false
            }
            (ShiftTapPhase::SecondPressed { down_at }, false) => {
                self.phase = ShiftTapPhase::Idle;
                now.saturating_sub(down_at) <= Self::MAX_HOLD
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    NoSelection,
    PermissionDenied,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureFeedback {
    Success,
    NoSelection,
    PermissionDenied,
}

impl CaptureFeedback {
    pub fn message(self, lang: Language) -> &'static str {
        match self {
            Self::Success => tr(lang, "Captured to Inbox"),
            Self::NoSelection => tr(lang, "No text selection detected"),
            Self::PermissionDenied => tr(lang, "Accessibility permission required"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardSnapshot {
    Text(String),
    Image {
        width: usize,
        height: usize,
        bytes: Vec<u8>,
    },
    Empty,
}

pub trait CaptureClipboard {
    fn snapshot(&mut self) -> ClipboardSnapshot;
    fn read_text(&mut self) -> Option<String>;
    fn restore(&mut self, snapshot: ClipboardSnapshot);
}

impl CaptureClipboard for arboard::Clipboard {
    fn snapshot(&mut self) -> ClipboardSnapshot {
        if let Ok(text) = self.get_text()
            && !text.is_empty()
        {
            return ClipboardSnapshot::Text(text);
        }
        if let Ok(img) = self.get_image()
            && img.width > 0
            && img.height > 0
        {
            return ClipboardSnapshot::Image {
                width: img.width,
                height: img.height,
                bytes: img.bytes.into_owned(),
            };
        }
        ClipboardSnapshot::Empty
    }

    fn read_text(&mut self) -> Option<String> {
        self.get_text().ok()
    }

    fn restore(&mut self, snapshot: ClipboardSnapshot) {
        match snapshot {
            ClipboardSnapshot::Text(text) => {
                let _ = self.set_text(text);
            }
            ClipboardSnapshot::Image {
                width,
                height,
                bytes,
            } => {
                let _ = self.set_image(arboard::ImageData {
                    width,
                    height,
                    bytes: std::borrow::Cow::Owned(bytes),
                });
            }
            ClipboardSnapshot::Empty => {}
        }
    }
}

pub fn capture_selection_with<C: CaptureClipboard>(
    clipboard: &mut C,
    sequence: impl Fn() -> u64,
    send_copy: impl FnOnce(),
    wait_step: impl Fn(),
) -> Result<String, CaptureError> {
    let before = sequence();
    let backup = clipboard.snapshot();
    send_copy();
    let mut changed = false;
    for _ in 0..20 {
        wait_step();
        if sequence() != before {
            changed = true;
            break;
        }
    }
    if !changed {
        return Err(CaptureError::NoSelection);
    }
    let captured = clipboard.read_text();
    clipboard.restore(backup);
    match captured {
        Some(text) if !text.trim().is_empty() => Ok(text),
        _ => Err(CaptureError::NoSelection),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
pub enum MenuCommand {
    ToggleWindow = 1,
    NewNote = 2,
    SearchNotes = 3,
    ToggleAlwaysOnTop = 4,
    ToggleFormatBar = 5,
    OpenSettings = 6,
    OpenFolder = 7,
    Quit = 8,
    CheckUpdates = 9,
}

impl MenuCommand {
    pub fn from_tag(tag: isize) -> Option<Self> {
        match tag {
            1 => Some(Self::ToggleWindow),
            2 => Some(Self::NewNote),
            3 => Some(Self::SearchNotes),
            4 => Some(Self::ToggleAlwaysOnTop),
            5 => Some(Self::ToggleFormatBar),
            6 => Some(Self::OpenSettings),
            7 => Some(Self::OpenFolder),
            8 => Some(Self::Quit),
            9 => Some(Self::CheckUpdates),
            _ => None,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::ToggleWindow => tr(lang, "Toggle Notes"),
            Self::NewNote => tr(lang, "Create New Note"),
            Self::SearchNotes => tr(lang, "Search Notes"),
            Self::ToggleAlwaysOnTop => tr(lang, "Always on Top"),
            Self::ToggleFormatBar => tr(lang, "Show Format Bar"),
            Self::OpenSettings => tr(lang, "Open Settings…"),
            Self::OpenFolder => {
                if cfg!(target_os = "macos") {
                    tr(lang, "Open Notes Folder in Finder")
                } else {
                    tr(lang, "Open Notes Folder")
                }
            }
            Self::Quit => tr(lang, "Quit Jotling"),
            Self::CheckUpdates => tr(lang, "Check for Updates…"),
        }
    }
}

pub fn update_menu_label(lang: Language, available: Option<&str>) -> String {
    match available {
        Some(version) => trf!(
            lang,
            format!("Download Jotling v{version}…"),
            format!("下载 Jotling v{version}…")
        ),
        None => tr(lang, "Check for Updates…").to_string(),
    }
}

pub fn is_primary_modifier(mods: GpuiModifiers) -> bool {
    if cfg!(target_os = "macos") {
        mods.platform
    } else {
        mods.control
    }
}

pub fn confirm_destructive(
    lang: Language,
    title: &str,
    message: &str,
    action_label: &str,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    let answers = [
        PromptButton::ok(action_label.to_string()),
        PromptButton::cancel(tr(lang, "Cancel").to_string()),
    ];
    window.prompt(PromptLevel::Warning, title, Some(message), &answers, cx)
}

pub fn pick_images(lang: Language, cx: &App) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
    cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some(tr(lang, "Select Images").into()),
    })
}

pub fn pick_directory(lang: Language, cx: &App) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
    cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(tr(lang, "Choose Notes Folder").into()),
    })
}

pub fn save_file(default_name: &str, cx: &App) -> oneshot::Receiver<Result<Option<PathBuf>>> {
    let base = dirs::document_dir().unwrap_or_else(|| PathBuf::from("."));
    cx.prompt_for_new_path(&base, Some(default_name))
}

pub fn reveal_in_finder(path: &Path, cx: &App) {
    cx.reveal_path(path);
}

pub fn open_in_default_app(path: &Path) {
    let _ = open::that(path);
}

pub fn copy_image_file_to_clipboard(path: &Path) -> Result<()> {
    let img = image::open(path).with_context(|| format!("decoding {}", path.display()))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut clipboard = arboard::Clipboard::new()?;
    clipboard.set_image(arboard::ImageData {
        width: w as usize,
        height: h as usize,
        bytes: std::borrow::Cow::Owned(rgba.into_raw()),
    })?;
    Ok(())
}

pub fn read_clipboard_image_png() -> Result<Option<Vec<u8>>> {
    let Ok(mut clipboard) = arboard::Clipboard::new() else {
        return Ok(None);
    };
    if let Ok(files) = clipboard.get().file_list() {
        let images: Vec<PathBuf> = files
            .into_iter()
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| {
                        crate::store::IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str())
                    })
                    .unwrap_or(false)
            })
            .collect();
        if let Some(first) = images.first() {
            let bytes = std::fs::read(first)?;
            return Ok(Some(bytes));
        }
    }
    let Ok(img) = clipboard.get().image() else {
        return Ok(None);
    };
    if img.width == 0 || img.height == 0 {
        return Ok(None);
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    let rgba: image::RgbaImage =
        image::ImageBuffer::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
            .context("invalid clipboard image buffer")?;
    rgba.write_to(&mut buf, image::ImageFormat::Png)?;
    Ok(Some(buf.into_inner()))
}

pub struct FocusHandback<T> {
    previous: Option<T>,
}

impl<T> FocusHandback<T> {
    pub const fn new() -> Self {
        Self { previous: None }
    }

    pub fn on_show(&mut self, window_already_active: bool, frontmost: Option<T>) {
        if !window_already_active && let Some(app) = frontmost {
            self.previous = Some(app);
        }
    }

    pub fn on_hide(&mut self) -> Option<T> {
        self.previous.take()
    }
}

impl<T> Default for FocusHandback<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyTrigger {
    Toggle,
    Create,
    Search,
    Capture,
}

#[derive(Clone, Copy, Debug)]
pub struct HotkeyBindings<'a> {
    pub toggle: &'a str,
    pub create: &'a str,
    pub search: &'a str,
    pub capture: &'a str,
}

pub fn validate_hotkey_bindings(bindings: &HotkeyBindings<'_>) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut seen = HashMap::new();
    for spec in [
        bindings.toggle,
        bindings.create,
        bindings.search,
        bindings.capture,
    ] {
        match parse_hotkey(spec) {
            Ok(hk) => {
                if seen.insert(hk.id(), spec).is_some() {
                    warnings.push(format!("Duplicate hotkey {spec}"));
                }
            }
            Err(e) => warnings.push(format!("Invalid hotkey {spec}: {e}")),
        }
    }
    warnings
}

#[derive(Default)]
pub struct GlobalHotkeys {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    triggers: Arc<Mutex<HashMap<u32, HotkeyTrigger>>>,
    init_error: Option<String>,
}

impl GlobalHotkeys {
    pub fn new() -> Self {
        let (manager, init_error) = match GlobalHotKeyManager::new() {
            Ok(manager) => (Some(manager), None),
            Err(err) => (None, Some(err.to_string())),
        };
        Self {
            manager,
            registered: Vec::new(),
            triggers: Arc::new(Mutex::new(HashMap::new())),
            init_error,
        }
    }

    pub fn rebind(&mut self, bindings: HotkeyBindings<'_>) -> Vec<String> {
        let mut warnings = validate_hotkey_bindings(&bindings);
        if !warnings.is_empty() {
            return warnings;
        }
        if let Some(err) = &self.init_error {
            warnings.push(format!("Global hotkeys unavailable: {err}"));
            return warnings;
        }
        let Some(manager) = &self.manager else {
            return warnings;
        };
        let specs = [
            (HotkeyTrigger::Toggle, bindings.toggle),
            (HotkeyTrigger::Create, bindings.create),
            (HotkeyTrigger::Search, bindings.search),
            (HotkeyTrigger::Capture, bindings.capture),
        ];
        for hk in self.registered.drain(..) {
            let _ = manager.unregister(hk);
        }
        let mut triggers = self.triggers.lock().unwrap();
        triggers.clear();
        for (trigger, spec) in specs {
            if let Ok(hk) = parse_hotkey(spec) {
                match manager.register(hk) {
                    Ok(()) => {
                        triggers.insert(hk.id(), trigger);
                        self.registered.push(hk);
                    }
                    Err(e) => warnings.push(format!("Failed to register {spec}: {e}")),
                }
            }
        }
        warnings
    }

    pub fn spawn_listener(&self) -> (Receiver<HotkeyTrigger>, Sender<HotkeyTrigger>) {
        let (tx, rx) = channel();
        let event_tx = tx.clone();
        let triggers = Arc::clone(&self.triggers);
        std::thread::Builder::new()
            .name("jotling-hotkeys".into())
            .spawn(move || {
                let events = GlobalHotKeyEvent::receiver();
                while let Ok(event) = events.recv() {
                    if event.state != HotKeyState::Pressed {
                        continue;
                    }
                    let trigger = triggers.lock().unwrap().get(&event.id).copied();
                    if let Some(trigger) = trigger
                        && event_tx.send(trigger).is_err()
                    {
                        break;
                    }
                }
            })
            .ok();
        (rx, tx)
    }
}

pub fn parse_hotkey(spec: &str) -> Result<HotKey> {
    let mut mods = Modifiers::empty();
    let mut key = None;
    for raw in spec.split('+') {
        let part = raw.trim().to_ascii_lowercase();
        match part.as_str() {
            "alt" | "option" | "opt" | "⌥" => mods |= Modifiers::ALT,
            "shift" | "⇧" => mods |= Modifiers::SHIFT,
            "cmd" | "command" | "super" | "meta" | "win" | "⌘" => mods |= Modifiers::META,
            "ctrl" | "control" | "⌃" => mods |= Modifiers::CONTROL,
            "space" => key = Some(Code::Space),
            "a" => key = Some(Code::KeyA),
            "b" => key = Some(Code::KeyB),
            "c" => key = Some(Code::KeyC),
            "d" => key = Some(Code::KeyD),
            "e" => key = Some(Code::KeyE),
            "f" => key = Some(Code::KeyF),
            "g" => key = Some(Code::KeyG),
            "h" => key = Some(Code::KeyH),
            "i" => key = Some(Code::KeyI),
            "j" => key = Some(Code::KeyJ),
            "k" => key = Some(Code::KeyK),
            "l" => key = Some(Code::KeyL),
            "m" => key = Some(Code::KeyM),
            "n" => key = Some(Code::KeyN),
            "o" => key = Some(Code::KeyO),
            "p" => key = Some(Code::KeyP),
            "q" => key = Some(Code::KeyQ),
            "r" => key = Some(Code::KeyR),
            "s" => key = Some(Code::KeyS),
            "t" => key = Some(Code::KeyT),
            "u" => key = Some(Code::KeyU),
            "v" => key = Some(Code::KeyV),
            "w" => key = Some(Code::KeyW),
            "x" => key = Some(Code::KeyX),
            "y" => key = Some(Code::KeyY),
            "z" => key = Some(Code::KeyZ),
            "0" => key = Some(Code::Digit0),
            "1" => key = Some(Code::Digit1),
            "2" => key = Some(Code::Digit2),
            "3" => key = Some(Code::Digit3),
            "4" => key = Some(Code::Digit4),
            "5" => key = Some(Code::Digit5),
            "6" => key = Some(Code::Digit6),
            "7" => key = Some(Code::Digit7),
            "8" => key = Some(Code::Digit8),
            "9" => key = Some(Code::Digit9),
            "" => {}
            _ => bail!("unknown key '{part}'"),
        }
    }
    let code = key.context("hotkey needs a non-modifier key")?;
    Ok(HotKey::new(Some(mods), code))
}

pub fn format_hotkey_display(spec: &str) -> String {
    let sep = if cfg!(target_os = "macos") { " " } else { "+" };
    spec.split('+')
        .filter_map(|raw| {
            let part = raw.trim().to_ascii_lowercase();
            match part.as_str() {
                "alt" | "option" | "opt" => Some(if cfg!(target_os = "macos") {
                    "⌥".to_string()
                } else {
                    "Alt".to_string()
                }),
                "shift" => Some(if cfg!(target_os = "macos") {
                    "⇧".to_string()
                } else {
                    "Shift".to_string()
                }),
                "cmd" | "command" | "super" | "meta" | "win" => {
                    Some(if cfg!(target_os = "macos") {
                        "⌘".to_string()
                    } else {
                        "Win".to_string()
                    })
                }
                "ctrl" | "control" => Some(if cfg!(target_os = "macos") {
                    "⌃".to_string()
                } else {
                    "Ctrl".to_string()
                }),
                "space" => Some("Space".to_string()),
                "" => None,
                other => Some(other.to_uppercase()),
            }
        })
        .collect::<Vec<_>>()
        .join(sep)
}
