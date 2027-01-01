//! Plays motions on top of the pose already set on the bones.
//!
//! Each frame, the bones are posed first (breathing, idle sway…); then every
//! bone a motion moves is blended from that pose towards the motion by the
//! motion's weight, which eases in when it starts and out when it stops.
//! Starting another cross-fades: the motions are mixed with each other first,
//! so it goes straight from one to the next, never dipping back towards the
//! pose under them on the way.

use super::clip::Clip;
use super::math::{Quat, V3};
use super::model::{Bone, Model};
use std::rc::Rc;

/// Seconds a motion takes to fade in or out by default.
pub const DEFAULT_FADE: f64 = 0.3;

#[derive(Clone, Copy, Debug)]
pub struct Play {
    /// Repeat until stopped; otherwise play once and fade out.
    pub looping: bool,
    pub fade: f64,
    /// Seconds into the motion to start at.
    pub from: f64,
    /// Start it afresh, cross-faded, even if it is playing already.
    pub restart: bool,
    /// Told of as `update` returns, once it comes to its end, played once.
    pub tell: bool,
}

impl Default for Play {
    fn default() -> Play {
        Play { looping: true, fade: DEFAULT_FADE, from: 0.0, restart: false, tell: false }
    }
}

/// What the motions together make of one bone this frame: their turns mixed
/// by weight, and how much they weigh in all.
#[derive(Clone, Copy, Default)]
struct Blend {
    turn: Quat,
    weight: f64,
}

/// One motion being played, faded in, or faded out.
struct Layer {
    clip: Rc<Clip>,
    time: f64,
    looping: bool,
    weight: f64,
    target: f64,
    fade: f64,
    tell: bool,
    /// How fast it plays: 1 as made.
    speed: f64,
    /// For sharp hips: the turn from this motion's start to where they were
    /// when it started, eased away as it fades in.
    offset: Option<Quat>,
    /// Its end meets its beginning.
    goes_round: bool,
}

impl Layer {
    fn fade_out(&mut self, fade: f64) {
        // One that fades in slowly fades out as slowly.
        self.target = 0.0;
        self.fade = fade.max(self.fade);
    }
}

/// Bones handed back, part way, to the pose under the motions: those `given`
/// take that pose, those `added` its turn on top of the motions' (being a
/// small turn from rest). `share` says how far, from 0 to 1.
#[derive(Clone, Debug, Default)]
pub struct HandBack {
    pub given: Vec<Bone>,
    pub added: Vec<Bone>,
    pub share: f64,
}

#[derive(Default)]
pub struct Player {
    /// Oldest first; the last one is the motion playing now.
    layers: Vec<Layer>,
    turns: [Blend; Bone::COUNT],
    place: (V3, f64),
    pub hand_back: Option<HandBack>,
    /// The hips take the newest motion's turn outright, not a blend of the
    /// motions fading: a blend of two turns half a turn apart flips side to
    /// side (the hips of one dance spinning into another).
    pub sharp_hips: bool,
    /// Where they were last frame, for the next motion to start from.
    hips_were: Option<Quat>,
}

impl Player {
    fn newest(&self) -> Option<&Layer> {
        self.layers.last()
    }

    fn newest_of(&self, clip: &Rc<Clip>) -> Option<&Layer> {
        self.layers.iter().rev().find(|layer| Rc::ptr_eq(&layer.clip, clip))
    }

    fn newest_of_mut(&mut self, clip: &Rc<Clip>) -> Option<&mut Layer> {
        self.layers.iter_mut().rev().find(|layer| Rc::ptr_eq(&layer.clip, clip))
    }

    /// The motion playing or fading out, if any.
    pub fn current(&self) -> Option<&Rc<Clip>> {
        self.newest().map(|layer| &layer.clip)
    }

    pub fn is_current(&self, clip: &Rc<Clip>) -> bool {
        self.current().is_some_and(|current| Rc::ptr_eq(current, clip))
    }

    /// How far into the newest motion it is, in seconds.
    pub fn time(&self) -> f64 {
        self.newest().map_or(0.0, |layer| layer.time)
    }

    /// How much of the newest motion shows, from 0 to 1.
    pub fn influence(&self) -> f64 {
        self.newest().map_or(0.0, |layer| layer.weight)
    }

    /// Plays the newest playing of `clip` `speed` times as fast as made.
    pub fn set_speed(&mut self, clip: &Rc<Clip>, speed: f64) {
        if let Some(layer) = self.newest_of_mut(clip) {
            layer.speed = speed;
        }
    }

