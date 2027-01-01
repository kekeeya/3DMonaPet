//! Motion that needs no files: a pose per state eased into, on top of
//! breathing, a slow sway, and the head following a target.
//!
//! A frame runs in two steps, so a motion can be played in between: `pose` sets
//! the body, then, after any motion has been blended over it, `finish` turns the
//! head towards the target, on top of whatever the motion did. (Mona's face
//! itself cannot move.)

use super::behavior::{BREAK_FREE_SECONDS, PetState, TAP_SECONDS, TapZone};
use super::math::{DEG, Quat, V2, V3, eased, smoothstep};
use super::model::{Bone, Model};
use super::random::{random, within};
use std::f64::consts::PI;

/// Head turn limits, in radians, so the pet never twists its neck.
const MAX_YAW: f64 = 0.7;
const MAX_PITCH: f64 = 0.45;
/// How a turn of the head to the side is shared down the body: the spine and
/// chest turn a little with it, so the pet turns rather than twists. Looking up
/// or down stays in the neck and head.
const SPINE_SHARE: f64 = 0.1;
const CHEST_SHARE: f64 = 0.15;
const NECK_SHARE: f64 = 0.3;
/// Of looking up or down, the neck's share; the head does the rest.
const NECK_PITCH_SHARE: f64 = 0.4;
/// Seconds for the head to cover most of the way to a new target.
const HEAD_LAG: f64 = 0.18;
/// Seconds for the body to settle into a new state's pose.
const POSE_LAG: f64 = 0.15;
/// How much the limbs trail when the body is swung, in radians a metre of the
/// body's lag behind the window.
const LIMB_TRAIL: f64 = 4.0;
/// Kneading presses a second, each paw, as an angular speed.
const KNEAD_RATE: f64 = 5.0;
/// Seconds between shifts of weight from one leg to the other.
const WEIGHT_SHIFT_EVERY: [f64; 2] = [5.0, 11.0];
/// How slowly it goes over, in seconds.
const WEIGHT_LAG: f64 = 3.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// Everything a state changes about the body. Angles in radians.
#[derive(Clone, Copy, Debug)]
struct Pose {
    /// Forward lean of the upper body.
    lean: f64,
    /// Added to where the head looks: up is positive.
    head_pitch: f64,
    /// Sideways tilt of the head.
    head_roll: f64,
    /// Added to where the head turns: a shake of the head.
    head_yaw: f64,
    /// How far the arms hang down from the T-pose.
    arm_down: f64,
    /// Breaths per second, as an angular speed.
    breath_rate: f64,
    /// How much the head follows the cursor.
    follow: f64,
    /// A happy side-to-side wiggle of the hips, from 0 to 1.
    wiggle: f64,
    /// Arms and legs flailing about, from 0 to 1: held up in the air.
    flail: f64,
    /// Paws kneading in front of the chest and the feet treading, from 0 to 1: a
    /// cat being petted.
    knead: f64,
    /// A tantrum, from 0 to 1: paws swiping, feet stamping.
    stomp: f64,
}

const REST: Pose = Pose {
    lean: 0.0,
    head_pitch: 0.0,
    head_roll: 0.0,
    head_yaw: 0.0,
    arm_down: 1.2,
    breath_rate: 1.6,
    follow: 1.0,
    wiggle: 0.0,
    flail: 0.0,
    knead: 0.0,
    stomp: 0.0,
};

impl Pose {
    fn ease(&mut self, to: &Pose, k: f64) {
        let Pose { lean, head_pitch, head_roll, head_yaw, arm_down, breath_rate, follow, wiggle, flail, knead, stomp } = self;
        for (now, to) in [
            (lean, to.lean),
            (head_pitch, to.head_pitch),
            (head_roll, to.head_roll),
            (head_yaw, to.head_yaw),
            (arm_down, to.arm_down),
            (breath_rate, to.breath_rate),
            (follow, to.follow),
            (wiggle, to.wiggle),
            (flail, to.flail),
            (knead, to.knead),
            (stomp, to.stomp),
        ] {
            *now += (to - *now) * k;
        }
    }
}

