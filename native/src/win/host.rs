//! The app's own window, with nothing in it: it hears the shortcuts, is what the
//! taskbar button is for, and has the icon in the tray with its menu. Always one of
//! the two shows, so the pet can be reached, hidden or not.

use super::app::{self, VERSION};
use super::home::{self, Word};
use super::pictures;
use super::sys::{self, APP_ICON, module, wide};
use super::{assets, panel, policy};
use crate::app::keys::{self, Action};
use crate::app::settings::{IconPlace, Shortcuts};
use crate::app::words::{CREDITS, words};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
use windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, ShellExecuteW, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCSTR, PCWSTR, w};

const CLASS: PCWSTR = w!("MonaPetHost");
/// Asks the app already running to show itself.
const REOPEN: u32 = WM_APP + 0x52;
/// The settings changed.
pub const CHANGED: u32 = WM_APP + 0x53;
/// The settings are to open.
pub const SETTINGS: u32 = WM_APP + 0x54;
/// Something was done to the icon in the tray.
const TRAY: u32 = WM_APP + 0x55;
/// The timer to put the icon in the tray again by, the taskbar having been too busy to
/// take it (as it is while the user logs in), and after how many milliseconds.
const TRAY_AGAIN: usize = 1;
const TRAY_AGAIN_AFTER: u32 = 2000;
/// The timer to see by whether the icon in the tray is still of the right size, the
/// screens having changed: once they, and the taskbar, have settled.
const TRAY_SIZE: usize = 2;
const TRAY_SIZE_AFTER: u32 = 1000;

static HOST: AtomicIsize = AtomicIsize::new(0);

fn host() -> Option<HWND> {
    let host = HOST.load(Ordering::Relaxed);
    (host != 0).then_some(HWND(host as *mut _))
}

/// Has the main thread see to something.
pub fn tell(what: u32) {
    // SAFETY: a message to this app's own window.
    let _ = unsafe { PostMessageW(host(), what, WPARAM(0), LPARAM(0)) };
}

/// Whether the app is running already; that one is then asked to show itself.
pub fn already_running() -> bool {
    // SAFETY: the mutex is held for as long as the app runs, on purpose; the message
    // goes to a window of this very app.
    unsafe {
        let made = CreateMutexW(None, false, w!("Local\\io.dollpal.monapet"));
        if made.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        if let Ok(host) = FindWindowW(CLASS, None) {
            let mut owner = 0;
            GetWindowThreadProcessId(host, Some(&mut owner));
            let _ = AllowSetForegroundWindow(owner);
            let _ = PostMessageW(Some(host), REOPEN, WPARAM(0), LPARAM(0));
        }
        true
    }
}

thread_local! {
    /// The settings its icons and shortcuts are as.
    static SHOWN: RefCell<Option<(IconPlace, Shortcuts)>> = const { RefCell::new(None) };
    /// The icon in the tray, and how many pixels wide it is.
    static ICON: Cell<Option<(HICON, u32)>> = const { Cell::new(None) };
    /// What Windows says when its taskbar is made anew.
    static TASKBAR_MADE: Cell<u32> = const { Cell::new(0) };
}

/// Makes the window, its shortcuts and its icon. On the main thread, once.
pub fn make() -> windows::core::Result<()> {
    // SAFETY: a window of this app's own class, there as long as it runs.
    let made = unsafe {
        let icon = LoadIconW(Some(module()), APP_ICON).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module(), hIcon: icon, lpszClassName: CLASS, ..Default::default() });
        TASKBAR_MADE.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        CreateWindowExW(WS_EX_APPWINDOW, CLASS, w!("MonaPet"), style, 0, 0, 0, 0, None, None, Some(module()), None)?
    };
    HOST.store(made.0 as isize, Ordering::Relaxed);
    dark_menus();
    // SAFETY: the app's own window, told for as long as it is there.
    unsafe {
        // Whether anybody can see the pet. Of the screens it is told at once how they are.
        let _ = WTSRegisterSessionNotification(made, NOTIFY_FOR_THIS_SESSION);
        let _ = RegisterPowerSettingNotification(HANDLE(made.0), &GUID_SESSION_DISPLAY_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE);
    }
    app::set_locked(sys::is_locked() == Some(true));
    Ok(())
}

