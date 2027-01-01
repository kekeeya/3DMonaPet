//! The pet: what it does, moment by moment, from what happens to it. It knows its
//! window only through its `Host`, which places it, draws it, and tells it of
//! everything else on the screen.
//!
//! A frame goes from what the user and the music do (`press`, `music`), to what
//! the pet does about it (`actions`), to its pose (`frame`).

mod actions;
pub mod dance;
pub mod effects;
mod frame;
pub mod grab;
pub mod music;
mod musical;
mod place;
mod press;
pub mod view;
pub mod walker;

use crate::core::behavior::{Behavior, PetState};
use crate::core::clip::Clip;
use crate::core::eyes::{Eyelids, Irises, Lids};
use crate::core::idle_actions::{IdleAction, IdleActions};
use crate::core::math::{Box3, Quat, V2, V3, v2};
use crate::core::model::{Bone, Model};
use crate::core::motion::PetMotion;
use crate::core::player::Player;
use crate::core::root_carry::RootCarry;
use crate::core::scene::NodeId;
use crate::core::stroke::Stroke;
use crate::core::tail::CatParts;
use dance::Dance;
use effects::{Anchor, Effects, Kind, Puff};
use grab::HandGrab;
use music::Music;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use view::View;
use walker::Walker;

/// What the pet does to music.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToMusic {
    Dance,
    Sway,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub lock_position: bool,
    /// How much bigger than it first is the pet is.
    pub scale: f64,
    pub music: ToMusic,
}

/// Where the cursor is, in window pixels, over the window or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub at: V2,
    pub inside: bool,
    /// Left button down; none where it cannot be told.
    pub pressed: Option<bool>,
}

/// The window the pet sits on: its number, how far right of its left edge the
/// pet's window is, and where in the pet's window the feet are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Perch {
    pub window: isize,
    pub dx: f64,
    pub feet_x: f64,
    pub floor_y: f64,
    /// The pet's size these are for.
    scale: f64,
}

/// Its feet this near an end of the window it sits on, the pet stands up off it.
pub const PERCH_MARGIN: f64 = 24.0;

/// All around the pet: its window, the screens and the other windows. Places and
/// lengths are in logical pixels, of the screen the pet is on.
pub trait Host {
    /// How many pixels a logical one is.
    fn unit_scale(&self) -> f64;
    /// Where the pet's window is, and moving it.
    fn position(&mut self) -> V2;
    fn place(&mut self, to: V2);
    /// Moves it as `place`, a small step, told nobody of until `settle`.
    fn shift(&mut self, to: V2);
    fn settle(&mut self);
    /// Its window so many times as wide as it first is.
    fn widen(&mut self, wide: f64);
    /// How far left and right the pet's window may go to walk.
    fn walk_range(&mut self) -> Option<[f64; 2]>;
    /// The screens' usable areas: x, y, width, height.
    fn work_areas(&mut self) -> Vec<[f64; 4]>;
    /// The top edge of a window at `x`, within `reach` below `y`: its number, and
    /// its frame.
    fn ledge_below(&mut self, at: V2, reach: f64) -> Option<(isize, [f64; 4])>;
    /// The pet's window goes where the one it sits on goes, till it is off it.
    fn perch_on(&mut self, perch: Perch);
    fn perch_off(&mut self);
    /// How far down its window the top of the head of the pet sitting there is.
    fn perch_head(&mut self, top: f64);

    /// The pet's window goes with the cursor, from now till the end of the carry,
    /// which tells where it left it.
    fn carry_start(&mut self);
    fn carry_end(&mut self) -> Option<V2>;
    /// The pet's window hangs from the cursor, by `at` in it.
    fn hang(&mut self, at: V2);
    /// A hand, or the feet, are held: the window takes the mouse wherever it goes.
    fn grabbing(&mut self, on: bool);
    /// The cursor is over the pet itself, or not: clicks land on it, or go through.
    fn hit(&mut self, on: bool);
    /// The user touches the pet: asleep, it is to wake.
    fn touched(&mut self);
    /// To fall asleep, the user having left all alone for `quiet` seconds.
    fn fall_asleep(&mut self, quiet: f64);

    /// The buttons at its feet, up if they are not: the middle of the feet, and how
    /// far down its feet and the top of its head are.
    fn toggle_buttons(&mut self, x: f64, feet: f64, head: f64);
    fn hide_buttons(&mut self);
    /// Whether it sits, for its buttons to say.
    fn sitting(&mut self, on: bool);