/// Rises over `rise` seconds, holds, and falls over the last `fall` seconds of `length`.
fn envelope(t: f64, length: f64, rise: f64, fall: f64) -> f64 {
    if t < 0.0 || t > length { 0.0 } else { (t / rise).min((length - t) / fall).min(1.0) }
}

/// The pose a state aims for, `t` seconds into it.
fn pose_for(state: PetState, t: f64, zone: TapZone) -> Pose {
    match state {
        // Never quite still: the head drifts in slow tilts and nods, out of step
        // with each other so the pattern never visibly repeats.
        PetState::Idle => Pose { head_roll: 0.13 * (t * 0.37).sin() + 0.06 * (t * 0.93 + 1.0).sin(), head_pitch: 0.06 * (t * 0.29 + 2.0).sin(), ..REST },
        // Leaning in, eyes on the keyboard.
        PetState::Typing => Pose { lean: 0.07, head_pitch: -0.2, follow: 0.3, ..REST },
        PetState::Tap if zone == TapZone::Head => {
            // A flinch, then pleased.
            let pleased = envelope(t - 0.25, TAP_SECONDS - 0.25, 0.1, 0.3);
            Pose { head_pitch: -0.12 * envelope(t, 0.4, 0.05, 0.3), head_roll: 0.1 * pleased, ..REST }
        }
        PetState::Tap | PetState::Wake | PetState::Action => REST,
        // Head tilted and nuzzling into the hand, the whole body wiggling along.
        PetState::Petting => Pose { lean: -0.03, head_pitch: 0.12, head_roll: 0.12 + (t * 2.5).sin() * 0.1, follow: 0.0, wiggle: 0.6, knead: 1.0, ..REST },
        // Picked up round the middle, like a cat: limp, paws hanging straight
        // down and only swinging a little, looking down at the ground.
        PetState::Drag => Pose { arm_down: 1.35, follow: 0.0, head_pitch: -0.5, flail: 0.25, ..REST },
        PetState::Sleep => Pose { lean: 0.05, head_pitch: -0.35, head_roll: 0.1, arm_down: 1.3, breath_rate: 0.9, follow: 0.0, ..REST },
        // Startled at first, then eyes on who is holding the hand.
        PetState::Held => Pose { head_roll: 0.12 * (1.0 - envelope(t, 0.7, 0.05, 0.4)), ..REST },
        // A pout and a quick shake of the head.
        PetState::BreakFree => {
            let shaking = (1.0 - t / 0.6).max(0.0);
            Pose { follow: 0.3, head_yaw: (t * 18.0).sin() * 0.18 * shaking, stomp: envelope(t, BREAK_FREE_SECONDS, 0.1, 0.4), ..REST }
        }
    }
}

/// A small hop for a body tap and for waking up, in metres.
fn hop_for(state: PetState, t: f64, zone: TapZone) -> f64 {
    let hop = |start: f64| {
        let s = t - start;
        if s > 0.0 && s < 0.35 { ((s / 0.35) * PI).sin() * 0.04 } else { 0.0 }
    };
    match state {
        PetState::Tap if zone == TapZone::Body => hop(0.0),
        PetState::Wake => hop(0.45),
        _ => 0.0,
    }
}

pub struct PetMotion {
    /// Where the pet looks, in world space.
    pub target: V3,
    /// How far the whole body is turned from facing front, in radians.
    pub body_yaw: f64,
    /// How far the body trails the window being moved, in metres: the limbs
    /// swing out after it.
    pub swing: V2,
    /// Little steps on the spot, from 0 to 1: the body turning to follow its gaze.
    pub shuffle: f64,
    /// Straining away from a held hand, from 0 to 1: leaning off the other way on
    /// the leg nearer the hand, the far leg lifted out that way.
    pub strain: f64,
    /// The arm held by the hand, if any: it is left alone for the grab.
    pub held_arm: Option<Side>,
    /// How much of a turn of the gaze the body below the neck takes, from 0 to 1:
    /// none while the paws rest somewhere, the neck and head turning the more.
    pub torso_gaze: f64,
    /// How far the head follows the target at least, whatever the state: a cat
    /// sitting up keeps facing the user while petted.
    pub follow_at_least: f64,
    current: Pose,
    time: f64,
    yaw: f64,
    pitch: f64,
    breath_phase: f64,
    /// Which leg takes the weight, from -1 (right) to 1 (left), easing towards a
    /// new side now and then.
    weight_side: f64,
    weight_target: f64,
    next_weight_shift: f64,
}

