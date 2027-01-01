//! The mouse on the pet: taps, clicks and drags, its head stroked, a hand held, and
//! turned round by its feet.

use super::grab::{Mode, Pulled, hand_at, hand_bone};
use super::{Click, Host, IdleAction, Later, Pet, Pointer, Press, Spin};
use crate::core::behavior::{PetState, TapZone};
use crate::core::math::{V2, V3, eased, sign, v2, v3};
use crate::core::model::Bone;

/// Movement below this between press and release is a tap, not a drag.
pub const DRAG_THRESHOLD: f64 = 4.0;
/// How long a press is held still before it counts as picking the cat up, in
/// seconds.
const PICK_UP_AFTER: f64 = 0.2;
/// Held no longer than this, in milliseconds, a press may be a mere click.
pub const CLICK_WITHIN: f64 = 400.0;
/// The head's area: a sphere this big, a little above the head bone, in metres.
const HEAD_RADIUS: f64 = 0.2;
const HEAD_LIFT: f64 = 0.08;
/// Radians the pet turns for each pixel the cursor moves across its feet.
const SPIN_PER_PIXEL: f64 = 0.012;
/// Seconds the pet stays turned after letting go, before walking back.
const SPIN_HOLD: f64 = 3.0;
/// How fast it turns back round, walking, in radians a second.
const SPIN_BACK_SPEED: f64 = 0.9;
/// How far round the feet a press counts as on them, in metres.
const FEET_REACH: f64 = 0.1;
/// How far the body turns towards the hand petting it, at most, in radians; and
/// how fast it follows, as a time constant in seconds.
const PET_TURN: f64 = 35.0 * crate::core::math::DEG;
const PET_TURN_LAG: f64 = 0.3;

impl Pet {
    /// Whether a window position is at the pet's feet: about either foot, or between
    /// them, down to the ground.
    fn is_on_feet(&self, at: V2) -> bool {
        let [a, b] = [Bone::LeftFoot, Bone::RightFoot].map(|foot| self.view.to_window(self.at(foot)));
        let reach = FEET_REACH / self.view.per_pixel();
        at.x >= a.x.min(b.x) - reach && at.x <= a.x.max(b.x) + reach && at.y >= a.y.min(b.y) - reach
    }

    /// Whether a window position is over the pet's head.
    pub(super) fn is_on_head(&self, at: V2) -> bool {
        // A chibi's head reaches far above its bone: the circle grows with it.
        let above = self.head_top - 0.04;
        let center = self.view.to_window(self.at(Bone::Head) + v3(0.0, HEAD_LIFT.max(above * 0.45), 0.0));
        at.distance(center) <= HEAD_RADIUS.max(above * 0.7) / self.view.per_pixel()
    }

    /// The left button goes down on the pet, at a place in its window, which is at
    /// `screen` on the screen.
    pub fn pressed(&mut self, ms: f64, at: V2, screen: V2, host: &mut impl Host) {
        self.advance(ms, host);
        let now = self.clock.elapsed;
        self.click = None;
        // Where it stands, should it be picked up: it falls back to there. Caught
        // falling, it is caught where it is.
        if self.falling.take().is_some() {
            self.behavior.dragging = false;
        }
        // A cat sitting up is held by the paws it rests above its feet: the paws first
        // then; otherwise the feet first.
        let sits_up = self.current_action == Some(IdleAction::SitUp);
        let side = hand_at(&self.model, at, &self.view);
        if self.is_on_feet(at) && !(sits_up && side.is_some()) {
            // The feet: dragging across turns the pet round, and the window stays.
            self.press = None;
            self.click = Some(Click { screen, at: self.clock.ms });
            self.spin = Some(Spin { last_x: at.x, seen_down: false });
            self.spin_released_at = None;
            self.stop_walking_back();
            host.grabbing(true);
        } else if let Some(side) = side {
            // A hand: the arm follows the cursor, and the window stays.
            self.press = None;
            self.click = Some(Click { screen, at: self.clock.ms });
            self.grab.start(side, at, screen, now);
            self.behavior.held = true;
            host.grabbing(true);
        } else {
            self.press = Some(Press { on_head: self.is_on_head(at), started_at: now, travelled: 0.0, seen_down: false, picked_up: false });
            if !self.settings.lock_position {
                host.carry_start();
            }
        }
        self.finish(host);
    }

