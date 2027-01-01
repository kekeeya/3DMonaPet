//! A hand held by the cursor. Within reach the arm follows the cursor and the
//! body leans after it; pulled out of reach, the hand either slips free (pulled
//! slowly) or the whole pet is lifted by it (flung). Lifting is the caller's to
//! do, moving the window, once `check` says so.

use super::view::View;
use crate::core::ik::{Chain, reach};
use crate::core::math::{Mat4, Quat, V2, V3, eased, smoothstep, v3};
use crate::core::model::{Bone, Model};
use crate::core::motion::Side;
use std::f64::consts::PI;

/// A press this close to a hand, in metres, takes the hand.
const HAND_RADIUS: f64 = 0.1;
/// Pulled this far, as a share of the arm's length…
const LIFT_SHARE: f64 = 1.1;
/// …this fast, in pixels a second, lifts the whole pet by the hand.
const FLING_SPEED: f64 = 1500.0;
/// Seconds the cursor must stay well off the body before the pet, fed up, pulls
/// its hand free.
const BREAK_HOLD: f64 = 1.2;
/// Seconds of cursor movement the speed is measured over.
const SPEED_WINDOW: f64 = 0.12;
/// Seconds for the arm to follow the hand in, and to fall back.
const TAKE_SECONDS: f64 = 0.12;
const LET_GO_SECONDS: f64 = 0.3;
/// Seconds the hand trails the cursor by, smoothing out the jitter of a hand on
/// a mouse.
const FOLLOW_LAG: f64 = 0.05;
/// The fastest a held hand travels, in arm's lengths a second.
const HAND_SPEED: f64 = 5.0;
/// Each frame, how far the elbow eases from where it was towards where it would
/// rather point.
const ELBOW_SETTLE: f64 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pulled {
    Lift,
    BreakFree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Held within reach.
    Reach,
    /// Lifting the whole pet.
    Lifted,
}

/// The bones of an arm: upper, lower and hand.
fn arm(side: Side) -> [Bone; 3] {
    match side {
        Side::Left => [Bone::LeftUpperArm, Bone::LeftLowerArm, Bone::LeftHand],
        Side::Right => [Bone::RightUpperArm, Bone::RightLowerArm, Bone::RightHand],
    }
}

fn outwards(side: Side) -> f64 {
    match side {
        Side::Left => 1.0,
        Side::Right => -1.0,
    }
}

/// The head, as an ellipse seen from the front: a held hand stays below it
/// rather than go behind it.
#[derive(Clone, Copy, Debug)]
pub struct Head {
    pub center: V3,
    pub radius: V2,
}

#[derive(Default)]
pub struct HandGrab {
    pub side: Option<Side>,
    pub mode: Option<Mode>,
    /// How much the arm follows the cursor, easing in and out.
    pub weight: f64,
    /// How far the cursor last was, as a share of the arm's length.
    pub share: f64,
    pub head: Option<Head>,
    /// Where the hand was put last frame.
    placed: Option<V3>,
    /// Since when the cursor has been well off the body, if it is.
    off_since: Option<f64>,
    now: f64,
    /// The cursor, in window pixels.
    pub cursor: V2,
    /// While lifted: where under the cursor the window hangs from.
    pub lift_offset: V2,
    /// The button has been reported down since the hand was taken. Until it has,
    /// its "not pressed" may date from before.
    seen_down: bool,
    samples: Vec<(V2, f64)>,
    let_go_side: Option<Side>,
    /// Which way the elbow pointed last frame, from the shoulder.
    elbow_hint: Option<V3>,
    /// Where the hand is headed, smoothed; none until the first frame held.
    smoothed: Option<V3>,
    /// Each hand's roll last frame.
    last_roll: [f64; 2],
}

impl HandGrab {
    pub fn active(&self) -> bool {
        self.mode.is_some()
    }

    /// The side whose arm is still moving: held, or falling back.
    pub fn arm_side(&self) -> Option<Side> {
        self.side.or(self.let_go_side)
    }

    pub fn start(&mut self, side: Side, at: V2, screen: V2, now: f64) {
        self.side = Some(side);
        self.mode = Some(Mode::Reach);
        self.share = 0.0;
        self.smoothed = None;
        self.placed = None;
        self.seen_down = false;
        self.off_since = None;
        self.elbow_hint = None;
        self.cursor = at;
        self.samples = vec![(screen, now)];
    }

