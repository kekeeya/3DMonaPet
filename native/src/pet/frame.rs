//! A frame of the pet: everything moved on, posed, and drawn.

use super::actions::{SIT_SETTLE, SIT_UP_HOLD, cat_stands, scratch_hold, sit_up_hold, stands_about};
use super::grab::{Head, Mode, upper_arm};
use super::press::CLICK_WITHIN;
use super::walker::Phase;
use super::{Host, IdleAction, Pet, Pointer};
use crate::core::behavior::{PetState, TapZone};
use crate::core::math::{DEG, Quat, V2, V3, eased, smoothstep, v2, v3};
use crate::core::model::Bone;
use crate::core::motion::Side;
use crate::core::player::HandBack;
use crate::core::random::within;
use crate::core::tail::{AsInGame, Doing, TailMood};
use std::f64::consts::PI;

/// Frames per second while something happens, while nothing does, and while asleep:
/// breathing and blinking look fine at the lower rates.
pub const ACTIVE_FPS: f64 = 30.0;
/// Moving across the screen, or holding a hand: smooth as the cursor itself.
pub const SMOOTH_FPS: f64 = 60.0;
const IDLE_FPS: f64 = 15.0;
const SLEEP_FPS: f64 = 8.0;
/// Milliseconds the active rate lasts after the last cursor movement.
const ACTIVE_FOR: f64 = 2000.0;
/// Seconds between blinks, at least and at most: about seven, as in the cat's game.
pub const BLINK_EVERY: [f64; 2] = [6.5, 7.5];
/// How high a startled cat jumps, in metres, and for how long, in seconds.
const STARTLE_HOP: f64 = 0.04;
const STARTLE_HOP_FOR: f64 = 0.35;
/// Picked up, a cat falls seen from aside, turned so far.
const FALLING_SIDE: f64 = -8.6 * DEG;
/// Sitting, how far the pet turns to show its left side, the side a little toward the
/// screen; and how far it moves left to stay in the middle, sat and turned, in metres.
const SIT_SIDE: f64 = -35.4 * DEG;
const SIT_SHIFT: f64 = 0.138;
/// Sitting up, likewise (here a little right).
const SIT_UP_SIDE: f64 = -36.8 * DEG;
const SIT_UP_SHIFT: f64 = -0.015;
/// Sitting up, how far the hips are tipped back: the tail stands up behind as on the
/// body upright, a little more, to clear the floor.
const SIT_UP_TAIL_LEAN: f64 = (40.0 + 20.0) * DEG;
/// Sat up, how much wider the tail sways than standing about.
const SIT_UP_TAIL_SWAY: f64 = 1.6;
/// Sitting up, petted or held, how fast the arms and back are handed over.
const HAND_BACK_FADE: f64 = 0.3;
/// Held by the hand, how many times as often as standing about a cat's ears twitch.
const HELD_TWITCH_PACE: f64 = 2.0;
/// How much more eagerly the eyes go to the cursor while a hand is held.
const HELD_EYES: f64 = 3.0;
/// Asking what shows at a place waits for the graphics to be done: with the cursor
/// still, only so often, in seconds. Moved this far, in pixels, it is asked at once.
const HIT_EVERY: f64 = 0.12;
const HIT_MOVED: f64 = 1.5;
/// Sitting on a window, how often it says how far down its window the top of its head
/// is, in seconds.
const HEAD_TELL_EVERY: f64 = 0.25;

const LEFT_ARM: [Bone; 4] = [Bone::LeftShoulder, Bone::LeftUpperArm, Bone::LeftLowerArm, Bone::LeftHand];
const RIGHT_ARM: [Bone; 4] = [Bone::RightShoulder, Bone::RightUpperArm, Bone::RightLowerArm, Bone::RightHand];

/// A jump, `t` seconds into it.
fn hop(t: f64) -> f64 {
    if (0.0..STARTLE_HOP_FOR).contains(&t) { ((t / STARTLE_HOP_FOR) * PI).sin() * STARTLE_HOP } else { 0.0 }
}

