//! The row of buttons that comes up at the pet's feet when it is clicked, in a small
//! window of its own: lock its place, stand, sit, what it does to music, hide,
//! settings. Under its feet, or over its head where there is no room below.
//!
//! The window takes the mouse only over the buttons. The cursor is followed while
//! they are up (macOS does not tell a window it goes through), and they are put away
//! once left alone, or something else is clicked.

use super::dust::{image, quietly};
use super::glass::{self, Glass, Which};
use super::home::{Event, Mouse, happened};
use super::paint::{Badge, Colour, Kit, Painter, Theme, area, drawn, line, rgba, set_in};
use super::{app, sys};
use crate::app::icons::Icon;
use crate::app::placement::{self, Rect};
use crate::app::settings::{Language, Music};
use crate::app::words::words;
use crate::core::math::V2;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGContext, CGImageAlphaInfo, CGImageByteOrderInfo};
use objc2_foundation::{NSNumber, ns_string};
use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, kCAMediaTimingFunctionEaseOut};

/// The row: how big it is, and the room round it in its window, for shadows, and
/// names above or below.
const ROW: (f64, f64) = (339.0, 48.0);
const ROUND: (f64, f64) = (24.0, 36.0);
const SIDE: f64 = 48.0;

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
const ALL: [(Button, f64); 6] = [(Button::Lock, 0.0), (Button::Stand, 61.0), (Button::Sit, 115.0), (Button::Music, 176.0), (Button::Hide, 237.0), (Button::Settings, 291.0)];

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
    /// Where the row is, on the screen, and how many pixels a point is there.
    row: Rect,
    scale: f64,
    above: bool,
    /// When they came up, or the cursor was last over them.
    minded: f64,
}

#[derive(Default)]
pub struct Buttons {
    window: Option<(Retained<Glass>, Retained<CALayer>)>,
    up: Option<Up>,
    shown: Option<Look>,
    kit: Kit,
    /// The cursor is over the row; over which button; and on which it was pressed.
    over_row: bool,
    over: Option<Button>,
    pressed_on: Option<Button>,
    /// How long ago the mouse was last pressed, as last seen: less long ago than that,
    /// it has been pressed again.
    pressed_ago: f64,
    next: f64,
    /// When the window goes, faded out.
    gone_at: Option<f64>,
}

/// The button at a place on the row, if any.
fn button_at(at: V2) -> Option<Button> {
    ALL.iter().find(|&&(_, left)| at.x >= left && at.x < left + SIDE && (0.0..SIDE).contains(&at.y)).map(|&(button, _)| button)
}

impl Buttons {
    /// The pet, its window at `pet`, was clicked: they come up, or go if they are up.
    /// Its feet are at (`x`, `feet`) in its window, and the top of its head at `head`.
    pub fn toggle(&mut self, pet: Rect, scale: f64, over_full_screen: bool, x: f64, feet: f64, head: f64) {
        if self.up.is_some() {
            return self.hide();
        }
        let (x, feet, head) = (pet.x + x, pet.y + feet, pet.y + head);
        let on = placement::area_of(&sys::work_areas(), x, feet).unwrap_or(pet);
        let (row_x, row_y, above) = placement::row_spot(ROW, x, feet, head, on);
        let whole = |v: f64| (v * scale).round() / scale;
        let row = Rect { x: whole(row_x), y: whole(row_y), width: ROW.0, height: ROW.1 };
        let at = Rect { x: row.x - ROUND.0, y: row.y - ROUND.1, width: ROW.0 + 2.0 * ROUND.0, height: ROW.1 + 2.0 * ROUND.1 };
        let now = sys::now();
        self.up = Some(Up { row, scale, above, minded: now });
        (self.shown, self.over_row, self.over, self.pressed_on, self.pressed_ago) = (None, false, None, None, 0.0);
        (self.next, self.gone_at) = (now + EVERY, None);
        let (window, _) = self.window.get_or_insert_with(|| {
            let layer = CALayer::new();
            layer.setOpacity(0.0);
            (glass::make(Which::Buttons, at, &layer), layer)
        });
        let window = window.clone();
        window.setFrame_display(sys::flipped(at), false);
        glass::layer(&window, true, over_full_screen);
        self.draw();
        self.fade_to(1.0);
        glass::show(&window, true);
        happened(Event::ButtonsUp(true));
    }

    /// Puts them away, if they are up.
    pub fn hide(&mut self) {
        if self.up.take().is_none() {
            return;
        }
        happened(Event::ButtonsUp(false));
        (self.over_row, self.over, self.pressed_on) = (false, None, None);
        if let Some((window, _)) = &self.window {
            window.setIgnoresMouseEvents(true);
        }
        // Faded out first, unless they come up again meanwhile.
        self.fade_to(0.0);
        self.gone_at = Some(sys::now() + GONE_AFTER);
    }