    pub fn moved(&mut self, at: V2, screen: V2, now: f64) {
        if !self.active() {
            return;
        }
        self.cursor = at;
        self.samples.push((screen, now));
        self.samples.retain(|&(_, t)| now - t <= SPEED_WINDOW);
    }

    /// The cursor's speed lately, in pixels a second.
    fn speed(&self) -> f64 {
        match (self.samples.first(), self.samples.last()) {
            (Some(&(a, from)), Some(&(b, to))) if to - from > 0.0 => b.distance(a) / (to - from),
            _ => 0.0,
        }
    }

    /// Tells where the cursor is: well off the body (past it by half its width)
    /// or not, at `now` seconds.
    pub fn pulled_off(&mut self, off: bool, now: f64) {
        self.off_since = if off { self.off_since.or(Some(now)) } else { None };
        self.now = now;
    }

    /// Whether being pulled out of reach lifts the pet, if it `may_lift`, or
    /// being kept pulled well off the body a while frees the hand.
    pub fn check(&self, may_lift: bool) -> Option<Pulled> {
        if self.mode != Some(Mode::Reach) {
            None
        } else if may_lift && self.share > LIFT_SHARE && self.speed() > FLING_SPEED {
            Some(Pulled::Lift)
        } else if self.off_since.is_some_and(|since| self.now - since >= BREAK_HOLD) {
            Some(Pulled::BreakFree)
        } else {
            None
        }
    }

    /// Lifts the pet: the window will hang from the hand, at `hand` in it.
    pub fn lift(&mut self, hand: V2) {
        self.mode = Some(Mode::Lifted);
        self.lift_offset = hand;
    }

    /// Whether the button state told, `pressed`, means the hand has been let go:
    /// only once it has been seen down since the hand was taken.
    pub fn released_by(&mut self, pressed: Option<bool>) -> bool {
        let Some(pressed) = pressed.filter(|_| self.active()) else { return false };
        self.seen_down |= pressed;
        !pressed && self.seen_down
    }

    /// Lets go: the arm falls back to its own pose.
    pub fn release(&mut self) {
        self.let_go_side = self.side.take();
        self.mode = None;
    }

    /// Eases the arm in while held and out after.
    pub fn update(&mut self, delta: f64) {
        self.weight = if self.active() { (self.weight + delta / TAKE_SECONDS).min(1.0) } else { (self.weight - delta / LET_GO_SECONDS).max(0.0) };
        if self.weight == 0.0 {
            self.let_go_side = None;
        }
    }

