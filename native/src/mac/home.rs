//! The pet's window and the pet in it, frame by frame, with the buttons at its feet
//! and the dust it leaves.
//!
//! Everything is done on the main thread, whose run loop sleeps till there is
//! something to do: a timer is set to when the pet next has something due, and
//! nothing turns over meanwhile. What happens (the mouse, a window moved, a word from
//! another thread) is noted as it does, and seen to in turn, one after the other:
//! never in the midst of a frame.

use super::app::{self, Watch};
use super::buttons::Buttons;
use super::card::{Card, Sheet};
use super::cat::Cat;
use super::dust::{Dust, quietly};
use super::follow::Follower;
use super::glass::{self, Glass, Which};
use super::{audio, listen, playing, sys};
use crate::app::placement::{self, Left, Rect};
use crate::app::settings::{Music, Position, Settings};
use crate::core::math::{V2, v2};
use crate::core::model::Model;
use crate::pet::effects::{Anchor, Effects, Puff};
use crate::pet::music::Heard;
use crate::pet::{self, Host, Looks, Perch, Pet, Pointer, ToMusic};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::NSWindowOcclusionState;
use objc2_core_foundation::{CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopSource, CFRunLoopSourceContext, CFRunLoopTimer, kCFRunLoopCommonModes};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, ns_string};
use objc2_quartz_core::kCAGravityBottom;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

/// The pet window's size in points as big as it first is. Wide enough for the pet
/// running, leaning far over one way and its tail streaming out the other.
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
/// it, and they are eased anyway: each frame looks, and no more is needed while there
/// are frames. So too with a cursor left lying near it for so long.
const POINTER_NEAR: f64 = 16.0;
const POINTER_FAR: f64 = 130.0;
const POINTER_STILL: f64 = 500.0;
/// A wait of this long, in milliseconds, may take a little longer, by this much of
/// it: the system wakes for several things at once then.
const LONG_WAIT: f64 = 50.0;
const WAIT_LOOSELY: f64 = 0.1;
/// "Near" is within this many points of the window.
const NEAR: f64 = 120.0;

/// The window's size at `scale`, `wide` times as wide as usual. In whole points, and
/// the width even, so that wide or not its middle is in the same place.
pub fn size(scale: f64, wide: f64) -> (f64, f64) {
    ((BASE_WIDTH * scale * wide / 2.0).round() * 2.0, (BASE_HEIGHT * scale).round())
}

/// Word of a change, from anywhere in the app.
pub enum Word {
    /// The settings changed.
    Settings,
    /// The pet is to be seen, or not.
    Shown,
    Sit(bool),
    Activity { typing: bool, asleep: bool },
    Heard(Heard),
    /// The colours apps are to have changed.
    Recoloured,
}

/// What the mouse did in a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Down,
    Moved,
    Up,
    RightDown,
}

/// What happened to the windows here.
pub enum Event {
    /// In which window, and where on the screen.
    Mouse(Which, Mouse, V2),
    /// The window went somewhere, and the pet is to know.
    Moved,
    /// AppKit had the window moved, or on another screen, or the screens changed.
    Screens,
    /// It came into sight, or went out of it.
    Sight,
    /// The window is to be fitted to its size.
    Refit,
    ButtonsUp(bool),
    PerchMoved,
    PerchLost(Option<V2>),
}

static WORDS: Mutex<VecDeque<Word>> = Mutex::new(VecDeque::new());

/// Wakes the main thread, for the words left for it.
struct Waker(CFRetained<CFRunLoopSource>, CFRetained<CFRunLoop>);
// SAFETY: a source may be signalled, and a run loop woken, from any thread.
unsafe impl Send for Waker {}
unsafe impl Sync for Waker {}
static WAKER: OnceLock<Waker> = OnceLock::new();

pub fn tell(word: Word) {
    WORDS.lock().unwrap().push_back(word);
    wake();
}

fn wake() {
    if let Some(Waker(source, main)) = WAKER.get() {
        source.signal();
        main.wake_up();
    }
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static LIFE: RefCell<Option<Life>> = const { RefCell::new(None) };
    static TIMER: RefCell<Option<CFRetained<CFRunLoopTimer>>> = const { RefCell::new(None) };
}

