//! What the pet does by itself when nothing else is going on, and what it does as
//! each state begins.

use super::effects::Kind;
use super::walker::{RUN_SPEED, WALK_SPEED, choose_walk};
use super::{Host, IdleAction, Later, Pet, Reaction, Timer};
use crate::core::behavior::{PetState, TapZone};
use crate::core::math::{DEG, V3, sign, v2};
use crate::core::model::Bone;
use crate::core::player::{DEFAULT_FADE, Play};
use crate::core::random::{random, within};

/// How often a cat standing about scratches its bottom, in seconds of standing
/// about from one start to the next: the count waits while it does anything else.
pub const SCRATCH_EVERY: f64 = 15.0;
/// However the beat comes out, scratches the pet starts by itself are at least this
/// far apart, in seconds from the end of one to the next.
const SCRATCH_GAP: f64 = 10.0;
/// How long the sit takes to sit down and to get up, in seconds.
pub const SIT_SETTLE: f64 = 0.8;
/// Sat up to stay, it goes back so many seconds from here, before it would get up.
pub const SIT_UP_HOLD: (f64, f64) = (SIT_SETTLE + 2.0 * 4.0, 4.0);
/// Where the proud pose's sway comes round, before it lets go of the pose: held
/// there, posing to music, by going back so many seconds.
pub const PROUD_HOLD: (f64, f64) = (4.4, 2.5);
/// Picked up, how fast the fall comes on and goes, in seconds.
const PICK_UP_FADE: f64 = 0.25;
/// Standing about in the game's pose, the tail now and then comes down out of its S
/// for a few lazy sweeps: how often that may happen, the chance it does, and how
/// long it lasts, in seconds.
const TAIL_SWEEP_EVERY: [f64; 2] = [6.0, 12.0];
const TAIL_SWEEP_CHANCE: f64 = 0.3;
const TAIL_SWEEP_FOR: f64 = 4.0;

/// The states that stand about: watching the user type is standing about too.
pub fn stands_about(state: PetState) -> bool {
    matches!(state, PetState::Idle | PetState::Typing)
}

/// A cat stands about through these too: startled by a tap on the head or waking,
/// and breaking free of a held hand.
pub fn cat_stands(state: PetState) -> bool {
    matches!(state, PetState::Tap | PetState::Wake | PetState::BreakFree)
}

impl Pet {
    /// Sitting up, a cat petted, held by the hand and breaking free, or tapped, stays
    /// sitting up: the arms petting or held do as they would standing, and its back,
    /// the rest of it sits on, and it is sitting up still once they are over.
    pub(super) fn sits_up_through(&self, state: PetState) -> bool {
        self.current_action == Some(IdleAction::SitUp) && matches!(state, PetState::Petting | PetState::Held | PetState::BreakFree | PetState::Tap)
    }

    /// On a window, or told to sit, a cat sitting up dozes off there as it would
    /// standing, and wakes sitting up again.
    pub(super) fn dozes_sat_up(&self, state: PetState) -> bool {
        self.sat_to_stay() && matches!(state, PetState::Sleep | PetState::Wake)
    }

    /// Sitting up on a window, or told to.
    fn sat_to_stay(&self) -> bool {
        self.current_action == Some(IdleAction::SitUp) && (self.perch.is_some() || self.seated)
    }

    /// Has the pet sit and stay sat, or stand and do as it likes.
    pub fn sit(&mut self, ms: f64, on: bool, host: &mut impl Host) {
        self.advance(ms, host);
        self.seated = on;
        if on {
            // Sat down by `update_actions`, as soon as nothing else has hold of it.
            self.stop_music(host);
            self.stop_walking_back();
        } else {
            self.idle_actions.postpone(self.clock.elapsed);
            self.stand_up(host);
        }
        self.finish(host);
    }

    /// Stands up where it sits; off a window, coming back into sight.
    pub(super) fn stand_up(&mut self, host: &mut impl Host) {
        if self.current_action != Some(IdleAction::SitUp) {
            return;
        }
        let perched = self.perch.is_some();
        self.end_action(host);
        if perched {
            self.after(100.0, Timer::KeepInSight(None));
        }
    }

    pub(super) fn tell_sitting(&mut self, host: &mut impl Host) {
        let sitting = self.seated || self.current_action == Some(IdleAction::SitUp);
        if sitting != self.sitting_told {
            self.sitting_told = sitting;
            host.sitting(sitting);
        }
    }

    /// Whether the tail is down sweeping now, rolling for the next sweep when due.
    pub(super) fn tail_sweeping(&mut self, now: f64) -> bool {
        if now >= self.tail_sweep_at {
            self.tail_sweep_at = now + within(TAIL_SWEEP_EVERY);
            if random() < TAIL_SWEEP_CHANCE {
                self.tail_sweep_until = now + TAIL_SWEEP_FOR;
            }
        }
        now < self.tail_sweep_until
    }

