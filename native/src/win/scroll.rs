//! The bar beside long words, to slide them by: a rounded knob as the app's other things
//! are drawn, always as wide, in place of Windows' own.

use super::paint::{Colour, Kit, Painter, Theme, area, rounded};
use super::sys::{self, module};
use std::cell::RefCell;
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::Controls::RichEdit::EM_SETSCROLLPOS;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const CLASS: PCWSTR = w!("MonaPetScroll");
/// How wide the knob is, and at least how long.
const KNOB: (f32, f32) = (6.0, 36.0);

/// How long the words are, how much of them shows, and from where.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Along {
    length: i32,
    page: i32,
    at: i32,
}

impl Along {
    fn of(words: HWND) -> Along {
        let mut now = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
        // SAFETY: a plain query into room of its size.
        let known = unsafe { GetScrollInfo(words, SB_VERT, &mut now) }.is_ok();
        if known { Along { length: now.nMax - now.nMin, page: now.nPage as i32, at: now.nPos - now.nMin } } else { Along::default() }
    }

    /// Where the knob begins on a bar so long, and how long it is; none, all showing.
    fn knob(self, bar: f32) -> Option<(f32, f32)> {
        let over = self.length - self.page;
        if over <= 0 || self.page <= 0 {
            return None;
        }
        let long = (bar * self.page as f32 / self.length as f32).max(KNOB.1).min(bar);
        Some(((bar - long) * (self.at as f32 / over as f32).clamp(0.0, 1.0), long))
    }

    /// From where the words are to show for the knob to begin there.
    fn for_knob(self, bar: f32, from: f32) -> i32 {
        let Some((_, long)) = self.knob(bar) else { return 0 };
        let share = if bar > long { (from / (bar - long)).clamp(0.0, 1.0) } else { 0.0 };
        (share * (self.length - self.page) as f32).round() as i32
    }
}

struct Bar {
    window: HWND,
    words: HWND,
    kit: Kit,
    target: Option<ID2D1HwndRenderTarget>,
    shown: Along,
    /// The knob is held, so far below where it begins.
    held: Option<f32>,
    /// The mouse is over it.
    over: bool,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

fn with<T>(what: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    BAR.with(|bar| bar.try_borrow_mut().ok()?.as_mut().map(what))
}

/// Makes the bar for `words`, in the same window. One at a time.
pub fn make(within: HWND, words: HWND) -> Result<()> {
    // SAFETY: a window of this app's own class, on the main thread.
    unsafe {
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module(), hCursor: arrow, lpszClassName: CLASS, ..Default::default() });
        let kit = Kit::new()?;
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, None, WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, Some(within), None, Some(module()), None)?;
        BAR.set(Some(Bar { window, words, kit, target: None, shown: Along::default(), held: None, over: false }));
        Ok(())
    }
}

pub fn window() -> Option<HWND> {
    with(|bar| bar.window)
}

/// The words may have moved: so does the knob.
pub fn follow() {
    with(|bar| {
        let now = Along::of(bar.words);
        if std::mem::replace(&mut bar.shown, now) != now {
            bar.redraw();
        }
    });
}

pub fn redraw() {
    with(Bar::redraw);
}

/// What the mouse has the words do: done once the bar is let go of, as they tell it.
enum Do {
    To(i32),
    By(SCROLLBAR_COMMAND),
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let y = f32::from((lparam.0 >> 16) as i16) / sys::scale_of(hwnd) as f32;
    let mut todo = None;
    // SAFETY: called by Windows with what each message comes with.
    unsafe {
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut paint);
                with(Bar::paint);
                let _ = EndPaint(hwnd, &paint);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                with(|bar| {
                    bar.target = None;
                    bar.redraw();
                });
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(hwnd);
                todo = with(|bar| bar.press(y)).flatten();
            }
            WM_MOUSEMOVE => {
                let mut leaving = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut leaving);
                todo = with(|bar| bar.slide(y)).flatten();
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => {
                with(|bar| {
                    bar.held = None;
                    bar.redraw();
                });
            }
            WM_MOUSELEAVE => {
                with(|bar| {
                    bar.over = false;
                    bar.redraw();
                });
            }
            WM_MOUSEWHEEL => {
                if let Some(words) = with(|bar| bar.words) {
                    return SendMessageW(words, message, Some(wparam), Some(lparam));
                }
            }
            WM_NCDESTROY => {
                let gone = BAR.with(|bar| bar.try_borrow_mut().ok().and_then(|mut bar| bar.take()));
                drop(gone);
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        if let (Some(what), Some(words)) = (todo, with(|bar| bar.words)) {
            match what {
                Do::To(at) => {
                    let to = POINT { x: 0, y: at };
                    SendMessageW(words, EM_SETSCROLLPOS, Some(WPARAM(0)), Some(LPARAM(&raw const to as isize)));
                }
                Do::By(how) => {
                    SendMessageW(words, WM_VSCROLL, Some(WPARAM(how.0 as usize)), Some(LPARAM(0)));
                }
            }
            follow();
        }
    }
    LRESULT(0)
}