pub fn happened(event: Event) {
    EVENTS.with_borrow_mut(|events| events.push_back(event));
}

/// The same, and seen to there and then.
pub fn happened_now(event: Event) {
    happened(event);
    turn();
}

/// Sees to all there is to do now, and has itself called when there next is.
fn turn() {
    LIFE.with(|life| {
        // In the midst of it already: it is seen to before that is done.
        let Ok(mut life) = life.try_borrow_mut() else { return wake() };
        let Some(life) = life.as_mut() else { return };
        autoreleasepool(|_| life.see_to_all());
        let wait = (life.next() - sys::now()).max(0.0);
        TIMER.with_borrow(|timer| {
            if let Some(timer) = timer {
                // SAFETY: a timer that is there.
                unsafe { timer.set_tolerance(if wait >= LONG_WAIT { (wait * WAIT_LOOSELY).min(LONG_WAIT) / 1000.0 } else { 0.0 }) };
                timer.set_next_fire_date(CFAbsoluteTimeGetCurrent() + wait / 1000.0);
            }
        });
    });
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
    /// When it was last seen to have moved, and is to be looked at next.
    moved_at: f64,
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
    window: Retained<Glass>,
    number: isize,
    /// Where its top left is, and where AppKit was last told it is: moved often, it is
    /// moved by the window server, and AppKit told once that is over.
    at: V2,
    told: V2,
    /// How big it is, in points, and how many pixels one is.
    size: V2,
    scale: f64,
    card: Card,
    cat: Cat,
    sheet: Sheet,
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
}

impl Home {
    fn frame(&self) -> Rect {
        Rect { x: self.at.x, y: self.at.y, width: self.size.x, height: self.size.y }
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
        let whole = |v: f64| (v * self.scale).round() / self.scale;
        let to = v2(whole(to.x), whole(to.y));
        if to == self.at {
            return;
        }
        self.at = to;
        if !(quietly && sys::shift_window(self.number, to)) {
            self.tell_appkit();
        }
        if !quietly {
            happened(Event::Moved);
        }
    }

    /// AppKit told where the window has been put.
    fn tell_appkit(&mut self) {
        if self.told != self.at {
            self.window.setFrame_display(sys::flipped(self.frame()), false);
            self.told = self.at;
        }
    }

    /// Clicks go through but while the cursor is over the pet itself, or holds it.
    fn mind_clicks(&mut self) {
        let through = !(self.over_pet() || self.pointer.grabbing) || self.settings.click_through;
        if std::mem::replace(&mut self.pointer.through, through) != through {
            self.window.setIgnoresMouseEvents(through);
        }
    }

    fn over_pet(&self) -> bool {
        self.pointer.hit && self.pointer.last.is_some_and(|last| last.inside)
    }

    /// Makes the window as big as it is to be, the middle of its bottom edge where it
    /// was. Returns whether it was not so already.
    fn refit(&mut self) -> bool {
        let (width, height) = size(self.settings.scale, self.wide);
        if self.size == v2(width, height) {
            return false;
        }
        let to = placement::resize_around_feet(self.frame(), width, height);
        (self.at, self.size) = (v2(to.x, to.y), v2(width, height));
        quietly(|| self.window.setFrame_display(sys::flipped(to), false));
        self.told = self.at;
        self.fit_sheet();
        true
    }

    fn fit_sheet(&mut self) {
        quietly(|| self.sheet.fit(self.size, self.scale));
    }

    /// The trail first, so the pet comes out over it.
    fn layer(&self) {
        let (on_top, over_all) = (self.settings.always_on_top, !self.settings.hide_in_full_screen);
        for window in [self.dust.window(), Some(&*self.window)].into_iter().flatten() {
            glass::layer(window, on_top, over_all);
        }
        if let Some(buttons) = self.buttons.window() {
            glass::layer(buttons, true, over_all);
        }
    }

    /// Whether any of the window is there to be seen: not all behind others, nor on a
    /// screen that is off, or full of another app.
    fn can_be_seen(&self) -> bool {
        self.window.occlusionState().contains(NSWindowOcclusionState::Visible)
    }

