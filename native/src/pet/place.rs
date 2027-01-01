//! Where the pet's window is: carried and let fall, sat on other windows, kept in
//! sight, and as wide as its pose needs; and the body swaying after it.

use super::effects::{Anchor, Puff};
use super::press::DRAG_THRESHOLD;
use super::{ComingBack, Falling, Host, IdleAction, Later, Pet, Timer, ToMusic};
use crate::core::behavior::PetState;
use crate::core::math::{V2, eased, v2, v3};
use crate::core::model::Bone;
use crate::core::player::DEFAULT_FADE;

/// Picked up, a cat is lifted this far up in its window, in logical pixels,
/// quickly; let go, it falls as far back down, speeding up so fast, and lands with
/// a jump.
const LIFT: f64 = 40.0;
const LIFT_LAG: f64 = 0.06;
const FALL: f64 = 3000.0;
/// Let go of over a window, a cat lands on it if its top edge is no further below
/// its feet than this, in logical pixels, and sits up there, facing the user, going
/// where the window goes, till picked up again; or till the window is gone or too
/// narrow for it: it stands up where it is.
const PERCH_REACH: f64 = 300.0;
/// Made bigger or smaller, it is seen to once that has rested so long, in
/// milliseconds.
pub const RESIZED_FOR: f64 = 250.0;
/// How long it takes to slide back into sight, in seconds.
const COME_BACK_FOR: f64 = 0.35;
/// How the body lags behind when the window is dragged: spring stiffness, damping,
/// and the furthest it may trail, in metres.
const SWAY_STIFFNESS: f64 = 120.0;
const SWAY_DAMPING: f64 = 12.0;
const SWAY_LIMIT: f64 = 0.12;
/// How many times wider than usual the window is, for a pose wider than tall
/// (clicks still only land on the model).
const WIDE: f64 = 1.35;

/// How far to move what is from `low` to `high` to be between `from` and `to`.
fn into(low: f64, high: f64, from: f64, to: f64) -> f64 {
    if low < from {
        from - low
    } else if high > to {
        (to - high).max(from - low)
    } else {
        0.0
    }
}

impl Pet {
    /// The pet made bigger or smaller, its feet where they were: it comes into sight
    /// if some of it no longer is, or, on a window, has its feet on its edge again.
    pub(super) fn resized(&mut self, host: &mut impl Host) {
        if let Some(carry) = &mut self.dance_carry {
            carry.range = host.walk_range();
        }
        let scale = self.settings.scale;
        let Some(perch) = &mut self.perch else { return self.keep_in_sight(None, host) };
        let by = scale / perch.scale;
        perch.dx += perch.feet_x * (1.0 - by);
        perch.feet_x *= by;
        perch.floor_y *= by;
        perch.scale = scale;
        host.perch_on(*perch);
    }

    /// Some of the model hidden off the screen, or under the taskbar: it slides back
    /// to where it all shows, the nearest such place. `at`: where its window is, if
    /// known.
    pub(super) fn keep_in_sight(&mut self, at: Option<V2>, host: &mut impl Host) {
        let at = at.unwrap_or_else(|| host.position());
        // Where on the screen the model shows, standing.
        let z = (self.bounds.min.z + self.bounds.max.z) / 2.0;
        let root = self.model.scene.nodes[self.model.root].position;
        let [a, b] = [self.bounds.min, self.bounds.max].map(|corner| at + self.view.to_window(v3(corner.x, corner.y, z) + root));
        let (left, right, top, bottom) = (a.x.min(b.x), a.x.max(b.x), a.y.min(b.y), a.y.max(b.y));
        // The area it is mostly in.
        let overlap = |[x, y, w, h]: [f64; 4]| (right.min(x + w) - left.max(x)).max(0.0) * (bottom.min(y + h) - top.max(y)).max(0.0);
        let mut area: Option<[f64; 4]> = None;
        for other in host.work_areas() {
            if area.is_none_or(|best| overlap(other) > overlap(best)) {
                area = Some(other);
            }
        }
        let Some([x, y, w, h]) = area else { return };
        let (dx, dy) = (into(left, right, x, x + w), into(top, bottom, y, y + h));
        if dx.abs() < 0.5 && dy.abs() < 0.5 {
            return;
        }
        self.coming_back = Some(ComingBack { from: at, to: at + v2(dx, dy), t: 0.0 });
        self.reshaping_until = self.clock.ms + COME_BACK_FOR * 1000.0 + 200.0;
    }

