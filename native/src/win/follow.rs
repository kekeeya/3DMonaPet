//! A cat sitting on another app's window goes where the window goes. Windows says
//! each time that window moves, and the pet's window is put after it there and then.
//!
//! Besides, it is looked at every so often: whether the window is still there, and
//! wide enough; and, while it is being moved, that no move is missed. The cat gets
//! off once the window is gone, too narrow, or so high its head is off the screen.

use super::home::{Event, happened};
use super::sys;
use crate::core::math::{V2, v2};
use crate::pet::{PERCH_MARGIN, Perch};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{EVENT_OBJECT_LOCATIONCHANGE, GetWindowThreadProcessId, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT};

/// How often, while the window is being moved by hand, where it is is asked
/// besides, should being told fall behind; and how often it is looked at otherwise.
const EVERY: Duration = Duration::from_millis(8);
const QUIET: Duration = Duration::from_millis(100);
/// How often it is made sure the window is still on screen, and wide enough: a far
/// dearer thing to ask than where it is.
const LOOK: Duration = Duration::from_millis(250);
/// How long the window may be gone, or too narrow, before the cat gives up on it: a
/// window being resized can briefly be neither.
const PATIENCE: Duration = Duration::from_millis(400);
/// How long the pet's window keeps still before the pet is told where it is.
const SETTLED: Duration = Duration::from_millis(150);
/// Moving with the button up a while, a window may be going off with its desktop,
/// another one shown: the cat stays where it is until the window has kept still this
/// long, where it went, still on screen. Just let go of, a window may still be
/// catching up with the cursor.
const LET_GO: Duration = Duration::from_millis(500);
/// How long a window that moved by itself must keep still to be followed.
const LANDED: Duration = Duration::from_millis(300);

/// Where the window sat on is.
struct Track {
    /// Where it was last seen, and since when it has been there.
    at: V2,
    since: Instant,
    /// Whether it moved by itself, and is not to be followed yet.
    leaving: bool,
    /// Where it was when the pet's window was last put after it.
    followed: Option<V2>,
}

impl Track {
    fn new(at: V2, now: Instant) -> Track {
        Track { at, since: now, leaving: false, followed: None }
    }

    /// The window seen at `at`, moved by hand (`held`) or not: where to follow it to,
    /// if the pet's window is not after it yet.
    fn seen(&mut self, at: V2, held: bool, now: Instant) -> Option<V2> {
        if at != self.at {
            (self.at, self.since) = (at, now);
            self.leaving |= !held;
        }
        (!self.leaving && self.followed != Some(at)).then(|| {
            self.followed = Some(at);
            at
        })
    }

    /// Seen on screen, still at `at`: one that moved by itself has landed, once it has
    /// kept still.
    fn on_screen(&mut self, at: V2, now: Instant) {
        if at == self.at && now.duration_since(self.since) > LANDED {
            self.leaving = false;
        }
    }
}

/// Whether the button is down, or was a moment ago: what moves is moved by hand.
fn held() -> bool {
    sys::left_button_down() || sys::seconds_since_let_go() < LET_GO.as_secs_f64()
}

/// Has Windows say each time a window moves, as the move is made, till dropped.
struct Hook(HWINEVENTHOOK);

thread_local! {
    static HOOKED: Cell<isize> = const { Cell::new(0) };
}

impl Hook {
    fn on(window: isize) -> Option<Hook> {
        unsafe extern "system" fn told(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
            if hwnd.0 as isize == HOOKED.get() && object == OBJID_WINDOW.0 {
                happened(Event::PerchMoved);
            }
        }
        HOOKED.set(window);
        // SAFETY: a hook of this thread's own, called from its message loop.
        let hook = unsafe {
            let mut owner = 0;
            let thread = GetWindowThreadProcessId(HWND(window as *mut _), Some(&mut owner));
            SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(told), owner, thread, WINEVENT_OUTOFCONTEXT)
        };
        (!hook.is_invalid()).then_some(Hook(hook))
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: made above, on this thread, and let go of just this once.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

/// What is to be done about the pet's window now.
#[derive(Default)]
pub struct Todo {
    /// It goes there.
    pub to: Option<V2>,
    /// The pet is told where it went.
    pub settled: bool,
}

pub struct Follower {
    perch: Perch,
    hook: Option<Hook>,
    track: Option<Track>,
    /// The screens' lefts, rights and highest tops.
    tops: Vec<(f64, f64, f64)>,
    /// How far down the pet's window the top of the cat's head is, sitting up; none
    /// till it has said.
    head_top: Option<f64>,
    /// Where the pet's window was last put.
    at: Option<V2>,
    /// Since when it has been there, while the pet is yet to be told.
    unsaid: Option<Instant>,
    /// Told to get off.
    lost: bool,
    fine_at: Instant,
    looked: Option<Instant>,
    next: Instant,
}

impl Follower {
    pub fn new(perch: Perch) -> Follower {
        let now = Instant::now();
        Follower { hook: Hook::on(perch.window), perch, track: None, tops: sys::screen_tops(), head_top: None, at: None, unsaid: None, lost: false, fine_at: now, looked: None, next: now }
    }

