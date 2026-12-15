use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::Window;
use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegSetValueExW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VK_CONTROL, VK_INSERT, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CallNextHookEx, CreateIconIndirect, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, HICON,
    HWND_MESSAGE, ICONINFO, IsWindow, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_CREATE, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_NCCREATE, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSW,
};

use super::{
    CaptureError, CaptureFeedback, DoubleShiftDetector, FocusHandback, HotkeyTrigger, MenuCommand,
    capture_selection_with, update_menu_label,
};
use crate::i18n::{Language, tr};

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_UPDATE_TIP: u32 = WM_APP + 2;
const WM_SET_VISIBLE: u32 = WM_APP + 3;
const WM_SHOW_BALLOON: u32 = WM_APP + 4;
const TRAY_UID: u32 = 1;
const HWND_TOPMOST: isize = -1;
const HWND_NOTOPMOST: isize = -2;

struct TrayShared {
    lang: Language,
    visible: bool,
    always_on_top: bool,
    format_bar: bool,
    update_version: Option<String>,
    balloon: Option<(String, bool)>,
    tx: Sender<MenuCommand>,
}

struct TrayContext {
    shared: Arc<Mutex<TrayShared>>,
    icon: HICON,
}

pub struct TrayController {
    shared: Arc<Mutex<TrayShared>>,
    hwnd: Arc<usize>,
    receiver: Receiver<MenuCommand>,
}

impl TrayController {
    pub fn install(lang: Language) -> Option<Self> {
        let (cmd_tx, cmd_rx) = channel();
        let shared = Arc::new(Mutex::new(TrayShared {
            lang,
            visible: true,
            always_on_top: true,
            format_bar: false,
            update_version: None,
            balloon: None,
            tx: cmd_tx,
        }));
        let (ready_tx, ready_rx) = channel();
        let thread_shared = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("jotling-tray".into())
            .spawn(move || run_tray_loop(thread_shared, ready_tx))
            .ok()?;
        let hwnd = ready_rx.recv().ok()??;
        Some(Self {
            shared,
            hwnd: Arc::new(hwnd),
            receiver: cmd_rx,
        })
    }

    pub fn set_language(&self, lang: Language) {
        self.shared.lock().unwrap().lang = lang;
        post_tray(*self.hwnd, WM_UPDATE_TIP);
    }

    pub fn set_available_update(&self, _lang: Language, version: Option<String>) {
        self.shared.lock().unwrap().update_version = version;
    }

    pub fn set_visible(&self, visible: bool) {
        self.shared.lock().unwrap().visible = visible;
        post_tray(*self.hwnd, WM_SET_VISIBLE);
    }

    pub fn sync_state(&self, always_on_top: bool, format_bar: bool) {
        let mut shared = self.shared.lock().unwrap();
        shared.always_on_top = always_on_top;
        shared.format_bar = format_bar;
    }