    /// The bags on the hips hang lower than the seat and would sink into the floor,
    /// sitting: they turn up back about the body's side axis, to lie on it instead.
    pub(super) fn lift_bags(&mut self, sat: f64) {
        const LIFT: f64 = -40.0 * DEG;
        let scene = &mut self.model.scene;
        let side = V3::X.turned(scene.world_turn(self.model.root));
        let lift = crate::core::math::Quat::about(side, LIFT * sat);
        for &(bag, rest) in &self.bags {
            let parent = scene.parent_turn(bag);
            *scene.turn_mut(bag) = parent.invert() * lift * parent * rest;
        }
    }

    /// Starts an idle action: a motion played once, or a short walk.
    pub(super) fn start_action(&mut self, action: IdleAction) {
        match action {
            IdleAction::Walk | IdleAction::Run => self.later.push_back(Later::Outing(action)),
            _ => self.begin(action),
        }
    }

    /// Sets out on a walk or a run, if there is room.
    pub(super) fn set_out(&mut self, action: IdleAction, host: &mut impl Host) {
        let runs = action == IdleAction::Run;
        self.walk_range = host.walk_range();
        // Where the window is now: it may not have moved yet.
        let at = host.position();
        self.window_at = Some(at);
        // A run dashes a long way: twice a walk, as far as there is room.
        let distance = self.walk_range.and_then(|range| choose_walk(at.x, range, random, if runs { 2.0 } else { 1.0 }));
        // Nowhere to go: it just stays.
        let Some(distance) = distance else { return };
        if runs {
            self.trail_at = host.place_trail();
        }
        self.walker.start(distance, if runs { RUN_SPEED } else { WALK_SPEED });
        self.begin(action);
    }

    fn begin(&mut self, action: IdleAction) {
        self.current_action = Some(action);
        let to_music = self.musical.on();
        let motions = &self.motions;
        let dance = self.musical.clip.as_ref().and_then(|id| self.dances.get(id));
        let motion = match action {
            IdleAction::Walk => Some(&motions.walk),
            IdleAction::Run => Some(&motions.run),
            IdleAction::Proud => Some(&motions.proud),
            IdleAction::Scratch => Some(&motions.scratch),
            IdleAction::SitUp => Some(&motions.sit_up),
            IdleAction::Dance => dance.map(|dance| &dance.clip),
        };
        self.action = Reaction {
            motion: motion.cloned(),
            // To music, the dance, or the proud pose waiting for its tempo, goes round
            // till the music stops or changes.
            looping: to_music || matches!(action, IdleAction::Walk | IdleAction::Run),
            fade: to_music.then_some(super::dance::MUSIC_FADE),
            from: match action {
                // Posing proudly after a dance, straight into the pose, arms crossed.
                IdleAction::Proud if self.musical.from_dance => PROUD_HOLD.0 - PROUD_HOLD.1,
                // A dance, from where it starts calm.
                IdleAction::Dance => dance.map_or(0.0, |dance| dance.start),
                _ => 0.0,
            },
            // Running, the legs whirl and kick up dust.
            effects: if action == IdleAction::Run { vec![Kind::Whirl, Kind::Dust] } else { Vec::new() },
            wide: action == IdleAction::Dance,
        };
        // Scratching and sitting up go on while the user types (a key for a screenshot,
        // say); the rest wait for them. To music, too: posing or dancing goes on through
        // typing.
        self.behavior.set_acting(true, to_music || matches!(action, IdleAction::Scratch | IdleAction::SitUp));
    }

    /// A motion played once comes to its end: the action ends, or, sat to stay, plays
    /// again.
    pub(super) fn action_finished(&mut self, host: &mut impl Host) {
        if self.sat_to_stay() {
            self.motion_state = None;
        } else {
            self.end_action(host);
        }
    }

    pub(super) fn end_action(&mut self, host: &mut impl Host) {
        let Some(action) = self.current_action.take() else { return };
        // Standing up off a window, it is done with it.
        if self.perch.take().is_some() {
            host.perch_off();
        }
        if action == IdleAction::Scratch {
            self.scratch_ended_at = self.clock.elapsed;
        }
        self.behavior.set_acting(false, false);
        self.walker.stop();
    }

