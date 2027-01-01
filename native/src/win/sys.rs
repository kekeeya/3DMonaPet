//! What the app asks of Windows: where the screens, the cursor and other apps'
//! windows are, and when the user last did something.
//!
//! Windows places everything in physical pixels, each screen with a scale of its
//! own. The rest of the app counts in logical ones: here, physical pixels over the
//! scale the pet's window has now, the same for the cursor, other windows and every
//! screen, so they can all be compared.

use crate::app::keys::scan_code;
use crate::app::placement::Rect;
use crate::core::math::{V2, v2};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_SUCCESS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetCompositionTimingInfo, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::RemoteDesktop::{WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTS_SESSIONSTATE_UNLOCK, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_BINARY, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW, VIRTUAL_KEY, VK_BROWSER_BACK, VK_CAPITAL, VK_CONTROL, VK_LAUNCH_APP2, VK_LBUTTON, VK_LWIN, VK_MBUTTON,
    VK_MENU, VK_NUMLOCK, VK_RBUTTON, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::Input::{GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RegisterRawInputDevices};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, PWSTR, w};

/// `RI_KEY_BREAK`: the key went up.
const KEY_UP: u16 = 1;
/// The app's icon in its own file.
pub const APP_ICON: PCWSTR = PCWSTR(32512 as *const u16);

pub fn module() -> HINSTANCE {
    // SAFETY: the app's own module, there as long as it runs.
    unsafe { GetModuleHandleW(None) }.map(Into::into).unwrap_or_default()
}

/// Text as Windows takes it.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// --- Time -------------------------------------------------------------------------

fn ticks_a_ms() -> f64 {
    static TICKS: OnceLock<f64> = OnceLock::new();
    *TICKS.get_or_init(|| {
        let mut ticks = 0;
        // SAFETY: a plain query.
        let _ = unsafe { QueryPerformanceFrequency(&mut ticks) };
        (ticks as f64 / 1000.0).max(1.0)
    })
}

/// Milliseconds since Windows started.
pub fn now() -> f64 {
    let mut at = 0;
    // SAFETY: a plain query.
    let _ = unsafe { QueryPerformanceCounter(&mut at) };
    at as f64 / ticks_a_ms()
}

/// When the desktop next starts afresh on a picture of the screen, no sooner than
/// `from`: what is drawn and moved right after shows in it together.
pub fn screen_after(from: f64) -> f64 {
    /// That much after it starts: not still in the last one, for being a bit early.
    const AFTER: f64 = 0.4;
    let mut info = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    // SAFETY: a plain query into room of its size.
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }.is_err() {
        return from;
    }
    let (last, every) = (info.qpcVBlank as f64 / ticks_a_ms(), info.qpcRefreshPeriod as f64 / ticks_a_ms());
    if !(1.0..=100.0).contains(&every) {
        return from;
    }
    last + ((from - last) / every).ceil() * every + AFTER
}

// --- The pet's window --------------------------------------------------------------

/// The pet's window, once made.
static PET: AtomicIsize = AtomicIsize::new(0);

pub fn set_pet(hwnd: HWND) {
    PET.store(hwnd.0 as isize, Ordering::Relaxed);
}

pub fn pet() -> Option<HWND> {
    let pet = PET.load(Ordering::Relaxed);
    (pet != 0).then_some(HWND(pet as *mut _))
}

/// The bits of the scale the pet's window has. Not asked of Windows each time: hidden
/// as its screen changes scale, a window goes on having the old one there.
static SCALE: AtomicU64 = AtomicU64::new(1f64.to_bits());

