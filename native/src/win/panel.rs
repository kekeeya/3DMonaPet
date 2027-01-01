//! The settings window: every change takes at once, and the window then shows what has
//! become of it. Laid out and coloured as the other version's page of it.
//!
//! All that can be used with the mouse can be with the keyboard too: Tab goes from one
//! to the next, Space or Enter uses it, the arrows slide the size.

use super::host::{self, Refused};
use super::paint::{Badge, Kit, Line, Painter, Theme, area, inset, rgb, rgba, rounded, set_in};
use super::sys::{self, APP_ICON, module, wide};
use super::{app, policy};
use crate::app::icons::{Icon, Step};
use crate::app::keys::{self, Action, Modifiers, Pressed};
use crate::app::settings::{IconPlace, Language, Music, SCALE_STEP, SCALES, SLEEP_CHOICES, Settings};
use crate::app::words::{Words, words};
use std::cell::RefCell;
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BeginPaint, ClientToScreen, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient};
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR,
    VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const CLASS: PCWSTR = w!("MonaPetSettings");
/// As big as what is in it, under Windows' title bar.
const SIZE: (f32, f32) = (1010.0, 596.0);
const CARD: f32 = 472.0;
const HEAD: f32 = 60.0;
const LINE: f32 = 53.0;
/// The size the pet first is, which has a dot by the slider.
const FIRST: f64 = 1.0;
const SLIDER: f32 = 200.0;
/// How long a switch takes to go over, in milliseconds.
const SWITCHING: f64 = 180.0;
const TICK: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Switch {
    OnTop,
    Lock,
    Through,
    FullScreen,
    Login,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    Sleep,
    Language,
}

/// Something that can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Size,
    Switch(Switch),
    Music(Music),
    Place(IconPlace),
    List(List),
    Shortcut(Action),
    Code,
    Policy,
    About,
}

impl Spot {
    /// Words underlined, with a hand for a cursor over them.
    fn is_link(self) -> bool {
        matches!(self, Spot::Code | Spot::Policy | Spot::About)
    }
}

const TO_MUSIC: [Music; 3] = [Music::Dance, Music::Sway, Music::Off];
const PLACES: [IconPlace; 2] = [IconPlace::Dock, IconPlace::MenuBar];
const LANGUAGES: [(Language, &str); 2] = [(Language::Zh, "简体中文"), (Language::En, "English")];

struct Panel {
    window: HWND,
    /// The window it belongs to, never seen, for it to have no button in the taskbar.
    owner: HWND,
    kit: Kit,
    target: Option<ID2D1HwndRenderTarget>,
    /// What can be used, and where, as last drawn.
    spots: Vec<(Spot, D2D_RECT_F)>,
    /// What the keyboard is on; and whether it shows, the keyboard being used.
    focus: Option<Spot>,
    by_keyboard: bool,
    /// What the mouse was pressed on, and is yet to be let go of.
    pressed: Option<Spot>,
    /// The slider is held by its knob, so far off its middle.
    sliding: Option<f32>,
    /// The shortcut asked for; and why the last one given is refused.
    asking: Option<Action>,
    refused: Option<Refused>,
    login: bool,
    /// Which switches show on, and since when.
    switched: Vec<(Switch, bool, f64)>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Does something with it, if it is open and nothing else is being done with it.
fn with<T>(what: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANEL.with(|panel| panel.try_borrow_mut().ok()?.as_mut().map(what))
}

/// Opens the settings, or brings them to the front.
pub fn open() {
    if with(|_| ()).is_none() && make().is_err() {
        return;
    }
    let Some(window) = with(|panel| panel.window) else { return };
    // SAFETY: the app's own live window, on its own thread.
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
    }
}

fn is_on(settings: &Settings, login: bool, which: Switch) -> bool {
    match which {
        Switch::OnTop => settings.always_on_top,
        Switch::Lock => settings.lock_position,
        Switch::Through => settings.click_through,
        Switch::FullScreen => settings.hide_in_full_screen,
        Switch::Login => login,
    }
}

