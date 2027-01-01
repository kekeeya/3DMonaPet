//! The app as a whole: how things are, for all its threads to go by, and what a
//! change of it sets off. Also whether the user is typing or away, looked at now
//! and then: only how long ago the last key or click was, never which key.

use super::home::{self, Word};
use super::{host, listen, sys};
use crate::app::keys::Action;
use crate::app::settings::{Language, Position, Settings};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const POLL_INTERVAL: Duration = Duration::from_millis(200);
/// A key within this many seconds means typing.
const TYPING_WITHIN: f64 = 1.5;
/// How often to check the pet is still on a screen, in polls.
const PLACEMENT_EVERY: u32 = 10;
/// How often, away, to look whether the user is back, in polls.
const RETURN_EVERY: u32 = 15;
/// How long after the button is let go the pet may still be falling, or coming back
/// into sight by itself.
const PUT_DOWN_FOR: f64 = 3.0;
/// Where the pet is, is saved once it has kept still this long: a drag writes the
/// file once, not on every step.
const STILL_FOR: Duration = Duration::from_millis(500);
/// The settings not to be written, how long before trying again.
const WRITE_AGAIN: Duration = Duration::from_secs(5);

struct State {
    settings: Settings,
    path: PathBuf,
    visible: bool,
    /// Kept out of sight while an app fills its screen.
    kept_out: bool,
    /// The computer is locked, or its screens are off: there is nobody to see it.
    locked: bool,
    dark: bool,
    /// The pet sits, told to or of its own accord.
    sitting: bool,
    /// Where the window was moved to and when, until it is saved.
    unsaved: Option<(Position, Instant)>,
    /// The settings changed, and are yet to be written down.
    unwritten: bool,
    /// When it last could not be written.
    failed_at: Option<Instant>,
    /// The shortcuts another app has.
    taken: Vec<Action>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    let path = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("io.dollpal.monapet").join("settings.json");
    Mutex::new(State { settings: Settings::load(&path), path, visible: true, kept_out: false, locked: false, dark: false, sitting: false, unsaved: None, unwritten: false, failed_at: None, taken: Vec::new() })
});

fn with<T>(what: impl FnOnce(&mut State) -> T) -> T {
    what(&mut STATE.lock().unwrap_or_else(|broken| broken.into_inner()))
}

pub fn settings() -> Settings {
    with(|s| s.settings.clone())
}

/// The language chosen, or the system's: Chinese for any Chinese, English otherwise.
pub fn language(settings: &Settings) -> Language {
    static SYSTEM: OnceLock<Language> = OnceLock::new();
    settings.language.unwrap_or_else(|| *SYSTEM.get_or_init(|| if sys_locale::get_locale().unwrap_or_default().starts_with("zh") { Language::Zh } else { Language::En }))
}

/// Changes the settings, and has all that goes by them know.
pub fn update(change: impl FnOnce(&mut Settings)) {
    with(|s| {
        change(&mut s.settings);
        s.unwritten = true;
    });
    home::tell(Word::Settings);
    host::tell(host::CHANGED);
    home::listen_as_set();
}

pub fn is_visible() -> bool {
    with(|s| s.visible)
}

impl State {
    fn in_sight(&self) -> bool {
        self.visible && !self.kept_out && !self.locked && !self.dark
    }
}

/// Shown, not kept out of sight, and somebody may be there to see it.
pub fn in_sight() -> bool {
    with(|s| s.in_sight())
}

/// Changes what it goes by, and has the pet come or go if that makes a difference.
fn see_whether(change: impl FnOnce(&mut State)) {
    let differs = with(|s| {
        let was = s.in_sight();
        change(s);
        s.in_sight() != was
    });
    if differs {
        home::tell(Word::Shown);
        home::listen_as_set();
    }
}

/// The computer was locked, or unlocked.
pub fn set_locked(locked: bool) {
    see_whether(|s| s.locked = locked);
}

/// The screens went off, or on.
pub fn set_dark(dark: bool) {
    see_whether(|s| s.dark = dark);
}

/// Should Windows not have said that the user is back: looked for now and then.
fn mind_return() {
    let (locked, dark) = with(|s| (s.locked, s.dark));
    if locked && sys::is_locked() == Some(false) {
        set_locked(false);
    }
    // Whatever is typed or clicked has the screens go on.
    if dark && sys::seconds_since_input().is_some_and(|s| s < 1.0) {
        set_dark(false);
    }
}

pub fn set_visible(visible: bool) {
    with(|s| s.visible = visible);
    home::tell(Word::Shown);
    home::listen_as_set();
}

pub fn is_sitting() -> bool {
    with(|s| s.sitting)
}

/// The pet says whether it sits now.
pub fn set_sitting(on: bool) {
    with(|s| s.sitting = on);
}

/// Has the pet sit down and stay sat, or stand up and do as it likes.
pub fn sit(on: bool) {
    home::tell(Word::Sit(on));
}

pub fn taken() -> Vec<Action> {
    with(|s| s.taken.clone())
}