pub fn set_scale(scale: f64) {
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

/// How many physical pixels one logical one is, for every screen alike.
pub fn scale() -> f64 {
    f64::from_bits(SCALE.load(Ordering::Relaxed))
}

/// The scale of a window.
pub fn scale_of(hwnd: HWND) -> f64 {
    // SAFETY: a plain query; 0 for a window that is gone.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi > 0 { f64::from(dpi) / 96.0 } else { 1.0 }
}

pub fn rect_of(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: a plain query into room of its size.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok().map(|_| rect)
}

fn units(rect: RECT) -> Rect {
    let scale = scale();
    Rect { x: f64::from(rect.left) / scale, y: f64::from(rect.top) / scale, width: f64::from(rect.right - rect.left) / scale, height: f64::from(rect.bottom - rect.top) / scale }
}

/// Where the pet's window is right now. Safe from any thread.
pub fn pet_frame() -> Option<Rect> {
    rect_of(pet()?).map(units)
}

/// To whole pixels, halves up.
pub fn round(v: f64) -> i32 {
    (v + 0.5).floor() as i32
}

// --- Screens -----------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub whole: RECT,
    pub work: RECT,
    pub scale: f64,
}

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn found(monitor: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
        // SAFETY: the list below, for as long as this is called.
        let all = unsafe { &mut *(all.0 as *mut Vec<Screen>) };
        all.extend(screen(monitor));
        true.into()
    }
    let mut all = Vec::new();
    // SAFETY: `found` is only called before this returns.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(found), LPARAM(&mut all as *mut _ as isize)) };
    all
}

fn screen(monitor: HMONITOR) -> Option<Screen> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: plain queries into room of their size.
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    Some(Screen { whole: info.rcMonitor, work: info.rcWork, scale: f64::from(dpi) / 96.0 })
}

/// The screens there are, to tell whether they are others than before: where each is,
/// and its scale in percent.
pub type Layout = Vec<([i32; 4], i32)>;

pub fn layout() -> Layout {
    let mut all: Layout = screens().iter().map(|s| ([s.whole.left, s.whole.top, s.whole.right, s.whole.bottom], round(s.scale * 100.0))).collect();
    all.sort_unstable();
    all
}

/// The usable area of every screen, the main one first.
pub fn work_areas() -> Vec<Rect> {
    let mut all = screens();
    // The main one has the top left of everything.
    all.sort_by_key(|s| (s.whole.left, s.whole.top) != (0, 0));
    all.iter().map(|s| units(s.work)).collect()
}

/// Each screen's left and right, and how high a window's top may go on it.
pub fn screen_tops() -> Vec<(f64, f64, f64)> {
    let scale = scale();
    screens().iter().map(|s| (f64::from(s.whole.left) / scale, f64::from(s.whole.right) / scale, f64::from(s.work.top) / scale)).collect()
}

/// The scale of the screen a window with its top left at `at` is mostly on.
fn scale_at(at: (i32, i32), size: (i32, i32), screens: &[Screen]) -> Option<f64> {
    let shared = |s: &Screen| {
        let across = (at.0 + size.0).min(s.whole.right) - at.0.max(s.whole.left);
        let down = (at.1 + size.1).min(s.whole.bottom) - at.1.max(s.whole.top);
        i64::from(across.max(0)) * i64::from(down.max(0))
    };
    screens.iter().max_by_key(|s| shared(s)).filter(|s| shared(s) > 0).map(|s| s.scale)
}

/// The scale a window is to have, not having that of the screen it is mostly on, if it
/// would still be mostly on it then. `held` as below.
pub fn scale_due(at: (i32, i32), size: (i32, i32), held: (i32, i32), scale: f64, screens: &[Screen]) -> Option<f64> {
    let new = scale_at(at, size, screens).filter(|&new| new != scale)?;
    let by = |v: i32| (f64::from(v) * new / scale).round() as i32;
    let stays = scale_at((at.0 + held.0 - by(held.0), at.1 + held.1 - by(held.1)), (by(size.0), by(size.1)), screens) == Some(new);
    (stays || screens.iter().all(|s| s.scale != scale)).then_some(new)
}

