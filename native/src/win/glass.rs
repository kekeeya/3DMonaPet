//! The pet's own windows: see-through, never in front of the app you are typing in,
//! nor in Alt+Tab or the taskbar, and on every desktop.

use super::sys::module;
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result};

/// Makes one, hidden, its top left at a place on the screens, in pixels.
pub fn make(class: PCWSTR, title: PCWSTR, procedure: WNDPROC, at: (i32, i32), size: (i32, i32)) -> Result<HWND> {
    // SAFETY: the class and the window are this app's own, there as long as it runs.
    unsafe {
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: procedure, hInstance: module(), lpszClassName: class, hCursor: arrow, ..Default::default() });
        // Clicks go through only a layered window; it is wholly there all the same,
        // what is drawn in it being see-through by itself.
        let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let hwnd = CreateWindowExW(style, class, title, WS_POPUP, at.0, at.1, size.0, size.1, None, None, Some(module()), None)?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        Ok(hwnd)
    }
}

/// Has clicks go through it, to what is under it, or land on it.
pub fn let_through(hwnd: HWND, through: bool) {
    // SAFETY: the app's own window, on its own thread.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if through { style | bit } else { style & !bit });
    }
}

/// Has it float over other apps' windows, or not, and brings it out over the pet's
/// others.
pub fn layer(hwnd: HWND, on_top: bool) {
    let after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: the app's own live window.
    let _ = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

pub fn show(hwnd: HWND, on: bool) {
    // SAFETY: the app's own live window.
    let _ = unsafe { ShowWindow(hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
}