impl Pet {
    /// How many frames a second it wants to be drawn, in a state.
    fn frame_rate(&self, state: PetState) -> f64 {
        // Asleep, the user is away: a slow motion is smooth enough at the idle rate, a
        // still pose at the sleep rate.
        let moves = self.player.current().is_some();
        if state == PetState::Sleep && self.press.is_none() {
            return if moves { IDLE_FPS } else { SLEEP_FPS };
        }
        // Carried or falling, the window moves every frame: as smooth as it. Spinning fast
        // in a dance, too: slower it strobes round. Dashing along, sliding back onto the
        // screen, walking or dancing across it as well: the window and the picture in it are
        // only ever in step on the screen's own frames.
        if self.grab.weight > 0.0
            || self.spin.is_some()
            || state == PetState::Drag
            || self.coming_back.is_some()
            || (self.walker.phase == Phase::Walking && self.current_action == Some(IdleAction::Run))
            || self.walker.active()
            || self.dance_carry.is_some()
            || self.spins_fast()
        {
            return SMOOTH_FPS;
        }
        let moving = matches!(state, PetState::Tap | PetState::Petting | PetState::Wake | PetState::Held | PetState::BreakFree | PetState::Action);
        let busy = self.press.is_some()
            || moving
            || self.sway != V2::default()
            || self.effects.busy()
            // A springy ear twitch is lost at the idle rate.
            || self.parts.twitch > 0.0
            // Standing about in a pose: a slow loop, smooth enough at the idle rate.
            || (moves && !stands_about(state))
            || self.clock.ms - self.last_activity < ACTIVE_FOR;
        if busy { ACTIVE_FPS } else { IDLE_FPS }
    }

    /// The head as an ellipse facing the viewer, in the world: from the head bone up to
    /// the top of the model.
    fn head_disc(&self) -> Head {
        let tall = self.head_top - 0.04;
        // A chibi's head is the widest part of it: as wide as the model.
        let wide = (self.bounds.max.x - self.bounds.min.x) / 2.0;
        Head { center: self.at(Bone::Head) + v3(0.0, tall / 2.0, 0.0), radius: v2(wide.max(tall / 2.0), tall / 2.0) * 1.1 }
    }

    /// Whether the cursor is over the model, as just drawn.
    fn check_hit(&mut self, host: &mut impl Host) {
        let Pointer { at, inside, .. } = self.pointer;
        let now = self.clock.elapsed;
        let hit = if !inside {
            self.hit_asked.1 = f64::NEG_INFINITY;
            false
        } else if now - self.hit_asked.1 < HIT_EVERY && at.distance(self.hit_asked.0) < HIT_MOVED {
            self.hit
        } else {
            self.hit_asked = (at, now);
            host.shows_at(at)
        };
        if hit != self.hit {
            self.hit = hit;
            host.hit(hit);
        }
    }

    /// Moves the pet on to `ms` milliseconds, and draws it. Returns how many frames a
    /// second it wants to be drawn from here.
    pub fn frame(&mut self, ms: f64, host: &mut impl Host) -> f64 {
        self.advance(ms, host);
        let delta = self.clock.step().min(0.1);
        let now = self.clock.elapsed;
        self.check_press(host);
        self.check_grab(now, host);
        let stroked = self.stroke.tick(now);
        self.set_stroked(stroked, host);
        let (state, elapsed) = self.behavior.update(now);
        let rate = self.frame_rate(state);
        self.act(state, elapsed, now, delta, host);
        self.pose(state, elapsed, now, delta, host);
        self.model.seen();
        host.draw(self.looks());
        self.check_hit(host);
        let anchor = self.anchor();
        if let Some(puff) = self.effects.update(delta, &anchor) {
            self.leave(puff, host);
        }
        host.show(&self.effects, &anchor);
        self.finish(host);
        rate
    }

