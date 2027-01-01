//! The pet's own thread: its window and the pet in it, frame by frame, with the
//! buttons at its feet and the dust it leaves. Nothing else is done here, so that
//! nothing holds it up.
//!
//! What happens (the mouse, a window moved, a word from another thread) is noted as
//! it does, and seen to in turn, one after the other: never in the midst of a frame.

use super::buttons::Buttons;
use super::card::{self, Card, Sheet};
use super::cat::Cat;
use super::dust::Dust;
use super::follow::Follower;
use super::marks::Marks;
use super::paint::{Kit, Painter};
use super::{app, glass, listen, sys};
use crate::app::placement::{self, Left, Rect};
use crate::app::settings::{Music, Position, Settings};
use crate::core::math::{V2, v2};
use crate::core::model::Model;
use crate::pet::effects::{Anchor, Effects, Puff};
use crate::pet::music::Heard;
use crate::pet::{self, Host, Looks, MotionFile, Perch, Pet, Pointer, ToMusic};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Mutex;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Threading::{CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer, TIMER_ALL_ACCESS};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

/// The pet window's size in logical pixels as big as it first is. Wide enough for
/// the pet running, leaning far over one way and its tail streaming out the other.
const BASE_WIDTH: f64 = 352.5;
/// Tall enough for the room kept above the head (for effects) and below the feet
/// (for the whirl a running pet runs on).
const BASE_HEIGHT: f64 = 436.5;
/// How much sooner than it is due a frame may be drawn, in milliseconds, for the
/// screen's own frames to be met.
const FRAME_EARLY: f64 = 5.0;
/// At this many frames a second or more, they keep step with the screen's own.
const IN_STEP_FROM: f64 = 30.0;

/// How often to look at the cursor near the pet, in milliseconds: fast enough that it
/// takes a click the moment the cursor reaches it. Further away only the eyes follow
/// it, and they are eased anyway.
const POINTER_NEAR: f64 = 16.0;
const POINTER_FAR: f64 = 100.0;
/// "Near" is within this many logical pixels of the window.
const NEAR: f64 = 120.0;

/// So many frames in a row not to be drawn, all there is on the card is made again.
const GIVE_UP_AFTER: u32 = 30;
/// How long, in milliseconds, before trying again to have a card; and, Windows drawing in
/// place of one, how often to see whether there is one now.
const CARD_AGAIN: f64 = 1000.0;
const CARD_EVERY: f64 = 3000.0;

/// The window's size at `scale`, `wide` times as wide as usual. In whole points, and
/// the width even, so that wide or not its middle is in the same place.
pub fn size(scale: f64, wide: f64) -> (f64, f64) {
    ((BASE_WIDTH * scale * wide / 2.0).round() * 2.0, (BASE_HEIGHT * scale).round())
}

/// Word from the app's other threads.
pub enum Word {
    /// The settings changed.
    Settings,
    /// The pet is to be seen, or not.
    Shown,
    Sit(bool),
    Activity { typing: bool, asleep: bool },
    Heard(Heard),
    /// To see whether it is still where it is to be, the screens maybe having changed.
    LookAround,
    /// The colours apps are to have changed.
    Recoloured,
}

/// What happened to the windows here.
pub enum Event {
    Pressed(V2),
    MouseMoved(V2),
    Released,
    RightClicked,
    /// The window went somewhere, and the pet is to know.
    Moved,
    /// So it did, but by no doing of the app's: the system moved it.
    Strayed,
    /// A logical pixel is another size now: before, so many times as big.
    Rescaled(f64),
    /// The window is to be fitted to its size.
    Refit,
    ButtonsUp(bool),
    ButtonPressed(V2),
    ButtonReleased(V2),
    PerchMoved,
    PerchLost(Option<V2>),
}

static WORDS: Mutex<VecDeque<Word>> = Mutex::new(VecDeque::new());
/// Wakes the thread, for the words left for it.
const WM_WORD: u32 = WM_APP + 0x51;

pub fn tell(word: Word) {
    WORDS.lock().unwrap().push_back(word);
    if let Some(pet) = sys::pet() {
        // SAFETY: a message to this app's own window.
        let _ = unsafe { PostMessageW(Some(pet), WM_WORD, WPARAM(0), LPARAM(0)) };
    }
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    /// The window is being moved without the pet to know (till later).
    static QUIETLY: Cell<bool> = const { Cell::new(false) };
    /// The app itself is moving the window, not the system.
    static OURS: Cell<bool> = const { Cell::new(false) };
    /// The pet hangs from the cursor.
    static CARRIED: Cell<bool> = const { Cell::new(false) };
    /// Its window's size in logical pixels, and how many pixels one is.
    static SIZE: Cell<(f64, f64)> = const { Cell::new((1.0, 1.0)) };
    static SCALE: Cell<f64> = const { Cell::new(1.0) };
}