    /// Moves the newest playing of a looping `clip` `by` seconds along (back if
    /// less than 0), to keep it in step with something.
    pub fn shift(&mut self, clip: &Rc<Clip>, by: f64) {
        if let Some(layer) = self.newest_of_mut(clip).filter(|layer| layer.looping) {
            let duration = layer.clip.duration;
            let to = layer.time + by;
            layer.time = match duration > 0.0 {
                true if layer.goes_round => ((to % duration) + duration) % duration,
                // Not back from its beginning to its end, nor on past it.
                true => to.clamp(0.0, duration),
                false => 0.0,
            };
        }
    }

    /// Takes the newest motion back `by` seconds, to hold part of it.
    pub fn rewind(&mut self, by: f64) {
        if let Some(layer) = self.layers.last_mut() {
            layer.time = (layer.time - by).max(0.0);
        }
    }

    /// How much the motions `which` picks show between them, from 0 to 1.
    pub fn weight_where(&self, which: impl Fn(&Rc<Clip>) -> bool) -> f64 {
        self.layers.iter().filter(|layer| which(&layer.clip)).map(|layer| layer.weight).sum::<f64>().min(1.0)
    }

    /// How much of `clip` shows, fading in or out.
    pub fn weight_of(&self, clip: &Rc<Clip>) -> f64 {
        self.layers.iter().filter(|layer| Rc::ptr_eq(&layer.clip, clip)).map(|layer| layer.weight).sum()
    }

    /// How far into the newest playing of `clip` it is, in seconds.
    pub fn time_of(&self, clip: &Rc<Clip>) -> f64 {
        self.newest_of(clip).map_or(0.0, |layer| layer.time)
    }

    /// Starts a motion, cross-fading from whatever was playing.
    pub fn play(&mut self, clip: &Rc<Clip>, how: Play) {
        if self.newest().is_some_and(|n| Rc::ptr_eq(&n.clip, clip) && n.target == 1.0) && !how.restart {
            return;
        }
        self.stop(how.fade);
        // Sharp hips take the new motion outright, but from where they were: the
        // gap eased away as it fades in, so they neither jump nor flip.
        // Whether they are by now or not: they are about to be, into the first dance.
        let offset = match (self.hips_were, clip.turns_of(Bone::Hips)) {
            (Some(were), Some(turns)) => Some(were * turns.at(how.from.min(clip.duration)).invert()),
            _ => None,
        };
        self.layers.push(Layer {
            clip: clip.clone(),
            time: how.from,
            looping: how.looping,
            weight: 0.0,
            target: 1.0,
            fade: how.fade,
            tell: how.tell,
            speed: 1.0,
            offset,
            goes_round: clip.goes_round(),
        });
    }

    /// Fades every motion out, back to the pose under them.
    pub fn stop(&mut self, fade: f64) {
        for layer in &mut self.layers {
            layer.fade_out(fade);
        }
    }

    /// Blends the motions over the pose just set on the model. True if one that
    /// was to be told of has come to its end.
    pub fn update(&mut self, model: &mut Model, delta: f64) -> bool {
        let mut finished = false;
        for blend in &mut self.turns {
            blend.weight = 0.0;
        }
        self.place.1 = 0.0;
        for layer in &mut self.layers {
            let duration = layer.clip.duration;
            layer.time += delta * layer.speed;
            // One whose end and beginning do not meet stays at its end once it fades out:
            // going round, it would jump, still showing.
            if layer.looping && (layer.goes_round || layer.target > 0.0) {
                layer.time = if duration > 0.0 { layer.time % duration } else { 0.0 };
            } else if layer.time >= duration && layer.target > 0.0 {
                layer.time = duration;
                layer.fade_out(layer.fade);
                finished |= layer.tell;
            }
            let step = if layer.fade > 0.0 { delta / layer.fade } else { 1.0 };
            layer.weight = if layer.weight < layer.target { (layer.weight + step).min(layer.target) } else { (layer.weight - step).max(layer.target) };
            if layer.weight == 0.0 {
                continue;
            }
            let t = layer.time.min(duration);
            for turns in &layer.clip.turns {
                let blend = &mut self.turns[turns.bone as usize];
                blend.weight += layer.weight;
                let turn = turns.at(t);
                // Taken outright by the newest (the layers come oldest first).
                blend.turn = if self.sharp_hips && turns.bone == Bone::Hips {
                    match layer.offset {
                        Some(offset) => Quat::IDENTITY.slerp(offset, 1.0 - layer.weight) * turn,
                        None => turn,
                    }
                } else {
                    blend.turn.slerp(turn, layer.weight / blend.weight)
                };
            }
            if let Some(places) = &layer.clip.hips {
                self.place.1 += layer.weight;
                self.place.0 = self.place.0.lerp(places.at(t), layer.weight / self.place.1);
            }
        }
        // All the motions together, over the pose under them by as much as they
        // weigh in all: fully while one fades into the next.
        let back = self.hand_back.as_ref().filter(|back| back.share > 0.0);
        for bone in Bone::ALL {
            let blend = self.turns[bone as usize];
            if blend.weight <= 0.0 {
                continue;
            }
            let weight = blend.weight.min(1.0);
            let rig = model.rig(bone);
            let turn = model.scene.turn_mut(rig);
            *turn = match back {
                Some(back) if back.given.contains(&bone) => turn.slerp(blend.turn, weight * (1.0 - back.share)),
                // The motion's turn, then the pose's on top, by its share.
                Some(back) if back.added.contains(&bone) => turn.slerp(blend.turn * Quat::IDENTITY.slerp(*turn, back.share), weight),
                _ => turn.slerp(blend.turn, weight),
            };
        }
        let hips = model.rig(Bone::Hips);
        if self.place.1 > 0.0 {
            let node = &mut model.scene.nodes[hips];
            node.position = node.position.lerp(self.place.0, self.place.1.min(1.0));
        }
        self.hips_were = Some(model.scene.turn(hips));
        self.layers.retain(|layer| layer.weight > 0.0 || layer.target > 0.0);
        finished
    }
}