    pub fn set_capture_feedback(&self, lang: Language, feedback: Option<CaptureFeedback>) {
        if let Some(fb) = feedback {
            let warning = fb != CaptureFeedback::Success;
            self.shared.lock().unwrap().balloon = Some((fb.message(lang).to_string(), warning));
            post_tray(*self.hwnd, WM_SHOW_BALLOON);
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

impl Drop for TrayController {
    fn drop(&mut self) {
        post_tray(*self.hwnd, WM_CLOSE);
    }
}

fn post_tray(hwnd: usize, msg: u32) {
    unsafe {
        PostMessageW(hwnd as HWND, msg, 0, 0);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn write_reg_str(subkey: &str, value_name: Option<&str>, data: &str) -> std::io::Result<()> {
    let subkey_w = wide(subkey);
    let value_w = value_name.map(wide);
    let value_ptr = value_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());
    let data_w = wide(data);
    let mut key: HKEY = ptr::null_mut();
    unsafe {
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        );
        if status != 0 {
            return Err(std::io::Error::from_raw_os_error(status as i32));
        }
        let set_status = RegSetValueExW(
            key,
            value_ptr,
            0,
            REG_SZ,
            data_w.as_ptr().cast(),
            (data_w.len() * 2) as u32,
        );
        RegCloseKey(key);
        if set_status != 0 {
            return Err(std::io::Error::from_raw_os_error(set_status as i32));
        }
    }
    Ok(())
}

pub fn register_url_scheme() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy();
    write_reg_str(r"Software\Classes\jotling", None, "URL:Jotling Protocol")?;
    write_reg_str(r"Software\Classes\jotling", Some("URL Protocol"), "")?;
    write_reg_str(
        r"Software\Classes\jotling\DefaultIcon",
        None,
        &format!("\"{exe_str}\",0"),
    )?;
    write_reg_str(
        r"Software\Classes\jotling\shell\open\command",
        None,
        &format!("\"{exe_str}\" --url \"%1\""),
    )
}

fn run_tray_loop(shared: Arc<Mutex<TrayShared>>, ready: Sender<Option<usize>>) {
    unsafe {
        let hinstance = GetModuleHandleW(ptr::null());
        let class_name = wide("JotlingTrayWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != 1410 {
            let _ = ready.send(None);
            return;
        }

        let context = Box::new(TrayContext {
            shared,
            icon: create_note_icon(),
        });
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            hinstance,
            Box::into_raw(context) as *const c_void,
        );
        if hwnd.is_null() {
            let _ = ready.send(None);
            return;
        }
        let _ = ready.send(Some(hwnd as usize));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCCREATE => {
                let cs = &*(lparam as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            WM_CREATE => {
                let ctx = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext);
                add_or_update_tray(hwnd, ctx, true);
                return 0;
            }
            WM_UPDATE_TIP => {
                let ctx = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext);
                let visible = ctx.shared.lock().unwrap().visible;
                add_or_update_tray(hwnd, ctx, visible);
                return 0;
            }
            WM_SET_VISIBLE => {
                let ctx = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext);
                let visible = ctx.shared.lock().unwrap().visible;
                if visible {
                    add_or_update_tray(hwnd, ctx, true);
                } else {
                    remove_tray(hwnd);
                }
                return 0;
            }
            WM_SHOW_BALLOON => {
                let ctx = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext);
                let balloon = ctx.shared.lock().unwrap().balloon.take();
                if let Some((message, warning)) = balloon {
                    let mut nid = NOTIFYICONDATAW {
                        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                        hWnd: hwnd,
                        uID: TRAY_UID,
                        uFlags: NIF_INFO,
                        dwInfoFlags: NIIF_NOSOUND | if warning { NIIF_WARNING } else { NIIF_INFO },
                        ..Default::default()
                    };
                    let title = wide("Jotling");
                    let len = title.len().min(nid.szInfoTitle.len());
                    nid.szInfoTitle[..len].copy_from_slice(&title[..len]);
                    let info: Vec<u16> = message.encode_utf16().take(254).collect();
                    nid.szInfo[..info.len()].copy_from_slice(&info);
                    Shell_NotifyIconW(NIM_MODIFY, &nid);
                }
                return 0;
            }
            WM_TRAYICON => {
                let event = (lparam as u32) & 0xFFFF;
                if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
                    let ctx = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext);
                    let _ = ctx
                        .shared
                        .lock()
                        .unwrap()
                        .tx
                        .send(MenuCommand::ToggleWindow);
                } else if event == WM_RBUTTONUP {
                    show_tray_menu(hwnd);
                }
                return 0;
            }
            WM_COMMAND => {
                let cmd_id = (wparam & 0xFFFF) as isize;
                if let Some(cmd) = MenuCommand::from_tag(cmd_id) {
                    let ctx = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext);
                    let _ = ctx.shared.lock().unwrap().tx.send(cmd);
                }
                return 0;
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                return 0;
            }
            WM_DESTROY => {
                remove_tray(hwnd);
                let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayContext;
                if !ctx_ptr.is_null() {
                    let ctx = Box::from_raw(ctx_ptr);
                    if !ctx.icon.is_null() {
                        DestroyIcon(ctx.icon);
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn tray_data(hwnd: HWND, lang: Language, icon: HICON) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_UID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: icon,
        ..Default::default()
    };
    let tip: Vec<u16> = tr(lang, "Jotling — Floating Markdown notes")
        .encode_utf16()
        .take(127)
        .collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

fn add_or_update_tray(hwnd: HWND, ctx: &TrayContext, initial: bool) {
    let lang = ctx.shared.lock().unwrap().lang;
    let nid = tray_data(hwnd, lang, ctx.icon);
    let action = if initial { NIM_ADD } else { NIM_MODIFY };
    unsafe {
        if Shell_NotifyIconW(action, &nid) == 0 && !initial {
            Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }
}

fn remove_tray(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_UID,
        ..Default::default()
    };
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn show_tray_menu(hwnd: HWND) {
    unsafe {
        let ctx = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext);
        let (lang, always_on_top, format_bar, update_version) = {
            let s = ctx.shared.lock().unwrap();
            (
                s.lang,
                s.always_on_top,
                s.format_bar,
                s.update_version.clone(),
            )
        };
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let add = |cmd: MenuCommand, checked: bool| {
            let text = if cmd == MenuCommand::CheckUpdates {
                update_menu_label(lang, update_version.as_deref())
            } else {
                cmd.label(lang).to_string()
            };
            let label = wide(&text);
            let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            AppendMenuW(menu, flags, cmd as usize, label.as_ptr());
        };

        add(MenuCommand::ToggleWindow, false);
        add(MenuCommand::NewNote, false);
        add(MenuCommand::SearchNotes, false);
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        add(MenuCommand::ToggleAlwaysOnTop, always_on_top);
        add(MenuCommand::ToggleFormatBar, format_bar);
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        add(MenuCommand::OpenSettings, false);
        add(MenuCommand::OpenFolder, false);
        add(MenuCommand::CheckUpdates, false);
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        add(MenuCommand::Quit, false);

        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let selected = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        );
        if selected > 0 {
            PostMessageW(hwnd, WM_COMMAND, selected as usize, 0);
        }
        PostMessageW(hwnd, 0, 0, 0);
        DestroyMenu(menu);
    }
}

fn create_note_icon() -> HICON {
    const N: usize = 32;
    let mut pixels = [0u32; N * N];
    for (i, px) in pixels.iter_mut().enumerate() {
        let x = (i % N) as f32 + 0.5;
        let y = (i / N) as f32 + 0.5;
        let in_bg = (1.0..31.0).contains(&x) && (1.0..31.0).contains(&y);
        if !in_bg {
            continue;
        }
        let (r, g, b, a) = if (7.0..24.0).contains(&x) && (6.0..26.0).contains(&y) {
            let hash_x = (10.0..11.5).contains(&x) || (13.5..15.0).contains(&x);
            let hash_y = (10.0..11.5).contains(&y) || (14.0..15.5).contains(&y);
            if (hash_x && (8.5..17.0).contains(&y)) || (hash_y && (8.5..16.5).contains(&x)) {
                (67, 56, 202, 255)
            } else if (17.0..22.0).contains(&x) && (9.5..11.5).contains(&y) {
                (71, 85, 105, 255)
            } else if (9.0..22.0).contains(&x) && (y - 19.0).abs() < 1.0 {
                (203, 213, 225, 255)
            } else if (18.0..20.0).contains(&x) && (21.0..24.0).contains(&y) {
                (249, 115, 22, 255)
            } else {
                (248, 250, 252, 255)
            }
        } else {
            (79, 70, 229, 255)
        };
        *px = ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    }

    unsafe {
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, ptr::null());
        let color = CreateBitmap(N as i32, N as i32, 1, 32, pixels.as_ptr() as *const c_void);
        let info = ICONINFO {
            fIcon: 1,
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        };
        let icon = CreateIconIndirect(&info);
        if !mask.is_null() {
            DeleteObject(mask);
        }
        if !color.is_null() {
            DeleteObject(color);
        }
        icon
    }
}