    /// Bends the arm towards `cursor` (in the world) over whatever pose the bones
    /// already have; `delta` seconds have passed since the last frame. Reads back
    /// how far the target was into `share`.
    pub fn apply(&mut self, model: &mut Model, cursor: V3, delta: f64) {
        let Some(side) = self.arm_side().filter(|_| self.weight != 0.0) else { return };
        // Held, the hand follows the cursor a moment behind; let go, it keeps the
        // last place while the arm falls back.
        let target = match self.smoothed {
            None => cursor,
            Some(was) if self.active() => was.lerp(cursor, eased(delta, FOLLOW_LAG)),
            Some(was) => was,
        };
        self.smoothed = Some(target);
        let [upper, lower, hand] = arm(side);
        let (shoulder, elbow) = (model.at(upper), model.at(lower));
        let arm_length = shoulder.distance(elbow) + elbow.distance(model.at(hand));
        let hips = model.at(Bone::Hips);
        // The shoulder joint sits close in on many models; the body is wider.
        let shoulder_out = (shoulder.x - hips.x).abs();
        let half_width = shoulder_out.max(arm_length * 0.3);
        let out = outwards(side);
        // The hand goes only where an arm can: in front of the body, not round the
        // back nor into it. Past that, it stays at the limit; pulled on further, it
        // slips free.
        let mut to = shoulder + constrain_reach(target - shoulder, side, half_width, arm_length);
        // Not up over the head: a big head would hide the hand. In front of it, the
        // hand goes no higher than its bottom; past its sides, easing out, as high
        // as it likes.
        if let Some(Head { center, radius }) = self.head {
            let beside = smoothstep((to.x - center.x).abs(), radius.x * 0.85, radius.x * 1.1);
            to.y = to.y.min(center.y - radius.y + 10.0 * beside);
        }
        let parts = body_parts(model, hips, shoulder_out);
        // Never across the body: where the arm would cross the trunk is too hard to
        // keep it from cutting through, so the hand stops at its own half, in front
        // of it at most. Pulled on, it slips free.
        let at_least = |to: &mut V3, least: f64| {
            if (to.x - hips.x) * out < least {
                to.x = hips.x + least * out;
            }
        };
        at_least(&mut to, shoulder_out * 0.6);
        // Below the hips the hand stays out at its own side, clear of the thighs: an
        // arm cannot reach across in front of the legs without going through them.
        // Easing in around hip height, so it never jumps.
        let low = 1.0 - smoothstep(to.y, hips.y - arm_length * 0.05, hips.y + arm_length * 0.2);
        at_least(&mut to, low * (parts[1].radius + arm_length * 0.12));
        for part in &parts {
            to = avoid_body(to, part, arm_length * 0.12);
        }
        // However the limits move it, the hand travels at most so fast: going round
        // the head it swings across instead of jumping.
        if let Some(placed) = self.placed.filter(|_| self.active()) {
            let (step, most) = (to - placed, arm_length * HAND_SPEED * delta);
            if step.length() > most {
                to = placed + step.normalize() * most;
            }
        }
        self.placed = Some(to);
        let across = ((-(to.x - shoulder.x) * out) / (2.0 * half_width)).clamp(0.0, 1.0);
        let preferred = v3(0.15 * out, -0.25, -0.5).lerp(v3(0.5 * out, -0.45, -0.1), across).normalize();
        let hint = self.elbow_hint.map_or(preferred, |hint| hint.lerp(preferred, ELBOW_SETTLE).normalize());
        let chain = Chain { upper: model.rig(upper), lower: model.rig(lower), hand: model.rig(hand) };
        reach(&mut model.scene, chain, to, shoulder + hint * arm_length, self.weight);
        self.elbow_hint = Some((model.at(lower) - shoulder).normalize());
        self.show_palm(model, side);
        // How far the cursor itself is, limits or not, decides slipping free.
        if self.active() {
            self.share = cursor.distance(shoulder) / arm_length;
        }
    }

    /// Turns a held hand about its forearm so the palm, a cat's paw pads, faces the
    /// viewer (+Z). At rest (T-pose) a hand runs out along ±X with its palm down
    /// (−Y); its own X carries on along the forearm, the left hand's outwards and
    /// the right's mirrored.
    fn show_palm(&mut self, model: &mut Model, side: Side) {
        /// How much of the roll that shows the palm a held hand makes: all of it
        /// twists the skin at elbow and wrist thin. And the share of that the forearm
        /// takes, turning at the elbow; the hand turns the rest.
        const PALM_ROLL: f64 = 0.7;
        const FOREARM_ROLL: f64 = 0.5;
        /// The most a held hand rolls to show its palm, in radians.
        const MAX_ROLL: f64 = 2.0;
        let [_, lower, hand] = arm(side);
        let along = (model.at(hand) - model.at(lower)).normalize();
        // The way to the viewer, square to the forearm.
        let palm = V3::Z + along * -along.z;
        if palm.length_sq() < 1e-4 {
            return;
        }
        let palm = palm.normalize();
        let x = if side == Side::Left { along } else { -along };
        let y = -palm;
        let world = Quat::of(&Mat4::basis(x, y, x.cross(y)));
        // Turned this far at one joint, the skin pinches thin: elbow and wrist share a
        // part of the roll, the palm facing mostly, not quite, front.
        let change = world * model.scene.world_turn(model.rig(hand)).invert();
        let twist = v3(change.x, change.y, change.z).dot(along);
        // Near half a turn either way is the same palm: the roll could flip sign from
        // one frame to the next and swing the forearm round. The way round nearest
        // last frame's is kept, and no more than a real arm could.
        let whole = 2.0 * twist.atan2(change.w);
        let last = &mut self.last_roll[side as usize];
        let mut roll = whole;
        for other in [whole - 2.0 * PI, whole + 2.0 * PI] {
            if (other - *last).abs() < (roll - *last).abs() {
                roll = other;
            }
        }
        let roll = roll.clamp(-MAX_ROLL, MAX_ROLL);
        *last = roll;
        let (lower, hand) = (model.rig(lower), model.rig(hand));
        model.scene.turn_in_world(lower, Quat::about(along, roll * PALM_ROLL * FOREARM_ROLL * self.weight));
        model.scene.turn_in_world(hand, Quat::about(along, roll * PALM_ROLL * (1.0 - FOREARM_ROLL) * self.weight));
    }
}