    /// What it does this frame, and where its window goes.
    fn act(&mut self, state: PetState, elapsed: f64, now: f64, delta: f64, host: &mut impl Host) {
        let carried = state == PetState::Drag;
        // Picked up from where it sat, it sits there no more.
        if carried {
            self.seated = false;
            if self.perch.is_some() {
                self.end_action(host);
            }
        }
        // Its buttons do not hang about where it was carried off from, or turned.
        let held = state == PetState::Held && elapsed * 1000.0 > CLICK_WITHIN;
        if self.buttons_up && (carried || held || (self.spin.is_some() && self.click.is_none())) {
            self.buttons_up = false;
            host.hide_buttons();
        }
        if carried {
            self.coming_back = None;
        }
        self.update_coming_back(delta, host);
        self.carry_dance(state, host);
        // The look target goes where the cursor is: on the screen, in front of the pet.
        self.looking = self.look_point(state);
        self.motion.target = self.view.on_screen(self.looking);
        // Petted (with no click), the user is there: asleep, it wakes.
        if state == PetState::Petting {
            self.touched(host);
        }
        self.update_actions(state, now, delta, host);
        self.update_music(state, now, delta, host);
        self.tell_sitting(host);
        if self.motion_state != Some(state) {
            self.start_motion_for(state, host);
        }
        self.update_sway(delta);
        self.update_lift(state, delta, host);
        self.turn_to_petter(state, delta);
        self.follow_gaze(state, delta);
        self.update_spin(delta);
        self.check_spin(host);
    }