    pub fn head_at(&mut self, top: f64) {
        self.head_top = Some(top);
    }

    /// When it is next to be looked at.
    pub fn next(&self) -> Instant {
        self.next
    }

    /// Whether the pet is yet to be told where its window went.
    pub fn is_unsaid(&self) -> bool {
        self.unsaid.is_some()
    }

    /// Where the pet's window goes, the window sat on being where it now is.
    pub fn follow(&mut self) -> Option<V2> {
        let at = sys::window_origin(self.perch.window)?;
        let now = Instant::now();
        let at = self.track.get_or_insert_with(|| Track::new(at, now)).seen(at, held(), now)?;
        let to = v2(at.x + self.perch.dx, at.y - self.perch.floor_y);
        if self.at.replace(to) != Some(to) {
            self.unsaid = Some(now);
        }
        // The cat's head off the screen (not just its window's empty top): it gets off.
        let feet = to.x + self.perch.feet_x;
        let top = self.tops.iter().find(|&&(left, right, _)| feet >= left && feet < right).map(|&(_, _, top)| top);
        if let (Some(top), Some(head)) = (top, self.head_top)
            && to.y + head < top
        {
            self.get_off();
        }
        Some(to)
    }

    fn get_off(&mut self) {
        if !std::mem::replace(&mut self.lost, true) {
            happened(Event::PerchLost(self.at));
        }
    }

    /// Looks at it, if it is time to.
    pub fn look(&mut self) -> Todo {
        let now = Instant::now();
        if now < self.next {
            return Todo::default();
        }
        let mut todo = Todo { to: self.follow(), settled: false };
        let moving = self.track.as_ref().is_some_and(|t| t.since.elapsed() < LET_GO);
        let by_hand = held() && (moving || self.hook.is_none());
        if !by_hand && self.unsaid.is_some_and(|since| since.elapsed() > SETTLED) {
            self.unsaid = None;
            todo.settled = true;
        }
        if !self.lost && self.looked.is_none_or(|at| at.elapsed() >= LOOK) {
            self.looked = Some(now);
            let known = sys::window_frame(self.perch.window);
            let mut leaving = false;
            if let (Some(frame), Some(track)) = (known, self.track.as_mut()) {
                track.on_screen(v2(frame.x, frame.y), now);
                leaving = track.leaving;
            }
            let feet = self.perch.dx + self.perch.feet_x;
            if leaving || known.is_some_and(|frame| feet >= PERCH_MARGIN && feet <= frame.width - PERCH_MARGIN) {
                self.fine_at = now;
            } else if self.fine_at.elapsed() > PATIENCE {
                self.get_off();
            }
        }
        self.next = now + if by_hand { EVERY } else { QUIET };
        todo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: V2 = v2(0.0, 0.0);

    #[test]
    fn moved_by_hand_a_window_is_followed_at_once() {
        let now = Instant::now();
        let mut track = Track::new(HERE, now);
        assert_eq!(track.seen(HERE, false, now), Some(HERE));
        assert_eq!(track.seen(HERE, true, now), None);
        assert_eq!(track.seen(v2(5.0, 0.0), true, now), Some(v2(5.0, 0.0)));
        assert_eq!(track.seen(v2(5.0, 0.0), false, now), None);
    }

    #[test]
    fn moved_by_itself_it_is_followed_only_once_it_has_landed() {
        let start = Instant::now();
        let (there, further) = (v2(900.0, 0.0), v2(1000.0, 0.0));
        let mut track = Track::new(HERE, start);
        track.seen(HERE, false, start);
        assert_eq!(track.seen(there, false, start), None);
        let soon = start + Duration::from_millis(200);
        track.on_screen(there, soon);
        assert_eq!(track.seen(there, false, soon), None);
        // Gone on meanwhile: not landed yet.
        assert_eq!(track.seen(further, false, soon), None);
        let later = start + Duration::from_millis(400);
        track.on_screen(further, later);
        assert_eq!(track.seen(further, false, later), None);
        let landed = start + Duration::from_millis(600);
        track.on_screen(further, landed);
        assert_eq!(track.seen(further, false, landed), Some(further));
    }
}