pub fn set_taken(taken: Vec<Action>) {
    with(|s| s.taken = taken);
}

pub fn open_settings() {
    host::tell(host::SETTINGS);
}

pub fn act(action: Action) {
    match action {
        Action::Visible => set_visible(!is_visible()),
        Action::ClickThrough => update(|s| s.click_through = !s.click_through),
        Action::Sit => sit(!is_sitting()),
        Action::Music => update(|s| s.music = s.music.next()),
    }
}

/// Notes where the pet's window was moved, saved once it stays put.
pub fn moved(position: Position) {
    with(|s| s.unsaved = Some((position, Instant::now())));
}

/// Writes the settings down, if they changed, and with them where the pet is, if it has
/// kept still `for_long`. A disk can be slow: nothing else waits for it meanwhile.
fn save(for_long: Duration) {
    /// One at a time: the newest is written last.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap();
    let changed = with(|s| {
        if for_long > Duration::ZERO && s.failed_at.is_some_and(|at| at.elapsed() < WRITE_AGAIN) {
            return None;
        }
        if let Some((position, _)) = s.unsaved.take_if(|(_, at)| at.elapsed() >= for_long) {
            s.unwritten |= s.settings.position.replace(position) != Some(position);
        }
        std::mem::take(&mut s.unwritten).then(|| (s.settings.clone(), s.path.clone()))
    });
    if let Some((settings, path)) = changed
        && let Err(e) = settings.save(&path)
    {
        eprintln!("MonaPet: could not save settings: {e}");
        with(|s| (s.unwritten, s.failed_at) = (true, Some(Instant::now())));
    }
}

/// The app is about to close.
pub fn finish() {
    save(Duration::ZERO);
}

// --- Typing, or away -------------------------------------------------------------

/// When the pet was last touched: petted, tapped or held.
static TOUCHED: Mutex<Option<Instant>> = Mutex::new(None);
/// Asked to fall asleep now (posing to music a long while), not waiting for the user
/// to be away: woken as ever.
static SLEEP_NOW: AtomicBool = AtomicBool::new(false);

/// The pet is touched: the user is not away.
pub fn touched() {
    *TOUCHED.lock().unwrap() = Some(Instant::now());
}

fn touched_for() -> f64 {
    TOUCHED.lock().unwrap().map_or(f64::INFINITY, |at| at.elapsed().as_secs_f64())
}

/// Seconds since a key, a click or a touch of the pet.
fn deliberate_for() -> f64 {
    sys::seconds_since_deliberate().min(touched_for())
}

/// The pet falls asleep now, woken as from any sleep: if the user has not typed,
/// clicked or touched it for `quiet` seconds.
pub fn fall_asleep(quiet: f64) {
    if deliberate_for() >= quiet {
        SLEEP_NOW.store(true, Ordering::Relaxed);
    }
}

pub fn start_watching() {
    touched();
    std::thread::spawn(watch);
}

fn watch() {
    let mut last = None;
    let mut polls = 0u32;
    // When the pet fell asleep, while it is.
    let mut asleep_since: Option<Instant> = None;
    loop {
        std::thread::sleep(POLL_INTERVAL);
        polls = polls.wrapping_add(1);
        let now = settings();
        let sleep_after = now.sleep_after_minutes * 60.0;
        if SLEEP_NOW.swap(false, Ordering::Relaxed) && asleep_since.is_none() && sleep_after > 0.0 {
            asleep_since = Some(Instant::now());
        }
        let asleep = sleep_after > 0.0
            && match asleep_since {
                // Woken by something done on purpose, or by music playing: not by the
                // mouse merely moving, or scrolling.
                Some(since) => deliberate_for() >= since.elapsed().as_secs_f64() && !listen::hearing_music(),
                // Counted from the last of any input, a touch, or a sound heard.
                None => sys::seconds_since_input().is_some_and(|s| s.min(touched_for()).min(listen::quiet_for().unwrap_or(f64::INFINITY)) >= sleep_after),
            };
        if asleep {
            asleep_since.get_or_insert_with(Instant::now);
        } else if asleep_since.take().is_some() {
            // Woken, however: awake a whole while again before it dozes off.
            touched();
        }
        let activity = (sys::seconds_since_key() < TYPING_WITHIN, asleep);
        if last.replace(activity) != Some(activity) {
            home::tell(Word::Activity { typing: activity.0, asleep });
        }

        let out = now.hide_in_full_screen && sys::full_screen_by_pet();
        see_whether(|s| s.kept_out = out);
        if polls % RETURN_EVERY == 0 {
            mind_return();
        }
        save(STILL_FOR);
        // The screens may have changed: it sees to where it is to be. Not while it is
        // being carried, or let go of: put down, it sees to that itself.
        if polls % PLACEMENT_EVERY == 0
            && is_visible()
            && !sys::left_button_down()
            && sys::seconds_since_let_go() > PUT_DOWN_FOR
        {
            home::tell(Word::LookAround);
        }
    }
}