    /// Notes where the window is, if that is its place now, and not where the system had
    /// it go.
    fn note_place(&mut self) {
        let at = usual_place(&self.settings, self.frame());
        if self.left.went(at, &sys::layout()) {
            app::moved(at);
        }
    }

    /// Notes the screen the window is on now.
    fn note_screen(&mut self) -> bool {
        let screen = self.window.screen();
        sys::on_screen(screen.as_deref());
        let scale = self.window.backingScaleFactor();
        std::mem::replace(&mut self.scale, scale) != scale
    }
}

/// Has what could not be drawn told of; the next picture may well be.
fn mind<T: Default>(done: Result<T, String>) -> T {
    done.unwrap_or_else(|e| {
        eprintln!("MonaPet: could not draw: {e}");
        T::default()
    })
}

impl Host for Home {
    fn unit_scale(&self) -> f64 {
        self.scale
    }

    fn position(&mut self) -> V2 {
        self.at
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
        let cursor = sys::cursor();
        self.settle();
        self.carry = Some(Carry { by: cursor - self.at, at: self.at, next: 0.0 });
    }

    fn carry_end(&mut self) -> Option<V2> {
        self.carry.take()?;
        self.left.put(sys::layout());
        happened(Event::Moved);
        Some(self.at)
    }

    fn hang(&mut self, at: V2) {
        self.go(sys::cursor() - at, false);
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
        let (frame, over_all) = (self.frame(), !self.settings.hide_in_full_screen);
        self.buttons.toggle(frame, self.scale, over_all, x, feet, head);
    }

    fn hide_buttons(&mut self) {
        self.buttons.hide();
    }

    fn sitting(&mut self, on: bool) {
        app::set_sitting(on);
        self.buttons.draw();
    }

    /// Across the screen the pet is on, level with its window, and a little lower, for
    /// puffs on the ground under it.
    fn place_trail(&mut self) -> Option<V2> {
        let (now, area) = (self.frame(), self.screen()?);
        self.dust.place(Rect { x: area.x, y: now.y, width: area.width, height: (now.height * 1.2).round() }, &self.window, !self.settings.hide_in_full_screen);
        Some(v2(area.x, now.y))
    }

    fn puff(&mut self, puff: Puff) {
        self.dust.leave(puff, self.scale);
    }

    fn draw(&mut self, looks: Looks) {
        self.cat.stand(&looks);
    }

    fn shows_at(&mut self, at: V2) -> bool {
        mind(self.cat.shows_at(&self.card, self.size, self.scale, at))
    }

    fn show(&mut self, effects: &Effects, anchor: &Anchor) {
        sys::note_the_screen();
        mind(self.cat.show(&self.card, &mut self.sheet, self.size, effects, anchor));
    }

    fn motion(&mut self, file: &str) -> Vec<u8> {
        super::assets::motion(file).to_vec()
    }
}

