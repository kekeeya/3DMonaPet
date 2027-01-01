//! What is asked of macOS itself: the screens, other apps' windows, the cursor, and
//! how long ago the user last did something. Places are in points from the top left
//! of the main screen, as windows' bounds are.

use crate::app::placement::Rect;
use crate::core::math::{V2, v2};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSScreen};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect};
use objc2_core_graphics::{CGDisplayBounds, CGDisplayIsAsleep, CGEvent, CGEventSource, CGEventSourceStateID, CGEventType, CGMainDisplayID, CGMouseButton, CGRectMakeWithDictionaryRepresentation, CGSessionCopyCurrentDictionary, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString};
use objc2_quartz_core::CADisplayLink;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

/// This is the main thread: all but the listening is done on it.
pub fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("on the main thread")
}

/// Whether nobody can be looking: the screens are off, the Mac is locked, or another
/// user has it.
pub fn is_unwatched() -> bool {
    if CGDisplayIsAsleep(CGMainDisplayID()) {
        return true;
    }
    let Some(session) = CGSessionCopyCurrentDictionary() else { return false };
    // SAFETY: a dictionary with names for keys, as this one is.
    let session = unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(session) };
    let is = |what: &'static str| session.get(&CFString::from_static_str(what)).and_then(|is| is.downcast::<CFBoolean>().ok()).map(|is| is.value());
    is("CGSSessionScreenIsLocked") == Some(true) || is("kCGSSessionOnConsoleKey") == Some(false)
}

/// Milliseconds since the computer was started, on the clock the screen goes by.
pub fn now() -> f64 {
    objc2_quartz_core::CACurrentMediaTime() * 1000.0
}

// --- The screen's own pictures ----------------------------------------------------------

/// How often that is noted again, the screen's clock not being quite this one.
const NOTED_EVERY: f64 = 4000.0;
/// Known that long ago, it is no more to go by.
const KNOWN_FOR: f64 = 60_000.0;

thread_local! {
    static NOTE_AT: Cell<f64> = const { Cell::new(0.0) };
    /// Goes by the screen's own clock, started now and then for a single picture.
    static CLOCK: RefCell<Option<Retained<CADisplayLink>>> = const { RefCell::new(None) };
    /// When it last started on one, as noted, and the one noted before that, in
    /// milliseconds; nought: not known.
    static SHOWN: Cell<[f64; 2]> = const { Cell::new([0.0; 2]) };
    /// How long the screen takes for a picture, as it says itself.
    static PERIOD: Cell<f64> = const { Cell::new(0.0) };
}

/// Notes, now and then, when the screen starts on a picture: for each one drawn.
pub fn note_the_screen() {
    let now = now();
    if now >= NOTE_AT.get() {
        NOTE_AT.set(now + NOTED_EVERY);
        CLOCK.with_borrow(|clock| clock.iter().for_each(|clock| clock.setPaused(false)));
    }
}

define_class!(
    /// Told by the screen's clock of each picture it starts on.
    // SAFETY: nothing is asked of those that are an NSObject, and it is not dropped anyhow.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Noter;

    impl Noter {
        #[unsafe(method(starts:))]
        fn starts(&self, clock: &CADisplayLink) {
            // Of one, each time.
            clock.setPaused(true);
            SHOWN.set([clock.timestamp() * 1000.0, SHOWN.get()[0]]);
        }
    }
);

/// The pet is on a screen, that may be another.
pub fn on_screen(screen: Option<&NSScreen>) {
    PERIOD.set(screen.map_or(0.0, |screen| screen.minimumRefreshInterval() * 1000.0));
    let clock = screen.and_then(clock_of);
    if let Some(was) = CLOCK.replace(clock) {
        was.invalidate();
    }
    SHOWN.set([0.0; 2]);
    NOTE_AT.set(0.0);
}

/// Its clock, not going yet. There is none before macOS 14: pictures are then drawn
/// when it is time, wherever the screen is.
fn clock_of(screen: &NSScreen) -> Option<Retained<CADisplayLink>> {
    if !screen.respondsToSelector(sel!(displayLinkWithTarget:selector:)) {
        return None;
    }
    // SAFETY: the clock keeps the noter, which has the method; both are of this thread.
    unsafe {
        let noter: Retained<Noter> = msg_send![Noter::alloc(main_thread()), init];
        let clock = screen.displayLinkWithTarget_selector(&noter, sel!(starts:));
        clock.setPaused(true);
        clock.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
        Some(clock)
    }
}

