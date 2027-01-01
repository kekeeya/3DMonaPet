//! The row of buttons that comes up at the pet's feet when it is clicked, in a small
//! window of its own: lock its place, stand, sit, what it does to music, hide,
//! settings. Under its feet, or over its head where there is no room below.
//!
//! The window takes the mouse only over the buttons. The cursor is followed while
//! they are up (Windows does not tell a window it goes through), and they are put
//! away once left alone, or something else is clicked.

use super::card::{Card, Sheet};
use super::home::{Event, happened};
use super::paint::{Badge, Colour, Kit, Painter, Theme, area, rgba, rounded, set_in};
use super::{app, glass, sys};
use crate::app::icons::Icon;
use crate::app::placement::{self, Rect};
use crate::app::settings::{Language, Music};
use crate::app::words::words;
use crate::core::math::V2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};
use windows_numerics::Matrix3x2;

/// The row: how big it is, and the room round it in its window, for shadows, and
/// names above or below.
const ROW: (f64, f64) = (339.0, 48.0);
const ROUND: (f64, f64) = (24.0, 36.0);
const SIDE: f32 = 48.0;

/// Left alone this long, in milliseconds, they go.
const LEFT_ALONE: f64 = 4000.0;
const EVERY: f64 = 16.0;
/// How long they take to fade in or out; and when, after, the window goes.
const FADE: f64 = 150.0;
const GONE_AFTER: f64 = 160.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Lock,
    Stand,
    Sit,
    Music,
    Hide,
    Settings,
}

/// Each, and where it is along the row.
const ALL: [(Button, f32); 6] = [(Button::Lock, 0.0), (Button::Stand, 61.0), (Button::Sit, 115.0), (Button::Music, 176.0), (Button::Hide, 237.0), (Button::Settings, 291.0)];

/// How things are, as far as the buttons show it.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    dark: bool,
    language: Language,
    locked: bool,
    sitting: bool,
    music: Music,
    above: bool,
    over: Option<Button>,
    down: bool,
}

/// The buttons, up.
struct Up {
    /// Where the row is, on the screen.
    row: Rect,
    above: bool,
    /// When they came up, or the cursor was last over them.
    minded: f64,
}

