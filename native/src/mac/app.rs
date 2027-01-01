//! The app as a whole: how things are, for all in it to go by, and what a
//! change of it sets off. Also whether the user is typing or away, looked at now
//! and then: only how long ago the last key or click was, never which key.

use super::home::{self, Word};
use super::{host, listen, playing, sys};
use crate::app::keys::Action;
use crate::app::settings::{Language, Position, Settings};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How often the user is looked at, in milliseconds: and with the pet out of sight.
const POLL_INTERVAL: f64 = 200.0;
const POLL_UNSEEN: f64 = 1000.0;
/// A key within this many seconds means typing.
const TYPING_WITHIN: f64 = 1.5;
/// How often to check the pet is still on a screen, in milliseconds.
const PLACEMENT_EVERY: f64 = 2000.0;
/// How often to see whether anybody can be looking, in milliseconds.
const WATCHED_EVERY: f64 = 1000.0;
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
    /// The Mac is locked, or its screens are off: nobody can see the pet.
    unwatched: bool,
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
    let path = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/io.dollpal.monapet/settings.json");
    Mutex::new(State { settings: Settings::load(&path), path, visible: true, unwatched: false, sitting: false, unsaved: None, unwritten: false, failed_at: None, taken: Vec::new() })
});

fn with<T>(what: impl FnOnce(&mut State) -> T) -> T {
    what(&mut STATE.lock().unwrap_or_else(|broken| broken.into_inner()))
}

impl State {
    /// Whether there is anything to write down by now, the pet having kept still
    /// `for_long`.
    fn to_write(&self, for_long: Duration) -> bool {
        let may = for_long.is_zero() || self.failed_at.is_none_or(|at| at.elapsed() >= WRITE_AGAIN);
        may && (self.unwritten || self.unsaved.as_ref().is_some_and(|(_, at)| at.elapsed() >= for_long))
    }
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
    host::changed();
    home::listen_as_set();
}

pub fn is_visible() -> bool {
    with(|s| s.visible)
}

/// Whether nobody can be looking, as last seen.
pub fn is_unwatched() -> bool {
    with(|s| s.unwatched)
}

pub fn set_visible(visible: bool) {
    with(|s| s.visible = visible);
    home::tell(Word::Shown);
    host::changed();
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
    host::open_settings();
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
/// kept still `for_long`. The disk takes longer over it than a frame lasts: not for the
/// pet's thread, but as the app closes.
fn save(for_long: Duration) {
    /// One at a time: the newest is written last.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(|broken| broken.into_inner());
    let changed = with(|s| {
        if !s.to_write(for_long) {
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

/// Looks at the user, and at where the pet is, every so often.
pub struct Watch {
    /// When it next does.
    pub next: f64,
    last: Option<(bool, bool)>,
    placed: f64,
    /// When it last saw whether anybody can be looking.
    watched: f64,
    /// When the pet fell asleep, while it is.
    asleep_since: Option<Instant>,
}

impl Watch {
    pub fn new() -> Watch {
        touched();
        Watch { next: 0.0, last: None, placed: 0.0, watched: 0.0, asleep_since: None }
    }

    /// Looks, if it is time to. `seen`: the pet can be seen, and has the user's typing
    /// to mind. Returns whether it is time to see to where the pet is, too.
    pub fn look(&mut self, seen: bool) -> bool {
        let at = sys::now();
        if at < self.next {
            return false;
        }
        self.next = at + if seen { POLL_INTERVAL } else { POLL_UNSEEN };
        if at - self.watched >= WATCHED_EVERY {
            self.watched = at;
            let unwatched = sys::is_unwatched();
            if with(|s| std::mem::replace(&mut s.unwatched, unwatched)) != unwatched {
                home::listen_as_set();
            }
        }
        let settings = settings();
        let sleep_after = settings.sleep_after_minutes * 60.0;
        if SLEEP_NOW.swap(false, Ordering::Relaxed) && self.asleep_since.is_none() && sleep_after > 0.0 {
            self.asleep_since = Some(Instant::now());
        }
        let quiet_for = listen::quiet_for().into_iter().chain(playing::quiet_for()).fold(f64::INFINITY, f64::min);
        let asleep = sleep_after > 0.0
            && match self.asleep_since {
                // Woken by something done on purpose, or by music playing: not by the
                // mouse merely moving, or scrolling.
                Some(since) => deliberate_for() >= since.elapsed().as_secs_f64() && !listen::hearing_music(),
                // Counted from the last of any input, a touch, or a sound heard.
                None => sys::seconds_since_input().min(touched_for()).min(quiet_for) >= sleep_after,
            };
        if asleep {
            self.asleep_since.get_or_insert_with(Instant::now);
        } else if self.asleep_since.take().is_some() {
            // Woken, however: awake a whole while again before it dozes off.
            touched();
        }
        let activity = (sys::seconds_since_key() < TYPING_WITHIN, asleep);
        if self.last.replace(activity) != Some(activity) {
            home::tell(Word::Activity { typing: activity.0, asleep });
        }
        if with(|s| s.to_write(STILL_FOR)) {
            std::thread::spawn(|| save(STILL_FOR));
        }
        // The screens may have changed. Not while it is being carried, or let go of: put
        // down, it sees to that itself.
        if at - self.placed < PLACEMENT_EVERY {
            return false;
        }
        self.placed = at;
        is_visible() && !sys::left_button_down() && sys::seconds_since_let_go() > PUT_DOWN_FOR
    }
}
