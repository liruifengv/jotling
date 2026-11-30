use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result, bail};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::Window;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSApplicationActivationPolicy,
    NSColor, NSEventModifierFlags, NSFloatingWindowLevel, NSImage, NSMenu, NSMenuItem,
    NSModalResponseOK, NSNormalWindowLevel, NSOpenPanel, NSSavePanel, NSStatusBar, NSStatusItem,
    NSView, NSWindow, NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_foundation::{NSArray, NSSize, NSString};
use raw_window_handle::RawWindowHandle;

use crate::i18n::{Language, tr};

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
}

impl MenuCommand {
    fn from_tag(tag: isize) -> Option<Self> {
        match tag {
            1 => Some(Self::ToggleWindow),
            2 => Some(Self::NewNote),
            3 => Some(Self::SearchNotes),
            4 => Some(Self::ToggleAlwaysOnTop),
            5 => Some(Self::ToggleFormatBar),
            6 => Some(Self::OpenSettings),
            7 => Some(Self::OpenFolder),
            8 => Some(Self::Quit),
            _ => None,
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NoteRsMenuTarget"]
    struct StatusMenuTarget;

    impl StatusMenuTarget {
        #[unsafe(method(onMenuItem:))]
        fn on_menu_item(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            if let Some(cmd) = MenuCommand::from_tag(tag)
                && let Some(tx) = menu_sender()
            {
                let _ = tx.send(cmd);
            }
        }
    }
);

impl StatusMenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![mtm.alloc::<Self>(), init] }
    }
}

thread_local! {
    static MENU_TX: std::cell::RefCell<Option<Sender<MenuCommand>>> = const { std::cell::RefCell::new(None) };
}

fn menu_sender() -> Option<Sender<MenuCommand>> {
    MENU_TX.with(|tx| tx.borrow().clone())
}

pub struct MenuBarController {
    status_item: Retained<NSStatusItem>,
    _target: Retained<StatusMenuTarget>,
    always_item: Retained<NSMenuItem>,
    format_item: Retained<NSMenuItem>,
    items: Vec<(MenuCommand, Retained<NSMenuItem>)>,
    receiver: Receiver<MenuCommand>,
}

impl MenuBarController {
    pub fn install(lang: Language) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let (tx, rx) = channel();
        MENU_TX.with(|slot| *slot.borrow_mut() = Some(tx));
        let target = StatusMenuTarget::new(mtm);

        let status_item = {
            let bar = NSStatusBar::systemStatusBar();
            let item = bar.statusItemWithLength(-1.0);
            if let Some(button) = item.button(mtm) {
                if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &NSString::from_str("note.text"),
                    Some(&NSString::from_str("note-rs")),
                ) {
                    icon.setTemplate(true);
                    button.setImage(Some(&icon));
                } else {
                    button.setTitle(&NSString::from_str("Notes"));
                }
            }
            item
        };

        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("note-rs"));
        let target_obj: &AnyObject = &target;

        let mut items = Vec::new();
        let mut add_item = |cmd: MenuCommand, key: &str, mods: NSEventModifierFlags| {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(""),
                    Some(sel!(onMenuItem:)),
                    &NSString::from_str(key),
                )
            };
            item.setKeyEquivalentModifierMask(mods);
            unsafe {
                item.setTag(cmd as isize);
                item.setTarget(Some(target_obj));
            }
            menu.addItem(&item);
            items.push((cmd, item.clone()));
            item
        };

        add_item(MenuCommand::ToggleWindow, " ", NSEventModifierFlags::Option);
        add_item(
            MenuCommand::NewNote,
            "n",
            NSEventModifierFlags::Option | NSEventModifierFlags::Shift,
        );
        add_item(MenuCommand::SearchNotes, "p", NSEventModifierFlags::Option);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let always_item = add_item(
            MenuCommand::ToggleAlwaysOnTop,
            "",
            NSEventModifierFlags::empty(),
        );
        let format_item = add_item(
            MenuCommand::ToggleFormatBar,
            "",
            NSEventModifierFlags::empty(),
        );
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        add_item(
            MenuCommand::OpenSettings,
            ",",
            NSEventModifierFlags::Command,
        );
        add_item(MenuCommand::OpenFolder, "", NSEventModifierFlags::empty());
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        add_item(MenuCommand::Quit, "q", NSEventModifierFlags::Command);

        status_item.setMenu(Some(&menu));

        let controller = Self {
            status_item,
            _target: target,
            always_item,
            format_item,
            items,
            receiver: rx,
        };
        controller.set_language(lang);
        Some(controller)
    }

    pub fn set_language(&self, lang: Language) {
        if let Some(mtm) = MainThreadMarker::new()
            && let Some(button) = self.status_item.button(mtm)
        {
            button.setToolTip(Some(&NSString::from_str(tr(
                lang,
                "note-rs — Floating Markdown notes",
            ))));
        }
        for (cmd, item) in &self.items {
            let title = match cmd {
                MenuCommand::ToggleWindow => tr(lang, "Toggle Notes"),
                MenuCommand::NewNote => tr(lang, "Create New Note"),
                MenuCommand::SearchNotes => tr(lang, "Search Notes"),
                MenuCommand::ToggleAlwaysOnTop => tr(lang, "Always on Top"),
                MenuCommand::ToggleFormatBar => tr(lang, "Show Format Bar"),
                MenuCommand::OpenSettings => tr(lang, "Open Settings…"),
                MenuCommand::OpenFolder => tr(lang, "Open Notes Folder in Finder"),
                MenuCommand::Quit => tr(lang, "Quit note-rs"),
            };
            item.setTitle(&NSString::from_str(title));
        }
    }

    pub fn set_visible(&self, visible: bool) {
        self.status_item.setVisible(visible);
    }

    pub fn sync_state(&self, always_on_top: bool, format_bar: bool) {
        self.always_item.setState(if always_on_top { 1 } else { 0 });
        self.format_item.setState(if format_bar { 1 } else { 0 });
    }

    pub fn drain(&self) -> Vec<MenuCommand> {
        let mut out = Vec::new();
        while let Ok(cmd) = self.receiver.try_recv() {
            out.push(cmd);
        }
        out
    }
}