    pub(super) fn update_coming_back(&mut self, delta: f64, host: &mut impl Host) {
        let Some(back) = &mut self.coming_back else { return };
        back.t = (back.t + delta / COME_BACK_FOR).min(1.0);
        host.place(back.from.lerp(back.to, 1.0 - (1.0 - back.t).powi(3)));
        if back.t == 1.0 {
            self.coming_back = None;
        }
    }

    /// Let go of after being carried: a cat lifted falls back down, and lands.
    pub(super) fn set_down(&mut self, carried_to: Option<V2>, host: &mut impl Host) {
        // Where its feet are on the screen, lifted as they are.
        let at = carried_to.unwrap_or_else(|| host.position());
        let hips = self.at(Bone::Hips);
        let floor = self.view.to_window(v3(hips.x, 0.0, hips.z));
        let raised = self.lift / self.view.per_pixel();
        // Dancing to music, it lands on the floor, not on a window to sit up on.
        let found = if self.musical.on() { None } else { host.ledge_below(v2(at.x + floor.x, at.y + floor.y - raised), PERCH_REACH) };
        if let Some((window, [left, ledge, ..])) = found {
            // The window, not the pet in it, drops from where it shows now till the feet
            // are on the ledge.
            let from = v2(at.x, at.y - raised);
            self.lift = 0.0;
            host.place(from);
            let perch = super::Perch { window, dx: at.x - left, feet_x: floor.x, floor_y: floor.y, scale: self.settings.scale };
            self.falling = Some(Falling { speed: 0.0, onto: Some((from, ledge - floor.y, perch)) });
            return;
        }
        if self.lift > 0.0 {
            self.falling = Some(Falling { speed: 0.0, onto: None });
            return;
        }
        self.behavior.dragging = false;
        self.keep_in_sight(None, host);
    }

    /// Lifts a carried cat up, or lets it fall a frame's worth, landing back where it
    /// stood: it jumps once, and stands about.
    pub(super) fn update_lift(&mut self, state: PetState, delta: f64, host: &mut impl Host) {
        let metres = self.view.per_pixel();
        let Some(falling) = &mut self.falling else {
            let up = if state == PetState::Drag { LIFT * metres } else { 0.0 };
            self.lift += (up - self.lift) * eased(delta, LIFT_LAG);
            return;
        };
        if let Some((at, to, perch)) = &mut falling.onto {
            falling.speed += FALL * delta;
            at.y = to.min(at.y + falling.speed * delta);
            host.place(*at);
            if at.y < *to {
                return;
            }
            // On the window: it sits up there.
            let perch = *perch;
            self.falling = None;
            self.behavior.dragging = false;
            self.perch = Some(perch);
            host.perch_on(perch);
            self.start_action(IdleAction::SitUp);
            self.landed_from_click(host);
            return;
        }
        falling.speed += FALL * metres * delta;
        self.lift = (self.lift - falling.speed * delta).max(0.0);
        if self.lift > 0.0 {
            return;
        }
        self.falling = None;
        self.landed_at = self.clock.elapsed;
        self.behavior.dragging = false;
        self.later.push_back(Later::KeepInSight(None));
        self.landed_from_click(host);
    }

    /// The window went to a screen where logical pixels are `by` times as many to the
    /// same length: the places it was on its way between, and to, in that one's.
    pub fn rescaled(&mut self, ms: f64, by: f64, host: &mut impl Host) {
        self.advance(ms, host);
        if by == 1.0 {
            return;
        }
        // Resized by it, not dragged.
        self.reshaping_until = self.clock.ms + 500.0;
        self.window_at = self.window_at.map(|at| at * by);
        if let Some(back) = &mut self.coming_back {
            (back.from, back.to) = (back.from * by, back.to * by);
        }
        if let Some((at, to, perch)) = self.falling.as_mut().and_then(|falling| falling.onto.as_mut()) {
            *at = *at * by;
            *to = (*to + perch.floor_y) * by - perch.floor_y;
        }
        self.walk_range = self.walk_range.map(|range| range.map(|x| x * by));
        self.trail_at = self.trail_at.map(|at| at * by);
        if let Some(carry) = &mut self.dance_carry {
            carry.pos = None;
            carry.range = host.walk_range();
        }
    }

