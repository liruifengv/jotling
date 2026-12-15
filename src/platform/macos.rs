use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::Window;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSColor,
    NSEventModifierFlags, NSFloatingWindowLevel, NSImage, NSMenu, NSMenuItem, NSNormalWindowLevel,
    NSPasteboard, NSRunningApplication, NSStatusBar, NSStatusItem, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, CFRunLoopMode, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType,
};
use objc2_foundation::{NSDictionary, NSNumber, NSSize, NSString};
use raw_window_handle::RawWindowHandle;

use super::{
    CaptureError, CaptureFeedback, DoubleShiftDetector, FocusHandback, HotkeyTrigger, MenuCommand,
    capture_selection_with, update_menu_label,
};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
}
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

    pub fn set_capture_feedback(&self, _lang: Language, feedback: Option<CaptureFeedback>) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(button) = self.status_item.button(mtm) else {
            return;
        };
        let symbol = match feedback {
            None => "note.text",
            Some(CaptureFeedback::Success) => "checkmark.circle.fill",
            Some(CaptureFeedback::NoSelection | CaptureFeedback::PermissionDenied) => {
                "exclamationmark.triangle"
            }
        };
        if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&NSString::from_str("Jotling")),
        ) {
            icon.setTemplate(true);
            button.setImage(Some(&icon));
        }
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

pub fn is_accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn prompt_accessibility_permission() {
    let key = NSString::from_str("AXTrustedCheckOptionPrompt");
    let value = NSNumber::new_bool(true);
    let options = NSDictionary::from_slices(&[&*key], &[&*value]);
    let ptr = Retained::as_ptr(&options).cast::<c_void>();
    unsafe {
        AXIsProcessTrustedWithOptions(ptr);
    }
}

pub fn open_accessibility_settings() {
    let _ =
        open::that("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
}

pub fn capture_selected_text() -> Result<String, CaptureError> {
    if !is_accessibility_trusted() {
        return Err(CaptureError::PermissionDenied);
    }
    let mut clipboard = arboard::Clipboard::new().map_err(|_| CaptureError::Unavailable)?;
    let held_modifiers = CGEventFlags::MaskAlternate
        | CGEventFlags::MaskShift
        | CGEventFlags::MaskControl
        | CGEventFlags::MaskCommand;
    for _ in 0..40 {
        let flags = CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState);
        if !flags.intersects(held_modifiers) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    capture_selection_with(
        &mut clipboard,
        || NSPasteboard::generalPasteboard().changeCount() as u64,
        || {
            for key_down in [true, false] {
                if let Some(event) = CGEvent::new_keyboard_event(None, 0x08, key_down) {
                    CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
                    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
                }
            }
        },
        || std::thread::sleep(Duration::from_millis(10)),
    )
}

struct TapContext {
    detector: DoubleShiftDetector,
    left_down: bool,
    epoch: Instant,
    tx: Sender<HotkeyTrigger>,
}

struct ActiveTap(NonNull<c_void>);
unsafe impl Send for ActiveTap {}
unsafe impl Sync for ActiveTap {}

static ACTIVE_TAP: OnceLock<ActiveTap> = OnceLock::new();

unsafe extern "C-unwind" fn double_shift_tap_callback(
    _proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: NonNull<CGEvent>,
    user_info: *mut c_void,
) -> *mut CGEvent {
    let ctx = unsafe { &mut *user_info.cast::<TapContext>() };
    if event_type == CGEventType::TapDisabledByTimeout
        || event_type == CGEventType::TapDisabledByUserInput
    {
        if let Some(active) = ACTIVE_TAP.get() {
            let tap = unsafe { active.0.cast::<CFMachPort>().as_ref() };
            CGEvent::tap_enable(tap, true);
        }
        return event.as_ptr();
    }
    let event_ref = unsafe { event.as_ref() };
    if event_type == CGEventType::FlagsChanged {
        let keycode =
            CGEvent::integer_value_field(Some(event_ref), CGEventField::KeyboardEventKeycode);
        if keycode != 0x38 {
            ctx.detector.reset();
            return event.as_ptr();
        }
        let shift_down = CGEvent::flags(Some(event_ref)).contains(CGEventFlags::MaskShift);
        if shift_down != ctx.left_down {
            ctx.left_down = shift_down;
            if ctx.detector.on_left_shift(shift_down, ctx.epoch.elapsed()) {
                let _ = ctx.tx.send(HotkeyTrigger::Capture);
            }
        }
    } else {
        ctx.detector.reset();
    }
    event.as_ptr()
}

#[derive(Default)]
pub struct DoubleShiftListener {
    running: Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)>,
}