    /// The mouse moves, over its window or having taken hold of it.
    pub fn mouse_moved(&mut self, ms: f64, at: V2, screen: V2, host: &mut impl Host) {
        self.advance(ms, host);
        if self.click.as_ref().is_some_and(|click| screen.distance(click.screen) >= DRAG_THRESHOLD) {
            self.click = None;
        }
        if let Some(spin) = &mut self.spin {
            self.spin_yaw += (at.x - spin.last_x) * SPIN_PER_PIXEL;
            spin.last_x = at.x;
            return;
        }
        if !self.grab.active() {
            return;
        }
        self.grab.moved(at, screen, self.clock.elapsed);
        // Lifted by the hand, the window hangs from it, under the cursor.
        if self.grab.mode == Some(Mode::Lifted) {
            host.hang(self.grab.lift_offset);
        }
        self.finish(host);
    }

    /// The left button comes up.
    pub fn released(&mut self, ms: f64, host: &mut impl Host) {
        self.advance(ms, host);
        if self.spin.is_some() {
            self.end_spin(host);
        } else if self.grab.active() {
            self.let_go(host);
        } else {
            self.finish_press(host);
        }
        self.finish(host);
    }

    /// The right button is clicked on it.
    pub fn right_clicked(&mut self, ms: f64, host: &mut impl Host) {
        self.advance(ms, host);
        self.press = None;
        self.toggle_buttons(host);
    }

    /// Where the cursor is now, told every so often, wherever it is.
    pub fn pointed(&mut self, ms: f64, pointer: Pointer, host: &mut impl Host) {
        self.advance(ms, host);
        self.pointer = pointer;
        self.last_activity = self.clock.ms;
        self.check_press(host);
        // The release of a hand pulled outside the window may be missed.
        if self.grab.released_by(pointer.pressed) {
            self.let_go(host);
        }
        let on_head = pointer.inside && self.is_on_head(pointer.at);
        let now = self.clock.elapsed;
        let stroked = self.stroke.feed(pointer.at.x, pointer.at.y, on_head, self.press.is_some(), now);
        self.set_stroked(stroked, host);
        self.finish(host);
    }

    /// The pet was clicked, but for a left click on its head: its buttons come up at
    /// its feet, or go.
    pub(super) fn toggle_buttons(&self, host: &mut impl Host) {
        let (hips, head) = (self.at(Bone::Hips), self.at(Bone::Head));
        let feet = self.view.to_window(v3(hips.x, 0.0, hips.z));
        host.toggle_buttons(feet.x, feet.y, self.view.to_window(head + V3::Y * self.head_top_above).y);
    }

    fn click_ends(&mut self, host: &mut impl Host) {
        if self.click.take().is_some_and(|click| self.clock.ms - click.at <= CLICK_WITHIN) {
            self.toggle_buttons(host);
        }
    }

    pub(super) fn landed_from_click(&mut self, host: &mut impl Host) {
        if std::mem::take(&mut self.buttons_on_landing) {
            self.toggle_buttons(host);
        }
    }

    fn finish_press(&mut self, host: &mut impl Host) {
        let Some(press) = self.press.take() else { return };
        let carried = host.carry_end();
        let now = self.clock.elapsed;
        let moved = press.travelled >= DRAG_THRESHOLD;
        if moved || press.picked_up {
            self.buttons_on_landing = !moved && !press.on_head && (now - press.started_at) * 1000.0 <= CLICK_WITHIN;
            self.later.push_back(Later::SetDown(carried));
            return;
        }
        // Its head clicked, it is startled, or, asleep or waking, wakes in its own way:
        // that is answer enough, and the buttons do not come up, though they still go.
        // It takes no notice of a tap on its body.
        if !press.on_head {
            self.toggle_buttons(host);
            return;
        }
        if !matches!(self.motion_state, Some(PetState::Sleep | PetState::Wake)) {
            self.behavior.tap(TapZone::Head, now);
        }
        if self.buttons_up {
            host.hide_buttons();
        }
    }

    /// Ends the press once the button is told up, or, for a click too quick to be
    /// seen, shortly after.
    pub(super) fn check_press(&mut self, host: &mut impl Host) {
        let (Some(press), Some(pressed)) = (&mut self.press, self.pointer.pressed) else { return };
        let held = self.clock.elapsed - press.started_at;
        if !pressed {
            if press.seen_down || held > 0.3 {
                self.finish_press(host);
            }
            return;
        }
        press.seen_down = true;
        // A cat held a moment is picked up, moved or not.
        if !self.settings.lock_position && !press.picked_up && held > PICK_UP_AFTER {
            press.picked_up = true;
            self.behavior.dragging = true;
        }
    }

    /// Lets go of a held hand.
    fn let_go(&mut self, host: &mut impl Host) {
        if !self.grab.active() {
            return;
        }
        if self.grab.mode == Some(Mode::Lifted) {
            self.later.push_back(Later::SetDown(None));
        }
        self.grab.release();
        self.behavior.held = false;
        host.grabbing(false);
        self.click_ends(host);
    }