/// When the screen next starts on a picture, no sooner than `from`: what is drawn and
/// moved right after shows in it together.
pub fn screen_after(from: f64) -> f64 {
    /// That much after it starts: not still in the last one, for being a bit early.
    const AFTER: f64 = 0.4;
    let ([last, before], told) = (SHOWN.get(), PERIOD.get());
    if last <= 0.0 || from - last > KNOWN_FOR || !(1.0..=100.0).contains(&told) {
        return from;
    }
    // Between two of them there are so many pictures: from that, how long one is, more
    // exactly than told.
    let pictures = ((last - before) / told).round();
    let measured = (last - before) / pictures;
    let every = if before > 0.0 && pictures >= 1.0 && (measured / told - 1.0).abs() < 0.01 { measured } else { told };
    last + ((from - last) / every).ceil() * every + AFTER
}

// --- The screens ---------------------------------------------------------------------

/// How tall the main screen is, which AppKit counts places up from the bottom of.
fn main_height() -> f64 {
    CGDisplayBounds(CGMainDisplayID()).size.height
}

/// A rectangle as AppKit has it, and the other way round.
pub fn flipped(of: Rect) -> NSRect {
    NSRect::new(NSPoint::new(of.x, main_height() - of.y - of.height), NSSize::new(of.width, of.height))
}

pub fn from_appkit(of: NSRect) -> Rect {
    Rect { x: of.origin.x, y: main_height() - of.origin.y - of.size.height, width: of.size.width, height: of.size.height }
}

/// The screens' usable areas, the main one's first.
pub fn work_areas() -> Vec<Rect> {
    let height = main_height();
    let screens = NSScreen::screens(main_thread());
    let areas = screens.iter().map(|screen| {
        let area = screen.visibleFrame();
        Rect { x: area.origin.x, y: height - area.origin.y - area.size.height, width: area.size.width, height: area.size.height }
    });
    areas.collect()
}

/// The screens there are, to tell whether they are others than before: where each is, in
/// points, and how many pixels one is there.
pub type Layout = Vec<[i64; 5]>;

pub fn layout() -> Layout {
    let height = main_height();
    let screens = NSScreen::screens(main_thread());
    let each = screens.iter().map(|screen| {
        let (all, scale) = (screen.frame(), screen.backingScaleFactor());
        [all.origin.x, height - all.origin.y - all.size.height, all.size.width, all.size.height, scale].map(|v| v.round() as i64)
    });
    let mut all: Layout = each.collect();
    all.sort_unstable();
    all
}

/// Each screen's left and right, and how high a window's top may go on it: below the
/// menu bar.
pub fn screen_tops() -> Vec<(f64, f64, f64)> {
    let height = main_height();
    let screens = NSScreen::screens(main_thread());
    let tops = screens.iter().map(|screen| {
        let (frame, area) = (screen.frame(), screen.visibleFrame());
        (frame.origin.x, frame.origin.x + frame.size.width, height - area.origin.y - area.size.height)
    });
    tops.collect()
}

/// Whether apps are to be dark.
pub fn apps_are_dark() -> bool {
    NSApplication::sharedApplication(main_thread()).effectiveAppearance().name().to_string().contains("Dark")
}

// --- The user ------------------------------------------------------------------------

pub fn cursor() -> V2 {
    let mut at = CGPoint::default();
    // SAFETY: into room of its size. Many times quicker than making an event to ask.
    if unsafe { CGSGetCurrentCursorLocation(CGSMainConnectionID(), &mut at) } != 0 {
        at = CGEvent::location(CGEvent::new(None).as_deref());
    }
    v2(at.x, at.y)
}

const ANY: CGEventSourceStateID = CGEventSourceStateID::CombinedSessionState;

fn seconds_since(kinds: &[CGEventType]) -> f64 {
    kinds.iter().map(|&kind| CGEventSource::seconds_since_last_event_type(ANY, kind)).fold(f64::INFINITY, f64::min)
}

/// Whether the left button is down, wherever the cursor is.
pub fn left_button_down() -> bool {
    CGEventSource::button_state(ANY, CGMouseButton::Left)
}

/// Seconds since a key last went down anywhere: which one is not part of it.
pub fn seconds_since_key() -> f64 {
    seconds_since(&[CGEventType::KeyDown])
}

/// Seconds since any keyboard or mouse input, the mouse merely moving too.
pub fn seconds_since_input() -> f64 {
    // `kCGAnyInputEventType`.
    seconds_since(&[CGEventType(u32::MAX)])
}