impl DoubleShiftListener {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_enabled(
        &mut self,
        enabled: bool,
        tx: Sender<HotkeyTrigger>,
    ) -> Result<(), CaptureError> {
        self.stop();
        if !enabled {
            return Ok(());
        }
        if !is_accessibility_trusted() {
            return Err(CaptureError::PermissionDenied);
        }
        let running = Arc::new(AtomicBool::new(true));
        let thread_flag = Arc::clone(&running);
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let handle = std::thread::Builder::new()
            .name("jotling-double-shift".into())
            .spawn(move || {
                let mask = (1u64 << CGEventType::FlagsChanged.0)
                    | (1u64 << CGEventType::KeyDown.0)
                    | (1u64 << CGEventType::LeftMouseDown.0)
                    | (1u64 << CGEventType::RightMouseDown.0)
                    | (1u64 << CGEventType::OtherMouseDown.0);
                let mut ctx = Box::new(TapContext {
                    detector: DoubleShiftDetector::new(),
                    left_down: false,
                    epoch: Instant::now(),
                    tx,
                });
                let user_info = (&mut *ctx as *mut TapContext).cast::<c_void>();
                let Some(tap) = (unsafe {
                    CGEvent::tap_create(
                        CGEventTapLocation::HIDEventTap,
                        CGEventTapPlacement::HeadInsertEventTap,
                        CGEventTapOptions::ListenOnly,
                        mask,
                        Some(double_shift_tap_callback),
                        user_info,
                    )
                }) else {
                    let _ = ready_tx.send(Err(CaptureError::Unavailable));
                    return;
                };
                let _ = ACTIVE_TAP.set(ActiveTap(CFRetained::as_ptr(&tap).cast::<c_void>()));
                let Some(source) = CFMachPort::new_run_loop_source(None, Some(&tap), 0) else {
                    let _ = ready_tx.send(Err(CaptureError::Unavailable));
                    return;
                };
                let Some(run_loop) = CFRunLoop::current() else {
                    let _ = ready_tx.send(Err(CaptureError::Unavailable));
                    return;
                };
                let mode: Option<&'static CFRunLoopMode> = unsafe { kCFRunLoopDefaultMode };
                CGEvent::tap_enable(&tap, true);
                run_loop.add_source(Some(&source), mode);
                let _ = ready_tx.send(Ok(()));
                while thread_flag.load(Ordering::SeqCst) {
                    CFRunLoop::run_in_mode(mode, 0.05, true);
                }
                tap.invalidate();
            })
            .map_err(|_| CaptureError::Unavailable)?;
        match ready_rx.recv() {
            Ok(Ok(())) => {
                self.running = Some((running, handle));
                Ok(())
            }
            Ok(Err(err)) => {
                running.store(false, Ordering::SeqCst);
                let _ = handle.join();
                Err(err)
            }
            Err(_) => Err(CaptureError::Unavailable),
        }
    }

    fn stop(&mut self) {
        if let Some((flag, handle)) = self.running.take() {
            flag.store(false, Ordering::SeqCst);
            std::thread::spawn(move || {
                let _ = handle.join();
            });
        }
    }
}

impl Drop for DoubleShiftListener {
    fn drop(&mut self) {
        self.stop();
    }
}