/// Where a window going `from` one place `to` another may go. Mostly on a
/// screen of another scale, Windows has it change size, which can leave it
/// mostly on the first again, and so on, back and forth. It keeps to the
/// screen it is on until it would stay on the other. `held` is the point of
/// it that keeps its place as it changes size.
pub fn cross_once(from: (i32, i32), to: (i32, i32), size: (i32, i32), held: (i32, i32), scale: f64, screens: &[Screen]) -> (i32, i32) {
    let Some(new) = scale_at(to, size, screens).filter(|&new| new != scale) else { return to };
    let by = |v: i32| (f64::from(v) * new / scale).round() as i32;
    let resized = (to.0 + held.0 - by(held.0), to.1 + held.1 - by(held.1));
    if scale_at(resized, (by(size.0), by(size.1)), screens) == Some(new) || scale_at(from, size, screens) != Some(scale) {
        return to;
    }
    // As far as it can go and still be on its own.
    let (mut near, mut far) = (0.0, 1.0);
    let along = |t: f64| (from.0 + (f64::from(to.0 - from.0) * t) as i32, from.1 + (f64::from(to.1 - from.1) * t) as i32);
    for _ in 0..12 {
        let t = (near + far) / 2.0;
        if scale_at(along(t), size, screens) == Some(scale) { near = t } else { far = t }
    }
    along(near)
}

// --- Other apps' windows -----------------------------------------------------------

fn attribute<T: Default>(hwnd: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: a plain query into room of its size.
    unsafe { DwmGetWindowAttribute(hwnd, which, &mut value as *mut T as *mut _, size_of::<T>() as u32) }.ok().map(|_| value)
}

/// Another app's window that can be seen: where it is, without the shadow
/// round it, and its extended style. Not one closed, hidden, minimised, see-
/// through or on another desktop, nor the desktop itself or a taskbar.
fn seen(hwnd: HWND) -> Option<(RECT, WINDOW_EX_STYLE)> {
    // SAFETY: plain queries, on a window that may be gone by now.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        if owner == std::process::id() {
            return None;
        }
        let style = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        if style.contains(WS_EX_TRANSPARENT) || attribute::<u32>(hwnd, DWMWA_CLOAKED).unwrap_or(0) != 0 {
            return None;
        }
        let mut alpha = 255;
        let mut given = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
        if style.contains(WS_EX_LAYERED) && GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut given)).is_ok() && given.contains(LWA_ALPHA) && alpha == 0 {
            return None;
        }
        let mut class = [0u16; 64];
        let length = GetClassNameW(hwnd, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        if ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class.as_str()) {
            return None;
        }
        let rect = attribute::<RECT>(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS).or_else(|| rect_of(hwnd))?;
        (rect.right > rect.left && rect.bottom > rect.top).then_some((rect, style))
    }
}

/// An ordinary window, neither a palette nor one kept over the others.
fn ordinary(style: WINDOW_EX_STYLE) -> bool {
    !style.contains(WS_EX_TOOLWINDOW) && !style.contains(WS_EX_TOPMOST) && !style.contains(WS_EX_NOACTIVATE)
}

/// Goes through the windows from front to back, until `each` says to stop.
fn each_window(mut each: impl FnMut(HWND) -> bool) {
    type Each<'a> = &'a mut dyn FnMut(HWND) -> bool;
    unsafe extern "system" fn found(hwnd: HWND, each: LPARAM) -> BOOL {
        // SAFETY: the closure below, for as long as this is called.
        unsafe { (*(each.0 as *mut Each))(hwnd) }.into()
    }
    let mut each: Each = &mut each;
    // SAFETY: `found` is only called before this returns.
    let _ = unsafe { EnumWindows(Some(found), LPARAM(&mut each as *mut _ as isize)) };
}

fn hwnd_from(number: isize) -> HWND {
    HWND(number as *mut _)
}

/// The windows on screen, front to back: other apps' ordinary windows only.
pub fn window_frames() -> Vec<(isize, Rect)> {
    let mut frames = Vec::new();
    each_window(|hwnd| {
        if let Some((rect, _)) = seen(hwnd).filter(|&(_, style)| ordinary(style)) {
            frames.push((hwnd.0 as isize, units(rect)));
        }
        true
    });
    frames
}