    /// A window for the dust it leaves, across its screen: where that is.
    fn place_trail(&mut self) -> Option<V2>;
    /// A puff of dust, to draw in that window.
    fn puff(&mut self, puff: Puff);

    /// Draws the model as it stands now.
    fn draw(&mut self, looks: Looks);
    /// Whether the model shows at a place in the window, as just drawn.
    fn shows_at(&mut self, at: V2) -> bool;
    /// Shows what was drawn, with the effects over it.
    fn show(&mut self, effects: &Effects, anchor: &Anchor);

    /// The motion in a file of the app's.
    fn motion(&mut self, file: &str) -> Vec<u8>;
}

/// How the pet looks now.
pub struct Looks<'a> {
    pub model: &'a Model,
    pub view: &'a View,
    pub lids: Option<&'a Lids>,
    pub irises_hidden: bool,
}

/// What the app's motions are, by name; and whether each poses the head itself.
#[derive(Clone, Debug)]
pub struct MotionFile {
    pub name: String,
    pub owns_gaze: bool,
}

/// What a state does beyond its built-in pose.
#[derive(Clone, Default)]
struct Reaction {
    /// A motion; none keeps the code-made pose.
    motion: Option<Rc<Clip>>,
    /// Repeat the motion for as long as the state lasts; otherwise play once.
    looping: bool,
    /// Seconds the motion fades in and out over; a short default.
    fade: Option<f64>,
    /// Seconds into the motion to start at.
    from: f64,
    effects: Vec<Kind>,
    /// It is posed wide: the window widens for it.
    wide: bool,
}

/// The pet's motions, fitted to the model.
struct Motions {
    walk: Rc<Clip>,
    run: Rc<Clip>,
    proud: Rc<Clip>,
    standing: Rc<Clip>,
    scratch: Rc<Clip>,
    sitting: Rc<Clip>,
    sit_up: Rc<Clip>,
    falling: Rc<Clip>,
}

/// What is left to do once the frame, or whatever else is under way, is done.
enum Later {
    Outing(IdleAction),
    SetDown(Option<V2>),
    KeepInSight(Option<V2>),
    MusicNext(musical::Next),
}

/// What is to be done after a while.
#[derive(Clone, Debug, PartialEq)]
enum Timer {
    Resized,
    KeepInSight(Option<V2>),
    Narrow,
    Unload(String),
}

/// A left press on the pet. Unless the pet is locked in place, its window goes
/// with the cursor from the first pixel.
struct Press {
    on_head: bool,
    started_at: f64,
    /// How far the window has moved since, in pixels.
    travelled: f64,
    /// The button has been reported down. Until it has, its "not pressed" may date
    /// from before the press.
    seen_down: bool,
    /// Held still long enough, a cat is picked up even before it moves.
    picked_up: bool,
}

/// A press on the feet or on a hand, while it may still be a mere click.
struct Click {
    screen: V2,
    /// In milliseconds.
    at: f64,
}

struct Spin {
    last_x: f64,
    seen_down: bool,
}

struct Falling {
    speed: f64,
    /// Dropping onto a window below: where its own window is and goes down to.
    onto: Option<(V2, f64, Perch)>,
}

/// Sliding back into sight: the window from where to where, how far along.
struct ComingBack {
    from: V2,
    to: V2,
    t: f64,
}

/// The dance carrying the window: how far sideways its steps had gone last frame
/// (none till it starts), and the room the window has.
struct DanceCarry {
    dance: Rc<Dance>,
    was: Option<f64>,
    at: f64,
    range: Option<[f64; 2]>,
    pos: Option<f64>,
}

/// Time as the pet counts it: in seconds, moved on by each frame.
#[derive(Default)]
struct Clock {
    /// Milliseconds since some moment, now.
    ms: f64,
    /// When it was last moved on, if ever.
    last: Option<f64>,
    elapsed: f64,
}

impl Clock {
    fn step(&mut self) -> f64 {
        let delta = self.last.map_or(0.0, |last| (self.ms - last) / 1000.0);
        self.last = Some(self.ms);
        self.elapsed += delta;
        delta
    }
}

pub struct Pet {
    model: Model,
    view: View,
    clock: Clock,
    settings: Settings,
    later: VecDeque<Later>,
    timers: Vec<(f64, Timer)>,