fn make() -> Result<()> {
    // SAFETY: a window of this app's own class, on the main thread.
    unsafe {
        let icon = LoadIconW(Some(module()), APP_ICON).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module(), hIcon: icon, hCursor: arrow, lpszClassName: CLASS, ..Default::default() });
        let title = wide(words(app::language(&app::settings())).title);
        // In the middle of the screen the cursor is on. It has no button in the
        // taskbar: the app's one, if any, is the pet's.
        let cursor = sys::physical_cursor().unwrap_or_default();
        let screens = sys::screens();
        let on = screens.iter().find(|s| cursor.x >= s.whole.left && cursor.x < s.whole.right && cursor.y >= s.whole.top && cursor.y < s.whole.bottom).or(screens.first());
        let (work, scale) = on.map_or((RECT { right: 1920, bottom: 1080, ..Default::default() }, 1.0), |s| (s.work, s.scale));
        let (style, extended) = (WS_POPUP | WS_CAPTION | WS_SYSMENU, WINDOW_EX_STYLE(0));
        let mut frame = RECT { left: 0, top: 0, right: (f64::from(SIZE.0) * scale).round() as i32, bottom: (f64::from(SIZE.1) * scale).round() as i32 };
        AdjustWindowRectExForDpi(&mut frame, style, false, extended, (scale * 96.0).round() as u32)?;
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let (x, y) = (work.left + (work.right - work.left - width) / 2, work.top + ((work.bottom - work.top - height) / 2).max(0));
        let kit = Kit::new()?;
        // Owned by a window never seen, it has no button.
        let owner = CreateWindowExW(extended, w!("Static"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(module()), None)?;
        let window = CreateWindowExW(extended, CLASS, PCWSTR(title.as_ptr()), style, x, y, width, height, Some(owner), None, Some(module()), None).inspect_err(|_| {
            let _ = DestroyWindow(owner);
        })?;
        let login = sys::starts_at_login();
        let panel = Panel { window, owner, kit, target: None, spots: Vec::new(), focus: None, by_keyboard: false, pressed: None, sliding: None, asking: None, refused: None, login, switched: Vec::new() };
        PANEL.set(Some(panel));
        colour_title(window);
        Ok(())
    }
}

/// A window's title bar is dark when apps are to be.
pub fn colour_title(window: HWND) {
    let dark = i32::from(sys::apps_are_dark());
    // SAFETY: a number of the size told. The other number for it is of before 2020.
    unsafe {
        if DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4).is_err() {
            let _ = DwmSetWindowAttribute(window, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19), (&raw const dark).cast(), 4);
        }
    }
}

/// The settings changed, here or elsewhere.
pub fn changed() {
    let Some(window) = with(|panel| {
        panel.redraw();
        panel.window
    }) else {
        return;
    };
    let title = wide(words(app::language(&app::settings())).title);
    // SAFETY: the text outlives the call.
    let _ = unsafe { SetWindowTextW(window, PCWSTR(title.as_ptr())) };
}

pub fn recoloured() {
    if let Some(window) = with(|panel| {
        panel.redraw();
        panel.window
    }) {
        colour_title(window);
    }
}

/// What a click, or a key, comes to: done once the panel is let go of, as it may have
/// Windows tell the panel something else.
enum Do {
    Change(Box<dyn FnOnce(&mut Settings)>),
    Login(bool),
    Code,
    About,
    Policy,
    Choose(List, D2D_RECT_F),
}

fn carry_out(what: Do) {
    match what {
        Do::Change(change) => app::update(change),
        Do::Login(on) => {
            sys::start_at_login(on);
            with(|panel| {
                panel.login = sys::starts_at_login();
                panel.redraw();
            });
        }
        Do::Code => host::show_code(),
        Do::About => host::about(),
        Do::Policy => {
            if let Some(window) = with(|panel| panel.window) {
                policy::show(window);
            }
        }
        Do::Choose(list, at) => choose(list, at),
    }
}