#[cfg(test)]
mod tests {
    use super::super::clip::Turns;
    use super::super::math::DEG;
    use super::*;

    /// A second long, the hips and an arm turning evenly from one way to another.
    fn clip(from: f64, to: f64) -> Rc<Clip> {
        let turn = |yaw: f64| {
            let q = Quat::about(V3::Y, yaw * DEG);
            [q.x as f32, q.y as f32, q.z as f32, q.w as f32]
        };
        let turns = |bone| Turns { bone, times: [0.0, 1.0].into(), turns: vec![turn(from), turn(to)] };
        Rc::new(Clip { name: String::new(), duration: 1.0, turns: vec![turns(Bone::Hips), turns(Bone::LeftUpperArm)], hips: None, owns_gaze: true })
    }

    /// The most either turns in a frame, in degrees, over so many.
    fn most_turned(player: &mut Player, model: &mut Model, frames: u32) -> f64 {
        let mut most = 0.0f64;
        let look = |model: &Model| [Bone::Hips, Bone::LeftUpperArm].map(|bone| model.scene.turn(model.rig(bone)));
        let mut were = look(model);
        for _ in 0..frames {
            model.reset_pose();
            player.update(model, 1.0 / 60.0);
            let now = look(model);
            most = were.iter().zip(now).fold(most, |most, (was, now)| most.max(was.angle_to(now) / DEG));
            were = now;
        }
        most
    }

    fn model() -> Model {
        Model::load(include_bytes!("../../../app/src-tauri/models/mona.vrm")).unwrap()
    }

    fn looping(fade: f64) -> Play {
        Play { looping: true, fade, restart: true, ..Play::default() }
    }

    #[test]
    fn a_dance_fading_out_does_not_go_round_to_its_beginning() {
        let (mut player, mut model) = (Player::default(), model());
        player.play(&clip(0.0, 60.0), looping(0.0));
        most_turned(&mut player, &mut model, 57);
        player.sharp_hips = true;
        player.play(&clip(60.0, 60.0), looping(0.6));
        assert!(most_turned(&mut player, &mut model, 60) < 3.0);
    }

    #[test]
    fn into_the_first_dance_the_hips_do_not_jump() {
        let (mut player, mut model) = (Player::default(), model());
        player.play(&clip(0.0, 0.0), looping(0.0));
        most_turned(&mut player, &mut model, 30);
        // Told to be sharp only once the dance has begun.
        player.play(&clip(80.0, 80.0), looping(0.6));
        player.sharp_hips = true;
        assert!(most_turned(&mut player, &mut model, 60) < 4.0);
    }

    #[test]
    fn shifted_back_from_its_beginning_a_dance_is_not_at_its_end() {
        let mut player = Player::default();
        let (dance, walk) = (clip(0.0, 60.0), clip(0.0, 0.0));
        player.play(&dance, looping(0.3));
        player.shift(&dance, -0.2);
        assert_eq!(player.time(), 0.0);
        player.play(&walk, looping(0.3));
        player.shift(&walk, -0.2);
        assert!((player.time() - 0.8).abs() < 1e-9);
    }
}