fn hwnd(window: &Window) -> Option<HWND> {
    let handle = raw_window_handle::HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return None;
    };
    Some(win32.hwnd.get() as HWND)
}

pub fn configure_notes_window(window: &Window, always_on_top: bool) {
    set_always_on_top(window, always_on_top);
}

pub fn set_always_on_top(window: &Window, always_on_top: bool) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let insert_after = if always_on_top {
        HWND_TOPMOST as HWND
    } else {
        HWND_NOTOPMOST as HWND
    };
    unsafe {
        SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

static FOCUS_HANDBACK: Mutex<FocusHandback<usize>> = Mutex::new(FocusHandback::new());

pub fn set_window_shown(window: &Window, shown: bool) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    unsafe {
        if shown {
            let foreground = GetForegroundWindow();
            let already_active = foreground == hwnd;
            let frontmost = if already_active || foreground.is_null() {
                None
            } else {
                Some(foreground as usize)
            };
            FOCUS_HANDBACK
                .lock()
                .unwrap()
                .on_show(already_active, frontmost);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        } else {
            ShowWindow(hwnd, SW_HIDE);
            if let Some(prev) = FOCUS_HANDBACK.lock().unwrap().on_hide()
                && IsWindow(prev as HWND) != 0
            {
                SetForegroundWindow(prev as HWND);
            }
        }
    }
}