/// Has one of a list chosen, from a menu under it.
fn choose(list: List, at: D2D_RECT_F) {
    let now = app::settings();
    let language = app::language(&now);
    let options: Vec<(String, bool)> = match list {
        List::Sleep => SLEEP_CHOICES.iter().map(|&n| (words(language).minutes(language, n), n == now.sleep_after_minutes)).collect(),
        List::Language => LANGUAGES.iter().map(|&(which, name)| (name.to_string(), which == language)).collect(),
    };
    let Some(window) = with(|panel| panel.window) else { return };
    let scale = sys::scale_of(window) as f32;
    let mut to = POINT { x: (at.right * scale) as i32, y: ((at.bottom + 2.0) * scale) as i32 };
    // SAFETY: the menu is this function's own, over the app's own window.
    let chosen = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (i, (name, on)) in options.iter().enumerate() {
            let _ = AppendMenuW(menu, if *on { MF_CHECKED } else { MF_STRING }, i + 1, PCWSTR(wide(name).as_ptr()));
        }
        let _ = CheckMenuRadioItem(menu, 1, options.len() as u32, options.iter().position(|o| o.1).map_or(0, |i| i as u32 + 1), MF_BYCOMMAND.0);
        let _ = ClientToScreen(window, &mut to);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN, to.x, to.y, None, window, None);
        let _ = DestroyMenu(menu);
        chosen.0 as usize
    };
    let Some(i) = chosen.checked_sub(1).filter(|&i| i < options.len()) else { return };
    app::update(|s| match list {
        List::Sleep => s.sleep_after_minutes = SLEEP_CHOICES[i],
        List::Language => s.language = Some(LANGUAGES[i].0),
    });
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let at = || {
        let scale = sys::scale_of(hwnd) as f32;
        (f32::from(lparam.0 as i16) / scale, f32::from((lparam.0 >> 16) as i16) / scale)
    };
    let mut todo = None;
    // SAFETY: called by Windows with what each message comes with.
    unsafe {
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut paint);
                with(Panel::paint);
                let _ = EndPaint(hwnd, &paint);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SETCURSOR => {
                let mut to = sys::physical_cursor().unwrap_or_default();
                let _ = ScreenToClient(hwnd, &mut to);
                let scale = sys::scale_of(hwnd) as f32;
                let link = with(|panel| panel.spot_at((to.x as f32 / scale, to.y as f32 / scale)).is_some_and(Spot::is_link));
                if lparam.0 as u16 != HTCLIENT as u16 || link != Some(true) {
                    return DefWindowProcW(hwnd, message, wparam, lparam);
                }
                SetCursor(LoadCursorW(None, IDC_HAND).ok());
                return LRESULT(1);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(hwnd);
                todo = with(|panel| panel.press(at())).flatten();
            }
            WM_MOUSEMOVE => todo = with(|panel| panel.slide(at())).flatten(),
            WM_LBUTTONUP => {
                todo = with(|panel| panel.let_go(at())).flatten();
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => {
                with(|panel| (panel.pressed, panel.sliding) = (None, None));
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => match with(|panel| panel.key(VIRTUAL_KEY(wparam.0 as u16), lparam.0 as u32)) {
                Some(Some(what)) => todo = what,
                _ => return DefWindowProcW(hwnd, message, wparam, lparam),
            },
            // No beep, nor the window's own menu, for a key pressed for a shortcut.
            WM_SYSCHAR | WM_SYSKEYUP if with(|panel| panel.asking.is_some()) == Some(true) => {}
            WM_ACTIVATE => {
                let active = wparam.0 as u16 != 0;
                with(|panel| {
                    if active {
                        // Turned on or off elsewhere meanwhile, maybe.
                        panel.login = sys::starts_at_login();
                        panel.redraw();
                    } else {
                        panel.stop_asking();
                    }
                });
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            WM_TIMER if wparam.0 == TICK => {
                with(Panel::redraw);
            }
            WM_DPICHANGED => {
                let to = *(lparam.0 as *const RECT);
                with(|panel| panel.target = None);
                let _ = SetWindowPos(hwnd, None, to.left, to.top, to.right - to.left, to.bottom - to.top, SWP_NOZORDER | SWP_NOACTIVATE);
                with(Panel::redraw);
            }
            WM_CLOSE => {
                with(Panel::stop_asking);
                let _ = DestroyWindow(hwnd);
            }
            WM_NCDESTROY => {
                // Not from within itself, which it cannot be: it is let go of whole.
                let gone = PANEL.with(|panel| panel.try_borrow_mut().ok().and_then(|mut panel| panel.take()));
                if let Some(gone) = gone {
                    let _ = PostMessageW(Some(gone.owner), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
    if let Some(what) = todo {
        carry_out(what);
    }
    LRESULT(0)
}

/// How far along the slider a size is.
fn along(scale: f64) -> f32 {
    9.0 + ((scale - SCALES.0) / (SCALES.1 - SCALES.0)) as f32 * (SLIDER - 18.0)
}

/// The size so far along the slider, by its steps.
fn size_at(x: f32) -> f64 {
    let share = f64::from((x - 9.0) / (SLIDER - 18.0)).clamp(0.0, 1.0);
    stepped(SCALES.0 + share * (SCALES.1 - SCALES.0))
}

fn stepped(scale: f64) -> f64 {
    let steps = 1.0 / SCALE_STEP;
    (scale.clamp(SCALES.0, SCALES.1) * steps).round() / steps
}

/// A page's `cubic-bezier`: how far on something is, `t` of the time gone.
fn eased(t: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
    let at = |s: f64, a: f64, b: f64| 3.0 * (1.0 - s).powi(2) * s * a + 3.0 * (1.0 - s) * s * s * b + s.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..30 {
        let middle = (low + high) / 2.0;
        if at(middle, x1, x2) < t { low = middle } else { high = middle }
    }
    at(low, y1, y2)
}

fn inside(at: (f32, f32), of: &D2D_RECT_F) -> bool {
    at.0 >= of.left && at.0 < of.right && at.1 >= of.top && at.1 < of.bottom
}

impl Panel {
    fn redraw(&mut self) {
        // SAFETY: the live window.
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    fn spot_at(&self, at: (f32, f32)) -> Option<Spot> {
        self.spots.iter().find(|(_, area)| inside(at, area)).map(|&(spot, _)| spot)
    }

    fn area_of(&self, spot: Spot) -> D2D_RECT_F {
        self.spots.iter().find(|(own, _)| *own == spot).map(|&(_, area)| area).unwrap_or_default()
    }

    fn press(&mut self, at: (f32, f32)) -> Option<Do> {
        let on = self.spot_at(at);
        // Clicked elsewhere, no shortcut is asked for any more.
        if !matches!(on, Some(Spot::Shortcut(_))) {
            self.stop_asking();
        }
        (self.focus, self.by_keyboard, self.pressed) = (on, false, on);
        self.redraw();
        match on {
            Some(Spot::Size) => {
                let x = at.0 - self.area_of(Spot::Size).left;
                let off = x - along(app::settings().scale);
                // Held by its knob it does not jump; beside it, it goes there.
                self.sliding = Some(if off.abs() <= 9.0 { off } else { 0.0 });
                self.slide(at)
            }
            // A list opens as it is pressed.
            Some(Spot::List(list)) => {
                self.pressed = None;
                Some(Do::Choose(list, self.area_of(Spot::List(list))))
            }
            _ => None,
        }
    }

    fn slide(&mut self, at: (f32, f32)) -> Option<Do> {
        let to = size_at(at.0 - self.sliding? - self.area_of(Spot::Size).left);
        (to != app::settings().scale).then(|| Do::Change(Box::new(move |s| s.scale = to)))
    }

    fn let_go(&mut self, at: (f32, f32)) -> Option<Do> {
        self.sliding = None;
        let on = self.pressed.take()?;
        if self.spot_at(at) == Some(on) { self.used(on) } else { None }
    }

    /// Clicked, or used by its key.
    fn used(&mut self, spot: Spot) -> Option<Do> {
        self.redraw();
        match spot {
            Spot::Size => None,
            Spot::Switch(Switch::Login) => Some(Do::Login(!self.login)),
            Spot::Switch(which) => Some(Do::Change(Box::new(move |s| {
                let on = match which {
                    Switch::OnTop => &mut s.always_on_top,
                    Switch::Lock => &mut s.lock_position,
                    Switch::Through => &mut s.click_through,
                    Switch::FullScreen | Switch::Login => &mut s.hide_in_full_screen,
                };
                *on = !*on;
            }))),
            Spot::Music(music) => Some(Do::Change(Box::new(move |s| s.music = music))),
            Spot::Place(place) => Some(Do::Change(Box::new(move |s| s.icon_place = place))),
            Spot::List(list) => Some(Do::Choose(list, self.area_of(spot))),
            Spot::Code => Some(Do::Code),
            Spot::About => Some(Do::About),
            Spot::Policy => Some(Do::Policy),
            Spot::Shortcut(action) => {
                let again = self.asking == Some(action);
                self.stop_asking();
                if !again {
                    self.asking = Some(action);
                    // None is listened for meanwhile, for any key to be heard.
                    host::listen_to_none();
                }
                None
            }
        }
    }

    fn stop_asking(&mut self) {
        if self.asking.take().is_some() {
            self.refused = None;
            host::listen(&app::settings().shortcuts);
            self.redraw();
        }
    }

    /// A key pressed. None: it is not for this window to act on.
    fn key(&mut self, key: VIRTUAL_KEY, how: u32) -> Option<Option<Do>> {
        // SAFETY: a plain query.
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0.into()) } < 0;
        let repeated = how & 1 << 30 != 0;
        if let Some(action) = self.asking {
            if !repeated {
                self.heard(action, key, how, Modifiers { ctrl: down(VK_CONTROL), alt: down(VK_MENU), shift: down(VK_SHIFT), win: down(VK_LWIN) || down(VK_RWIN) });
            }
            return Some(None);
        }
        if key == VK_TAB && !down(VK_CONTROL) && !down(VK_MENU) {
            let count = self.spots.len();
            let now = self.focus.and_then(|focus| self.spots.iter().position(|&(spot, _)| spot == focus));
            let next = match (now, down(VK_SHIFT)) {
                (None, false) => 0,
                (None, true) => count.checked_sub(1)?,
                (Some(i), false) => (i + 1) % count,
                (Some(i), true) => (i + count - 1) % count,
            };
            (self.focus, self.by_keyboard) = (self.spots.get(next).map(|&(spot, _)| spot), true);
            self.redraw();
            return Some(None);
        }
        let focus = self.focus?;
        let used = matches!(key, VK_SPACE | VK_RETURN) || (matches!(focus, Spot::List(_)) && matches!(key, VK_DOWN | VK_UP));
        if used && !down(VK_MENU) {
            self.by_keyboard = true;
            return Some(if repeated { None } else { self.used(focus) });
        }
        if focus == Spot::Size {
            let now = app::settings().scale;
            let to = stepped(match key {
                VK_LEFT | VK_DOWN => now - SCALE_STEP,
                VK_RIGHT | VK_UP => now + SCALE_STEP,
                VK_PRIOR => now + 2.0 * SCALE_STEP,
                VK_NEXT => now - 2.0 * SCALE_STEP,
                VK_HOME => SCALES.0,
                VK_END => SCALES.1,
                _ => return None,
            });
            self.by_keyboard = true;
            self.redraw();
            return Some((to != now).then(|| Do::Change(Box::new(move |s: &mut Settings| s.scale = to)) as Do));
        }
        None
    }

    /// A key pressed while a shortcut is asked for.
    fn heard(&mut self, action: Action, key: VIRTUAL_KEY, how: u32, held: Modifiers) {
        let code = how >> 16 & 0xff | if how & 1 << 24 != 0 { 0xE000 } else { 0 };
        let shortcut = match keys::pressed(keys::key_at(code), key == VK_ESCAPE, matches!(key, VK_BACK | VK_DELETE), held) {
            Pressed::Cancel => return self.stop_asking(),
            Pressed::Clear => None,
            Pressed::Shortcut(shortcut) => Some(shortcut),
            Pressed::Nothing => {
                // A key by itself, not a modifier on its way to one.
                if !matches!(key, VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_LWIN | VK_RWIN | VK_CAPITAL) {
                    self.refused = Some(Refused::Invalid);
                    self.redraw();
                }
                return;
            }
        };
        match host::set_shortcut(action, shortcut) {
            Ok(()) => (self.asking, self.refused) = (None, None),
            Err(why) => {
                self.refused = Some(why);
                // Trying it had the others listened for again: not yet.
                host::listen_to_none();
            }
        }
        self.redraw();
    }

    fn paint(&mut self) {
        match self.draw() {
            Ok(()) => {}
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => {
                self.target = None;
                self.redraw();
            }
            Err(e) => eprintln!("MonaPet: could not draw the settings: {e}"),
        }
    }

    fn draw(&mut self) -> Result<()> {
        let scale = sys::scale_of(self.window) as f32;
        let target = match &self.target {
            Some(target) => target.clone(),
            None => {
                let mut client = RECT::default();
                // SAFETY: plain calls on the live window.
                let made = unsafe {
                    GetClientRect(self.window, &mut client)?;
                    // Drawn by the processor: there is little to it, and nothing of it is
                    // left on the card once the window closes.
                    let how = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, dpiX: 96.0 * scale, dpiY: 96.0 * scale, ..Default::default() };
                    let on = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.window, pixelSize: D2D_SIZE_U { width: client.right as u32, height: client.bottom as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                    self.kit.shapes.CreateHwndRenderTarget(&how, &on)?
                };
                self.target.insert(made).clone()
            }
        };
        let settings = app::settings();
        let theme = Theme::of(sys::apps_are_dark());
        self.follow_switches(&settings);
        // SAFETY: drawn between the two.
        unsafe {
            target.BeginDraw();
            target.SetTextAntialiasMode(if scale >= 1.5 { D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE } else { D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE });
            target.Clear(Some(&theme.back));
        }
        let mut sheet = Sheet {
            words: words(app::language(&settings)),
            language: app::language(&settings),
            taken: app::taken(),
            theme,
            spots: Vec::new(),
            edge: 0.0,
            painter: Painter { kit: &mut self.kit, on: &target },
            settings: &settings,
            asking: self.asking,
            refused: self.refused,
            switched: &self.switched,
        };
        let drawn = sheet.draw();
        let spots = std::mem::take(&mut sheet.spots);
        let ringed = self.focus.filter(|_| self.by_keyboard).and_then(|focus| spots.iter().find(|(spot, _)| *spot == focus));
        let ring = ringed.map_or(Ok(()), |&(spot, at)| {
            let radius = match spot {
                Spot::Switch(_) => 12.0,
                Spot::Shortcut(_) => 10.0,
                _ => 0.0,
            };
            sheet.painter.edge(rounded(inset(at, -3.0), if radius > 0.0 { radius + 3.0 } else { 2.0 }), theme.ink, 2.0)
        });
        // SAFETY: as above.
        unsafe { target.EndDraw(None, None)? };
        self.spots = spots;
        // On till every switch has gone over.
        let moving = self.switched.iter().any(|(_, _, since)| sys::now() - since < SWITCHING + 20.0);
        // SAFETY: a timer of the live window's own.
        unsafe {
            if moving {
                SetTimer(Some(self.window), TICK, 10, None);
            } else {
                let _ = KillTimer(Some(self.window), TICK);
            }
        }
        drawn.and(ring)
    }

    /// Notes which switches have gone over, and when.
    fn follow_switches(&mut self, settings: &Settings) {
        for which in [Switch::OnTop, Switch::Lock, Switch::Through, Switch::FullScreen, Switch::Login] {
            let on = is_on(settings, self.login, which);
            match self.switched.iter_mut().find(|(own, ..)| *own == which) {
                Some(was) if was.1 != on => (was.1, was.2) = (on, sys::now()),
                Some(_) => {}
                None => self.switched.push((which, on, f64::NEG_INFINITY)),
            }
        }
    }
}

/// The page being drawn.
struct Sheet<'a> {
    words: &'static Words,
    language: Language,
    taken: Vec<Action>,
    theme: &'static Theme,
    spots: Vec<(Spot, D2D_RECT_F)>,
    /// How wide the edges of the cards and the lines between are.
    edge: f32,
    painter: Painter<'a>,
    settings: &'a Settings,
    asking: Option<Action>,
    refused: Option<Refused>,
    switched: &'a [(Switch, bool, f64)],
}

impl Sheet<'_> {
    fn draw(&mut self) -> Result<()> {
        use Badge::*;
        let w = self.words;
        self.edge = self.painter.hairline(1.0);
        let (left, right) = (24.0, 24.0 + CARD + 18.0);

        let mut y = self.card(left, 26.0, 5, Icon::Screen, Blue, w.display)?;
        let middle = self.line(left, &mut y, Icon::Size, Peach, w.size)?;
        self.slider(left, middle)?;
        for (icon, badge, name, which) in [(Icon::Pin, Pink, w.on_top, Switch::OnTop), (Icon::Lock, Matcha, w.lock, Switch::Lock), (Icon::Through, Yellow, w.through, Switch::Through), (Icon::Full, Lav, w.full_screen, Switch::FullScreen)] {
            let middle = self.line(left, &mut y, icon, badge, name)?;
            self.switch(left, middle, which)?;
        }
        let mut y = self.card(left, y + self.edge + 18.0, 2, Icon::Paw, Mint, w.behaviour)?;
        let middle = self.line(left, &mut y, Icon::Dance, Lav, w.music)?;
        self.choices(left, middle, &TO_MUSIC.map(Spot::Music), &w.to_music, TO_MUSIC.iter().position(|&m| m == self.settings.music))?;
        let middle = self.line(left, &mut y, Icon::Moon, Blue, w.sleep)?;
        let delays: Vec<String> = SLEEP_CHOICES.iter().map(|&n| w.minutes(self.language, n)).collect();
        let chosen = SLEEP_CHOICES.iter().position(|&n| n == self.settings.sleep_after_minutes).unwrap_or(0);
        self.list(left, middle, List::Sleep, &delays, chosen)?;
        let foot = y + self.edge + 22.0 + 7.5;

        let mut y = self.card(right, 26.0, 4, Icon::Keys, Lav, w.shortcuts)?;
        for (icon, badge, name, action) in [(Icon::Hide, Hush, w.visible, Action::Visible), (Icon::Through, Yellow, w.through, Action::ClickThrough), (Icon::Sit, Mint, w.sit, Action::Sit), (Icon::Dance, Lav, w.next_music, Action::Music)] {
            let middle = self.line(right, &mut y, icon, badge, name)?;
            self.shortcut(right, middle, action)?;
        }
        let mut y = self.card(right, y + self.edge + 18.0, 3, Icon::Gear, Yellow, w.general)?;
        let middle = self.line(right, &mut y, Icon::Power, Blue, w.login)?;
        self.switch(right, middle, Switch::Login)?;
        let middle = self.line(right, &mut y, Icon::Dock, Lav, w.place)?;
        self.choices(right, middle, &PLACES.map(Spot::Place), &w.places, PLACES.iter().position(|&p| p == self.settings.icon_place))?;
        let middle = self.line(right, &mut y, Icon::Lang, Mint, w.language)?;
        let names = LANGUAGES.map(|(_, name)| name.to_string());
        self.list(right, middle, List::Language, &names, LANGUAGES.iter().position(|l| l.0 == self.language).unwrap_or(0))?;

        let version = format!("MonaPet {}", app::VERSION);
        let between = "\u{2002}|\u{2002}";
        let parts = [(version.as_str(), Some(Spot::Code)), (between, None), (policy::name(self.language), Some(Spot::Policy)), (between, None), (w.about, Some(Spot::About))];
        let mut lines = Vec::new();
        for (words, spot) in parts {
            let line = self.text(words, 12.0, 400)?;
            lines.push((if spot.is_some() { line.underlined() } else { line }, spot));
        }
        let mut x = (SIZE.0 - lines.iter().map(|(line, _)| line.width).sum::<f32>()) / 2.0;
        for (line, spot) in &lines {
            self.painter.words(line, x, foot, self.theme.text_soft)?;
            if let Some(spot) = *spot {
                self.spots.push((spot, area(x, foot - 7.5, line.width, 15.0)));
            }
            x += line.width;
        }
        Ok(())
    }

    fn text(&self, text: &str, size: f32, weight: i32) -> Result<Line> {
        self.painter.kit.line(text, set_in(size, weight))
    }

    /// A card with room for so many lines, and its head. Returns where the lines begin.
    fn card(&mut self, x: f32, y: f32, lines: u8, icon: Icon, badge: Badge, name: &str) -> Result<f32> {
        let top = y + self.edge;
        self.painter.boxed(area(x, y, CARD, HEAD + f32::from(lines) * LINE + 2.0 * self.edge), 18.0, self.theme.card, self.theme.card_edge, self.edge)?;
        let left = x + self.edge + 16.0;
        self.painter.badge(icon, self.theme.badge(badge), area(left, top + 11.0, 38.0, 38.0), 17.0, 30.0)?;
        let name = self.text(name, 17.0, 700)?;
        self.painter.words(&name, left + 50.0, top + HEAD / 2.0, self.theme.text)?;
        Ok(top + HEAD)
    }

    /// The right end of a card's lines.
    fn end(&self, x: f32) -> f32 {
        x + CARD - self.edge - 16.0
    }

    /// A line of a card, and what it is about. Returns where its middle is.
    fn line(&mut self, x: f32, y: &mut f32, icon: Icon, badge: Badge, name: &str) -> Result<f32> {
        let (left, top) = (x + self.edge + 16.0, *y);
        *y += LINE;
        self.painter.fill(rounded(area(left, top, self.end(x) - left, self.edge), 0.0), self.theme.line)?;
        let middle = top + self.edge + (LINE - self.edge) / 2.0;
        self.painter.badge(icon, self.theme.badge(badge), area(left, middle - 17.0, 34.0, 34.0), 15.3, 27.0)?;
        let name = self.text(name, 14.0, 500)?;
        self.painter.words(&name, left + 46.0, middle, self.theme.text)?;
        Ok(middle)
    }

    fn slider(&mut self, x: f32, middle: f32) -> Result<()> {
        let (end, scale) = (self.end(x), self.settings.scale);
        let left = end - 52.0 - SLIDER;
        let knob = left + along(scale);
        let theme = self.theme;
        self.painter.fill(rounded(area(left, middle - 1.0, SLIDER, 2.0), 1.0), theme.off)?;
        self.painter.fill(rounded(area(left, middle - 1.0, knob - left, 2.0), 1.0), theme.ink)?;
        let round = |x: f32, y: f32, r: f32| rounded(area(x - r, y - r, 2.0 * r, 2.0 * r), r);
        self.painter.fill(round(knob, middle, 12.0), theme.card)?;
        self.painter.fill(round(knob, middle, 9.0), theme.ink)?;
        // A dot where the pet is as big as it first was.
        self.painter.fill(round(left + along(FIRST), middle + 15.0, 2.0), theme.text_soft)?;
        let percent = self.text(&format!("{}%", (scale * 100.0).round()), 13.0, 500)?;
        self.painter.words(&percent, end - percent.width, middle, theme.text_soft)?;
        self.spots.push((Spot::Size, area(left, middle - 18.0, SLIDER, 36.0)));
        Ok(())
    }

    fn switch(&mut self, x: f32, middle: f32, which: Switch) -> Result<()> {
        let at = area(self.end(x) - 42.0, middle - 12.0, 42.0, 24.0);
        let (_, on, since) = self.switched.iter().find(|(own, ..)| *own == which).copied().unwrap_or((which, false, f64::NEG_INFINITY));
        let gone = ((sys::now() - since) / SWITCHING).clamp(0.0, 1.0);
        let towards = |t: f64| (if on { t } else { 1.0 - t }) as f32;
        // The knob goes a little too far, and back.
        let (colour, knob) = (towards(eased(gone, [0.25, 0.1, 0.25, 1.0])), towards(eased(gone, [0.3, 1.4, 0.6, 1.0])));
        let between = |a: D2D1_COLOR_F, b: D2D1_COLOR_F| D2D1_COLOR_F { r: a.r + (b.r - a.r) * colour, g: a.g + (b.g - a.g) * colour, b: a.b + (b.b - a.b) * colour, a: 1.0 };
        self.painter.fill(rounded(at, 12.0), between(self.theme.off, self.theme.ink))?;
        let round = rounded(area(at.left + 3.0 + 18.0 * knob, at.top + 3.0, 18.0, 18.0), 9.0);
        self.painter.shadow(round, 1.0, 2.0, rgba(0, 0.2))?;
        // White, off; as the card is, on, at once.
        self.painter.fill(round, if on { self.theme.card } else { rgb(0xffffff) })?;
        self.spots.push((Spot::Switch(which), at));
        Ok(())
    }

    fn choices(&mut self, x: f32, middle: f32, spots: &[Spot], names: &[&str], chosen: Option<usize>) -> Result<()> {
        let mut lines = Vec::new();
        for (i, name) in names.iter().enumerate() {
            lines.push(self.text(name, 14.0, if chosen == Some(i) { 700 } else { 500 })?);
        }
        let mut left = self.end(x) - lines.iter().map(|line| line.width).sum::<f32>() - 18.0 * (lines.len() - 1) as f32;
        for (i, line) in lines.iter().enumerate() {
            let on = chosen == Some(i);
            self.painter.words(line, left, middle, if on { self.theme.text } else { self.theme.text_soft })?;
            if on {
                self.painter.fill(rounded(area(left, middle + 12.0, line.width, 3.0), 1.5), self.theme.ink)?;
            }
            self.spots.push((spots[i], area(left, middle - 16.0, line.width, 32.0)));
            left += line.width + 18.0;
        }
        Ok(())
    }

    fn list(&mut self, x: f32, middle: f32, list: List, names: &[String], chosen: usize) -> Result<()> {
        let end = self.end(x);
        let mut widest = 0.0f32;
        for name in names {
            widest = widest.max(self.text(name, 14.0, 600)?.width);
        }
        let name = self.text(&names[chosen], 14.0, 600)?;
        self.painter.words(&name, end - 20.0 - name.width, middle, self.theme.text)?;
        let (left, top) = (f64::from(end) - 10.0, f64::from(middle) - 3.0);
        let mark = self.painter.kit.outline(&[Step::Move([left + 1.0, top + 1.0]), Step::Line([left + 5.0, top + 5.0]), Step::Line([left + 9.0, top + 1.0])])?;
        let round = self.painter.kit.stroke(true, true, None)?;
        // SAFETY: drawn between `BeginDraw` and `EndDraw`.
        unsafe { self.painter.on.DrawGeometry(&mark, &self.painter.brush(self.theme.text)?, 1.8, &round) };
        self.spots.push((Spot::List(list), area(end - 20.0 - widest, middle - 16.0, widest + 20.0, 32.0)));
        Ok(())
    }

    fn shortcut(&mut self, x: f32, middle: f32, action: Action) -> Result<()> {
        let asking = self.asking == Some(action);
        let key = action.of(&self.settings.shortcuts);
        let shown = match key {
            _ if asking => self.words.ask.to_string(),
            Some(key) => keys::shown(key),
            None => self.words.none.to_string(),
        };
        let plain = asking || key.is_none();
        let line = if plain { self.text(&shown, 12.0, 500)? } else { self.text(&shown, 13.0, 600)? };
        let width = line.width + 24.0;
        let at = area(self.end(x) - width, middle - 16.0, width, 32.0);
        if asking {
            self.painter.fill(rounded(inset(at, -2.0), 12.0), self.theme.ink)?;
        }
        self.painter.fill(rounded(at, 10.0), self.theme.well)?;
        self.painter.words(&line, at.left + 12.0, middle, if plain { self.theme.text_soft } else { self.theme.text })?;
        let wrong = match self.refused.filter(|_| asking) {
            Some(Refused::Invalid) => self.words.invalid,
            Some(Refused::Used) => self.words.used,
            Some(Refused::Taken) => self.words.taken,
            None if !asking && self.taken.contains(&action) => self.words.taken,
            None => "",
        };
        if !wrong.is_empty() {
            let line = self.text(wrong, 11.5, 500)?;
            self.painter.words(&line, at.left - 10.0 - line.width, middle, self.theme.bad)?;
        }
        self.spots.push((Spot::Shortcut(action), at));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_goes_by_its_steps() {
        for i in 5..=20 {
            let scale = f64::from(i) / 10.0;
            assert_eq!(size_at(along(scale)), scale);
        }
        assert_eq!((size_at(-50.0), size_at(500.0)), (0.5, 2.0));
        assert_eq!((stepped(1.0 + SCALE_STEP), stepped(2.1)), (1.1, 2.0));
    }

    #[test]
    fn eased_it_begins_and_ends_where_it_should() {
        for curve in [[0.25, 0.1, 0.25, 1.0], [0.3, 1.4, 0.6, 1.0]] {
            assert!(eased(0.0, curve).abs() < 1e-6 && (eased(1.0, curve) - 1.0).abs() < 1e-6);
        }
        assert!(eased(0.5, [0.3, 1.4, 0.6, 1.0]) > 1.0);
    }
}