pub fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    MainThreadMarker::new()?;
    let handle = raw_window_handle::HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    unsafe {
        let view = &*appkit.ns_view.as_ptr().cast::<NSView>();
        let win: *mut NSWindow = msg_send![view, window];
        if win.is_null() {
            None
        } else {
            objc2::rc::Retained::retain(win)
        }
    }
}

pub fn configure_notes_window(window: &Window, always_on_top: bool) {
    let Some(ns_win) = ns_window(window) else {
        return;
    };
    ns_win.setOpaque(false);
    ns_win.setBackgroundColor(Some(&NSColor::clearColor()));
    ns_win.setHasShadow(true);
    unsafe {
        ns_win.setContentMinSize(NSSize::new(380.0, 280.0));
        for button_kind in 0..=2isize {
            let btn: *mut AnyObject = msg_send![&*ns_win, standardWindowButton: button_kind];
            if !btn.is_null() {
                let _: () = msg_send![btn, setHidden: true];
            }
        }
    }
    apply_window_level(&ns_win, always_on_top);
}

pub fn apply_window_level(ns_win: &NSWindow, always_on_top: bool) {
    ns_win.setLevel(if always_on_top {
        NSFloatingWindowLevel
    } else {
        NSNormalWindowLevel
    });
    let behavior = if always_on_top {
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
    } else {
        NSWindowCollectionBehavior::empty()
    };
    ns_win.setCollectionBehavior(behavior);
}

pub fn set_always_on_top(window: &Window, always_on_top: bool) {
    if let Some(ns_win) = ns_window(window) {
        apply_window_level(&ns_win, always_on_top);
    }
}

pub fn set_window_shown(window: &Window, shown: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(ns_win) = ns_window(window) else {
        return;
    };
    if shown {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        ns_win.makeKeyAndOrderFront(None);
        ns_win.orderFrontRegardless();
    } else {
        ns_win.orderOut(None);
    }
}

pub fn is_window_shown(window: &Window) -> bool {
    ns_window(window).is_some_and(|w| w.isVisible())
}

pub fn is_window_active(window: &Window) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(ns_win) = ns_window(window) else {
        return false;
    };
    NSApplication::sharedApplication(mtm).isActive() && ns_win.isKeyWindow()
}

pub fn set_accessory_mode(accessory: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if accessory {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    let _ = app.setActivationPolicy(policy);
}

pub fn confirm_destructive(lang: Language, title: &str, message: &str, action_label: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    alert.addButtonWithTitle(&NSString::from_str(action_label));
    alert.addButtonWithTitle(&NSString::from_str(tr(lang, "Cancel")));
    alert.runModal() == NSAlertFirstButtonReturn
}

#[allow(deprecated)]
pub fn pick_images(lang: Language) -> Vec<PathBuf> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setAllowsMultipleSelection(true);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setTitle(Some(&NSString::from_str(tr(lang, "Select Images"))));
    let types: Vec<Retained<NSString>> = crate::store::IMAGE_EXTENSIONS
        .iter()
        .map(|e| NSString::from_str(e))
        .collect();
    let type_refs: Vec<&NSString> = types.iter().map(|s| &**s).collect();
    let array = NSArray::from_slice(&type_refs);
    panel.setAllowedFileTypes(Some(&array));
    if panel.runModal() != NSModalResponseOK {
        return Vec::new();
    }
    panel
        .URLs()
        .iter()
        .filter_map(|url| url.filePathURL().and_then(|u| u.path()))
        .map(|p| PathBuf::from(p.to_string()))
        .collect()
}