    fn fade_to(&self, to: f32) {
        let Some((_, layer)) = &self.window else { return };
        // From how it is now, faded in or out already or on its way.
        // SAFETY: only looked at, here and now.
        let from = unsafe { layer.presentationLayer() }.map_or(layer.opacity(), |now| now.opacity());
        quietly(|| {
            layer.setOpacity(to);
            let fade = CABasicAnimation::animationWithKeyPath(Some(ns_string!("opacity")));
            // SAFETY: a number, as this takes; a name the system has.
            unsafe {
                fade.setFromValue(Some(&NSNumber::new_f32(from)));
                fade.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(kCAMediaTimingFunctionEaseOut)));
            }
            fade.setDuration(FADE / 1000.0);
            layer.addAnimation_forKey(&fade, Some(ns_string!("fade")));
        });
    }

    /// When they are next to be seen to.
    pub fn next(&self) -> Option<f64> {
        self.up.as_ref().map(|_| self.next).or(self.gone_at)
    }

    /// Follows the cursor, and sees whether they are left alone. `over_pet`: the cursor
    /// is over the pet.
    pub fn tend(&mut self, over_pet: bool) {
        let now = sys::now();
        let (Some((window, _)), Some(up)) = (&self.window, &mut self.up) else {
            if self.gone_at.is_some_and(|at| at <= now) {
                // Nothing is kept for them while they are not there.
                if let Some((window, _)) = &self.window {
                    glass::show(window, false);
                }
                *self = Buttons::default();
            }
            return;
        };
        if now < self.next {
            return;
        }
        self.next = now + EVERY;
        let cursor = sys::cursor();
        let at = V2 { x: cursor.x - up.row.x, y: cursor.y - up.row.y };
        let over = at.x >= 0.0 && at.y >= 0.0 && at.x < up.row.width && at.y < up.row.height;
        if over != self.over_row {
            self.over_row = over;
            window.setIgnoresMouseEvents(!over);
        }
        self.over = button_at(at).filter(|_| over);
        if over {
            up.minded = now;
            return self.draw();
        }
        let ago = sys::seconds_since_press();
        let pressed = ago < self.pressed_ago;
        self.pressed_ago = ago;
        // A click on the pet is the pet's own to act on.
        if now - up.minded > LEFT_ALONE || (pressed && !over_pet) {
            return self.hide();
        }
        self.draw();
    }

    /// The mouse did something in their window, at a place on the screen.
    pub fn mouse(&mut self, what: Mouse, at: V2) {
        let Some(up) = &self.up else { return };
        self.over = button_at(V2 { x: at.x - up.row.x, y: at.y - up.row.y });
        match what {
            Mouse::Down => {
                self.pressed_on = self.over;
                self.draw();
            }
            Mouse::Up => {
                let on = self.pressed_on.take().filter(|&on| self.over == Some(on));
                self.draw();
                self.act(on);
            }
            Mouse::Moved | Mouse::RightDown => {}
        }
    }

    fn act(&mut self, on: Option<Button>) {
        match on {
            Some(Button::Lock) => app::update(|s| s.lock_position = !s.lock_position),
            Some(Button::Stand) => app::sit(false),
            Some(Button::Sit) => app::sit(true),
            Some(Button::Music) => app::update(|s| s.music = s.music.next()),
            Some(Button::Hide) => app::set_visible(false),
            Some(Button::Settings) => {
                self.hide();
                app::open_settings();
            }
            None => {}
        }
    }

    pub fn window(&self) -> Option<&Glass> {
        self.window.as_ref().map(|(window, _)| &**window)
    }

    /// Draws them, if they are up and look otherwise than when last drawn.
    pub fn draw(&mut self) {
        let (Some((_, layer)), Some(up)) = (&self.window, &self.up) else { return };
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
            return;
        }
        let scale = up.scale;
        let pixels = |v: f64| (v * scale).round() as u32;
        let size = (pixels(ROW.0 + 2.0 * ROUND.0), pixels(ROW.1 + 2.0 * ROUND.1));
        let kit = &mut self.kit;
        let drawn = drawn(size, |on| {
            CGContext::scale_ctm(Some(on), scale, scale);
            row(&mut Painter { kit, on, scale }, &look);
        });
        let Some(picture) = image(size, &drawn, CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0) else { return };
        quietly(|| {
            layer.setContentsScale(scale);
            // SAFETY: a picture, as a layer takes.
            unsafe { layer.setContents(Some(&*CFRetained::as_ptr(&picture).as_ptr().cast::<AnyObject>())) };
        });
        self.shown = Some(look);
    }
}

/// What a button is drawn with, and its name.
fn looks(button: Button, look: &Look) -> (Icon, Badge, &'static str, bool) {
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

fn row(painter: &mut Painter, look: &Look) {
    let theme = Theme::of(look.dark);
    let (left, top) = ROUND;
    let (thin, thick, hair) = (painter.hairline(1.5), painter.hairline(2.0), painter.hairline(1.0));
    for (button, x) in ALL {
        let (icon, badge, _, on) = looks(button, look);
        let over = look.over == Some(button);
        let at = area(left + x, top, SIDE, SIDE);
        painter.shadow(at, 21.5, 4.0, 10.0, SHADOW);
        let back = if on || over { theme.button_over } else { theme.button };
        painter.boxed(at, 21.5, back, if on { theme.accent } else { theme.button_edge }, if on { thick } else { thin });
        let by = if over && look.down { 0.93 } else { 1.0 };
        painter.stretched(by, (at.left + SIDE / 2.0, at.top + SIDE / 2.0), |painter| {
            painter.badge(icon, theme.badge(badge), area(at.left + 4.0, at.top + 4.0, 40.0, 40.0), 18.0, 33.0);
        });
    }
    // The name of the one the cursor is on, over all the rest.
    let Some((button, x)) = ALL.into_iter().find(|&(button, _)| look.over == Some(button)) else { return };
    let (_, _, name, on) = looks(button, look);
    let line = line(name, set_in(12.0, 600));
    let (width, height) = (line.width + 2.0 * (9.0 + hair), 15.0 + 2.0 * (3.0 + hair));
    let border = if on { thick } else { thin };
    let y = if look.above { SIDE - border - 53.0 - height } else { border + 53.0 };
    let at = area(left + x + SIDE / 2.0 - width / 2.0, top + y, width, height);
    painter.shadow(at, 9.0, 2.0, 6.0, NAME_SHADOW);
    painter.boxed(at, 9.0, theme.button, theme.button_edge, hair);
    painter.words(&line, at.left + hair + 9.0, (at.top + at.bottom) / 2.0, theme.button_text);
}