/// Where window `number` is now, if it is still one of those.
pub fn window_frame(number: isize) -> Option<Rect> {
    seen(hwnd_from(number)).filter(|&(_, style)| ordinary(style)).map(|(rect, _)| units(rect))
}

/// Where the top left of window `number` is now, as last put: asked of the
/// window itself, the frame it shows being told of late while it moves. None
/// while minimised: Windows keeps it far off the screens then.
pub fn window_origin(number: isize) -> Option<V2> {
    /// A window, its size, and how far in from its own top left the frame it
    /// shows is (an invisible border round it): the same till it is resized.
    static INSET: Mutex<Option<(isize, (i32, i32), (i32, i32))>> = Mutex::new(None);
    let hwnd = hwnd_from(number);
    let rect = rect_of(hwnd)?;
    // Asked after where it is: minimised in between, it is told all the same.
    // SAFETY: a plain query.
    if unsafe { IsIconic(hwnd) }.as_bool() {
        return None;
    }
    let size = (rect.right - rect.left, rect.bottom - rect.top);
    let mut inset = INSET.lock().unwrap();
    if inset.is_none_or(|(of, was, _)| (of, was) != (number, size)) {
        let shown = attribute::<RECT>(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS)?;
        *inset = Some((number, size, (shown.left - rect.left, shown.top - rect.top)));
    }
    let (_, _, (left, top)) = (*inset)?;
    let scale = scale();
    Some(v2(f64::from(rect.left + left) / scale, f64::from(rect.top + top) / scale))
}

/// Whether an app fills the screen the pet is on, taskbar and all: a video, a
/// game, a presentation; not a window merely maximised.
pub fn full_screen_by_pet() -> bool {
    /// What was found last, when, and for which screen and window in front:
    /// while neither changes, all the windows are gone through less often.
    static FOUND: Mutex<Option<((isize, isize, Option<RECT>), Instant, bool)>> = Mutex::new(None);
    const AGAIN_AFTER: Duration = Duration::from_secs(1);
    let Some(pet) = pet() else { return false };
    // SAFETY: plain queries.
    let (monitor, front) = unsafe { (MonitorFromWindow(pet, MONITOR_DEFAULTTONEAREST), GetForegroundWindow()) };
    let now = (monitor.0 as isize, front.0 as isize, rect_of(front));
    let mut found = FOUND.lock().unwrap();
    if let Some((_, _, full)) = found.filter(|(then, at, _)| *then == now && at.elapsed() < AGAIN_AFTER) {
        return full;
    }
    let full = full_screen_on(monitor);
    *found = Some((now, Instant::now(), full));
    full
}

fn full_screen_on(monitor: HMONITOR) -> bool {
    let Some(screen) = screen(monitor) else { return false };
    let whole = screen.whole;
    let mut full = false;
    each_window(|hwnd| {
        let Some((rect, style)) = seen(hwnd) else { return true };
        let on_screen = rect.left < whole.right && rect.right > whole.left && rect.top < whole.bottom && rect.bottom > whole.top;
        if !on_screen || style.contains(WS_EX_NOACTIVATE) || style.contains(WS_EX_TOOLWINDOW) {
            return true;
        }
        // SAFETY: plain queries, on a window that may be gone by now.
        let (titled, maximised) = unsafe { (WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32).contains(WS_CAPTION), IsZoomed(hwnd).as_bool()) };
        let fills = rect.left <= whole.left && rect.top <= whole.top && rect.right >= whole.right && rect.bottom >= whole.bottom;
        full = fills && !(titled && maximised);
        // The frontmost ordinary window tells; one kept over the others tells
        // only if it fills the screen.
        !full && style.contains(WS_EX_TOPMOST)
    });
    full
}

// --- The mouse and the keyboard ------------------------------------------------------

pub fn physical_cursor() -> Option<POINT> {
    let mut at = POINT::default();
    // SAFETY: a plain query into room of its size.
    unsafe { GetCursorPos(&mut at) }.ok().map(|_| at)
}