/// The pet's all.
struct Life {
    pet: Pet,
    home: Home,
    watch: Watch,
    /// Shown, and somewhere it can be seen.
    visible: bool,
    /// While it is, macOS is not to have the app nap.
    awake: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// When the next frame is due.
    frame_at: f64,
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

/// Makes the pet and its window, and has them go on by themselves; or says why that
/// cannot be.
pub fn begin() -> Result<(), String> {
    let life = Life::begin()?;
    LIFE.set(Some(life));
    extern "C-unwind" fn due(_: *mut CFRunLoopTimer, _: *mut c_void) {
        turn();
    }
    extern "C-unwind" fn woken(_: *mut c_void) {
        turn();
    }
    let main = CFRunLoop::main().ok_or("no run loop")?;
    // SAFETY: a timer and a source of the main thread's, there as long as the app runs;
    // neither is given anything to keep.
    unsafe {
        // Again and again, but never by itself: it is set anew each time.
        let timer = CFRunLoopTimer::new(None, CFAbsoluteTimeGetCurrent(), 1e9, 0, 0, Some(due), std::ptr::null_mut()).ok_or("no timer")?;
        main.add_timer(Some(&timer), kCFRunLoopCommonModes);
        TIMER.set(Some(timer));
        let mut context: CFRunLoopSourceContext = std::mem::zeroed();
        context.perform = Some(woken);
        let source = CFRunLoopSource::new(None, 0, &mut context).ok_or("no source")?;
        main.add_source(Some(&source), kCFRunLoopCommonModes);
        let _ = WAKER.set(Waker(source, main));
    }
    turn();
    Ok(())
}

impl Life {
    fn begin() -> Result<Life, String> {
        let settings = app::settings();
        let (width, height) = size(settings.scale, 1.0);
        let areas = sys::work_areas();
        let in_reach = settings.position.is_some_and(|p| is_in_reach(p, &settings, &areas));
        let at = match settings.position {
            Some(p) => placement::keep_reachable(Rect { x: p.x, y: p.y, width, height }, &areas).unwrap_or((p.x, p.y)),
            None => areas.first().map_or((100.0, 100.0), |main| placement::first_spot(*main, width, height)),
        };
        let at = v2(at.0.round(), at.1.round());

        let card = Card::open()?;
        let model = Model::load(super::assets::MODEL)?;
        let cat = Cat::new(&card, &model)?;
        let sheet = Sheet::new();
        let window = glass::make(Which::Pet, Rect { x: at.x, y: at.y, width, height }, &sheet.layer);
        window.setTitle(ns_string!("MonaPet"));
        // Resized, what it shows stays standing where it is till it is drawn anew.
        // SAFETY: a name the system has.
        sheet.layer.setContentsGravity(unsafe { kCAGravityBottom });
        let mut home = Home {
            number: window.windowNumber(),
            window,
            at,
            told: at,
            size: v2(width, height),
            scale: 1.0,
            card,
            cat,
            sheet,
            buttons: Buttons::default(),
            dust: Dust::default(),
            wide: 1.0,
            pointer: Watching { last: None, moved_at: 0.0, next: 0.0, hit: false, through: true, grabbing: false },
            carry: None,
            perch: None,
            shifted: false,
            left: Left::new(settings.position, in_reach, sys::layout()),
            settings,
        };
        home.note_screen();
        home.fit_sheet();
        let pet = Pet::new(model, home.size, for_pet(&home.settings), &super::assets::motions(), super::assets::dances(), &mut home)?;
        home.layer();
        let mut life = Life { pet, home, watch: Watch::new(), visible: false, awake: None, frame_at: 0.0 };
        life.pet.forget_looks();
        life.see_to_events();
        life.draw_frame();
        life.see_to_events();
        glass::show(&life.home.window, true);
        life.mind_sight();
        sys::tidy();
        Ok(life)
    }

    fn see_to_all(&mut self) {
        self.see_to_events();
        self.hear();
        self.see_to_time();
        self.hear();
    }

    fn draw_frame(&mut self) {
        // Awake as it is, it looks where the cursor is, not to be woken for that alone.
        self.look_at_cursor();
        let began = sys::now();
        let rate = self.pet.frame(began, &mut self.home);
        self.frame_at = if rate < IN_STEP_FROM { began + 1000.0 / rate } else { sys::screen_after(began + 1000.0 / rate - FRAME_EARLY) };
    }

    /// When there is next something to do.
    fn next(&self) -> f64 {
        if !WORDS.lock().unwrap().is_empty() || EVENTS.with_borrow(|events| !events.is_empty()) {
            return 0.0;
        }
        let now = sys::now();
        let home = &self.home;
        let mut next = home.dust.next().unwrap_or(f64::INFINITY).min(self.watch.next);
        let mut or = |at: Option<f64>| next = at.map_or(next, |at| next.min(at));
        or(home.buttons.next());
        or(self.pet.next_due());
        or(home.carry.as_ref().map(|carry| carry.next));
        or(home.perch.as_ref().map(|perch| now + perch.next().saturating_duration_since(std::time::Instant::now()).as_secs_f64() * 1000.0));
        if self.visible {
            or(Some(self.frame_at));
            or(Some(home.pointer.next));
        }
        next
    }