    /// Starts an idle action when one is due; anything else going on puts the next one
    /// off, and interrupts one under way.
    pub(super) fn update_actions(&mut self, state: PetState, now: f64, delta: f64, host: &mut impl Host) {
        let travels = |action: Option<IdleAction>| matches!(action, Some(IdleAction::Walk | IdleAction::Run));
        let scratching = state == PetState::Action && self.current_action == Some(IdleAction::Scratch);
        let standing = stands_about(state);
        // Told to sit: whatever it does by itself, it leaves for that.
        if self.seated && self.current_action != Some(IdleAction::SitUp) && (standing || state == PetState::Action) {
            self.end_action(host);
            self.start_action(IdleAction::SitUp);
            // From one action to another, the state stays the same: started anew.
            self.motion_state = None;
            return;
        }
        // Clicked, it stays where it is while its buttons are up.
        if self.buttons_up {
            self.idle_actions.postpone(now);
            if travels(self.current_action) {
                self.end_action(host);
            }
        }
        if standing || scratching {
            self.scratch_wait -= delta;
        }
        self.parts.scratch_in = if standing { self.scratch_wait.max(self.scratch_ended_at + SCRATCH_GAP - now) } else { f64::INFINITY };
        if standing && self.scratch_wait <= 0.0 && now - self.scratch_ended_at >= SCRATCH_GAP {
            self.scratch_wait = SCRATCH_EVERY;
            self.scratch_from = state;
            self.start_action(IdleAction::Scratch);
        } else if state == PetState::Idle {
            if let Some(due) = self.idle_actions.due(now, !self.settings.lock_position) {
                self.start_action(due);
            }
        } else if state != PetState::Action {
            self.idle_actions.postpone(now);
            if !self.sits_up_through(state) && !self.dozes_sat_up(state) && !self.music_through(state) {
                self.end_action(host);
            }
        }
        if self.walker.active() {
            let dx = self.walker.update(delta, 1.0 / self.view.per_pixel());
            self.walk_window(dx, host);
            if !self.walker.active() && travels(self.current_action) {
                self.end_action(host);
            }
        }
    }

    fn reaction(&self, state: PetState) -> Reaction {
        let standing = Reaction { motion: Some(self.motions.standing.clone()), looping: true, ..Default::default() };
        match state {
            // Standing about, and watching the user type, as in the game. Startled or
            // breaking free, it stands as it stands about; waking, it gets up from its sit
            // as slowly as it sat down.
            PetState::Idle | PetState::Typing | PetState::Tap => standing,
            PetState::Wake => Reaction { fade: Some(SIT_SETTLE), ..standing },
            PetState::BreakFree => Reaction { effects: vec![Kind::Anger], ..standing },
            // Hearts only: purring, not talking.
            PetState::Petting => Reaction { effects: vec![Kind::Hearts], ..Default::default() },
            // Pulled by the hand: no words, the face and ears say it.
            PetState::Held => Reaction { effects: vec![Kind::Question], ..Default::default() },
            // Picked up, it falls, as standing about otherwise: ears, tail and eyes.
            PetState::Drag => Reaction { motion: Some(self.motions.falling.clone()), fade: Some(PICK_UP_FADE), ..standing },
            // While the user is away it sits down and dozes, as in its game; it sits down
            // and gets up as slowly as its sit does.
            PetState::Sleep => Reaction { motion: Some(self.motions.sitting.clone()), fade: Some(SIT_SETTLE), ..standing },
            PetState::Action => self.action.clone(),
        }
    }

    /// Plays the motion the state's reaction asks for, or returns to the code-made
    /// pose if it asks for none.
    pub(super) fn start_motion_for(&mut self, state: PetState, host: &mut impl Host) {
        self.motion_state = Some(state);
        let anchor = self.anchor();
        // Woken sitting up: straight back to sitting up, from its doze, an exclamation
        // mark over its head.
        if state == PetState::Wake && self.dozes_sat_up(state) {
            let how = Play { looping: false, fade: SIT_SETTLE, from: SIT_UP_HOLD.0 - SIT_UP_HOLD.1, tell: true, ..Default::default() };
            self.player.play(&self.motions.sit_up, how);
            self.effects.start(&[Kind::Exclaim], &anchor);
            return;
        }
        // To music, held by the hand or picked up: the dance, or pose, goes on.
        if self.music_through(state) {
            return;
        }
        let reaction = self.reaction(state);
        // Sitting up, petted or held: the sit goes on under it.
        if self.sits_up_through(state) {
            self.effects.start(&reaction.effects, &anchor);
            return;
        }
        match &reaction.motion {
            None => self.player.stop(DEFAULT_FADE),
            // An idle action played once ends with its motion. A loop already playing, as
            // standing about goes on into a startle, plays on.
            Some(clip) if !reaction.looping || !self.player.is_current(clip) => {
                let how = Play { looping: reaction.looping, fade: reaction.fade.unwrap_or(DEFAULT_FADE), from: reaction.from, restart: false, tell: state == PetState::Action && !reaction.looping };
                self.player.play(clip, how);
            }
            Some(_) => {}
        }
        // A tap on the head startles; woken, a cat shows an exclamation mark over its
        // head the moment it wakes.
        let startled = state == PetState::Wake || (state == PetState::Tap && self.behavior.tap_zone == TapZone::Head);
        self.effects.start(if startled { &[Kind::Exclaim] } else { &reaction.effects }, &anchor);
        // Dancing, room for a turn with the arms out.
        self.posed_wide = reaction.wide && reaction.motion.is_some();
        self.fit_width(host);
    }