/// Where the cursor is. Safe from any thread.
pub fn cursor() -> Option<V2> {
    let scale = scale();
    physical_cursor().map(|at| v2(f64::from(at.x) / scale, f64::from(at.y) / scale))
}

/// The button clicked with: the right one, where the two are swapped.
fn left_button() -> VIRTUAL_KEY {
    // SAFETY: a plain query.
    if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON }
}

/// Whether the left mouse button is down right now, wherever the cursor is.
pub fn left_button_down() -> bool {
    // SAFETY: a plain query.
    unsafe { GetAsyncKeyState(i32::from(left_button().0)) < 0 }
}

/// When each last happened, in milliseconds since Windows started.
static KEY_AT: AtomicU64 = AtomicU64::new(0);
static OTHER_KEY_AT: AtomicU64 = AtomicU64::new(0);
static PRESS_AT: AtomicU64 = AtomicU64::new(0);
static LET_GO_AT: AtomicU64 = AtomicU64::new(0);

fn note(when: &AtomicU64) {
    // SAFETY: a plain query.
    when.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
}

fn since(when: &AtomicU64) -> f64 {
    // SAFETY: a plain query.
    unsafe { GetTickCount64() }.saturating_sub(when.load(Ordering::Relaxed)) as f64 / 1000.0
}

/// Seconds since a key last went down anywhere, modifiers and media keys aside.
pub fn seconds_since_key() -> f64 {
    since(&KEY_AT)
}

/// Seconds since any keyboard or mouse input, the mouse merely moving too.
pub fn seconds_since_input() -> Option<f64> {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: plain queries.
    unsafe { GetLastInputInfo(&mut last).as_bool().then(|| f64::from(GetTickCount().wrapping_sub(last.dwTime)) / 1000.0) }
}

/// Whether the user has locked the computer, if Windows says.
pub fn is_locked() -> Option<bool> {
    let (mut told, mut size) = (PWSTR::null(), 0);
    // SAFETY: what is handed over is read only if it is all there, and given back.
    unsafe {
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut told, &mut size).ok()?;
        let info = told.0.cast::<WTSINFOEXW>();
        let state = (size as usize >= size_of::<WTSINFOEXW>() && (*info).Level == 1).then(|| (*info).Data.WTSInfoExLevel1.SessionFlags as u32);
        WTSFreeMemory(told.0.cast());
        match state? {
            WTS_SESSIONSTATE_LOCK => Some(true),
            WTS_SESSIONSTATE_UNLOCK => Some(false),
            _ => None,
        }
    }
}

/// Seconds since the user last did something on purpose: any key, or a click.
pub fn seconds_since_deliberate() -> f64 {
    [&KEY_AT, &OTHER_KEY_AT, &PRESS_AT].into_iter().map(since).fold(f64::INFINITY, f64::min)
}

/// Seconds since a mouse button last went down, anywhere.
pub fn seconds_since_press() -> f64 {
    since(&PRESS_AT)
}

/// Seconds since the left mouse button last went up, anywhere.
pub fn seconds_since_let_go() -> f64 {
    since(&LET_GO_AT)
}

/// Whether a key types nothing by itself: a modifier, a lock or a media key.
fn types_nothing(key: VIRTUAL_KEY) -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_CAPITAL, VK_NUMLOCK, VK_SCROLL].contains(&key) || (VK_BROWSER_BACK.0..=VK_LAUNCH_APP2.0).contains(&key.0)
}

/// How often the mouse buttons are looked at.
const BUTTONS_EVERY: u32 = 30;

