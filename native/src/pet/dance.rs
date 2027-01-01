//! A dance: its motion, how it turns and where it goes, worked out once as it is
//! loaded.

use crate::core::clip::{Clip, quat};
use crate::core::math::{DEG, V3, modulo};
use crate::core::model::Bone;
use std::f64::consts::PI;
use std::rc::Rc;

/// Seconds one dance, or round of it, cross-fades into the next over: its end
/// and start never quite meet.
pub const MUSIC_FADE: f64 = 0.6;
/// Within this much of its first facing, in radians, and over this last share of
/// it, a dance may hand over.
const OUT_TURN: f64 = 15.0 * DEG;
const OUT_WITHIN: f64 = 0.35;
/// Within this much of its first facing, in radians, a start counts as calm.
const IN_TURN: f64 = 30.0 * DEG;
/// Spinning this fast, in degrees a second, it is drawn at the full rate, not
/// strobing round. Measured over so many seconds, not frame to frame: the hips'
/// small shakes are no spin.
const SPIN_FAST: f64 = 300.0;
const SPIN_OVER: f64 = 0.2;

pub struct Dance {
    pub clip: Rc<Clip>,
    /// Its steps sideways, in metres from where it starts, by time: they carry the
    /// window, not the cat in it.
    steps: Vec<(f64, f64)>,
    /// Where it faces about as it started, near its end: its rounds hand over
    /// there, not turned some other way (a spin may end facing aside).
    pub hand_over: f64,
    /// Where it starts calm, facing as at its start a while: fading in mid-spin,
    /// the blend of two far-apart facings would flip.
    pub start: f64,
    /// Which way it faces, and how fast it turns (degrees a second), by time.
    turns: Vec<Facing>,
}

#[derive(Clone, Copy)]
struct Facing {
    at: f64,
    yaw: f64,
    speed: f64,
}

/// How far round it is from one way to another, the shorter way.
fn between(a: f64, b: f64) -> f64 {
    along(a, b).abs()
}

fn along(a: f64, b: f64) -> f64 {
    modulo(b - a + PI, 2.0 * PI) - PI
}

impl Dance {
    /// Takes the steps sideways out of `clip`'s hips, and measures its turns.
    pub fn new(mut clip: Clip) -> Dance {
        let mut steps = Vec::new();
        if let Some(hips) = &mut clip.hips {
            let first = hips.places[0][0];
            steps = hips.times.iter().zip(&hips.places).map(|(&t, place)| (t.into(), f64::from(place[0]) - f64::from(first))).collect();
            hips.places.iter_mut().for_each(|place| place[0] = first);
        }
        Dance::of(clip, steps, None)
    }

    fn of(mut clip: Clip, steps: Vec<(f64, f64)>, hand_over: Option<f64>) -> Dance {
        clip.owns_gaze = true;
        let duration = clip.duration;
        let facings: Vec<(f64, f64)> = clip.turns_of(Bone::Hips).map_or(Vec::new(), |hips| {
            let yaw = |&q| {
                let forward = V3::Z.turned(quat(q));
                forward.x.atan2(forward.z)
            };
            hips.times.iter().map(|&t| t.into()).zip(hips.turns.iter().map(yaw)).collect()
        });
        let turns = (0..facings.len())
            .map(|i| {
                let (at, yaw) = facings[i];
                let mut from = i;
                while from > 0 && at - facings[from].0 < SPIN_OVER {
                    from -= 1;
                }
                let span = at - facings[from].0;
                // Turned through, frame by frame, then net over the span.
                let turned: f64 = facings[from..=i].windows(2).map(|two| along(two[0].1, two[1].1)).sum();
                Facing { at, yaw, speed: if span > 0.0 { turned.abs() / DEG / span } else { 0.0 } }
            })
            .collect();
        let first = facings.first().map_or(0.0, |f| f.1);
        // The first moment from which it faces as it began for a whole fade.
        let calm = |from: f64| facings.iter().filter(|(t, _)| (from..=from + MUSIC_FADE).contains(t)).all(|f| between(first, f.1) <= IN_TURN);
        let start = facings.iter().map(|f| f.0).take_while(|&t| t < duration * 0.4).find(|&t| calm(t)).unwrap_or(0.0);
        let hand_over = hand_over.unwrap_or_else(|| {
            let late = facings.iter().rev().take_while(|f| f.0 >= duration * (1.0 - OUT_WITHIN));
            late.into_iter().find(|f| between(first, f.1) <= OUT_TURN).map_or(duration, |f| f.0)
        });
        Dance { clip: Rc::new(clip), steps, hand_over, start, turns }
    }

    /// It the other way round, left for right.
    pub fn mirrored(&self) -> Dance {
        Dance::of(self.clip.mirrored(), self.steps.iter().map(|&(t, x)| (t, -x)).collect(), Some(self.hand_over))
    }

    fn facing(&self, t: f64) -> Option<&Facing> {
        self.turns.iter().find(|f| f.at >= t).or(self.turns.last())
    }

    /// How far, in radians, it faces from the way it began, `t` seconds in.
    pub fn turned_aside(&self, t: f64) -> f64 {
        self.facing(t).map_or(0.0, |facing| between(self.turns[0].yaw, facing.yaw))
    }

    pub fn spins_fast(&self, t: f64) -> bool {
        self.facing(t).is_some_and(|facing| facing.speed > SPIN_FAST)
    }

    /// How far sideways its steps have gone, `t` seconds in.
    pub fn stepped(&self, t: f64) -> Option<f64> {
        let last = self.steps.len().checked_sub(1)?;
        let k = self.steps.iter().position(|step| step.0 > t).unwrap_or(last).max(1).min(last);
        let ((t0, x0), (t1, x1)) = (self.steps[k.max(1) - 1], self.steps[k]);
        let span = if t1 == t0 { 1.0 } else { t1 - t0 };
        Some(x0 + (x1 - x0) * ((t - t0) / span).clamp(0.0, 1.0))
    }

    /// How far its steps take it sideways, all told, to the right.
    pub fn net_step(&self) -> f64 {
        self.steps.last().map_or(0.0, |step| step.1)
    }
}