    behavior: Behavior,
    motion: PetMotion,
    player: Player,
    stroke: Stroke,
    grab: HandGrab,
    walker: Walker,
    idle_actions: IdleActions,
    effects: Effects,
    parts: CatParts,
    irises: Option<Irises>,
    eyelids: Option<Eyelids>,
    root_carry: Option<RootCarry>,
    /// The bags on the hips, and how they turn at rest.
    bags: Vec<(NodeId, Quat)>,
    motions: Motions,

    /// The model's bounds as it stands.
    bounds: Box3,
    /// How far above the head bone effects sit, in metres: just over the top of the
    /// head; and how far above it that top (its ears) is.
    head_top: f64,
    head_top_above: f64,

    /// The latest cursor position, in window pixels, and when it last moved.
    pointer: Pointer,
    last_activity: f64,
    /// Where the pet looks this frame, in window pixels.
    looking: V2,
    look_about: Option<(V2, f64)>,
    /// Whether the cursor is over the pet itself, as last told, and when and where
    /// that was last looked at.
    hit: bool,
    hit_asked: (V2, f64),

    press: Option<Press>,
    click: Option<Click>,
    /// A click a little long has already picked the pet up: its buttons come up once
    /// it is back on its feet.
    buttons_on_landing: bool,
    buttons_up: bool,

    /// The turns of the whole body: towards the petting hand, after the gaze, given
    /// by hand, sat, and fallen.
    pet_yaw: f64,
    gaze_yaw: f64,
    spin_yaw: f64,
    sit_yaw: f64,
    falling_yaw: f64,
    spin: Option<Spin>,
    spin_released_at: Option<f64>,
    /// Walking back round; and doing just that (sitting up, it only turns).
    walking_back: bool,
    walking_back_acts: bool,

    /// How far up it is lifted now, in metres.
    lift: f64,
    falling: Option<Falling>,
    landed_at: f64,
    perch: Option<Perch>,
    head_told_at: f64,
    coming_back: Option<ComingBack>,
    /// How far round to face the user it sits up, perched: eased.
    perch_front: f64,
    window_at: Option<V2>,
    /// Until then, in milliseconds, window moves are the window reshaping itself,
    /// not a drag.
    reshaping_until: f64,
    sway: V2,
    sway_velocity: V2,

    current_action: Option<IdleAction>,
    /// What the "action" state does now.
    action: Reaction,
    /// The state whose motion is playing.
    motion_state: Option<PetState>,
    /// Told to sit: it sits up, and stays so till told to stand, or picked up.
    seated: bool,
    sitting_told: bool,
    scratch_wait: f64,
    /// What the cat was doing when it began scratching: it goes on standing so.
    scratch_from: PetState,
    scratch_ended_at: f64,
    tail_sweep_at: f64,
    tail_sweep_until: f64,
    /// Sitting up, how still its body keeps for the cursor over it, eased.
    torso_still: f64,
    last_startle: Option<f64>,
    next_blink: f64,
    touch_told_at: f64,
    /// Where the window's left edge may walk to, for the walk under way.
    walk_range: Option<[f64; 2]>,
    /// Running, where the window with the dust is.
    trail_at: Option<V2>,

    wide: f64,
    posed_wide: bool,
    /// To dance or sway to music, the window is wide throughout, and stays so once it
    /// has been: never resized as music starts or stops, or by the button.
    wide_for_music: bool,

    music: Music,
    musical: musical::Musical,
    /// Dances loaded, by name (see `musical`).
    dances: HashMap<String, Rc<Dance>>,
    dance_carry: Option<DanceCarry>,
}