pub fn is_window_active(window: &Window) -> bool {
    let Some(hwnd) = hwnd(window) else {
        return false;
    };
    unsafe { GetForegroundWindow() == hwnd }
}

pub fn set_accessory_mode(_accessory: bool) {}

pub fn is_accessibility_trusted() -> bool {
    true
}

pub fn prompt_accessibility_permission() {}

pub fn open_accessibility_settings() {}

pub fn capture_selected_text() -> Result<String, CaptureError> {
    let mut clipboard = arboard::Clipboard::new().map_err(|_| CaptureError::Unavailable)?;
    unsafe {
        for _ in 0..40 {
            let any_held = [VK_MENU, VK_SHIFT, VK_CONTROL, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(|vk| (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0);
            if !any_held {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        capture_selection_with(
            &mut clipboard,
            || u64::from(GetClipboardSequenceNumber()),
            || {
                let key = |vk: u16, flags: u32| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: 0,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                };
                let inputs = [
                    key(VK_CONTROL, 0),
                    key(VK_INSERT, 0),
                    key(VK_INSERT, KEYEVENTF_KEYUP),
                    key(VK_CONTROL, KEYEVENTF_KEYUP),
                ];
                SendInput(
                    inputs.len() as u32,
                    inputs.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                );
            },
            || std::thread::sleep(Duration::from_millis(10)),
        )
    }
}

struct HookContext {
    detector: DoubleShiftDetector,
    epoch: Instant,
    tx: Sender<HotkeyTrigger>,
}

static HOOK_CONTEXT: Mutex<Option<HookContext>> = Mutex::new(None);

unsafe extern "system" fn double_shift_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 {
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if kb.flags & LLKHF_INJECTED == 0
            && let Ok(mut guard) = HOOK_CONTEXT.lock()
            && let Some(ctx) = guard.as_mut()
        {
            let msg = wparam as u32;
            if kb.vkCode == u32::from(VK_LSHIFT) {
                let pressed = if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                    Some(true)
                } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                    Some(false)
                } else {
                    None
                };
                if let Some(pressed) = pressed
                    && ctx.detector.on_left_shift(pressed, ctx.epoch.elapsed())
                {
                    let _ = ctx.tx.send(HotkeyTrigger::Capture);
                }
            } else if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                ctx.detector.reset();
            }
        }
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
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
        let running = Arc::new(AtomicBool::new(true));
        let thread_flag = Arc::clone(&running);
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let handle = std::thread::Builder::new()
            .name("jotling-double-shift".into())
            .spawn(move || unsafe {
                *HOOK_CONTEXT.lock().unwrap() = Some(HookContext {
                    detector: DoubleShiftDetector::new(),
                    epoch: Instant::now(),
                    tx,
                });
                let hinstance = GetModuleHandleW(ptr::null());
                let hook =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(double_shift_hook_proc), hinstance, 0);
                if hook.is_null() {
                    *HOOK_CONTEXT.lock().unwrap() = None;
                    let _ = ready_tx.send(Err(CaptureError::Unavailable));
                    return;
                }
                let _ = ready_tx.send(Ok(()));
                let mut msg = MSG::default();
                while thread_flag.load(Ordering::SeqCst) {
                    while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                UnhookWindowsHookEx(hook);
                *HOOK_CONTEXT.lock().unwrap() = None;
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

pub fn system_locale() -> Option<String> {
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..(len as usize - 1)]))
}