/// Where a held hand may go, for a target `offset` from the shoulder (in the
/// world, the body facing +Z). A hand is never pulled behind the body: the
/// further across the body it goes, the further in front of it, so it passes in
/// front of the chest; and it goes no further across than a little past the other
/// shoulder. Nor does it come close to the shoulder: there a tiny move of the
/// cursor would swing the arm right round, so the hand passes in front of it
/// instead. `half_width` is the shoulder's distance from the body's middle;
/// `arm_length` the arm's.
fn constrain_reach(offset: V3, side: Side, half_width: f64, arm_length: f64) -> V3 {
    let out = outwards(side);
    let mut result = offset;
    // How far across the body, towards the other side: 0 at this shoulder, 1 at
    // the other.
    let most = 2.0 * half_width + 0.15 * arm_length;
    if -result.x * out > most {
        result.x = -most * out;
    }
    let across = (-result.x * out / (2.0 * half_width)).clamp(0.0, 1.0);
    result.z = result.z.max(arm_length * (0.1 + 0.55 * across));
    // Kept half an arm from the shoulder, by coming forward: a parabola, so it
    // eases in from nothing at that distance.
    let near = arm_length * 0.5;
    let off = (result.x * result.x + result.y * result.y) / (near * near);
    if off < 1.0 {
        result.z = result.z.max(near * (1.0 - off));
    }
    result
}

/// A part of the body, as a capsule: a line, and how far the body reaches out
/// from it.
struct Part {
    bottom: V3,
    top: V3,
    radius: f64,
}

/// Keeps a hand `margin` clear of the trunk. A hand that would go into it is
/// brought forward onto the trunk's front, where an arm reaching across goes.
/// Only forward: coming in from the side, it is moved by nothing at the edge and
/// more the deeper it goes, so it never jumps.
fn avoid_body(point: V3, part: &Part, margin: f64) -> V3 {
    let axis = part.top - part.bottom;
    let along = ((point - part.bottom).dot(axis) / axis.length_sq()).clamp(0.0, 1.0);
    let closest = part.bottom + axis * along;
    // A little wider than the trunk: the profile below runs inside a circle.
    let clear = (part.radius + margin) * 1.1;
    let (sideways, rise) = (point.x - closest.x, point.y - closest.y);
    let off = (sideways * sideways + rise * rise) / (clear * clear);
    if off >= 1.0 {
        return point;
    }
    // How far forward the trunk's front is, this far to the side and up: a
    // parabola, which unlike a circle has no sheer edge for a hand to jump at.
    v3(point.x, point.y, point.z.max(closest.z + clear * (1.0 - off)))
}

/// The body a held hand keeps clear of: the trunk, from the hips to the neck, and
/// below it the pelvis and thighs down to above the knees, as wide as the legs
/// stand apart or the body is, whichever is more. `shoulder_out` is how far the
/// shoulder joints are from the middle.
fn body_parts(model: &Model, hips: V3, shoulder_out: f64) -> [Part; 2] {
    let legs_apart = model.at(Bone::LeftUpperLeg).distance(model.at(Bone::RightUpperLeg)) / 2.0;
    let knee = model.at(Bone::LeftLowerLeg);
    [
        // The shoulder joints sit at the trunk's sides: the trunk is a little
        // narrower, so arms hanging at the sides are outside it.
        Part { bottom: hips, top: model.at(Bone::Neck), radius: shoulder_out * 0.75 },
        Part {
            bottom: v3(hips.x, hips.y + (knee.y - hips.y) * 0.7, hips.z),
            top: hips,
            radius: (legs_apart + shoulder_out * 0.35).max(shoulder_out * 0.9),
        },
    ]
}

/// Which hand, if any, is at a window position.
pub fn hand_at(model: &Model, at: V2, view: &View) -> Option<Side> {
    let mut best = (None, HAND_RADIUS / view.per_pixel());
    for side in [Side::Left, Side::Right] {
        let [_, lower, hand] = arm(side);
        // Aim a little past the wrist, at the palm.
        let wrist = model.at(hand);
        let palm = wrist + (wrist - model.at(lower)) * 0.3;
        let distance = view.to_window(palm).distance(at);
        if distance < best.1 {
            best = (Some(side), distance);
        }
    }
    best.0
}

