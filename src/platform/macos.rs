use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use gpui_kit::Window;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSColor,
    NSEventModifierFlags, NSFloatingWindowLevel, NSImage, NSMenu, NSMenuItem, NSNormalWindowLevel,
    NSRunningApplication, NSStatusBar, NSStatusItem, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWorkspace,
};
use objc2_foundation::{NSSize, NSString};
use raw_window_handle::RawWindowHandle;

use super::{FocusHandback, MenuCommand, update_menu_label};
use crate::i18n::{Language, tr};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "JotlingMenuTarget"]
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
    update_version: std::cell::RefCell<Option<String>>,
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
                    Some(&NSString::from_str("Jotling")),
                ) {
                    icon.setTemplate(true);
                    button.setImage(Some(&icon));
                } else {
                    button.setTitle(&NSString::from_str("Notes"));
                }
            }
            item
        };

        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Jotling"));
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
        add_item(MenuCommand::CheckUpdates, "", NSEventModifierFlags::empty());
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        add_item(MenuCommand::Quit, "q", NSEventModifierFlags::Command);

        status_item.setMenu(Some(&menu));

        let controller = Self {
            status_item,
            _target: target,
            always_item,
            format_item,
            items,
            update_version: std::cell::RefCell::new(None),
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
                "Jotling — Floating Markdown notes",
            ))));
        }
        for (cmd, item) in &self.items {
            let title = if *cmd == MenuCommand::CheckUpdates {
                update_menu_label(lang, self.update_version.borrow().as_deref())
            } else {
                cmd.label(lang).to_string()
            };
            item.setTitle(&NSString::from_str(&title));
        }
    }

    pub fn set_available_update(&self, lang: Language, version: Option<String>) {
        *self.update_version.borrow_mut() = version;
        self.set_language(lang);
    }

    pub fn set_visible(&self, visible: bool) {
        self.status_item.setVisible(visible);
    }

    pub fn sync_state(&self, always_on_top: bool, format_bar: bool) {
        self.always_item.setState(isize::from(always_on_top));
        self.format_item.setState(isize::from(format_bar));
    }

    pub fn drain(&self) -> Vec<MenuCommand> {
        let mut out = Vec::new();
        while let Ok(cmd) = self.receiver.try_recv() {
            out.push(cmd);
        }
        out
    }
}

fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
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
            Retained::retain(win)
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

fn apply_window_level(ns_win: &NSWindow, always_on_top: bool) {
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

static FOCUS_HANDBACK: Mutex<FocusHandback<Retained<NSRunningApplication>>> =
    Mutex::new(FocusHandback::new());

pub fn set_window_shown(window: &Window, shown: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(ns_win) = ns_window(window) else {
        return;
    };
    if shown {
        let app = NSApplication::sharedApplication(mtm);
        let already_active = app.isActive();
        let frontmost = if already_active {
            None
        } else {
            NSWorkspace::sharedWorkspace().frontmostApplication()
        };
        FOCUS_HANDBACK
            .lock()
            .unwrap()
            .on_show(already_active, frontmost);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        ns_win.makeKeyAndOrderFront(None);
        ns_win.orderFrontRegardless();
    } else {
        ns_win.orderOut(None);
        if let Some(prev) = FOCUS_HANDBACK.lock().unwrap().on_hide()
            && !prev.isTerminated()
        {
            prev.activateWithOptions(NSApplicationActivationOptions(0));
        }
    }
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

pub fn register_url_scheme() -> std::io::Result<()> {
    Ok(())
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