/// Brings the icons and the shortcuts up to the settings.
pub fn as_set() {
    let now = app::settings();
    let was = SHOWN.replace(Some((now.icon_place, now.shortcuts.clone())));
    let Some(host) = host() else { return };
    if was.as_ref().is_none_or(|(_, keys)| *keys != now.shortcuts) {
        listen(&now.shortcuts);
    }
    if was.is_none_or(|(place, _)| place != now.icon_place) {
        let in_taskbar = now.icon_place == IconPlace::Dock;
        // SAFETY: the app's own window, on its own thread.
        let _ = unsafe { ShowWindow(host, if in_taskbar { SW_SHOWMINNOACTIVE } else { SW_HIDE }) };
        if in_taskbar { tray(NIM_DELETE) } else { tray(NIM_ADD) };
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: called by Windows with what each message comes with.
    unsafe {
        match message {
            WM_HOTKEY => {
                if let Some(&action) = wparam.0.checked_sub(1).and_then(|i| Action::ALL.get(i)) {
                    app::act(action);
                }
            }
            // Always minimised, its button clicked, it is not opened: the pet, or its
            // settings, are.
            WM_QUERYOPEN => tell(REOPEN),
            REOPEN => {
                if app::is_visible() {
                    panel::open();
                } else {
                    app::set_visible(true);
                }
            }
            SETTINGS => panel::open(),
            CHANGED => {
                as_set();
                panel::changed();
                policy::as_set();
            }
            TRAY if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) => menu(hwnd),
            WM_CLOSE => PostQuitMessage(0),
            // Windows closes.
            WM_ENDSESSION if wparam.0 != 0 => app::finish(),
            WM_SETTINGCHANGE => {
                if lparam.0 != 0 && PCWSTR(lparam.0 as *const u16).as_wide() == w!("ImmersiveColorSet").as_wide() {
                    redraw_tray();
                    panel::recoloured();
                    policy::as_set();
                    home::tell(Word::Recoloured);
                }
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                SetTimer(Some(hwnd), TRAY_SIZE, TRAY_SIZE_AFTER, None);
            }
            WM_TIMER if wparam.0 == TRAY_SIZE => {
                let _ = KillTimer(Some(hwnd), TRAY_SIZE);
                if ICON.get().is_some_and(|(_, size)| size != tray_size()) {
                    redraw_tray();
                }
            }
            WM_WTSSESSION_CHANGE => match wparam.0 as u32 {
                WTS_SESSION_LOCK => app::set_locked(true),
                WTS_SESSION_UNLOCK => app::set_locked(false),
                _ => {}
            },
            WM_POWERBROADCAST => {
                if wparam.0 as u32 == PBT_POWERSETTINGCHANGE && lparam.0 != 0 {
                    let told = &*(lparam.0 as *const POWERBROADCAST_SETTING);
                    if told.PowerSetting == GUID_SESSION_DISPLAY_STATUS && told.DataLength >= 1 {
                        // Off; or on, dimmed or not.
                        app::set_dark(told.Data[0] == 0);
                    }
                }
                return LRESULT(1);
            }
            WM_TIMER if wparam.0 == TRAY_AGAIN => tray(NIM_ADD),
            _ if message != 0 && message == TASKBAR_MADE.get() => tray(NIM_ADD),
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// Takes the icon away: the app closes.
pub fn finish() {
    tray(NIM_DELETE);
}

// --- The tray ------------------------------------------------------------------------

/// Puts the icon in the tray, has it as it is to be now, or takes it away.
fn tray(how: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE) {
    let Some(host) = host() else { return };
    if how != NIM_DELETE && app::settings().icon_place != IconPlace::MenuBar {
        return;
    }
    let mut icon = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: host, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP, uCallbackMessage: TRAY, ..Default::default() };
    for (into, letter) in icon.szTip.iter_mut().zip("MonaPet".encode_utf16()) {
        *into = letter;
    }
    if how != NIM_DELETE {
        if ICON.get().is_none() {
            ICON.set(tray_icon());
        }
        icon.hIcon = ICON.get().map(|(icon, _)| icon).unwrap_or_default();
    }
    // SAFETY: as long as it says it is; a timer of the app's own window's.
    unsafe {
        // Not to be added, it may be there already.
        let done = Shell_NotifyIconW(how, &icon).as_bool() || (how == NIM_ADD && Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool());
        if how == NIM_ADD && !done {
            SetTimer(Some(host), TRAY_AGAIN, TRAY_AGAIN_AFTER, None);
        } else if how != NIM_MODIFY {
            let _ = KillTimer(Some(host), TRAY_AGAIN);
        }
    }
}

/// Has the icon in the tray drawn anew, and lets go of the old.
fn redraw_tray() {
    let old = ICON.take();
    tray(NIM_MODIFY);
    if let Some((old, _)) = old {
        // SAFETY: its own, and shown no more.
        let _ = unsafe { DestroyIcon(old) };
    }
}

/// How many pixels wide the icon in the tray is to be: as the main screen has it.
fn tray_size() -> u32 {
    let screens = sys::screens();
    // The main one has the top left of everything.
    let main = screens.iter().find(|s| (s.whole.left, s.whole.top) == (0, 0)).or(screens.first());
    // SAFETY: a plain query.
    unsafe { GetSystemMetricsForDpi(SM_CXSMICON, (main.map_or(1.0, |main| main.scale) * 96.0) as u32) }.max(8) as u32
}

/// The icon in the tray, square, and white on a dark taskbar; and its size.
fn tray_icon() -> Option<(HICON, u32)> {
    let ((width, height), drawn) = pictures::decode(assets::TRAY)?;
    let side = width.max(height);
    let (left, top) = ((side - width) / 2, (side - height) / 2);
    let mut square = vec![0u8; (side * side * 4) as usize];
    for (i, pixel) in drawn.chunks_exact(4).enumerate() {
        let i = i as u32;
        let at = (((i / width + top) * side + i % width + left) * 4) as usize;
        square[at + 3] = pixel[3];
    }
    // SAFETY: plain calls; as many pixels are handed on as the size says.
    unsafe {
        let size = tray_size();
        let to = size.min(side);
        let mut pixels = pictures::shrink(&((side, side), square), (to, to));
        let shade = if sys::taskbar_is_light() { 0 } else { 255 };
        pixels.chunks_exact_mut(4).for_each(|p| p[..3].fill(shade));
        let mask = vec![0u8; (to.div_ceil(16) * 2 * to) as usize];
        CreateIcon(Some(module()), to as i32, to as i32, 1, 32, mask.as_ptr(), pixels.as_ptr()).ok().map(|icon| (icon, size))
    }
}

/// Has menus go dark with the rest of Windows: there is no telling it so but by
/// numbers of its library's that have no names, the same since 2018.
fn dark_menus() {
    // SAFETY: the function at that number takes a number, in every Windows since then.
    unsafe {
        let mut version = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
        if GetVersionExW(&mut version).is_err() || version.dwBuildNumber < 17763 {
            return;
        }
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(allow) = GetProcAddress(library, PCSTR(135 as *const u8)) {
            let allow: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(allow);
            allow(1);
        }
    }
}

/// The tray icon's menu, kept short: whatever can be adjusted is in the settings.
fn menu(hwnd: HWND) {
    let now = app::settings();
    let s = words(app::language(&now));
    let key = now.shortcuts.visible.filter(|key| keys::parse(key).is_some()).map(|key| format!("\t{}", keys::shown(&key))).unwrap_or_default();
    let show = format!("{}{key}", if app::is_visible() { s.hide } else { s.show });
    let mut at = POINT::default();
    // SAFETY: the menu is this function's own; it comes up over the app's own window,
    // which is to be in front for it to go once something else is clicked.
    let chosen = unsafe {
        let _ = GetCursorPos(&mut at);
        let Ok(menu) = CreatePopupMenu() else { return };
        for (id, text) in [(1, show.as_str()), (2, s.settings), (0, ""), (3, s.about_app), (4, s.quit)] {
            let _ = AppendMenuW(menu, if id == 0 { MF_SEPARATOR } else { MF_STRING }, id, PCWSTR(wide(text).as_ptr()));
        }
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        chosen.0
    };
    match chosen {
        1 => app::set_visible(!app::is_visible()),
        2 => panel::open(),
        3 => about(),
        // SAFETY: ends the main thread's loop.
        4 => unsafe { PostQuitMessage(0) },
        _ => {}
    }
}

/// Shows what the app is, in a box of the system's, one at a time.
pub fn about() {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    if SHOWN.swap(true, Ordering::Relaxed) {
        return;
    }
    // On a thread of its own: it waits there for the box to be closed.
    std::thread::spawn(|| {
        let text = wide(&format!("MonaPet {VERSION}\n\n{CREDITS}"));
        let about = MSGBOXPARAMSW {
            cbSize: size_of::<MSGBOXPARAMSW>() as u32,
            hInstance: module(),
            lpszText: PCWSTR(text.as_ptr()),
            lpszCaption: w!("MonaPet"),
            dwStyle: MB_USERICON | MB_SETFOREGROUND | MB_TOPMOST,
            lpszIcon: APP_ICON,
            ..Default::default()
        };
        // SAFETY: the texts outlive the box.
        unsafe { MessageBoxIndirectW(&about) };
        SHOWN.store(false, Ordering::Relaxed);
    });
}

/// Opens where the code is, in the user's browser.
pub fn show_code() {
    // On a thread of its own: the browser may take a while to start.
    std::thread::spawn(|| {
        // SAFETY: the texts are constants; what was begun on this thread ends with it.
        unsafe {
            let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            ShellExecuteW(None, w!("open"), w!("https://github.com/kekeeya/3DMonaPet"), None, None, SW_SHOWNORMAL);
            if begun.is_ok() {
                CoUninitialize();
            }
        }
    });
}

// --- Shortcuts -----------------------------------------------------------------------

/// Listens for none of the shortcuts: another is asked for, and any key is to be heard.
pub fn listen_to_none() {
    for id in 1..=Action::ALL.len() as i32 {
        // SAFETY: the app's own, or none.
        let _ = unsafe { UnregisterHotKey(host(), id) };
    }
}

/// Listens for `keys`, and no others; notes which are not to be had, some other app
/// having them.
pub fn listen(keys: &Shortcuts) {
    listen_to_none();
    let register = |id: i32, key: &str| {
        let Some((held, key)) = keys::parse(key) else { return false };
        let Some(code) = sys::key_code(key) else { return false };
        let held = [(held.win, MOD_WIN), (held.shift, MOD_SHIFT), (held.alt, MOD_ALT), (held.ctrl, MOD_CONTROL)];
        let held = held.iter().filter(|(on, _)| *on).fold(HOT_KEY_MODIFIERS::default(), |all, &(_, bit)| all | bit);
        // SAFETY: registers one key for this app's own window.
        unsafe { RegisterHotKey(host(), id, held | MOD_NOREPEAT, code) }.is_ok()
    };
    let missed = Action::ALL.into_iter().zip(1..).filter(|&(action, id)| action.of(keys).is_some_and(|key| !register(id, key)));
    app::set_taken(missed.map(|(action, _)| action).collect());
}

/// Why a shortcut is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No shortcut at all.
    Invalid,
    /// One of the pet's others.
    Used,
    /// Another app's.
    Taken,
}

/// Gives `action` the shortcut `key`, or none. Refused, the old one stays.
pub fn set_shortcut(action: Action, key: Option<String>) -> Result<(), Refused> {
    let old = app::settings().shortcuts;
    let mut keys = old.clone();
    if let Some(key) = &key {
        if keys::parse(key).is_none_or(|(_, key)| sys::key_code(key).is_none()) {
            return Err(Refused::Invalid);
        }
        if Action::ALL.iter().any(|&other| other != action && other.of(&old) == Some(key)) {
            return Err(Refused::Used);
        }
    }
    action.set(&mut keys, key);
    listen(&keys);
    if app::taken().contains(&action) {
        listen(&old);
        return Err(Refused::Taken);
    }
    app::update(|s| s.shortcuts = keys);
    Ok(())
}