/// Notes when keys and buttons go down, for the functions above, on a thread
/// of its own. Of a key only the time is kept, never which it was.
pub fn watch_input() {
    unsafe extern "system" fn heard(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: called by Windows with what each message comes with.
        unsafe {
            match message {
                WM_INPUT => {
                    let mut input = RAWINPUT::default();
                    let mut size = size_of::<RAWINPUT>() as u32;
                    let read = GetRawInputData(HRAWINPUT(lparam.0 as *mut _), RID_INPUT, Some(&mut input as *mut _ as *mut _), &mut size, size_of::<RAWINPUTHEADER>() as u32);
                    // `RIM_TYPEKEYBOARD`.
                    if read != u32::MAX && input.header.dwType == 1 && input.data.keyboard.Flags & KEY_UP == 0 {
                        note(if types_nothing(VIRTUAL_KEY(input.data.keyboard.VKey)) { &OTHER_KEY_AT } else { &KEY_AT });
                    }
                }
                WM_TIMER => look_at_buttons(),
                _ => {}
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
    }
    for when in [&KEY_AT, &OTHER_KEY_AT, &PRESS_AT, &LET_GO_AT] {
        note(when);
    }
    std::thread::Builder::new()
        .name("input".into())
        .spawn(|| {
            // SAFETY: a window of this thread's own, never shown, told of keys
            // whatever app is in front, for as long as the app runs.
            unsafe {
                let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: module(), lpszClassName: w!("MonaPetInput"), ..Default::default() };
                RegisterClassW(&class);
                let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module()), None) else {
                    return eprintln!("MonaPet: cannot tell when keys are pressed");
                };
                // The generic desktop page's keyboard.
                let keyboard = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
                if let Err(e) = RegisterRawInputDevices(&[keyboard], size_of::<RAWINPUTDEVICE>() as u32) {
                    eprintln!("MonaPet: cannot tell when keys are pressed: {e}");
                }
                SetTimer(Some(hwnd), 1, BUTTONS_EVERY, None);
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            }
        })
        .expect("failed to start the input watcher");
}

fn look_at_buttons() {
    /// The buttons that were down when last looked at, a bit each.
    static DOWN: AtomicU64 = AtomicU64::new(0);
    /// When there was last any input at all, as last looked.
    static INPUT_AT: AtomicU64 = AtomicU64::new(0);
    let was = DOWN.load(Ordering::Relaxed);
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: a plain query.
    let known = unsafe { GetLastInputInfo(&mut last) }.as_bool();
    if INPUT_AT.swap(u64::from(last.dwTime), Ordering::Relaxed) == u64::from(last.dwTime) && known && was == 0 {
        return;
    }
    let mut now = 0;
    for (i, button) in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2].into_iter().enumerate() {
        // SAFETY: a plain query: down now, or gone down and up since asked last.
        let state = unsafe { GetAsyncKeyState(i32::from(button.0)) };
        let (down, clicked, before) = (state < 0, state & 1 != 0, was & (1 << i) != 0);
        now |= u64::from(down) << i;
        if (down || clicked) && !before {
            note(&PRESS_AT);
        }
        if !down && (before || clicked) && button == left_button() {
            note(&LET_GO_AT);
        }
    }
    DOWN.store(now, Ordering::Relaxed);
}

// --- How the user has things ---------------------------------------------------------

/// Whether a theme setting says light, where it says anything.
fn light(which: PCWSTR) -> Option<bool> {
    let (mut light, mut size) = (0u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    // SAFETY: a plain query into room of its size.
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, which, RRF_RT_REG_DWORD, None, Some(&mut light as *mut _ as *mut _), Some(&mut size)) };
    read.is_ok().then_some(light != 0)
}

/// Whether the taskbar is light, for the icon on it to be dark.
pub fn taskbar_is_light() -> bool {
    light(w!("SystemUsesLightTheme")) == Some(true)
}

/// Whether apps are to be dark.
pub fn apps_are_dark() -> bool {
    light(w!("AppsUseLightTheme")) == Some(false)
}

/// Windows' lists of what starts with it, and of what of that the user turned off
/// in the Task Manager.
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("MonaPet");