    /// Does whatever is due by now.
    fn see_to_time(&mut self) {
        let now = sys::now();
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
        if self.visible && self.frame_at <= sys::now() {
            self.draw_frame();
        }
        let over_pet = self.home.over_pet();
        self.home.dust.tidy();
        self.home.buttons.tend(over_pet);
        if self.watch.look(self.visible) {
            self.look_around();
        }
        self.see_to_events();
    }

    /// Carried, the window goes where the cursor is, each time the screen is drawn.
    fn carry_on(&mut self) {
        let Some(carry) = &mut self.home.carry else { return };
        carry.next = sys::screen_after(sys::now() + 1.0).max(sys::now() + 4.0);
        if !sys::left_button_down() {
            return;
        }
        let cursor = sys::cursor();
        let to = cursor - carry.by;
        if std::mem::replace(&mut carry.at, to) != to {
            self.home.go(to, true);
            self.see_to_events();
            self.pet.window_moved(sys::now(), to, &mut self.home);
        }
    }

    fn look_at_cursor(&mut self) {
        let now = sys::now();
        let cursor = sys::cursor();
        let frame = self.home.frame();
        let at = cursor - self.home.at;
        let within = |margin: f64| at.x >= -margin && at.y >= -margin && at.x < frame.width + margin && at.y < frame.height + margin;
        let pointer = Pointer { at, inside: within(0.0), pressed: Some(sys::left_button_down()) };
        let watching = &mut self.home.pointer;
        let same = watching.last.replace(pointer) == Some(pointer);
        if !same {
            watching.moved_at = now;
        }
        let still = now - watching.moved_at > POINTER_STILL;
        watching.next = now + if within(NEAR) && !still { POINTER_NEAR } else { POINTER_FAR };
        if same {
            return;
        }
        if !pointer.inside {
            self.home.pointer.hit = false;
        }
        self.home.mind_clicks();
        self.pet.pointed(now, pointer, &mut self.home);
    }

    fn see_to_events(&mut self) {
        while let Some(event) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
            self.see_to(event);
        }
    }

    fn see_to(&mut self, event: Event) {
        let (pet, home, now) = (&mut self.pet, &mut self.home, sys::now());
        match event {
            Event::Mouse(Which::Pet, what, screen) => {
                let at = screen - home.at;
                match what {
                    Mouse::Down => pet.pressed(now, at, screen, home),
                    Mouse::Moved => pet.mouse_moved(now, at, screen, home),
                    Mouse::Up => pet.released(now, home),
                    Mouse::RightDown => pet.right_clicked(now, home),
                }
            }
            Event::Mouse(Which::Buttons, what, at) => home.buttons.mouse(what, at),
            Event::Mouse(Which::Trail, ..) => {}
            Event::Moved => {
                home.tell_appkit();
                home.note_place();
                pet.window_moved(now, home.at, home);
            }
            Event::Screens => {
                let frame = sys::from_appkit(home.window.frame());
                let at = v2(frame.x, frame.y);
                if at != home.told {
                    // Told late of where the pet went, or moved by the system, a screen
                    // being gone or waking up: that is not its place.
                    let off = at - home.at;
                    (home.at, home.told) = (at, at);
                    if off.x.abs().max(off.y.abs()) >= 1.0 {
                        home.left.stray();
                    }
                    happened(Event::Moved);
                }
                if home.note_screen() {
                    home.fit_sheet();
                    pet.redraw(home);
                }
            }
            Event::Sight => self.mind_sight(),
            Event::Refit => {
                if home.refit() {
                    let size = home.size;
                    pet.resize(size);
                    if self.visible {
                        pet.redraw(home);
                    }
                }
            }
            Event::ButtonsUp(up) => pet.buttons(up),
            Event::PerchMoved => {
                if let Some(to) = home.perch.as_mut().and_then(Follower::follow) {
                    home.go(to, true);
                }
            }
            Event::PerchLost(at) => pet.perch_lost(now, at, home),
        }
    }