    /// The window is about to be put back where it belongs: nothing takes it on to where
    /// it was going meanwhile.
    pub fn put_back(&mut self, host: &mut impl Host) {
        self.coming_back = None;
        self.walk_range = host.walk_range();
        if let Some(carry) = &mut self.dance_carry {
            carry.pos = None;
            carry.range = host.walk_range();
        }
    }

    /// The window moved: the body stays behind for a moment, and its tail with it.
    pub fn window_moved(&mut self, ms: f64, at: V2, host: &mut impl Host) {
        self.advance(ms, host);
        let Some(last) = self.window_at.replace(at) else { return };
        let (dx, dy) = (at.x - last.x, at.y - last.y);
        let far = dx.hypot(dy);
        // A jump this far is a placement, not a drag; nor is the window reshaping. Nor is
        // being carried along by the window it sits on.
        if far > 200.0 || self.clock.ms < self.reshaping_until || self.walker.active() || self.dance_carry.is_some() {
            return;
        }
        if let Some(press) = &mut self.press {
            press.travelled += far;
            if press.travelled >= DRAG_THRESHOLD {
                self.behavior.dragging = true;
            }
        }
        if self.perch.is_some() {
            return;
        }
        let metres = self.view.per_pixel();
        self.sway = v2(self.sway.x - dx * metres, self.sway.y + dy * metres).clamp_length(SWAY_LIMIT);
    }

    pub(super) fn update_sway(&mut self, delta: f64) {
        // A damped spring pulling the body back under the window.
        let pull = self.sway * -SWAY_STIFFNESS + self.sway_velocity * -SWAY_DAMPING;
        self.sway_velocity = self.sway_velocity + pull * delta;
        self.sway = self.sway + self.sway_velocity * delta;
        if self.sway.length() < 1e-4 && self.sway_velocity.length() < 1e-3 {
            self.sway = V2::default();
            self.sway_velocity = V2::default();
        }
    }

    /// Moves the window sideways for a walk, within the screen.
    pub(super) fn walk_window(&mut self, dx: f64, host: &mut impl Host) {
        let (Some(at), Some([left, right])) = (self.window_at.filter(|_| dx != 0.0), self.walk_range) else { return };
        let x = (at.x + dx).min(right).max(left);
        // At the edge of the screen: stop there.
        if x == at.x {
            return self.walker.stop();
        }
        self.effects.scroll(x - at.x);
        self.window_at = Some(v2(x, at.y));
        host.place(v2(x, at.y));
    }

    pub(super) fn fit_width(&mut self, host: &mut impl Host) {
        self.wide_for_music |= self.settings.music != ToMusic::Off;
        let next = if self.posed_wide || self.wide_for_music { WIDE } else { 1.0 };
        self.timers.retain(|(_, timer)| *timer != Timer::Narrow);
        // Widened for a wide pose at once; narrowed only once the pose has faded out, so
        // it is never cut off.
        if next > self.wide {
            self.set_width(next, host);
        } else if next < self.wide {
            self.after(DEFAULT_FADE * 1000.0, Timer::Narrow);
        }
    }

    pub(super) fn set_width(&mut self, wide: f64, host: &mut impl Host) {
        self.wide = wide;
        self.reshaping_until = self.clock.ms + 500.0;
        host.widen(wide);
    }

    /// Where effects come from.
    pub(super) fn anchor(&self) -> Anchor {
        let head = self.at(Bone::Head);
        // The legs: from the hips down to the floor under them.
        let hips = self.at(Bone::Hips);
        let floor = self.view.to_window(v3(hips.x, self.model.scene.nodes[self.model.root].position.y, hips.z));
        let length = floor.y - self.view.to_window(hips).y;
        Anchor {
            at: self.view.to_window(head + v3(0.0, self.head_top, 0.0)),
            scale: 0.25 / self.view.per_pixel(),
            // Centred a little above halfway: the floor seen in perspective lies below the
            // soles.
            legs: v2(floor.x, floor.y - length * 0.65),
            leg_length: length,
            heading: self.walker.heading,
        }
    }

    /// Hands a puff of dust to the window for them, placed on the screen where it was
    /// left.
    pub(super) fn leave(&self, puff: Puff, host: &mut impl Host) {
        if let (Some(trail), Some(at)) = (self.trail_at, self.window_at) {
            host.puff(Puff { at: v2(at.x + puff.at.x - trail.x, at.y + puff.at.y - trail.y), ..puff });
        }
    }
}