/// Seconds since a mouse button last went down, anywhere.
pub fn seconds_since_press() -> f64 {
    seconds_since(&[CGEventType::LeftMouseDown, CGEventType::RightMouseDown, CGEventType::OtherMouseDown])
}

/// Seconds since the user last did something on purpose: a key (a modifier alone, or a
/// media key, too), or a click. The mouse merely moving, or scrolling, is not.
pub fn seconds_since_deliberate() -> f64 {
    // `NX_SYSDEFINED`: media and brightness keys.
    seconds_since(&[CGEventType::KeyDown, CGEventType::FlagsChanged, CGEventType(14)]).min(seconds_since_press())
}

/// Seconds since the left button last went up, anywhere.
pub fn seconds_since_let_go() -> f64 {
    seconds_since(&[CGEventType::LeftMouseUp])
}

// --- Windows -------------------------------------------------------------------------

type Told = extern "C" fn(event: u32, data: *const c_void, size: usize, context: *mut c_void);

// The window server's own calls, which have no public counterpart that does not wait
// on AppKit: the same since long before macOS 13.
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSMainConnectionID() -> i32;
    fn CGSGetCurrentCursorLocation(connection: i32, at: *mut CGPoint) -> i32;
    fn CGSMoveWindow(connection: i32, window: u32, to: *const CGPoint) -> i32;
    fn CGSGetWindowBounds(connection: i32, window: u32, bounds: *mut CGRect) -> i32;
    fn CGSRegisterNotifyProc(told: Told, event: u32, context: *mut c_void) -> i32;
    fn CGSRequestNotificationsForWindows(connection: i32, windows: *const u32, count: i32) -> i32;
}

/// Where any app's window has its top left, whether it shows or not. Quick.
pub fn window_origin(window: isize) -> Option<V2> {
    let mut bounds = CGRect::default();
    // SAFETY: into room of its size.
    let found = unsafe { CGSGetWindowBounds(CGSMainConnectionID(), window as u32, &mut bounds) == 0 };
    found.then_some(v2(bounds.origin.x, bounds.origin.y))
}

/// Puts this app's own window there at once, AppKit not told.
pub fn shift_window(window: isize, to: V2) -> bool {
    // SAFETY: the place is read during the call.
    unsafe { CGSMoveWindow(CGSMainConnectionID(), window as u32, &CGPoint::new(to.x, to.y)) == 0 }
}

/// A window moved, and resized (from its left or its top, it moves as well).
const MOVED: [u32; 2] = [806, 807];