    /// Where to look in window pixels: the cursor, or, left alone a while, somewhere
    /// round about, up, across, down at the desk.
    pub(super) fn look_point(&mut self, state: PetState) -> crate::core::math::V2 {
        /// After this long without the cursor moving, in milliseconds, the pet looks
        /// about; it picks somewhere new to look every so often, in seconds.
        const LOOK_ABOUT_AFTER: f64 = 3000.0;
        const LOOK_ABOUT_EVERY: [f64; 2] = [1.5, 4.0];
        let (w, h) = (self.view.width, self.view.height);
        // Carried, it looks down at the ground going by.
        if state == PetState::Drag {
            return v2(w / 2.0, h * 1.6);
        }
        if state != PetState::Idle || self.clock.ms - self.last_activity < LOOK_ABOUT_AFTER {
            self.look_about = None;
            return self.pointer.at;
        }
        let now = self.clock.elapsed;
        match self.look_about {
            Some((at, until)) if now < until => at,
            _ => {
                let at = v2(w * (0.5 + (random() - 0.5) * 3.0), h * (0.15 + random() * 0.8));
                self.look_about = Some((at, now + within(LOOK_ABOUT_EVERY)));
                at
            }
        }
    }

    /// Turns the whole body, shuffling, after a gaze turned far to a side: the head
    /// turns alone a little way, then the body comes round.
    pub(super) fn follow_gaze(&mut self, state: PetState, delta: f64) {
        /// Past this far round, in radians, looking takes the body along.
        const FROM: f64 = 0.3;
        /// How far the body turns after the gaze at most, and how fast, as a time constant
        /// in seconds.
        const MOST: f64 = 0.8;
        const LAG: f64 = 0.5;
        /// How fast it takes to stepping, and leaves off, likewise: a foot is not in the air
        /// from one moment to the next.
        const STEPS_LAG: f64 = 0.1;
        let mut want = 0.0;
        // A cat startled or breaking free stands about, its body turned as it was.
        let stands = !self.sits_up_through(state) && (stands_about(state) || state == PetState::Held || cat_stands(state));
        if stands && self.spin.is_none() && self.spin_released_at.is_none() {
            // The cursor beside the pet, at the head's depth, against a viewer a body's
            // height in front: off past the window's side reads as far round.
            let head = self.at(Bone::Head);
            let cursor = self.view.at_depth(self.looking, head.z);
            let yaw = (cursor.x - head.x).atan2(self.bounds.max.y - self.bounds.min.y);
            // Held by the hand, it turns to whoever holds it straight away.
            let past = yaw.abs() - if state == PetState::Held { 0.0 } else { FROM };
            if past > 0.0 {
                want = sign(yaw) * past.min(MOST);
            }
        }
        let before = self.gaze_yaw;
        self.gaze_yaw += (want - self.gaze_yaw) * crate::core::math::eased(delta, LAG);
        // Steps while turning at any speed worth seeing.
        let speed = if delta > 0.0 { (self.gaze_yaw - before).abs() / delta } else { 0.0 };
        let steps = ((speed - 0.08) / 0.5).clamp(0.0, 1.0);
        self.motion.shuffle += (steps - self.motion.shuffle) * crate::core::math::eased(delta, STEPS_LAG);
    }
}

/// Rises over the first `up` of `t` (0 to 1), holds, and falls from `down` on.
fn rise(t: f64, up: f64, down: f64) -> f64 {
    let ease = |x: f64| x * x * (3.0 - 2.0 * x);
    if t < up {
        ease(t / up)
    } else if t > down {
        ease((1.0 - t) / (1.0 - down))
    } else {
        1.0
    }
}

/// How far into its scratch the cat is, `t` seconds into it: 0 to 1.
pub fn scratch_hold(t: f64) -> f64 {
    const TAKES: f64 = 2.4;
    rise(t.min(TAKES) / TAKES, 0.25, 0.58)
}

/// How far into sitting up, likewise.
pub fn sit_up_hold(t: f64) -> f64 {
    const TAKES: f64 = 10.0;
    rise(t.min(TAKES) / TAKES, SIT_SETTLE / TAKES, 1.0 - SIT_SETTLE / TAKES)
}