pub struct Buttons {
    window: Option<HWND>,
    sheet: Option<Sheet>,
    up: Option<Up>,
    shown: Option<Look>,
    /// The cursor is over the row; over which button; and on which it was pressed.
    over_row: bool,
    over: Option<Button>,
    pressed_on: Option<Button>,
    /// How long ago the mouse was last pressed, as last seen: less long ago than that,
    /// it has been pressed again.
    pressed_ago: f64,
    /// Since when they fade, from how opaque, and to.
    fade: (f64, f32, f32),
    next: f64,
    /// When the window goes, faded out.
    gone_at: Option<f64>,
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: called by Windows with what each message comes with.
    unsafe {
        let at = || {
            let scale = sys::scale();
            V2 { x: f64::from(lparam.0 as i16) / scale - ROUND.0, y: f64::from((lparam.0 >> 16) as i16) / scale - ROUND.1 }
        };
        match message {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN => happened(Event::ButtonPressed(at())),
            WM_LBUTTONUP => happened(Event::ButtonReleased(at())),
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// The button at a place on the row, if any.
fn button_at(at: V2) -> Option<Button> {
    let (x, y) = (at.x as f32, at.y as f32);
    ALL.iter().find(|&&(_, left)| x >= left && x < left + SIDE && (0.0..SIDE).contains(&y)).map(|&(button, _)| button)
}

impl Buttons {
    pub fn new() -> Buttons {
        Buttons { window: None, sheet: None, up: None, shown: None, over_row: false, over: None, pressed_on: None, pressed_ago: 0.0, fade: (0.0, 0.0, 0.0), next: 0.0, gone_at: None }
    }

    /// The pet was clicked: they come up, or go if they are up. Its feet are at (`x`,
    /// `feet`) in its window, and the top of its head is at `head`.
    pub fn toggle(&mut self, card: &Card, kit: &mut Kit, x: f64, feet: f64, head: f64) -> Result<()> {
        if self.up.is_some() {
            self.hide(card);
            return Ok(());
        }
        let Some(pet) = sys::pet_frame() else { return Ok(()) };
        let (x, feet, head) = (pet.x + x, pet.y + feet, pet.y + head);
        let on = placement::area_of(&sys::work_areas(), x, feet).unwrap_or(pet);
        let (row_x, row_y, above) = placement::row_spot(ROW, x, feet, head, on);
        let to = |v: f64| sys::round(v * sys::scale());
        let (at, size) = ((to(row_x - ROUND.0), to(row_y - ROUND.1)), (to(ROW.0 + 2.0 * ROUND.0), to(ROW.1 + 2.0 * ROUND.1)));
        let window = match self.window {
            Some(window) => window,
            None => *self.window.insert(glass::make(w!("MonaPetButtons"), w!("MonaPet buttons"), Some(procedure), at, size)?),
        };
        // SAFETY: the app's own live window.
        unsafe { SetWindowPos(window, None, at.0, at.1, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE)? };
        let size = (size.0 as u32, size.1 as u32);
        match &mut self.sheet {
            Some(sheet) => sheet.resize(size)?,
            None => self.sheet = Some(Sheet::new(card, window, size)?),
        }
        let now = sys::now();
        self.up = Some(Up { row: Rect { x: row_x, y: row_y, width: ROW.0, height: ROW.1 }, above, minded: now });
        (self.shown, self.over_row, self.over, self.pressed_on, self.pressed_ago) = (None, false, None, None, 0.0);
        (self.next, self.gone_at) = (now + EVERY, None);
        self.draw(card, kit)?;
        self.fade_to(card, 1.0)?;
        glass::show(window, true);
        // Over the pet, whichever of the two was in front.
        glass::layer(window, true);
        happened(Event::ButtonsUp(true));
        Ok(())
    }

    /// Puts them away, if they are up.
    pub fn hide(&mut self, card: &Card) {
        if self.up.take().is_none() {
            return;
        }
        happened(Event::ButtonsUp(false));
        (self.over_row, self.over, self.pressed_on) = (false, None, None);
        if let Some(window) = self.window {
            glass::let_through(window, true);
        }
        // Faded out first, unless they come up again meanwhile.
        let _ = self.fade_to(card, 0.0);
        self.gone_at = Some(sys::now() + GONE_AFTER);
    }

    fn fade_to(&mut self, card: &Card, to: f32) -> Result<()> {
        let (since, from, last) = self.fade;
        let t = ((sys::now() - since) / FADE).clamp(0.0, 1.0) as f32;
        let now = from + (last - from) * t * (1.724 + t * (-0.448 - t * 0.276));
        self.fade = (sys::now(), now, to);
        self.sheet.as_ref().map_or(Ok(()), |sheet| sheet.fade(card, now, to, (FADE / 1000.0) as f32))
    }

    pub fn is_up(&self) -> bool {
        self.up.is_some()
    }

    /// When they are next to be seen to.
    pub fn next(&self) -> Option<f64> {
        self.up.as_ref().map(|_| self.next).or(self.gone_at)
    }

    /// Follows the cursor, and sees whether they are left alone. `over_pet`: the cursor
    /// is over the pet.
    pub fn tend(&mut self, card: &Card, kit: &mut Kit, over_pet: bool) -> Result<()> {
        let now = sys::now();
        let (Some(window), Some(up)) = (self.window, &mut self.up) else {
            if self.gone_at.is_some_and(|at| at <= now) {
                self.gone_at = None;
                self.window.inspect(|&window| glass::show(window, false));
                // Nothing is kept for them while they are not there.
                self.clear();
            }
            return Ok(());
        };
        if now < self.next {
            return Ok(());
        }
        self.next = now + EVERY;
        let Some(cursor) = sys::cursor() else { return Ok(()) };
        let at = V2 { x: cursor.x - up.row.x, y: cursor.y - up.row.y };
        let over = at.x >= 0.0 && at.y >= 0.0 && at.x < up.row.width && at.y < up.row.height;
        if over != self.over_row {
            self.over_row = over;
            glass::let_through(window, !over);
        }
        self.over = button_at(at).filter(|_| over);
        if over {
            up.minded = now;
            return self.draw(card, kit);
        }
        let ago = sys::seconds_since_press();
        let pressed = ago < self.pressed_ago;
        self.pressed_ago = ago;
        // A click on the pet is the pet's own to act on.
        if now - up.minded > LEFT_ALONE || (pressed && !over_pet) {
            self.hide(card);
            return Ok(());
        }
        self.draw(card, kit)
    }

    pub fn pressed(&mut self, card: &Card, kit: &mut Kit, at: V2) -> Result<()> {
        (self.over, self.pressed_on) = (button_at(at), button_at(at));
        self.draw(card, kit)
    }

    pub fn released(&mut self, card: &Card, kit: &mut Kit, at: V2) -> Result<()> {
        self.over = button_at(at);
        let on = self.pressed_on.take().filter(|&on| self.over == Some(on));
        self.draw(card, kit)?;
        match on {
            Some(Button::Lock) => app::update(|s| s.lock_position = !s.lock_position),
            Some(Button::Stand) => app::sit(false),
            Some(Button::Sit) => app::sit(true),
            Some(Button::Music) => app::update(|s| s.music = s.music.next()),
            Some(Button::Hide) => app::set_visible(false),
            Some(Button::Settings) => {
                self.hide(card);
                app::open_settings();
            }
            None => {}
        }
        Ok(())
    }

    /// Lets go of all there is on the card.
    pub fn clear(&mut self) {
        (self.sheet, self.shown) = (None, None);
    }

    pub fn window(&self) -> Option<HWND> {
        self.window
    }

    /// Draws them, if they are up and look otherwise than when last drawn.
    pub fn draw(&mut self, card: &Card, kit: &mut Kit) -> Result<()> {
        let (Some(sheet), Some(up)) = (&self.sheet, &self.up) else { return Ok(()) };
        let settings = app::settings();
        let look = Look {
            dark: sys::apps_are_dark(),
            language: app::language(&settings),
            locked: settings.lock_position,
            sitting: app::is_sitting(),
            music: settings.music,
            above: up.above,
            over: self.over,
            down: self.over.is_some() && self.over == self.pressed_on,
        };
        if self.shown == Some(look) {
            return Ok(());
        }
        let on = card.painter()?;
        let scale = sys::scale() as f32;
        sheet.paint(&on, scale, |on| {
            // SAFETY: drawn between `BeginDraw` and `EndDraw`.
            unsafe {
                on.Clear(None);
                on.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            }
            row(&mut Painter { kit, on }, &look)
        })?;
        sheet.show()?;
        self.shown = Some(look);
        Ok(())
    }
}

/// What a button is drawn with, and its name.
fn drawn(button: Button, look: &Look) -> (Icon, Badge, &'static str, bool) {
    let words = words(look.language);
    match button {
        Button::Lock => (Icon::Lock, Badge::Matcha, words.button_lock, look.locked),
        Button::Stand => (Icon::Stand, Badge::Sky, words.button_stand, !look.sitting),
        Button::Sit => (Icon::Sit, Badge::Mint, words.button_sit, look.sitting),
        Button::Music => {
            let (icon, badge, i) = match look.music {
                Music::Dance => (Icon::Dance, Badge::Lav, 0),
                Music::Sway => (Icon::Nod, Badge::Lav, 1),
                Music::Off => (Icon::Off, Badge::Gray, 2),
            };
            (icon, badge, words.button_music[i], look.music != Music::Off)
        }
        Button::Hide => (Icon::Hide, Badge::Hush, words.button_hide, false),
        Button::Settings => (Icon::Gear, Badge::Sun, words.button_settings, false),
    }
}

const SHADOW: Colour = rgba(0x1e193c, 0.2);
const NAME_SHADOW: Colour = rgba(0x1e193c, 0.15);

fn row(painter: &mut Painter, look: &Look) -> Result<()> {
    let theme = Theme::of(look.dark);
    let (left, top) = (painter.whole(ROUND.0 as f32), painter.whole(ROUND.1 as f32));
    let (thin, thick, hair) = (painter.hairline(1.5), painter.hairline(2.0), painter.hairline(1.0));
    for (button, x) in ALL {
        let (icon, badge, _, on) = drawn(button, look);
        let over = look.over == Some(button);
        let at = area(left + x, top, SIDE, SIDE);
        painter.shadow(rounded(at, 21.5), 4.0, 10.0, SHADOW)?;
        let back = if on || over { theme.button_over } else { theme.button };
        painter.boxed(at, 21.5, back, if on { theme.accent } else { theme.button_edge }, if on { thick } else { thin })?;
        let was = painter.moved(if over && look.down { Matrix3x2::scale_around(0.93, 0.93, windows_numerics::Vector2 { X: at.left + SIDE / 2.0, Y: at.top + SIDE / 2.0 }) } else { Matrix3x2::identity() });
        painter.badge(icon, theme.badge(badge), area(at.left + 4.0, at.top + 4.0, 40.0, 40.0), 18.0, 33.0)?;
        painter.back_to(was);
    }
    // The name of the one the cursor is on, over all the rest.
    let Some((button, x)) = ALL.into_iter().find(|&(button, _)| look.over == Some(button)) else { return Ok(()) };
    let (_, _, name, on) = drawn(button, look);
    let line = painter.kit.line(name, set_in(12.0, 600))?;
    let (width, height) = (line.width + 2.0 * (9.0 + hair), 15.0 + 2.0 * (3.0 + hair));
    let border = if on { thick } else { thin };
    let y = if look.above { SIDE - border - 53.0 - height } else { border + 53.0 };
    let at = area(left + x + SIDE / 2.0 - width / 2.0, top + y, width, height);
    painter.shadow(rounded(at, 9.0), 2.0, 6.0, NAME_SHADOW)?;
    painter.boxed(at, 9.0, theme.button, theme.button_edge, hair)?;
    painter.words(&line, at.left + hair + 9.0, (at.top + at.bottom) / 2.0, theme.button_text)
}