thread_local! {
    static WATCHED: Cell<(isize, Option<fn()>)> = const { Cell::new((0, None)) };
    static TOLD_OF: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Has the window server say, on this thread, each time `window` (any app's) moves; or,
/// with none, no more. False where it will not.
pub fn tell_of_moves(window: Option<isize>, moved: fn()) -> bool {
    extern "C" fn told(_: u32, data: *const c_void, size: usize, _: *mut c_void) {
        if data.is_null() || size < 4 {
            return;
        }
        // SAFETY: these events' data begins with the window's number.
        let number = unsafe { data.cast::<u32>().read_unaligned() };
        let (window, moved) = WATCHED.get();
        if window == number as isize
            && let Some(moved) = moved
        {
            moved();
        }
    }
    WATCHED.set((window.unwrap_or(0), window.map(|_| moved)));
    // SAFETY: the callback is there for as long as the app runs, and the list is read
    // during the call.
    unsafe {
        let ready = TOLD_OF.get().unwrap_or_else(|| MOVED.iter().all(|&event| CGSRegisterNotifyProc(told, event, std::ptr::null_mut()) == 0));
        TOLD_OF.set(Some(ready));
        let windows = [window.unwrap_or(0) as u32];
        ready && CGSRequestNotificationsForWindows(CGSMainConnectionID(), windows.as_ptr(), i32::from(window.is_some())) == 0
    }
}

/// The windows on screen, front to back, each by its number: other apps' ordinary ones
/// only (not the menu bar, the Dock or this app's own).
pub fn window_frames() -> Vec<(isize, Rect)> {
    windows(CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements, 0)
}

/// Where a window is now, if it is still one of those: not closed, hidden, minimised
/// or on another desktop.
pub fn window_frame(window: isize) -> Option<Rect> {
    windows(CGWindowListOption::OptionIncludingWindow, window as u32).into_iter().find(|(own, _)| *own == window).map(|(_, frame)| frame)
}

fn windows(which: CGWindowListOption, of: u32) -> Vec<(isize, Rect)> {
    let ours = f64::from(std::process::id());
    let Some(list) = CGWindowListCopyWindowInfo(which, of) else { return Vec::new() };
    // SAFETY: a list of what is known of each window, by name.
    let list: CFRetained<CFArray<CFDictionary<CFString, CFType>>> = unsafe { CFRetained::cast_unchecked(list) };
    let names = ["kCGWindowNumber", "kCGWindowLayer", "kCGWindowOwnerPID", "kCGWindowAlpha", "kCGWindowIsOnscreen", "kCGWindowBounds"].map(CFString::from_static_str);
    let one = |info: &CFDictionary<CFString, CFType>| {
        let number = |i: usize| {
            let value = info.get(&names[i])?;
            // Whether it shows is told as yes or no, or not at all.
            value.downcast_ref::<CFNumber>().and_then(CFNumber::as_f64).or_else(|| value.downcast_ref::<objc2_core_foundation::CFBoolean>().map(|on| f64::from(on.as_bool())))
        };
        if number(1) != Some(0.0) || number(2) == Some(ours) || number(3) == Some(0.0) || number(4) != Some(1.0) {
            return None;
        }
        let bounds = info.get(&names[5])?;
        let mut frame = CGRect::default();
        // SAFETY: into room of its size.
        let read = unsafe { CGRectMakeWithDictionaryRepresentation(bounds.downcast_ref::<CFDictionary>(), &mut frame) };
        read.then_some((number(0)? as isize, Rect { x: frame.origin.x, y: frame.origin.y, width: frame.size.width, height: frame.size.height }))
    };
    list.iter().filter_map(|info| one(&info)).collect()
}

// --- Keys ----------------------------------------------------------------------------

const LETTERS: [u16; 26] = [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
const DIGITS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
const FUNCTIONS: [u16; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];
const OTHERS: [(&str, u16); 19] = [
    ("Equal", 24),
    ("Minus", 27),
    ("BracketRight", 30),
    ("BracketLeft", 33),
    ("Enter", 36),
    ("Quote", 39),
    ("Semicolon", 41),
    ("Backslash", 42),
    ("Comma", 43),
    ("Slash", 44),
    ("Period", 47),
    ("Tab", 48),
    ("Space", 49),
    ("Backquote", 50),
    ("ArrowLeft", 123),
    ("ArrowRight", 124),
    ("ArrowDown", 125),
    ("ArrowUp", 126),
    ("Home", 115),
];

/// The keys that may be in a shortcut, by their place on the keyboard, each with the
/// system's number for it.
fn keys() -> impl Iterator<Item = (String, u16)> {
    let letters = LETTERS.iter().zip('A'..).map(|(&code, letter)| (format!("Key{letter}"), code));
    let digits = DIGITS.iter().enumerate().map(|(i, &code)| (format!("Digit{i}"), code));
    let functions = FUNCTIONS.iter().zip(1..).map(|(&code, i)| (format!("F{i}"), code));
    letters.chain(digits).chain(functions).chain(OTHERS.iter().map(|&(name, code)| (name.to_string(), code)))
}

pub fn key_code(key: &str) -> Option<u16> {
    keys().find(|(name, _)| name == key).map(|(_, code)| code)
}

/// The key with a number, if it can be in a shortcut.
pub fn key_at(code: u16) -> Option<String> {
    keys().find(|&(_, own)| own == code).map(|(name, _)| name)
}

pub fn text(of: &str) -> Retained<NSString> {
    NSString::from_str(of)
}

/// Gives back to the system what was let go of and is only kept in case: much is needed
/// but once, to start with or while a window is open.
pub fn tidy() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: every zone, and as much as there is.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_number_of_its_own() {
        let all: Vec<(String, u16)> = keys().collect();
        for (name, code) in &all {
            assert_eq!((key_code(name), key_at(*code).as_ref()), (Some(*code), Some(name)));
        }
        assert_eq!((key_code("KeyM"), key_code("KeyP"), key_code("Digit0"), key_code("F5"), key_code("Escape")), (Some(46), Some(35), Some(29), Some(96), None));
        assert_eq!((key_at(53), key_at(51)), (None, None));
    }

    #[test]
    #[ignore = "reads the live screen"]
    fn lists_other_windows() {
        let frames = window_frames();
        println!("{} windows: {:?}", frames.len(), &frames[..frames.len().min(6)]);
        let (window, frame) = frames[0];
        assert_eq!(window_frame(window), Some(frame));
        assert_eq!(window_origin(window), Some(v2(frame.x, frame.y)));
    }
}