impl Pet {
    /// The pet of a model, in a window of a size, doing the motions in `files` and
    /// dancing the dances in `dances` (each danced at so many beats a minute).
    pub fn new(mut model: Model, size: V2, settings: Settings, files: &[MotionFile], dances: Vec<(String, f64)>, host: &mut impl Host) -> Result<Pet, String> {
        let mut load = |path: String, name: &str, owns_gaze: bool| {
            let mut clip = Clip::load(&host.motion(&path), &model, name).map_err(|error| format!("{path}: {error}"))?;
            clip.owns_gaze = owns_gaze;
            Ok::<_, String>(Rc::new(clip))
        };
        let mut built_in = |name: &str| {
            let owns_gaze = files.iter().find(|file| file.name == name).ok_or(format!("no motion {name}"))?.owns_gaze;
            load(format!("motions/{name}.vrma"), name, owns_gaze)
        };
        let motions = Motions {
            walk: built_in("walk")?,
            run: built_in("run")?,
            proud: built_in("proud")?,
            standing: built_in("idle2")?,
            scratch: built_in("scratch")?,
            sitting: built_in("sitting")?,
            sit_up: built_in("sitUp")?,
            falling: load("imported/falling-idle.vrma".into(), "falling-idle", true)?,
        };
        let parts = CatParts::find(&model).ok_or("not Mona's model: no tail and ears found")?;
        let root_carry = RootCarry::of(&model);
        let is_bag = |name: &str| ["b___l___bag01", "b___r___bag01"].iter().any(|bag| name.starts_with(bag));
        let bags = (0..model.scene.nodes.len()).filter(|&id| is_bag(&model.scene.nodes[id].name)).map(|id| (id, model.scene.turn(id))).collect();

        // Pose first, so the arms are down before measuring the model.
        let mut motion = PetMotion::default();
        motion.pose(&mut model, 0.0, PetState::Idle, 0.0, crate::core::behavior::TapZone::Body);
        motion.finish(&mut model, 0.0, 1.0);
        match &root_carry {
            Some(carry) => carry.update(&mut model, 0.0),
            None => model.update(0.0),
        }
        model.seen();
        let bounds = view::measure(&model);
        let head = model.at(Bone::Head).y;
        let height = bounds.max.y - bounds.min.y;
        let irises = Irises::find(&model, height);
        let eyelids = irises.as_ref().and_then(|_| Eyelids::find(&model));
        let mut view = View::new(size.x, size.y);
        view.frame(&bounds);
        Ok(Pet {
            clock: Clock::default(),
            settings,
            later: VecDeque::new(),
            timers: Vec::new(),
            behavior: Behavior::default(),
            motion,
            player: Player::default(),
            stroke: Stroke::default(),
            grab: HandGrab::default(),
            walker: Walker::default(),
            idle_actions: IdleActions::new(0.0),
            effects: Effects::default(),
            parts,
            irises,
            eyelids,
            root_carry,
            bags,
            motions,
            bounds,
            head_top: (bounds.max.y - head + 0.04).max(0.14),
            head_top_above: bounds.max.y - head,
            pointer: Pointer { at: v2(size.x / 2.0, 0.0), inside: false, pressed: None },
            last_activity: 0.0,
            looking: V2::default(),
            look_about: None,
            hit: false,
            hit_asked: (V2::default(), f64::NEG_INFINITY),
            press: None,
            click: None,
            buttons_on_landing: false,
            buttons_up: false,
            pet_yaw: 0.0,
            gaze_yaw: 0.0,
            spin_yaw: 0.0,
            sit_yaw: 0.0,
            falling_yaw: 0.0,
            spin: None,
            spin_released_at: None,
            walking_back: false,
            walking_back_acts: false,
            lift: 0.0,
            falling: None,
            landed_at: f64::NEG_INFINITY,
            perch: None,
            head_told_at: f64::NEG_INFINITY,
            coming_back: None,
            perch_front: 0.0,
            window_at: None,
            reshaping_until: 0.0,
            sway: V2::default(),
            sway_velocity: V2::default(),
            current_action: None,
            action: Reaction::default(),
            motion_state: None,
            seated: false,
            sitting_told: false,
            scratch_wait: actions::SCRATCH_EVERY,
            scratch_from: PetState::Idle,
            scratch_ended_at: f64::NEG_INFINITY,
            tail_sweep_at: 0.0,
            tail_sweep_until: 0.0,
            torso_still: 0.0,
            last_startle: None,
            next_blink: frame::BLINK_EVERY[0],
            touch_told_at: f64::NEG_INFINITY,
            walk_range: None,
            trail_at: None,
            wide: 1.0,
            posed_wide: false,
            wide_for_music: false,
            music: Music::default(),
            musical: musical::Musical::new(dances),
            dances: HashMap::new(),
            dance_carry: None,
            model,
            view,
        })
    }

    /// Where something in the world is in the window, from a bone.
    fn at(&self, bone: Bone) -> V3 {
        self.model.at(bone)
    }

    fn after(&mut self, ms: f64, timer: Timer) {
        self.timers.push((self.clock.ms + ms, timer));
    }