    /// Acts on a held hand pulled out of reach: lifting the pet, or the hand slipping
    /// free.
    pub(super) fn check_grab(&mut self, now: f64, host: &mut impl Host) {
        if self.grab.active() {
            // Well off the body: past its sides, top or feet by half its width.
            let hips = self.at(Bone::Hips);
            let at = self.view.at_depth(self.pointer.at, hips.z);
            let width = self.bounds.max.x - self.bounds.min.x;
            let off = (at.x - hips.x).abs() > width || at.y > self.bounds.max.y + width / 2.0 || at.y < self.bounds.min.y - width / 2.0;
            self.grab.pulled_off(off, now);
        }
        match (self.grab.check(!self.settings.lock_position), self.grab.side) {
            (Some(Pulled::BreakFree), _) => {
                self.grab.release();
                self.behavior.break_free(now);
                host.grabbing(false);
            }
            (Some(Pulled::Lift), Some(side)) => {
                // From now on the window hangs from where the hand is.
                let at = self.view.to_window(self.at(hand_bone(side)));
                self.grab.lift(v2(at.x.clamp(0.0, self.view.width), at.y.clamp(0.0, self.view.height)));
                self.behavior.dragging = true;
            }
            _ => {}
        }
    }

    /// The head stroked, or not. Asleep, or still waking, stroking only wakes it, as
    /// it wakes; awake, it is petting.
    pub(super) fn set_stroked(&mut self, stroked: bool, host: &mut impl Host) {
        let dozing = matches!(self.motion_state, Some(PetState::Sleep | PetState::Wake));
        if stroked && dozing {
            self.touched(host);
        }
        self.behavior.petting = stroked && !dozing;
    }

    /// Tells that the user is there, touching the pet: asleep, it wakes.
    pub(super) fn touched(&mut self, host: &mut impl Host) {
        let now = self.clock.elapsed;
        if now - self.touch_told_at >= 1.0 {
            self.touch_told_at = now;
            host.touched();
        }
    }

    /// Turns the whole body towards the cursor while being petted: the farther to a
    /// side of the head the hand strokes, the more, and back after.
    pub(super) fn turn_to_petter(&mut self, state: PetState, delta: f64) {
        let mut want = 0.0;
        // Sitting up, the body keeps the sit's turn.
        if state == PetState::Petting && !self.sits_up_through(state) {
            let head = self.at(Bone::Head);
            let hand = self.view.at_depth(self.pointer.at, head.z);
            let half_width = (self.bounds.max.x - self.bounds.min.x) / 2.0;
            want = ((hand.x - head.x) / half_width).clamp(-1.0, 1.0) * PET_TURN;
        }
        self.pet_yaw += (want - self.pet_yaw) * eased(delta, PET_TURN_LAG);
    }

    fn end_spin(&mut self, host: &mut impl Host) {
        if self.spin.take().is_none() {
            return;
        }
        host.grabbing(false);
        // The shortest way back round.
        self.spin_yaw = self.spin_yaw.sin().atan2(self.spin_yaw.cos());
        self.spin_released_at = Some(self.clock.elapsed);
        self.click_ends(host);
    }

    pub(super) fn stop_walking_back(&mut self) {
        if !std::mem::take(&mut self.walking_back) {
            return;
        }
        if std::mem::take(&mut self.walking_back_acts) {
            self.behavior.set_acting(false, false);
        }
    }

    /// After a while turned, walks round on the spot back to facing front.
    pub(super) fn update_spin(&mut self, delta: f64) {
        let Some(released_at) = self.spin_released_at.filter(|_| self.spin.is_none()) else { return };
        if !self.walking_back && self.clock.elapsed - released_at >= SPIN_HOLD {
            self.walking_back = true;
            self.walking_back_acts = self.current_action != Some(IdleAction::SitUp);
            if self.walking_back_acts {
                self.action = super::Reaction { motion: Some(self.motions.walk.clone()), looping: true, ..Default::default() };
                self.behavior.set_acting(true, false);
            }
        }
        if !self.walking_back {
            return;
        }
        let step = SPIN_BACK_SPEED * delta;
        self.spin_yaw = if self.spin_yaw.abs() <= step { 0.0 } else { self.spin_yaw - sign(self.spin_yaw) * step };
        if self.spin_yaw == 0.0 {
            self.spin_released_at = None;
            self.stop_walking_back();
        }
    }

    /// The button may be told up first off the window, once it has been told down: the
    /// first word of it may predate the press.
    pub(super) fn check_spin(&mut self, host: &mut impl Host) {
        let Some(spin) = &mut self.spin else { return };
        spin.seen_down |= self.pointer.pressed == Some(true);
        if spin.seen_down && self.pointer.pressed == Some(false) {
            self.end_spin(host);
        }
    }
}
