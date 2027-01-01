//! Whether any app is playing sound: only then is it listened to, and only then does
//! macOS show, in the menu bar, that the pet hears what the Mac plays. The system says
//! as each app begins and stops: next to nothing is asked meanwhile, and nothing heard.

use super::home;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Listened on for this long after the last app stops: from one song to the next is no
/// time to start afresh. By then the pet has long let go of the music.
const LINGER: Duration = Duration::from_secs(10);
/// How often an app that only listens is asked whether it plays by now.
const ASK_EVERY: Duration = Duration::from_secs(1);

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

type Listener = extern "C" fn(u32, u32, *const Address, *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> i32;
    fn AudioObjectGetPropertyData(object: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    fn AudioObjectAddPropertyListener(object: u32, address: *const Address, listener: Listener, client: *mut c_void) -> i32;
}

const fn address(selector: &[u8; 4]) -> Address {
    Address { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*b"glob"), element: 0 }
}

/// The system's sound as a whole, the apps that have to do with it, whose they are, and
/// whether one of them has sound going, in or out: the system tells of that changing,
/// but not of whether it is playing.
const SYSTEM: u32 = 1;
const APPS: Address = address(b"prs#");
const PROCESS: Address = address(b"ppid");
const GOING: Address = address(b"pir?");
const PLAYING: Address = address(b"piro");

fn apps() -> Option<Vec<u32>> {
    let mut size = 0;
    // SAFETY: the list is asked for with room for as many as there are said to be.
    unsafe {
        if AudioObjectGetPropertyDataSize(SYSTEM, &APPS, 0, std::ptr::null(), &mut size) != 0 {
            return None;
        }
        let mut apps = vec![0u32; size as usize / size_of::<u32>()];
        if AudioObjectGetPropertyData(SYSTEM, &APPS, 0, std::ptr::null(), &mut size, apps.as_mut_ptr().cast()) != 0 {
            return None;
        }
        apps.truncate(size as usize / size_of::<u32>());
        Some(apps)
    }
}

/// Nought, if it is gone.
fn ask(app: u32, what: &Address) -> u32 {
    let (mut answer, mut size) = (0u32, size_of::<u32>() as u32);
    // SAFETY: the answer is one number, and there is room for it.
    let status = unsafe { AudioObjectGetPropertyData(app, what, 0, std::ptr::null(), &mut size, (&raw mut answer).cast()) };
    if status == 0 { answer } else { 0 }
}

/// What an app does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sound {
    None,
    /// Only listens, as far as is known.
    In,
    Plays,
}

fn sound(app: u32) -> Sound {
    if ask(app, &PLAYING) != 0 {
        Sound::Plays
    } else if ask(app, &GOING) != 0 && ask(app, &PROCESS) != std::process::id() {
        Sound::In
    } else {
        Sound::None
    }
}

/// What has changed: an app, or (`SYSTEM`) which there are.
static CHANGED: OnceLock<Sender<u32>> = OnceLock::new();

extern "C" fn changed(object: u32, _: u32, _: *const Address, _: *mut c_void) -> i32 {
    if let Some(changed) = CHANGED.get() {
        let _ = changed.send(object);
    }
    0
}

fn tell_of(object: u32, what: &Address) -> bool {
    // SAFETY: the listener is there for good, and takes nothing with it.
    unsafe { AudioObjectAddPropertyListener(object, what, changed, std::ptr::null_mut()) == 0 }
}

/// Whether there is anything to listen to; there is, for all that is known, where the
/// system cannot say.
static ANYTHING: AtomicBool = AtomicBool::new(false);
/// When something was last heard, as listening last ended.
static HEARD_AT: Mutex<Option<Instant>> = Mutex::new(None);

pub fn anything() -> bool {
    ANYTHING.load(Ordering::Relaxed)
}

/// Seconds since something was last heard before listening last ended.
pub fn quiet_for() -> Option<f64> {
    HEARD_AT.lock().unwrap().map(|at| at.elapsed().as_secs_f64())
}

/// Keeps when something was last heard, listening being about to end.
pub fn keep_heard(quiet: Option<f64>) {
    if let Some(at) = quiet.and_then(|quiet| Instant::now().checked_sub(Duration::from_secs_f64(quiet))) {
        *HEARD_AT.lock().unwrap() = Some(at);
    }
}

fn set(anything: bool) {
    if ANYTHING.swap(anything, Ordering::Relaxed) != anything {
        home::listen_as_set();
    }
}

/// Begins to mind which apps play.
pub fn mind() {
    let (send, changes) = channel();
    if CHANGED.set(send).is_ok() {
        std::thread::spawn(move || watch(&changes));
    }
}

fn watch(changes: &Receiver<u32>) {
    // Told of first, looked at after: none slips by in between.
    if !tell_of(SYSTEM, &APPS) {
        return set(true);
    }
    let mut known: HashMap<u32, Sound> = HashMap::new();
    let mut change = Some(SYSTEM);
    let mut stopped: Option<Instant> = None;
    loop {
        match change {
            Some(SYSTEM) => {
                if let Some(apps) = apps() {
                    known.retain(|app, _| apps.contains(app));
                    for app in apps {
                        known.entry(app).or_insert_with(|| {
                            tell_of(app, &GOING);
                            sound(app)
                        });
                    }
                }
            }
            Some(app) => {
                if let Some(known) = known.get_mut(&app) {
                    *known = sound(app);
                }
            }
            None => known.iter_mut().filter(|(_, known)| **known == Sound::In).for_each(|(&app, known)| *known = sound(app)),
        }
        if known.values().any(|&sound| sound == Sound::Plays) {
            stopped = None;
            set(true);
        } else if anything() && stopped.get_or_insert_with(Instant::now).elapsed() >= LINGER {
            stopped = None;
            set(false);
        }
        let ask = (!anything() || stopped.is_some()) && known.values().any(|&sound| sound == Sound::In);
        let wait = stopped.map(|at| LINGER.saturating_sub(at.elapsed())).into_iter().chain(ask.then_some(ASK_EVERY)).min();
        change = match wait {
            None => match changes.recv() {
                Ok(app) => Some(app),
                Err(_) => return,
            },
            Some(wait) => match changes.recv_timeout(wait) {
                Ok(app) => Some(app),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
    }
}