pub fn happened(event: Event) {
    EVENTS.with_borrow_mut(|events| events.push_back(event));
}

/// The window's size in pixels.
fn pixels() -> (i32, i32) {
    let ((width, height), scale) = (SIZE.get(), SCALE.get());
    (sys::round(width * scale), sys::round(height * scale))
}

/// Moves the pet's window, and gives it a size, or not. On its own thread.
fn put_window(hwnd: HWND, at: (i32, i32), size: Option<(i32, i32)>) -> Result<()> {
    let ((width, height), keep) = (size.unwrap_or_default(), if size.is_none() { SWP_NOSIZE } else { SET_WINDOW_POS_FLAGS(0) });
    let was = OURS.replace(true);
    // SAFETY: the live window, on its own thread.
    let done = unsafe { SetWindowPos(hwnd, None, at.0, at.1, width, height, keep | SWP_NOZORDER | SWP_NOACTIVATE) };
    OURS.set(was);
    done
}

fn set_scale(scale: f64) {
    SCALE.set(scale);
    sys::set_scale(scale);
}

/// The window's screen is of another scale now: it changes size with it.
fn rescale(hwnd: HWND, now: f64) {
    let was = SCALE.get();
    let Some(rect) = sys::rect_of(hwnd).filter(|_| was != now) else { return };
    let hold = held((rect.left, rect.top), (rect.right - rect.left, rect.bottom - rect.top));
    set_scale(now);
    let (width, height) = pixels();
    let by = |v: i32| (f64::from(v) * now / was).round() as i32;
    happened(Event::Rescaled(was / now));
    // SAFETY: the live window, on its own thread.
    let _ = unsafe { SetWindowPos(hwnd, None, rect.left + hold.0 - by(hold.0), rect.top + hold.1 - by(hold.1), width, height, SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// The point of the window that keeps its place as it changes size, going to a screen
/// of another scale: where it is held, or else its feet.
fn held(at: (i32, i32), size: (i32, i32)) -> (i32, i32) {
    match sys::physical_cursor().filter(|_| CARRIED.get()) {
        Some(cursor) => (cursor.x - at.0, cursor.y - at.1),
        None => (size.0 / 2, size.1 * 9 / 10),
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: called by Windows with what each message comes with.
    unsafe {
        let at = || v2(f64::from(lparam.0 as i16), f64::from((lparam.0 >> 16) as i16)) * (1.0 / SCALE.get());
        match message {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            // With Control held it is not a click for the pet.
            WM_LBUTTONDOWN if wparam.0 as u32 & 0x8 == 0 => {
                SetCapture(hwnd);
                happened(Event::Pressed(at()));
            }
            WM_MOUSEMOVE => happened(Event::MouseMoved(at())),
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                happened(Event::Released);
            }
            WM_RBUTTONUP => happened(Event::RightClicked),
            WM_WINDOWPOSCHANGED => {
                let told = &*(lparam.0 as *const WINDOWPOS);
                if !told.flags.contains(SWP_NOMOVE) && !QUIETLY.get() {
                    happened(if OURS.get() { Event::Moved } else { Event::Strayed });
                }
            }
            WM_DPICHANGED => rescale(hwnd, f64::from(wparam.0 as u16) / 96.0),
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// The pet carried by the mouse: its window goes with the cursor.
struct Carry {
    /// Where in it the cursor holds it.
    by: V2,
    at: V2,
    next: f64,
}

/// The cursor, as last looked at.
struct Watching {
    last: Option<Pointer>,
    next: f64,
    /// Whether the pixel under it is the pet, and whether clicks go through.
    hit: bool,
    through: bool,
    /// A hand is held: the pet keeps the mouse, wherever the cursor goes, until the
    /// button is released.
    grabbing: bool,
}

/// All around the pet.
struct Home {
    window: HWND,
    card: Card,
    cat: Cat,
    sheet: Sheet,
    kit: Kit,
    marks: Marks,
    buttons: Buttons,
    dust: Dust,
    settings: Settings,
    /// Where it was left, and is to be again.
    left: Left<sys::Layout>,
    /// How many times wider than usual the window is.
    wide: f64,
    pointer: Watching,
    carry: Option<Carry>,
    perch: Option<Follower>,
    /// Moved by a dance, the pet not yet told.
    shifted: bool,
    /// The card is gone, and everything on it.
    lost: bool,
    /// Whether the last frame could be drawn; and how many in a row could not be.
    drawn: bool,
    failed: u32,
}

impl Home {
    fn frame(&self) -> Rect {
        sys::pet_frame().unwrap_or(Rect { x: 0.0, y: 0.0, width: SIZE.get().0, height: SIZE.get().1 })
    }

    /// The usable area of the screen the window is on (the main one if on none).
    fn screen(&self) -> Option<Rect> {
        let now = self.frame();
        let (x, y) = (now.x + now.width / 2.0, now.y + now.height / 2.0);
        let areas = sys::work_areas();
        areas.iter().find(|a| x >= a.x && x < a.x + a.width && y >= a.y && y < a.y + a.height).or(areas.first()).copied()
    }

    /// Puts the window's top left somewhere, telling the pet of it or not.
    fn go(&mut self, to: V2, quietly: bool) {
        let Some(was) = sys::rect_of(self.window) else { return };
        let (from, size, scale) = ((was.left, was.top), (was.right - was.left, was.bottom - was.top), SCALE.get());
        let to = (sys::round(to.x * scale), sys::round(to.y * scale));
        let to = sys::cross_once(from, to, size, held(to, size), scale, &sys::screens());
        if to == from {
            return;
        }
        QUIETLY.set(quietly);
        let _ = put_window(self.window, to, None);
        QUIETLY.set(false);
    }

    /// Clicks go through but while the cursor is over the pet itself, or holds it.
    fn mind_clicks(&mut self) {
        let through = !(self.over_pet() || self.pointer.grabbing) || self.settings.click_through;
        if std::mem::replace(&mut self.pointer.through, through) != through {
            glass::let_through(self.window, through);
        }
    }

    fn over_pet(&self) -> bool {
        self.pointer.hit && self.pointer.last.is_some_and(|last| last.inside)
    }

    /// Has the card's failings noted, for all on it to be made again.
    fn mind<T: Default>(&mut self, done: Result<T>) -> T {
        done.unwrap_or_else(|e| {
            if card::lost(&e) || self.card.is_lost() {
                self.lost = true;
            } else {
                eprintln!("MonaPet: could not draw: {e}");
                self.drawn = false;
            }
            T::default()
        })
    }

    /// Makes the window as big as it is to be, the middle of its bottom edge where it
    /// was, to the very pixel. Returns whether it was not so already.
    fn refit(&mut self) -> bool {
        SIZE.set(size(self.settings.scale, self.wide));
        let Some(was) = sys::rect_of(self.window) else { return false };
        let (width, height) = pixels();
        if (was.right - was.left, was.bottom - was.top) == (width, height) && self.sheet.size == (width as u32, height as u32) {
            return false;
        }
        let (x, y) = (was.left + (was.right - was.left - width) / 2, was.bottom - height);
        // SAFETY: only waits for the screen's next picture, for the window and what is in
        // it to change in the same one.
        let _ = unsafe { DwmFlush() };
        let _ = put_window(self.window, (x, y), Some((width, height)));
        self.fit_sheet();
        true
    }

    fn fit_sheet(&mut self) {
        let (width, height) = pixels();
        let done = self.sheet.resize((width as u32, height as u32));
        self.mind(done);
    }

    /// The trail first, so the pet comes out over it.
    fn layer(&self) {
        for window in [self.dust.window(), Some(self.window)].into_iter().flatten() {
            glass::layer(window, self.settings.always_on_top);
        }
        if let Some(buttons) = self.buttons.window().filter(|_| self.buttons.is_up()) {
            glass::layer(buttons, true);
        }
    }

    /// The driver restarted, or the card gone: everything on it is made again.
    fn start_afresh(&mut self, model: &'static [u8]) -> bool {
        let made = (|| {
            let card = Card::open()?;
            let whole = Model::load(model).map_err(|_| windows::core::Error::empty())?;
            let cat = Cat::new(&card, &whole)?;
            Ok::<_, windows::core::Error>((card, cat))
        })();
        let Ok((card, cat)) = made else { return false };
        self.buttons.clear();
        self.dust.clear();
        self.marks = Marks::default();
        // The window is let go of by the old before the new takes it.
        let (width, height) = pixels();
        self.sheet.let_go();
        let Ok(sheet) = Sheet::new(&card, self.window, (width as u32, height as u32)) else { return false };
        (self.sheet, self.cat, self.card) = (sheet, cat, card);
        (self.lost, self.failed) = (false, 0);
        self.buttons.hide(&self.card);
        true
    }
}

impl Host for Home {
    fn unit_scale(&self) -> f64 {
        SCALE.get()
    }

    fn position(&mut self) -> V2 {
        let now = self.frame();
        v2(now.x, now.y)
    }

    fn place(&mut self, to: V2) {
        self.go(to, false);
    }

    fn shift(&mut self, to: V2) {
        self.go(to, true);
        self.shifted = true;
    }

    fn settle(&mut self) {
        if std::mem::take(&mut self.shifted) {
            happened(Event::Moved);
        }
    }

    fn widen(&mut self, wide: f64) {
        self.wide = wide;
        happened(Event::Refit);
    }

    /// The window may hang off either side by a little, as the pet itself fills only its
    /// middle.
    fn walk_range(&mut self) -> Option<[f64; 2]> {
        let (now, area) = (self.frame(), self.screen()?);
        let overhang = now.width * 0.3;
        Some([area.x - overhang, area.x + area.width - now.width + overhang])
    }

    fn work_areas(&mut self) -> Vec<[f64; 4]> {
        sys::work_areas().iter().map(|a| [a.x, a.y, a.width, a.height]).collect()
    }

    fn ledge_below(&mut self, at: V2, reach: f64) -> Option<(isize, [f64; 4])> {
        let windows = sys::window_frames();
        let frames: Vec<Rect> = windows.iter().map(|&(_, frame)| frame).collect();
        let (window, on) = windows[placement::ledge_below(&frames, at.x, at.y, reach)?];
        Some((window, [on.x, on.y, on.width, on.height]))
    }

    fn perch_on(&mut self, perch: Perch) {
        self.perch_off();
        let mut follower = Follower::new(perch);
        if let Some(to) = follower.follow() {
            self.go(to, true);
        }
        self.perch = Some(follower);
    }

    fn perch_off(&mut self) {
        if self.perch.take().is_some_and(|perch| perch.is_unsaid()) {
            happened(Event::Moved);
        }
    }

    fn perch_head(&mut self, top: f64) {
        if let Some(perch) = &mut self.perch {
            perch.head_at(top);
        }
    }

    fn carry_start(&mut self) {
        let Some(cursor) = sys::cursor() else { return };
        self.settle();
        let now = self.frame();
        CARRIED.set(true);
        self.carry = Some(Carry { by: v2(cursor.x - now.x, cursor.y - now.y), at: v2(now.x, now.y), next: 0.0 });
    }

    fn carry_end(&mut self) -> Option<V2> {
        self.carry.take()?;
        CARRIED.set(false);
        self.left.put(sys::layout());
        happened(Event::Moved);
        Some(self.position())
    }

    fn hang(&mut self, at: V2) {
        if let Some(cursor) = sys::cursor() {
            self.go(v2(cursor.x - at.x, cursor.y - at.y), false);
        }
    }

    fn grabbing(&mut self, on: bool) {
        self.pointer.grabbing = on;
        self.mind_clicks();
    }

    fn hit(&mut self, on: bool) {
        self.pointer.hit = on;
        self.mind_clicks();
    }

    fn touched(&mut self) {
        app::touched();
    }

    fn fall_asleep(&mut self, quiet: f64) {
        app::fall_asleep(quiet);
    }

    fn toggle_buttons(&mut self, x: f64, feet: f64, head: f64) {
        let Home { buttons, card, kit, .. } = self;
        let done = buttons.toggle(card, kit, x, feet, head);
        self.mind(done);
    }

    fn hide_buttons(&mut self) {
        self.buttons.hide(&self.card);
    }

    fn sitting(&mut self, on: bool) {
        app::set_sitting(on);
    }

    /// Across the screen the pet is on, level with its window, and a little lower, for
    /// puffs on the ground under it.
    fn place_trail(&mut self) -> Option<V2> {
        let (now, area) = (self.frame(), self.screen()?);
        self.dust.place(Rect { x: area.x, y: now.y, width: area.width, height: now.height * 1.2 }, self.window);
        Some(v2(area.x, now.y))
    }

    fn puff(&mut self, puff: Puff) {
        let done = self.dust.leave(&self.card, puff);
        self.mind(done);
    }

    fn draw(&mut self, looks: Looks) {
        if self.lost {
            return;
        }
        self.drawn = true;
        let done = self.sheet.buffer::<ID3D11Texture2D>().and_then(|on| self.cat.draw(&self.card, &looks, &on, self.sheet.size));
        self.mind(done);
    }

    fn shows_at(&mut self, at: V2) -> bool {
        if self.lost {
            return false;
        }
        let pixel = |v: f64| (v * SCALE.get()).floor() as i32;
        let done = self.sheet.buffer::<ID3D11Texture2D>().and_then(|on| self.cat.shows_at(&self.card, &on, self.sheet.size, (pixel(at.x), pixel(at.y))));
        self.mind(done)
    }

    fn show(&mut self, effects: &Effects, anchor: &Anchor) {
        if self.lost {
            return;
        }
        let done = (|| {
            if effects.shows() {
                let (on, scale) = (self.card.painter()?, SCALE.get() as f32);
                let Home { sheet, marks, kit, .. } = self;
                sheet.paint(&on, scale, |on| {
                    // SAFETY: a plain call.
                    unsafe { on.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                    marks.draw(&mut Painter { kit, on }, scale, effects, anchor)
                })?;
            }
            self.sheet.show()
        })();
        self.mind(done);
        // Failing on and on, whatever the reason given, it would stand there frozen for
        // good: as good as gone.
        self.failed = if self.drawn { 0 } else { self.failed + 1 };
        self.lost |= self.failed >= GIVE_UP_AFTER;
    }

    fn motion(&mut self, file: &str) -> Vec<u8> {
        super::assets::motion(file).to_vec()
    }
}

/// Wakes the thread when it is time to.
struct Alarm(HANDLE);

impl Alarm {
    fn new() -> Result<Alarm> {
        // SAFETY: plain calls.
        unsafe {
            let exact = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0);
            // Before 2018's Windows 10 there is none so exact: all timers are to be, then.
            exact.or_else(|_| {
                windows::Win32::Media::timeBeginPeriod(1);
                CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0)
            })
            .map(Alarm)
        }
    }

    /// Waits until `at`, or till there is something in the thread's queue.
    fn wait(&self, at: f64) {
        let wait = ((at - sys::now()) * 10_000.0) as i64;
        // SAFETY: the timer lives as long as the app.
        unsafe {
            if wait > 0 {
                let _ = SetWaitableTimer(self.0, &-wait, 0, None, None, false);
                MsgWaitForMultipleObjectsEx(Some(&[self.0]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}

const INFINITE: u32 = u32::MAX;

/// The thread's all.
struct Life {
    pet: Pet,
    home: Home,
    visible: bool,
    /// When the next frame is due.
    frame_at: f64,
    /// When to try again to have a card, there being none.
    again_at: f64,
    /// When to see next whether there is a better card to be had.
    card_at: f64,
}

/// The settings as the pet itself takes them.
fn for_pet(settings: &Settings) -> pet::Settings {
    let music = match settings.music {
        Music::Dance => ToMusic::Dance,
        Music::Sway => ToMusic::Sway,
        Music::Off => ToMusic::Off,
    };
    pet::Settings { lock_position: settings.lock_position, scale: settings.scale, music }
}

/// Makes the pet and its window, and goes on with them for good. `ready` is told once
/// it is there, or why it cannot be.
pub fn live(ready: std::sync::mpsc::Sender<std::result::Result<(), String>>) {
    match Life::begin() {
        Ok(mut life) => {
            let _ = ready.send(Ok(()));
            match Alarm::new() {
                Ok(alarm) => life.go_on(&alarm),
                Err(e) => eprintln!("MonaPet: no timer to be had: {e}"),
            }
        }
        Err(e) => {
            let _ = ready.send(Err(e));
        }
    }
}

impl Life {
    fn begin() -> std::result::Result<Life, String> {
        let said = |e: windows::core::Error| e.to_string();
        let settings = app::settings();
        // First to the screen it was left on, whose scale its size goes by.
        let left = settings.position.map_or((0, 0), |p| (p.x.round() as i32, p.y.round() as i32));
        let window = glass::make(w!("MonaPetWindow"), w!("MonaPet"), Some(procedure), left, (1, 1)).map_err(said)?;
        sys::set_pet(window);
        set_scale(sys::scale_of(window));
        SIZE.set(size(settings.scale, 1.0));
        let ((width, height), scale) = (SIZE.get(), SCALE.get());
        let areas = sys::work_areas();
        let elsewhere = settings.position.and_then(|p| placement::keep_reachable(Rect { x: p.x / scale, y: p.y / scale, width, height }, &areas));
        let (x, y) = match settings.position {
            Some(_) => elsewhere.map_or(left, |(x, y)| (sys::round(x * scale), sys::round(y * scale))),
            None => areas.first().map(|main| placement::first_spot(*main, width, height)).map_or((100, 100), |(x, y)| (sys::round(x * scale), sys::round(y * scale))),
        };
        let (wide, high) = pixels();
        put_window(window, (x, y), Some((wide, high))).map_err(said)?;
        // Made on its way there, it did not stray.
        EVENTS.with_borrow_mut(|events| events.retain(|event| !matches!(event, Event::Strayed)));
        // Gone to a screen of another scale, it has another size.
        let (wide, high) = pixels();

        let card = Card::open().map_err(said)?;
        let model = Model::load(super::assets::MODEL)?;
        let cat = Cat::new(&card, &model).map_err(said)?;
        let sheet = Sheet::new(&card, window, (wide as u32, high as u32)).map_err(said)?;
        let mut home = Home {
            window,
            card,
            cat,
            sheet,
            kit: Kit::new().map_err(said)?,
            marks: Marks::default(),
            buttons: Buttons::new(),
            dust: Dust::default(),
            wide: 1.0,
            pointer: Watching { last: None, next: 0.0, hit: false, through: true, grabbing: false },
            carry: None,
            perch: None,
            shifted: false,
            lost: false,
            drawn: true,
            failed: 0,
            left: Left::new(settings.position, elsewhere.is_none(), sys::layout()),
            settings,
        };
        let motions: Vec<MotionFile> = super::assets::motions();
        let (width, height) = SIZE.get();
        let pet = Pet::new(model, v2(width, height), for_pet(&home.settings), &motions, super::assets::dances(), &mut home)?;
        home.layer();
        let mut life = Life { pet, home, visible: true, frame_at: 0.0, again_at: 0.0, card_at: 0.0 };
        life.pet.forget_looks();
        life.see_to_events();
        life.draw_frame();
        life.see_to_events();
        life.visible = app::in_sight();
        glass::show(window, life.visible);
        Ok(life)
    }

    fn go_on(&mut self, alarm: &Alarm) {
        loop {
            let mut message = MSG::default();
            // SAFETY: the thread's own queue.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                if message.message == WM_QUIT {
                    return;
                }
                // SAFETY: as above.
                unsafe { DispatchMessageW(&message) };
                self.see_to_events();
            }
            // Told of other windows' moves without a message.
            self.see_to_events();
            self.hear();
            self.see_to_time();
            alarm.wait(self.next());
        }
    }

    fn draw_frame(&mut self) {
        let began = sys::now();
        let rate = self.pet.frame(began, &mut self.home);
        self.frame_at = if rate < IN_STEP_FROM { began + 1000.0 / rate } else { sys::screen_after(began + 1000.0 / rate - FRAME_EARLY) };
    }

    /// When there is next something to do.
    fn next(&self) -> f64 {
        let now = sys::now();
        let home = &self.home;
        let mut next = home.dust.next().unwrap_or(f64::INFINITY);
        let mut or = |at: Option<f64>| next = at.map_or(next, |at| next.min(at));
        or(home.buttons.next());
        or(self.pet.next_due());
        or(home.carry.as_ref().map(|carry| carry.next));
        or(home.perch.as_ref().map(|perch| now + perch.next().saturating_duration_since(std::time::Instant::now()).as_secs_f64() * 1000.0));
        if self.visible {
            or(Some(if home.lost { self.again_at } else { self.frame_at }));
            or(Some(home.pointer.next));
        }
        // Whatever is not told of is still seen to before long.
        next.min(now + 60_000.0)
    }

    /// Does whatever is due by now.
    fn see_to_time(&mut self) {
        let now = sys::now();
        if self.visible && now >= self.card_at {
            self.card_at = now + CARD_EVERY;
            self.home.lost |= self.home.card.is_outdone();
        }
        if self.home.lost && now >= self.again_at {
            // Gone again at once, it is not made again at once.
            self.again_at = now + CARD_AGAIN;
            if self.home.start_afresh(super::assets::MODEL) {
                self.redraw();
            }
        }
        if self.home.carry.as_ref().is_some_and(|carry| carry.next <= now) {
            self.carry_on();
        }
        if self.home.perch.is_some() {
            let todo = self.home.perch.as_mut().map(Follower::look).unwrap_or_default();
            if let Some(to) = todo.to {
                self.home.go(to, true);
            }
            if todo.settled {
                happened(Event::Moved);
            }
        }
        if self.visible && self.home.pointer.next <= now {
            self.look_at_cursor();
        }
        if self.pet.next_due().is_some_and(|due| due <= now) {
            self.pet.advance(now, &mut self.home);
        }
        self.see_to_events();
        if self.visible && !self.home.lost && self.frame_at <= sys::now() {
            self.draw_frame();
        }
        let over_pet = self.home.over_pet();
        let Home { buttons, card, kit, dust, .. } = &mut self.home;
        dust.tidy(card);
        let done = buttons.tend(card, kit, over_pet);
        self.home.mind(done);
        self.see_to_events();
    }

    /// Carried, the window goes where the cursor is, each time the screen is drawn.
    fn carry_on(&mut self) {
        let Some(carry) = &mut self.home.carry else { return };
        carry.next = sys::screen_after(sys::now() + 1.0);
        if !sys::left_button_down() {
            return;
        }
        let Some(cursor) = sys::cursor() else { return };
        let to = v2(cursor.x - carry.by.x, cursor.y - carry.by.y);
        if std::mem::replace(&mut carry.at, to) != to {
            self.home.go(to, true);
            self.see_to_events();
            self.pet.window_moved(sys::now(), to, &mut self.home);
        }
    }

    fn look_at_cursor(&mut self) {
        let now = sys::now();
        // Not told while the screen is locked, say: asked again later, not at once, over
        // and over.
        self.home.pointer.next = now + POINTER_FAR;
        let Some(cursor) = sys::cursor() else { return };
        let frame = self.home.frame();
        let at = v2(cursor.x - frame.x, cursor.y - frame.y);
        let within = |margin: f64| at.x >= -margin && at.y >= -margin && at.x < frame.width + margin && at.y < frame.height + margin;
        self.home.pointer.next = now + if within(NEAR) { POINTER_NEAR } else { POINTER_FAR };
        let pointer = Pointer { at, inside: within(0.0), pressed: Some(sys::left_button_down()) };
        if self.home.pointer.last.replace(pointer) == Some(pointer) {
            return;
        }
        if !pointer.inside {
            self.home.pointer.hit = false;
        }
        self.home.mind_clicks();
        self.pet.pointed(now, pointer, &mut self.home);
    }

    /// Draws it again as it stands.
    fn redraw(&mut self) {
        self.pet.redraw(&mut self.home);
    }

    fn see_to_events(&mut self) {
        while let Some(event) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
            self.see_to(event);
        }
    }

    fn see_to(&mut self, event: Event) {
        let (pet, home, now) = (&mut self.pet, &mut self.home, sys::now());
        let on_screen = |home: &Home, at: V2| {
            let frame = home.frame();
            v2(frame.x + at.x, frame.y + at.y)
        };
        match event {
            Event::Pressed(at) => {
                let screen = on_screen(home, at);
                pet.pressed(now, at, screen, home);
            }
            Event::MouseMoved(at) => {
                let screen = on_screen(home, at);
                pet.mouse_moved(now, at, screen, home);
            }
            Event::Released => pet.released(now, home),
            Event::RightClicked => pet.right_clicked(now, home),
            Event::Moved => {
                let frame = home.frame();
                let at = usual_place(&home.settings, frame);
                if home.left.went(at, &sys::layout()) {
                    app::moved(at);
                }
                pet.window_moved(now, v2(frame.x, frame.y), home);
            }
            Event::Strayed => {
                home.left.stray();
                let frame = home.frame();
                pet.window_moved(now, v2(frame.x, frame.y), home);
            }
            Event::Rescaled(by) => {
                pet.rescaled(now, by, home);
                // Drawn at once in its new size: resized, what it showed no longer fits.
                home.fit_sheet();
                self.redraw();
            }
            Event::Refit => {
                if home.refit() {
                    let (width, height) = SIZE.get();
                    pet.resize(v2(width, height));
                    self.redraw();
                }
            }
            Event::ButtonsUp(up) => pet.buttons(up),
            Event::ButtonPressed(at) | Event::ButtonReleased(at) => {
                let Home { buttons, card, kit, .. } = home;
                let done = if matches!(event, Event::ButtonPressed(_)) { buttons.pressed(card, kit, at) } else { buttons.released(card, kit, at) };
                home.mind(done);
            }
            Event::PerchMoved => {
                if let Some(to) = home.perch.as_mut().and_then(Follower::follow) {
                    home.go(to, true);
                }
            }
            Event::PerchLost(at) => pet.perch_lost(now, at, home),
        }
    }

    /// Hears what the other threads have to say.
    fn hear(&mut self) {
        loop {
            let Some(word) = WORDS.lock().unwrap().pop_front() else { return };
            let now = sys::now();
            match word {
                Word::Settings => self.set_settings(),
                Word::Shown => self.show_as_set(),
                Word::Sit(on) => self.pet.sit(now, on, &mut self.home),
                Word::Activity { typing, asleep } => self.pet.activity(now, typing, asleep, &mut self.home),
                Word::Heard(heard) => self.pet.heard(now, heard, &mut self.home),
                Word::LookAround => self.look_around(),
                Word::Recoloured => {
                    let Home { buttons, card, kit, .. } = &mut self.home;
                    let done = buttons.draw(card, kit);
                    self.home.mind(done);
                }
            }
            self.see_to_events();
        }
    }

    /// Sees to the pet being where it was left and as big as it is to be, the screens
    /// maybe having changed: Windows does not tell a hidden window all of it.
    fn look_around(&mut self) {
        if self.home.carry.is_some() || self.home.pointer.grabbing {
            return;
        }
        let window = self.home.window;
        if let Some(rect) = sys::rect_of(window) {
            let (at, size) = ((rect.left, rect.top), (rect.right - rect.left, rect.bottom - rect.top));
            if let Some(scale) = sys::scale_due(at, size, held(at, size), SCALE.get(), &sys::screens()) {
                rescale(window, scale);
                self.see_to_events();
            }
        }
        let (home, scale, areas) = (&mut self.home, SCALE.get(), sys::work_areas());
        let (usual, height) = size(home.settings.scale, 1.0);
        let in_reach = |p: Position| placement::keep_reachable(Rect { x: p.x / scale, y: p.y / scale, width: usual, height }, &areas).is_none();
        let (layout, now) = (sys::layout(), home.frame());
        if let Some(place) = home.left.back(&layout, in_reach) {
            home.left.put(layout);
            // On another app's window it goes where that does.
            if home.perch.is_none() {
                self.pet.put_back(home);
                home.go(v2(place.x / scale + (usual - now.width) / 2.0, place.y / scale), false);
            }
            // Told even if it was there all along.
            happened(Event::Moved);
        } else if let Some((x, y)) = placement::keep_reachable(now, &areas) {
            home.go(v2(x, y), false);
        }
        self.see_to_events();
    }

    fn set_settings(&mut self) {
        let new = app::settings();
        let old = std::mem::replace(&mut self.home.settings, new.clone());
        if old.scale != new.scale {
            // The buttons would be left hanging where its feet were.
            self.home.buttons.hide(&self.home.card);
            self.see_to(Event::Refit);
        }
        if old.always_on_top != new.always_on_top {
            self.home.layer();
        }
        if new.click_through {
            self.home.buttons.hide(&self.home.card);
        }
        self.home.mind_clicks();
        self.pet.set_settings(sys::now(), for_pet(&new), &mut self.home);
        let Home { buttons, card, kit, .. } = &mut self.home;
        let done = buttons.draw(card, kit);
        self.home.mind(done);
    }

    /// Shows the pet, or not, as it is to be now.
    fn show_as_set(&mut self) {
        let visible = app::in_sight();
        if std::mem::replace(&mut self.visible, visible) == visible {
            return;
        }
        if visible {
            // In its place before it is seen.
            self.look_around();
            self.pet.shown_again(sys::now(), &mut self.home);
            self.draw_frame();
            glass::show(self.home.window, true);
            return;
        }
        glass::show(self.home.window, false);
        self.home.buttons.hide(&self.home.card);
        self.home.dust.put_away();
        // Nothing is drawn till then: nothing is kept for it either.
        self.home.cat.rest();
        self.home.marks = Marks::default();
        self.home.card.trim();
    }
}

/// Where the window is, or would be as wide as usual, which it is when it next opens.
fn usual_place(settings: &Settings, now: Rect) -> Position {
    let (usual, _) = size(settings.scale, 1.0);
    let scale = SCALE.get();
    let x = now.x + (now.width - usual) / 2.0;
    // Whole pixels, the half one a widened window may be off by dropped: it would add
    // up, opened again and again.
    Position { x: (x * scale - 0.1).round(), y: (now.y * scale).round() }
}

/// Listens to what the computer plays only while the pet does something to it, and can
/// be seen.
pub fn listen_as_set() {
    /// One thread at a time: how things are now has the last word.
    static SETTING: Mutex<()> = Mutex::new(());
    let _setting = SETTING.lock().unwrap();
    listen::set(app::settings().music != Music::Off && app::in_sight());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_or_not_its_middle_is_in_the_same_place() {
        for scale in [0.5, 0.7, 1.0, 1.3, 2.0] {
            let ((width, height), (wider, same)) = (size(scale, 1.0), size(scale, 1.35));
            assert_eq!((((wider - width) / 2.0).fract(), height), (0.0, same));
        }
    }
}