impl Bar {
    fn redraw(&mut self) {
        // SAFETY: the live window.
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    /// How wide and high it is.
    fn size(&self) -> (f32, f32) {
        let mut inner = RECT::default();
        // SAFETY: a plain query into room of its size.
        let _ = unsafe { GetClientRect(self.window, &mut inner) };
        let scale = sys::scale_of(self.window) as f32;
        (inner.right as f32 / scale, inner.bottom as f32 / scale)
    }

    fn press(&mut self, y: f32) -> Option<Do> {
        let (from, long) = self.shown.knob(self.size().1)?;
        if y < from {
            return Some(Do::By(SB_PAGEUP));
        }
        if y >= from + long {
            return Some(Do::By(SB_PAGEDOWN));
        }
        self.held = Some(y - from);
        self.redraw();
        None
    }

    fn slide(&mut self, y: f32) -> Option<Do> {
        if !std::mem::replace(&mut self.over, true) {
            self.redraw();
        }
        let to = self.shown.for_knob(self.size().1, y - self.held?);
        (to != self.shown.at).then_some(Do::To(to))
    }

    fn paint(&mut self) {
        match self.draw() {
            Ok(()) => {}
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => {
                self.target = None;
                self.redraw();
            }
            Err(e) => eprintln!("MonaPet: could not draw the scroll bar: {e}"),
        }
    }

    fn draw(&mut self) -> Result<()> {
        let (wide, high) = self.size();
        let target = match &self.target {
            Some(target) => target.clone(),
            None => {
                let scale = sys::scale_of(self.window) as f32;
                let how = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, dpiX: 96.0 * scale, dpiY: 96.0 * scale, ..Default::default() };
                let pixels = D2D_SIZE_U { width: (wide * scale).round() as u32, height: (high * scale).round() as u32 };
                let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.window, pixelSize: pixels, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                // SAFETY: a plain call on the live window.
                self.target.insert(unsafe { self.kit.shapes.CreateHwndRenderTarget(&how, &on)? }).clone()
            }
        };
        let theme = Theme::of(sys::apps_are_dark());
        // SAFETY: drawn between the two.
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&theme.back));
        }
        let drawn = self.shown.knob(high).map_or(Ok(()), |(from, long)| {
            // Darker as it is reached for, and as it is held: never wider.
            let a = if self.held.is_some() { 0.6 } else if self.over { 0.45 } else { 0.25 };
            let colour = Colour { a, ..theme.text };
            Painter { kit: &mut self.kit, on: &target }.fill(rounded(area((wide - KNOB.0) / 2.0, from, KNOB.0, long), KNOB.0 / 2.0), colour)
        });
        // SAFETY: as above.
        unsafe { target.EndDraw(None, None)? };
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_knob_is_where_the_words_are() {
        let along = |at| Along { length: 2000, page: 500, at };
        assert_eq!(along(0).knob(400.0), Some((0.0, 100.0)));
        assert_eq!(along(750).knob(400.0), Some((150.0, 100.0)));
        assert_eq!(along(1500).knob(400.0), Some((300.0, 100.0)));
        for at in [0, 1, 333, 750, 1499, 1500] {
            assert_eq!(along(at).for_knob(400.0, along(at).knob(400.0).unwrap().0), at);
        }
        assert_eq!((along(0).for_knob(400.0, -50.0), along(0).for_knob(400.0, 900.0)), (0, 1500));
    }

    #[test]
    fn it_can_always_be_got_hold_of_if_there_is_a_use_for_it() {
        assert_eq!(Along { length: 100_000, page: 100, at: 99_900 }.knob(400.0), Some((400.0 - KNOB.1, KNOB.1)));
        assert_eq!(Along { length: 300, page: 500, at: 0 }.knob(400.0), None);
        assert_eq!(Along::default().knob(400.0), None);
    }
}