    fn pose(&mut self, state: PetState, elapsed: f64, now: f64, delta: f64, host: &mut impl Host) {
        let root = self.model.root;
        let falls = state == PetState::Drag;
        self.falling_yaw += (if falls { FALLING_SIDE } else { 0.0 } - self.falling_yaw) * eased(delta, 0.3);
        // Turned towards where it walks, and all the other turns on top.
        let yaw = self.walker.yaw + self.pet_yaw + self.spin_yaw + self.gaze_yaw + self.sit_yaw;
        *self.model.scene.turn_mut(root) = Quat::about(V3::Y, yaw + self.falling_yaw);
        // Hanging from the cursor, in whatever motion: no sway of its own.
        let hanging = self.player.weight_of(&self.motions.falling);
        self.motion.body_yaw = yaw;
        self.motion.swing = self.sway;
        self.motion.held_arm = self.grab.arm_side();
        self.grab.head = Some(self.head_disc());
        // The harder the hand is pulled, the more the pet strains away.
        self.motion.strain = if self.grab.arm_side().is_some() { self.grab.weight * smoothstep(self.grab.share, 0.5, 1.0) } else { 0.0 };
        // Scratching is done standing about (or watching the user type): the rest of the
        // pet stands as it did, the scratch only on top. A cat startled or breaking free
        // stands about too.
        let stands_as = if state == PetState::Action && self.current_action == Some(IdleAction::Scratch) {
            self.scratch_from
        } else if cat_stands(state) {
            PetState::Idle
        } else {
            state
        };
        let own_hop = self.motion.pose(&mut self.model, delta, stands_as, elapsed, self.behavior.tap_zone);
        // Startled, a cat jumps, standing as it stands about: tapped on the head, or waking,
        // once it has got up. Woken where it sits, it is not startled: it sits up again.
        let startle_at = match state {
            PetState::Tap if self.behavior.tap_zone == TapZone::Head => Some(0.0),
            PetState::Wake if !self.dozes_sat_up(state) => Some(SIT_SETTLE),
            _ => None,
        };
        let startled = startle_at.map_or(-1.0, |at| elapsed - at);
        // Sitting up, it stays sat. Set down after a fall, it jumps once as it lands.
        let jump = if self.sits_up_through(state) { 0.0 } else { hop(startled) } + hop(now - self.landed_at);
        // Dangling, it hangs still from the cursor rather than trailing the window.
        let sway = self.sway * (1.0 - hanging);
        self.model.scene.nodes[root].position = v3(sway.x, own_hop + jump + self.lift + sway.y, 0.0);

        self.hand_back(state, delta);
        // Dancing to music, the hips go straight into each next round or dance: they hand
        // over facing alike, and a blend of spins would flip. So too out of a dance into the
        // proud pose, mid-spin as it may be.
        self.player.sharp_hips = self.musical.hands_over(self.player.influence());
        if self.player.update(&mut self.model, delta) {
            self.action_finished(host);
        }
        // The ears twitch and the tail jerks the moment it is startled.
        let startle = startle_at.map(|_| ((now - elapsed) * 1000.0 + 0.5).floor());
        if startled >= 0.0 && startle != self.last_startle {
            self.last_startle = startle;
            self.parts.startle();
        }

        // Sitting, it turns as it sits down, to show most of its left side.
        let sat = self.player.weight_of(&self.motions.sitting);
        // Sat to stay, it goes back before it would get up.
        let stays = self.perch.is_some() || self.seated || self.sits_up_through(state);
        if stays && self.player.is_current(&self.motions.sit_up) && self.player.time() > SIT_UP_HOLD.0 {
            self.player.rewind(SIT_UP_HOLD.1);
        }
        self.hold_pose();
        // Sitting up, it turns a little the same way, as in the game's still.
        let sat_up = sit_up_hold(self.player.time_of(&self.motions.sit_up)) * self.player.weight_of(&self.motions.sit_up);
        // Perched on a window, it faces the user; standing up off it, it stands where it
        // sat, still facing front.
        if self.perch.is_some() || sat_up < 0.001 {
            self.perch_front += (if self.perch.is_some() { 1.0 } else { 0.0 } - self.perch_front) * eased(delta, 0.3);
        }
        let aside = sat_up * (1.0 - self.perch_front);
        self.sit_yaw = SIT_SIDE * sat + SIT_UP_SIDE * aside;
        // Sat up on a window: how far down its window the top of its head is.
        if self.perch.is_some() && sat_up > 0.98 && now - self.head_told_at > HEAD_TELL_EVERY {
            self.head_told_at = now;
            let top = self.at(Bone::Head) + V3::Y * self.head_top_above;
            host.perch_head(self.view.to_window(top).y);
        }
        // Its back and tail then reach off to the right: moved back to the middle.
        self.model.scene.nodes[root].position.x -= SIT_SHIFT * sat + SIT_UP_SHIFT * aside;
        // Sitting up, with the cursor over its body (reaching for a paw, say), its body
        // stays still for it.
        let over_body = sat_up > 0.0 && self.pointer.inside && !self.is_on_head(self.pointer.at);
        self.torso_still += (if over_body { 1.0 } else { 0.0 } - self.torso_still) * eased(delta, 0.25);
        self.motion.torso_gaze = 1.0 - self.torso_still * sat_up;
        self.motion.follow_at_least = if self.sits_up_through(state) { 1.0 } else { 0.0 };

        // A motion posing the head itself takes the gaze over as it fades in; fading into
        // another such (a dance's next round), they hold it between them, never letting it go
        // to the cursor for a moment. A scratch holds it by how far into it the cat is: the
        // ears and the gaze come back with the body, not after it.
        let scratches = self.player.is_current(&self.motions.scratch);
        let scratched = if scratches { scratch_hold(self.player.time()) * self.player.influence() } else { 0.0 };
        let owns_gaze = self.player.current().is_some_and(|clip| clip.owns_gaze);
        let gaze = match (owns_gaze, scratches) {
            (false, _) => 1.0,
            (_, true) => 1.0 - scratched,
            _ => 1.0 - self.player.weight_where(|clip| clip.owns_gaze),
        };
        self.motion.finish(&mut self.model, delta, gaze);

        // Last, so nothing turns the arm off the cursor afterwards.
        self.grab.update(delta);
        if let Some(side) = self.grab.arm_side() {
            // Lifted, the window trails the cursor: the hand stays where the window hangs from
            // rather than chasing a cursor that keeps slipping ahead.
            let at = if self.grab.mode == Some(Mode::Lifted) { self.grab.lift_offset } else { self.grab.cursor };
            let to = self.view.at_depth(at, self.at(upper_arm(side)).z);
            self.grab.apply(&mut self.model, to, delta);
        }

        let dozing = self.pose_parts(state, stands_as, now, delta, sat_up, scratched);
        match &self.root_carry {
            Some(carry) => carry.update(&mut self.model, delta),
            None => self.model.update(delta),
        }
        self.lift_bags(sat + sat_up);
        self.pose_eyes(state, now, delta, gaze, dozing);
    }

    /// Sitting up, petted or held: the arms and back handed to them. Petted, both arms;
    /// held, the held one, the other as it sits. The back's turn goes on top of the sit's.
    fn hand_back(&mut self, state: PetState, delta: f64) {
        let sits = self.sits_up_through(state);
        let given = match (state, self.grab.side) {
            (PetState::Petting, _) => [LEFT_ARM, RIGHT_ARM].concat(),
            (PetState::Held | PetState::BreakFree, Some(Side::Left)) => LEFT_ARM.to_vec(),
            (PetState::Held | PetState::BreakFree, Some(Side::Right)) => RIGHT_ARM.to_vec(),
            _ => Vec::new(),
        };
        let added = || vec![Bone::Spine, Bone::Chest, Bone::UpperChest];
        let back = self.player.hand_back.get_or_insert_with(|| HandBack { given: given.clone(), added: added(), share: 0.0 });
        if sits {
            back.given = given;
        }
        back.share += (if sits { 1.0 } else { 0.0 } - back.share) * eased(delta, HAND_BACK_FADE / 3.0);
    }