    /// Hears what the rest of the app has to say.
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
                Word::Recoloured => self.home.buttons.draw(),
            }
            self.see_to_events();
        }
    }

    fn set_settings(&mut self) {
        let new = app::settings();
        let old = std::mem::replace(&mut self.home.settings, new.clone());
        if old.scale != new.scale {
            // The buttons would be left hanging where its feet were.
            self.home.buttons.hide();
            self.see_to(Event::Refit);
            // Its top left is elsewhere now, its feet being where they were.
            self.home.note_place();
        }
        if (old.always_on_top, old.hide_in_full_screen) != (new.always_on_top, new.hide_in_full_screen) {
            self.home.layer();
        }
        if new.click_through {
            self.home.buttons.hide();
        }
        self.home.mind_clicks();
        self.pet.set_settings(sys::now(), for_pet(&new), &mut self.home);
        self.home.buttons.draw();
    }

    /// Sees to the pet being where it was left, the screens maybe having changed.
    fn look_around(&mut self) {
        let home = &mut self.home;
        if home.carry.is_some() || home.pointer.grabbing {
            return;
        }
        let (layout, areas) = (sys::layout(), sys::work_areas());
        if let Some(place) = home.left.back(&layout, |p| is_in_reach(p, &home.settings, &areas)) {
            home.left.put(layout);
            // On another app's window it goes where that does.
            if home.perch.is_none() {
                let (usual, _) = size(home.settings.scale, 1.0);
                self.pet.put_back(home);
                home.go(v2(place.x + (usual - home.size.x) / 2.0, place.y), false);
            }
            // Told even if it was there all along.
            happened(Event::Moved);
        } else if let Some((x, y)) = placement::keep_reachable(home.frame(), &areas) {
            home.go(v2(x, y), false);
        }
        self.see_to_events();
    }

    /// Shows the pet, or not, as it is to be now.
    fn show_as_set(&mut self) {
        let shown = app::is_visible();
        if shown == self.home.window.isVisible() {
            return;
        }
        if !shown {
            self.home.buttons.hide();
            self.home.dust.put_away();
        } else {
            // In its place before it is seen.
            self.look_around();
        }
        glass::show(&self.home.window, shown);
        self.mind_sight();
    }

    /// The pet goes on only while it can be seen; what is not drawn takes no memory
    /// either.
    fn mind_sight(&mut self) {
        let shown = self.home.window.isVisible();
        let visible = shown && self.home.can_be_seen();
        if std::mem::replace(&mut self.visible, visible) == visible {
            return;
        }
        let system = NSProcessInfo::processInfo();
        if visible {
            self.awake = Some(system.beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, ns_string!("The pet is in sight")));
            self.pet.shown_again(sys::now(), &mut self.home);
            self.draw_frame();
            return;
        }
        if let Some(awake) = self.awake.take() {
            // SAFETY: begun above, and ended just this once.
            unsafe { system.endActivity(&awake) };
        }
        self.home.cat.rest();
        // Only covered, it is to be there the moment it no longer is.
        if !shown {
            self.home.sheet.clear();
            sys::tidy();
        }
    }
}

/// Where the window is, or would be as wide as usual, which it is when it next opens.
fn usual_place(settings: &Settings, now: Rect) -> Position {
    let (usual, _) = size(settings.scale, 1.0);
    Position { x: now.x + (now.width - usual) / 2.0, y: now.y }
}

/// Whether the pet can be seen, left there, on the screens there are (none, as they all
/// sleep: it cannot).
fn is_in_reach(at: Position, settings: &Settings, areas: &[Rect]) -> bool {
    let (width, height) = size(settings.scale, 1.0);
    !areas.is_empty() && placement::keep_reachable(Rect { x: at.x, y: at.y, width, height }, areas).is_none()
}

/// Listens to what the computer plays only while something is played, the pet does
/// something to it, and somebody may be there to see it. From any thread.
pub fn listen_as_set() {
    // One at a time: the last to be asked is the last to be done.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let wanted = app::settings().music != Music::Off && app::is_visible();
    let on = wanted && !app::is_unwatched() && playing::anything();
    if !on {
        playing::keep_heard(listen::quiet_for());
    }
    audio::keep_ready(wanted);
    listen::set(on);
    if !on {
        audio::make_ready();
    }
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