pub fn pick_directory(lang: Language) -> Option<PathBuf> {
    let mtm = MainThreadMarker::new()?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setAllowsMultipleSelection(false);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setCanCreateDirectories(true);
    panel.setTitle(Some(&NSString::from_str(tr(lang, "Choose Notes Folder"))));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel
        .URLs()
        .firstObject()
        .and_then(|url| url.path().map(|p| PathBuf::from(p.to_string())))
}

#[allow(deprecated)]
pub fn save_file(default_name: &str, extensions: &[&str]) -> Option<PathBuf> {
    let mtm = MainThreadMarker::new()?;
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(default_name));
    let types: Vec<Retained<NSString>> = extensions.iter().map(|e| NSString::from_str(e)).collect();
    let type_refs: Vec<&NSString> = types.iter().map(|s| &**s).collect();
    let array = NSArray::from_slice(&type_refs);
    panel.setAllowedFileTypes(Some(&array));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel
        .URL()
        .and_then(|url| url.path())
        .map(|p| PathBuf::from(p.to_string()))
}

pub fn reveal_in_finder(path: &Path) {
    let ns_path = NSString::from_str(&path.to_string_lossy());
    let workspace = NSWorkspace::sharedWorkspace();
    workspace.selectFile_inFileViewerRootedAtPath(Some(&ns_path), &NSString::from_str(""));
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyTrigger {
    Toggle,
    Create,
    Search,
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

    pub fn rebind(&mut self, toggle: &str, create: &str, search: &str) -> Vec<String> {
        let mut warnings = Vec::new();
        if let Some(err) = &self.init_error {
            warnings.push(format!("Global hotkeys unavailable: {err}"));
            return warnings;
        }
        let Some(manager) = &self.manager else {
            return warnings;
        };
        for hk in self.registered.drain(..) {
            let _ = manager.unregister(hk);
        }
        let mut triggers = self.triggers.lock().unwrap();
        triggers.clear();
        let specs = [
            (HotkeyTrigger::Toggle, toggle),
            (HotkeyTrigger::Create, create),
            (HotkeyTrigger::Search, search),
        ];
        for (trigger, spec) in specs {
            match parse_hotkey(spec) {
                Ok(hk) => {
                    if triggers.contains_key(&hk.id()) {
                        warnings.push(format!("Duplicate hotkey {spec}"));
                        continue;
                    }
                    match manager.register(hk) {
                        Ok(()) => {
                            triggers.insert(hk.id(), trigger);
                            self.registered.push(hk);
                        }
                        Err(e) => warnings.push(format!("Failed to register {spec}: {e}")),
                    }
                }
                Err(e) => warnings.push(format!("Invalid hotkey {spec}: {e}")),
            }
        }
        warnings
    }

    pub fn spawn_listener(&self) -> Receiver<HotkeyTrigger> {
        let (tx, rx) = channel();
        let triggers = Arc::clone(&self.triggers);
        std::thread::Builder::new()
            .name("note-rs-hotkeys".into())
            .spawn(move || {
                let events = GlobalHotKeyEvent::receiver();
                while let Ok(event) = events.recv() {
                    if event.state != HotKeyState::Pressed {
                        continue;
                    }
                    let trigger = triggers.lock().unwrap().get(&event.id).copied();
                    if let Some(trigger) = trigger
                        && tx.send(trigger).is_err()
                    {
                        break;
                    }
                }
            })
            .ok();
        rx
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
            "cmd" | "command" | "super" | "meta" | "⌘" => mods |= Modifiers::META,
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
    spec.split('+')
        .filter_map(|raw| {
            let part = raw.trim().to_ascii_lowercase();
            match part.as_str() {
                "alt" | "option" | "opt" => Some("⌥".to_string()),
                "shift" => Some("⇧".to_string()),
                "cmd" | "command" | "super" | "meta" => Some("⌘".to_string()),
                "ctrl" | "control" => Some("⌃".to_string()),
                "space" => Some("Space".to_string()),
                "" => None,
                other => Some(other.to_uppercase()),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