    /// The tail and ears. Returns whether it is sat dozing.
    fn pose_parts(&mut self, state: PetState, stands_as: PetState, now: f64, delta: f64, sat_up: f64, scratched: f64) -> bool {
        let acts = |pet: &Pet, action| state == PetState::Action && pet.current_action == Some(action);
        let falls = state == PetState::Drag;
        let petted = state == PetState::Petting;
        let pulled = matches!(state, PetState::Held | PetState::BreakFree);
        // A cat startled or waking holds its tail as standing about.
        let stands = stands_about(state) || matches!(state, PetState::Tap | PetState::Wake);
        // Dancing, its ears do as they do standing about.
        let dances = acts(self, IdleAction::Dance);
        let mood = if falls {
            Some(TailMood::Idle)
        } else if petted {
            Some(TailMood::Happy)
        } else if pulled {
            Some(TailMood::Agitated)
        } else if self.current_action == Some(IdleAction::Proud) {
            Some(TailMood::Proud)
        } else {
            (stands || dances).then_some(TailMood::Idle)
        };
        // Falling, the tail in its S as standing about, never swept along the floor.
        let up = falls || (stands && !self.tail_sweeping(now)) || acts(self, IdleAction::Scratch) || acts(self, IdleAction::Walk) || acts(self, IdleAction::SitUp);
        // Running, it streams out straight behind.
        let runs = acts(self, IdleAction::Run);
        // Away, it sits dozing: the ears as standing about too, but still; the tail along
        // the floor.
        let sits = state == PetState::Sleep && self.player.is_current(&self.motions.sitting);
        let sits_up = acts(self, IdleAction::SitUp) || self.sits_up_through(state);
        // Held by the hand, a cat's ears stand as standing about; petted, as petted sitting
        // up; walking or running too.
        let as_standing = stands_about(stands_as) || runs || acts(self, IdleAction::Walk) || sits_up || pulled || dances || falls || petted;
        self.parts.tail_lean = SIT_UP_TAIL_LEAN * sat_up;
        self.parts.sway_scale = 1.0 + (SIT_UP_TAIL_SWAY - 1.0) * sat_up;
        // Sat up, the left ear is the right's mirror image, as in the game's still. Held by
        // the hand, or breaking free, so too, both twitching more often. Petted, so too.
        self.parts.mirror_ears = sits_up || pulled || petted;
        self.parts.twitch_pace = if pulled { HELD_TWITCH_PACE } else { 1.0 };
        let game = match (as_standing, sits) {
            (true, _) => AsInGame::Yes,
            (_, true) => AsInGame::Still,
            _ => AsInGame::No,
        };
        self.parts.update(&mut self.model, delta, Doing { tail: mood, flick: petted, curl: up, game, scratch: scratched, stream: runs, floor: sits });
        sits && self.player.influence() >= 1.0
    }

    fn pose_eyes(&mut self, state: PetState, now: f64, delta: f64, gaze: f64, dozing: bool) {
        if let Some(irises) = &mut self.irises {
            // Where the cursor is beside the pet, at the head's depth.
            let to = self.view.at_depth(self.looking, self.model.at(Bone::Head).z);
            // Dozing, the eyes are shut: blank whites with a line across.
            let hidden = state == PetState::BreakFree || self.eyelids.as_ref().is_some_and(|eyelids| eyelids.dozing);
            irises.update(&mut self.model, delta, to, gaze, hidden, if state == PetState::Held { HELD_EYES } else { 1.0 });
        }
        if let Some(eyelids) = &mut self.eyelids {
            // Awake, a slow blink every seven seconds or so; not while the eyes go blank.
            eyelids.doze(dozing);
            if now >= self.next_blink && !matches!(state, PetState::Sleep | PetState::BreakFree) && !eyelids.dozing {
                eyelids.blink();
                self.next_blink = now + within(BLINK_EVERY);
            }
            eyelids.update(&self.model, delta);
        }
    }
}