impl Default for PetMotion {
    fn default() -> PetMotion {
        PetMotion {
            target: V3::ZERO,
            body_yaw: 0.0,
            swing: V2::default(),
            shuffle: 0.0,
            strain: 0.0,
            held_arm: None,
            torso_gaze: 1.0,
            follow_at_least: 0.0,
            current: REST,
            time: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            breath_phase: 0.0,
            weight_side: 0.0,
            weight_target: 0.0,
            next_weight_shift: 3.0,
        }
    }
}

fn turn(model: &mut Model, bone: Bone, x: f64, y: f64, z: f64) {
    let rig = model.rig(bone);
    *model.scene.turn_mut(rig) = Quat::euler(x, y, z);
}

/// Adds a turn to whatever the bone already has.
fn add_turn(model: &mut Model, bone: Bone, x: f64, y: f64, z: f64) {
    let rig = model.rig(bone);
    let turn = model.scene.turn_mut(rig);
    *turn = *turn * Quat::euler(x, y, z);
}

impl PetMotion {
    /// Poses the body for `delta` seconds of `state`, `elapsed` seconds in.
    /// Returns the height of any hop, for the caller to lift the model by.
    pub fn pose(&mut self, model: &mut Model, delta: f64, state: PetState, elapsed: f64, zone: TapZone) -> f64 {
        self.time += delta;
        self.current.ease(&pose_for(state, elapsed, zone), eased(delta, POSE_LAG));
        self.breath_phase += delta * self.current.breath_rate;
        // Every bone starts from rest, so nothing a motion left behind lingers.
        model.reset_pose();
        self.body(model, delta);
        hop_for(state, elapsed, zone)
    }

    /// Turns the head towards the target, over the pose and any motion blended
    /// onto it. `gaze` scales how much the head follows the target: a motion
    /// that poses the head itself sets it to 0.
    pub fn finish(&mut self, model: &mut Model, delta: f64, gaze: f64) {
        self.steps(model);
        self.head(model, delta, gaze);
    }