    /// Does what was left till now, and whatever came due by `ms`: called first
    /// thing whenever something happens, `ms` milliseconds since some moment.
    pub fn advance(&mut self, ms: f64, host: &mut impl Host) {
        while let Some(next) = (0..self.timers.len()).filter(|&i| self.timers[i].0 <= ms).min_by(|&a, &b| self.timers[a].0.total_cmp(&self.timers[b].0)) {
            let (due, timer) = self.timers.remove(next);
            self.clock.ms = self.clock.ms.max(due);
            match timer {
                Timer::Resized => self.resized(host),
                Timer::KeepInSight(at) => self.keep_in_sight(at, host),
                Timer::Narrow => self.set_width(1.0, host),
                Timer::Unload(id) => self.unload_dance(&id),
            }
            self.finish(host);
        }
        self.clock.ms = ms;
    }

    /// When the next thing left for later comes due, if any, in milliseconds.
    pub fn next_due(&self) -> Option<f64> {
        self.timers.iter().map(|timer| timer.0).min_by(f64::total_cmp)
    }

    /// Does what the moment's doings left for right after them.
    fn finish(&mut self, host: &mut impl Host) {
        while let Some(later) = self.later.pop_front() {
            match later {
                Later::Outing(action) => self.set_out(action, host),
                Later::SetDown(at) => self.set_down(at, host),
                Later::KeepInSight(at) => self.keep_in_sight(at, host),
                Later::MusicNext(next) => self.music_next(next, host),
            }
        }
    }

    // --- What happens to the pet, each `ms` milliseconds since some moment ------

    /// The user changed the settings.
    pub fn set_settings(&mut self, ms: f64, settings: Settings, host: &mut impl Host) {
        self.advance(ms, host);
        if settings.music != self.settings.music {
            self.musical.chosen_at = self.clock.elapsed;
        }
        let resized = settings.scale != self.settings.scale;
        self.settings = settings;
        self.fit_width(host);
        if resized {
            // A dance carries the window on from where it now is.
            if let Some(carry) = &mut self.dance_carry {
                carry.pos = None;
            }
            self.timers.retain(|(_, timer)| *timer != Timer::Resized);
            self.after(place::RESIZED_FOR, Timer::Resized);
        }
        self.finish(host);
    }

    /// Its window is another size now.
    pub fn resize(&mut self, size: V2) {
        (self.view.width, self.view.height) = (size.x, size.y);
        self.view.frame(&self.bounds);
    }

    /// Draws it again as it stands, its window resized.
    pub fn redraw(&self, host: &mut impl Host) {
        host.draw(self.looks());
        host.show(&self.effects, &self.anchor());
    }

    /// Its buttons are up, or not.
    pub fn buttons(&mut self, up: bool) {
        self.buttons_up = up;
    }

    /// The user types, or is away.
    pub fn activity(&mut self, ms: f64, typing: bool, asleep: bool, host: &mut impl Host) {
        self.advance(ms, host);
        self.behavior.typing = typing;
        self.behavior.set_asleep(asleep, self.clock.elapsed);
    }

    /// Kept out of sight a while, it is shown again: the time between is nothing to
    /// it.
    pub fn shown_again(&mut self, ms: f64, host: &mut impl Host) {
        self.advance(ms, host);
        self.clock.step();
    }

    /// The window it sat on is gone, or too narrow, or so high its head is off the
    /// screen: it stands up where it is. Standing, it comes back into sight.
    pub fn perch_lost(&mut self, ms: f64, at: Option<V2>, host: &mut impl Host) {
        self.advance(ms, host);
        if self.perch.is_none() {
            return;
        }
        self.end_action(host);
        // Dozing there, it wakes with a start, and stands about.
        if self.motion_state == Some(PetState::Sleep) {
            self.behavior.set_asleep(false, self.clock.elapsed);
        }
        self.after(100.0, Timer::KeepInSight(at));
    }

    /// Lets go of the model's outsides, which it needs no more, the window having its
    /// own copy on the graphics card.
    pub fn forget_looks(&mut self) {
        self.model.meshes = Vec::new();
        self.model.textures = Vec::new();
        self.model.materials = Vec::new();
    }

    /// How many dances are loaded, and things left for later: none, at rest.
    #[cfg(test)]
    pub fn left_over(&self) -> usize {
        self.dances.len() + self.timers.len() + self.later.len() + usize::from(self.dance_carry.is_some())
    }

    pub fn is_seated(&self) -> bool {
        self.seated
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    fn looks(&self) -> Looks<'_> {
        Looks {
            model: &self.model,
            view: &self.view,
            lids: self.eyelids.as_ref().map(|eyelids| &eyelids.lids),
            irises_hidden: self.irises.as_ref().is_some_and(|irises| irises.hidden),
        }
    }
}