/// Whether the app starts as the user logs in.
pub fn starts_at_login() -> bool {
    let listed = |root: HKEY| {
        // SAFETY: only asks whether it is there.
        unsafe { RegGetValueW(root, RUN, NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok()
    };
    let turned_off = |root: HKEY| {
        let (mut how, mut size) = ([0u8; 12], 12u32);
        // SAFETY: a plain query into room of its size.
        let read = unsafe { RegGetValueW(root, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(how.as_mut_ptr().cast()), Some(&mut size)) };
        // When it was turned off, if it was.
        read.is_ok() && how[4..].iter().any(|&b| b != 0)
    };
    let roots = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE];
    roots.into_iter().any(listed) && !roots.into_iter().any(turned_off)
}

pub fn start_at_login(on: bool) {
    if !on {
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            // SAFETY: the app's own entry.
            let _ = unsafe { RegDeleteKeyValueW(root, RUN, NAME) };
        }
        // Nor is anything left of whether it was turned off.
        // SAFETY: as above.
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME) };
        return;
    }
    let Ok(program) = std::env::current_exe() else { return };
    let command = wide(&format!("\"{}\"", program.display()));
    let approved = [2u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    // SAFETY: the app's own entry, each value as long as told.
    unsafe {
        let written = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(command.as_ptr().cast()), command.len() as u32 * 2);
        if written != ERROR_SUCCESS {
            eprintln!("MonaPet: could not change launch at login: {written:?}");
        }
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME, REG_BINARY.0, Some(approved.as_ptr().cast()), 12);
    }
}

/// The system's number for a key at its place on the keyboard, whatever the
/// keyboard in use has there.
pub fn key_code(key: &str) -> Option<u32> {
    // SAFETY: a plain query.
    let code = unsafe { MapVirtualKeyW(scan_code(key)?, MAPVK_VSC_TO_VK_EX) };
    (code != 0).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_has_the_keys_there_are() {
        for key in ["KeyA", "Digit1", "F5", "F12", "ArrowUp", "Home", "Space"] {
            assert!(key_code(key).is_some(), "{key}");
        }
    }

    fn screen(left: i32, right: i32, scale: f64) -> Screen {
        let whole = RECT { left, top: 0, right, bottom: 1440 };
        Screen { whole, work: whole, scale }
    }

    #[test]
    fn a_screen_of_the_same_scale_is_simply_crossed_to() {
        let screens = [screen(0, 1920, 1.0), screen(1920, 3840, 1.0)];
        assert_eq!(cross_once((1700, 100), (1800, 100), (350, 440), (300, 200), 1.0, &screens), (1800, 100));
    }

    #[test]
    fn left_with_the_scale_of_a_screen_that_is_gone_it_takes_the_new_one() {
        let screens = [screen(0, 3840, 1.5)];
        assert_eq!(scale_due((393, 331), (476, 437), (238, 393), 1.0, &screens), Some(1.5));
        assert_eq!(scale_due((393, 331), (714, 656), (357, 590), 1.5, &screens), None);
        // Off every screen: nothing to go by.
        assert_eq!(scale_due((9000, 331), (476, 437), (238, 393), 1.0, &screens), None);
    }

    #[test]
    fn crossing_to_another_scale_never_goes_back_and_forth() {
        let screens = [screen(0, 1920, 1.0), screen(1920, 4480, 1.5)];
        // Carried slowly across, held near either side of it.
        for held in [20, 175, 330] {
            let (mut scale, mut at) = (1.0, (1500, 100));
            let mut crossed = 0;
            for cursor in 1500 + held..2600 + held {
                let grown = |v: i32| (f64::from(v) * scale).round() as i32;
                let size = (grown(350), grown(440));
                let to = (cursor - grown(held), 100);
                at = cross_once(at, to, size, (grown(held), 200), scale, &screens);
                let new = scale_at(at, size, &screens).unwrap();
                if new != scale {
                    crossed += 1;
                    scale = new;
                }
            }
            assert_eq!((crossed, scale), (1, 1.5), "held at {held}");
        }
    }

    #[test]
    #[ignore = "reads the live screen"]
    fn lists_other_windows() {
        let frames = window_frames();
        println!("{} windows, {:?}", frames.len(), screens());
        let (number, frame) = frames[0];
        assert_eq!(window_frame(number), Some(frame));
    }
}