    fn body(&mut self, model: &mut Model, delta: f64) {
        let weight = self.shift_weight(delta);
        let Pose { lean, arm_down, flail, knead, stomp, wiggle, .. } = self.current;
        let t = self.time;
        let breath = self.breath_phase.sin();
        let sway = (t * 0.5).sin();
        // Swung by the window, arms and legs trail behind the body.
        let trail = (self.swing.x * LIMB_TRAIL).clamp(-0.6, 0.6);

        // Arms hang loosely, rising a little with each breath, drifting forward
        // and back a touch each on its own; flailing when held up.
        let arm = arm_down - breath * 0.02;
        let drift = |f: f64, phase: f64| (t * f + phase).sin();
        let flap = |f: f64, phase: f64| (t * f + phase).sin() * flail;
        // Kneading: upper arms forward, forearms folded up to the chest, each paw
        // pressing down in turn.
        let press = |phase: f64| (t * KNEAD_RATE + phase).sin().max(0.0) * knead;
        let (press_left, press_right) = (press(0.0), press(PI));
        turn(
            model,
            Bone::LeftUpperArm,
            0.05 * drift(0.7, 0.0) + 0.3 * flap(5.3, 0.0) - knead * 0.55 + 0.12 * press_left,
            0.0,
            -arm + trail + 0.25 * flap(7.0, 1.0) - knead * 0.1,
        );
        turn(
            model,
            Bone::RightUpperArm,
            0.05 * drift(0.63, 2.0) + 0.3 * flap(4.7, 2.0) - knead * 0.55 + 0.12 * press_right,
            0.0,
            arm + trail - 0.25 * flap(6.4, 0.0) + knead * 0.1,
        );
        turn(model, Bone::LeftLowerArm, 0.0, -0.22 - 0.06 * drift(0.9, 1.0) - 0.4 * flap(6.0, 0.5).abs() - knead * 1.6 + 0.25 * press_left, 0.0);
        turn(model, Bone::RightLowerArm, 0.0, 0.22 + 0.06 * drift(0.8, 3.0) + 0.4 * flap(5.5, 1.5).abs() + knead * 1.6 - 0.25 * press_right, 0.0);

        // Weight on one leg: the hips tip, the other knee eases.
        let wiggle = (t * 5.0).sin() * 0.05 * wiggle;
        turn(model, Bone::Hips, 0.0, sway * 0.03, sway * 0.015 + wiggle + weight * 2.5 * DEG);
        turn(model, Bone::Spine, lean * 0.4 + breath * 0.012, 0.0, -sway * 0.01 - weight * 1.5 * DEG);
        turn(model, Bone::Chest, lean * 0.6 + breath * 0.018, 0.0, 0.0);
        let relax_left = (-weight).max(0.0) * 8.0 * DEG;
        let relax_right = weight.max(0.0) * 8.0 * DEG;
        // Held up, the legs dangle with bent knees and kick.
        turn(model, Bone::LeftUpperLeg, -relax_left * 0.4 - 0.25 * flail * 0.6 + 0.3 * flap(8.5, 0.0), 0.0, trail * 0.5);
        turn(model, Bone::RightUpperLeg, -relax_right * 0.4 - 0.25 * flail * 0.6 + 0.3 * flap(8.5, PI), 0.0, trail * 0.5);
        // Treading while kneading: each heel lifts in turn, the knee easing.
        turn(model, Bone::LeftLowerLeg, relax_left + 0.45 * flail + 0.35 * flap(8.5, 0.8).abs() + 0.3 * press(PI), 0.0, 0.0);
        turn(model, Bone::RightLowerLeg, relax_right + 0.45 * flail + 0.35 * flap(8.5, PI + 0.8).abs() + 0.3 * press(0.0), 0.0, 0.0);
        turn(model, Bone::LeftFoot, 0.25 * press(PI), 0.0, 0.0);
        turn(model, Bone::RightFoot, 0.25 * press(0.0), 0.0, 0.0);
        // Straining away from the held hand: the upper body leans a little off
        // towards the other side while both feet stay planted, the legs turning
        // back under the hips. Only pulled hard does the weight leave the far
        // foot, and only then does it come off the floor, a little.
        if let Some(held) = self.held_arm.filter(|_| self.strain > 0.0) {
            let k = self.strain;
            let (away, far_upper, far_lower) = match held {
                Side::Left => (-1.0, Bone::RightUpperLeg, Bone::RightLowerLeg),
                Side::Right => (1.0, Bone::LeftUpperLeg, Bone::LeftLowerLeg),
            };
            let tilt = away * 0.05 * k;
            add_turn(model, Bone::Hips, 0.0, 0.0, tilt);
            add_turn(model, Bone::Spine, 0.0, 0.0, away * 0.07 * k);
            add_turn(model, Bone::LeftUpperLeg, 0.0, 0.0, -tilt);
            add_turn(model, Bone::RightUpperLeg, 0.0, 0.0, -tilt);
            let off = smoothstep(k, 0.75, 1.0);
            add_turn(model, far_upper, -0.2 * off, 0.0, away * 0.15 * off);
            add_turn(model, far_lower, 0.35 * off, 0.0, 0.0);
        }
        // A tantrum: paws up in front, swiping down in turn.
        let swipe = |phase: f64| (t * 13.0 + phase).sin();
        add_turn(model, Bone::LeftUpperArm, (-0.9 + 0.45 * swipe(0.0)) * stomp, 0.0, 0.35 * stomp);
        add_turn(model, Bone::RightUpperArm, (-0.9 + 0.45 * swipe(PI)) * stomp, 0.0, -0.35 * stomp);
        add_turn(model, Bone::LeftLowerArm, 0.0, (-0.9 - 0.4 * swipe(0.6)) * stomp, 0.0);
        add_turn(model, Bone::RightLowerArm, 0.0, (0.9 + 0.4 * swipe(PI + 0.6)) * stomp, 0.0);
    }