/// The held hand's bone, and its upper arm's.
pub fn hand_bone(side: Side) -> Bone {
    arm(side)[2]
}

pub fn upper_arm(side: Side) -> Bone {
    arm(side)[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::math::v2;

    fn held(share: f64) -> HandGrab {
        let mut grab = HandGrab::default();
        grab.start(Side::Left, v2(0.0, 0.0), v2(0.0, 0.0), 0.0);
        grab.share = share;
        grab
    }

    #[test]
    fn flung_out_of_reach_it_lifts_the_pet_unless_it_is_locked() {
        let mut grab = held(LIFT_SHARE + 0.1);
        grab.moved(v2(300.0, 0.0), v2(300.0, 0.0), 0.1);
        assert_eq!(grab.check(true), Some(Pulled::Lift));
        assert_eq!(grab.check(false), None);
        grab.lift(v2(1.0, 2.0));
        assert_eq!(grab.check(true), None);
    }

    #[test]
    fn pulled_slowly_it_does_not_and_within_reach_it_does_not() {
        let mut grab = held(LIFT_SHARE + 0.1);
        grab.moved(v2(50.0, 0.0), v2(50.0, 0.0), 0.1);
        assert_eq!(grab.check(true), None);
        let mut grab = held(LIFT_SHARE - 0.1);
        grab.moved(v2(300.0, 0.0), v2(300.0, 0.0), 0.1);
        assert_eq!(grab.check(true), None);
    }

    #[test]
    fn kept_well_off_the_body_a_while_it_slips_free() {
        let mut grab = held(1.0);
        grab.pulled_off(true, 0.0);
        grab.pulled_off(true, BREAK_HOLD - 0.1);
        assert_eq!(grab.check(true), None);
        // Back for a moment, the wait starts over.
        grab.pulled_off(false, BREAK_HOLD);
        grab.pulled_off(true, BREAK_HOLD + 0.1);
        grab.pulled_off(true, 2.0 * BREAK_HOLD);
        assert_eq!(grab.check(true), None);
        grab.pulled_off(true, 2.0 * BREAK_HOLD + 0.11);
        assert_eq!(grab.check(true), Some(Pulled::BreakFree));
    }

    #[test]
    fn a_button_told_up_from_before_the_press_does_not_let_go() {
        let mut grab = held(0.0);
        assert!(!grab.released_by(Some(false)));
        assert!(!grab.released_by(None));
        assert!(!grab.released_by(Some(true)));
        assert!(grab.released_by(Some(false)));
    }

    #[test]
    fn the_arm_eases_in_and_out() {
        let mut grab = held(0.0);
        grab.update(TAKE_SECONDS / 2.0);
        assert!((grab.weight - 0.5).abs() < 1e-9);
        grab.update(1.0);
        assert_eq!(grab.weight, 1.0);
        grab.release();
        assert_eq!(grab.arm_side(), Some(Side::Left));
        grab.update(LET_GO_SECONDS + 0.01);
        assert_eq!((grab.weight, grab.arm_side()), (0.0, None));
    }

    #[test]
    fn a_hand_never_goes_behind_the_body_nor_far_across_it() {
        for side in [Side::Left, Side::Right] {
            for (x, y, z) in [(0.0, 0.0, -1.0), (-2.0, 0.1, -0.3), (0.4, -0.4, -0.2), (2.0, 0.0, 0.0)] {
                let to = constrain_reach(v3(x * outwards(side), y, z), side, 0.1, 0.5);
                assert!(to.z >= 0.05 - 1e-12);
                assert!(-to.x * outwards(side) <= 0.275 + 1e-12);
            }
        }
    }

    #[test]
    fn a_hand_near_the_body_comes_forward_smoothly() {
        let trunk = Part { bottom: v3(0.0, 0.5, 0.0), top: v3(0.0, 1.0, 0.0), radius: 0.1 };
        let mut last: Option<f64> = None;
        for i in 0..200 {
            let z = avoid_body(v3(0.3 - f64::from(i) * 0.003, 0.8, 0.0), &trunk, 0.05).z;
            assert!(last.is_none_or(|last| (z - last).abs() < 0.01));
            last = Some(z);
        }
        assert!((avoid_body(v3(0.0, 0.8, -0.1), &trunk, 0.05).z - 0.165).abs() < 1e-9);
    }
}