    /// Shuffling round, or in a tantrum: each foot lifts in turn. Added last, on
    /// top of any motion posing the legs.
    fn steps(&self, model: &mut Model) {
        let stomp = self.current.stomp;
        let feet = self.shuffle.max(stomp * 1.3);
        if feet <= 0.0 {
            return;
        }
        let rate = 11.0 + 3.0 * stomp;
        let step = |phase: f64| (self.time * rate + phase).sin().max(0.0) * feet;
        add_turn(model, Bone::LeftUpperLeg, -0.35 * step(0.0), 0.0, 0.0);
        add_turn(model, Bone::RightUpperLeg, -0.35 * step(PI), 0.0, 0.0);
        add_turn(model, Bone::LeftLowerLeg, 0.6 * step(0.0), 0.0, 0.0);
        add_turn(model, Bone::RightLowerLeg, 0.6 * step(PI), 0.0, 0.0);
    }

    /// Eases the weight from leg to leg, a new side every few seconds.
    fn shift_weight(&mut self, delta: f64) -> f64 {
        if self.time >= self.next_weight_shift {
            self.next_weight_shift = self.time + within(WEIGHT_SHIFT_EVERY);
            self.weight_target = if random() < 0.5 { -1.0 } else { 1.0 };
        }
        self.weight_side += (self.weight_target - self.weight_side) * eased(delta, WEIGHT_LAG);
        self.weight_side
    }

    fn head(&mut self, model: &mut Model, delta: f64, gaze: f64) {
        // Measured as if the body faced front: it may be turned, walking sideways.
        let to = (self.target - model.at(Bone::Head)).turned(Quat::about(V3::Y, -self.body_yaw));
        let want_yaw = to.x.atan2(to.z).clamp(-MAX_YAW, MAX_YAW);
        let want_pitch = to.y.atan2(to.x.hypot(to.z)).clamp(-MAX_PITCH, MAX_PITCH);

        let k = eased(delta, HEAD_LAG);
        let follow = self.current.follow.max(self.follow_at_least) * gaze;
        self.yaw += (want_yaw * follow + self.current.head_yaw - self.yaw) * k;
        self.pitch += (want_pitch * follow + self.current.head_pitch * gaze - self.pitch) * k;

        // Looking up turns +Z towards +Y, a negative turn about X. Added on top,
        // so the pet keeps looking at the cursor while a motion moves its head.
        let (yaw, roll, torso) = (self.yaw, self.current.head_roll, self.torso_gaze);
        add_turn(model, Bone::Spine, 0.0, yaw * SPINE_SHARE * torso, 0.0);
        add_turn(model, Bone::Chest, 0.0, yaw * CHEST_SHARE * torso, 0.0);
        add_turn(model, Bone::Neck, -self.pitch * NECK_PITCH_SHARE, yaw * NECK_SHARE, roll * NECK_PITCH_SHARE);
        let head_yaw = 1.0 - (SPINE_SHARE + CHEST_SHARE) * torso - NECK_SHARE;
        add_turn(model, Bone::Head, -self.pitch * (1.0 - NECK_PITCH_SHARE), yaw * head_yaw, roll * (1.0 - NECK_PITCH_SHARE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weight_goes_over_as_fast_however_many_frames_there_are() {
        let after = |rate: u32| {
            let mut motion = PetMotion { weight_target: 1.0, next_weight_shift: f64::INFINITY, ..PetMotion::default() };
            (0..2 * rate).map(|_| motion.shift_weight(1.0 / f64::from(rate))).last().unwrap()
        };
        assert!((after(8) - after(60)).abs() < 1e-9 && (after(15) - after(60)).abs() < 1e-9);
        assert!((0.4..0.5).contains(&after(15)));
    }
}
