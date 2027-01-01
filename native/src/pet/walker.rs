//! A short walk along the screen: the pet turns towards where it is going, walks
//! there, the window carrying it, and turns back to face the user. Pure
//! bookkeeping: the caller moves the window and turns the body.

use crate::core::math::DEG;

/// Walking speed, in metres a second: matches the walk motion's stride.
pub const WALK_SPEED: f64 = 0.55;
/// Running speed, cartoon fast.
pub const RUN_SPEED: f64 = 1.5;
/// How far the body turns towards where it walks: three-quarters, which reads
/// better than a flat profile.
pub const WALK_TURN: f64 = 70.0 * DEG;
/// Turning speed, in radians a second.
const TURN_SPEED: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Turning,
    Walking,
    Returning,
    Done,
}

pub struct Walker {
    pub phase: Phase,
    /// The body's turn about the vertical, in radians: positive faces right.
    pub yaw: f64,
    /// Which way it is going on the screen: 1 right, -1 left.
    pub heading: f64,
    remaining: f64,
    speed: f64,
}

impl Default for Walker {
    fn default() -> Walker {
        Walker { phase: Phase::Done, yaw: 0.0, heading: 1.0, remaining: 0.0, speed: WALK_SPEED }
    }
}

impl Walker {
    pub fn active(&self) -> bool {
        self.phase != Phase::Done
    }

    /// Walks `distance` pixels to the right (positive) or left (negative), at
    /// `speed` metres a second.
    pub fn start(&mut self, distance: f64, speed: f64) {
        self.speed = speed;
        self.heading = if distance < 0.0 { -1.0 } else { 1.0 };
        self.remaining = distance.abs();
        self.phase = Phase::Turning;
    }

    /// Stops where it is and turns back to the front.
    pub fn stop(&mut self) {
        if self.active() {
            self.phase = Phase::Returning;
        }
    }

    /// Advances by `delta` seconds; `per_metre` converts the walking speed to
    /// pixels. Returns how many pixels the window should move now.
    pub fn update(&mut self, delta: f64, per_metre: f64) -> f64 {
        match self.phase {
            Phase::Turning => {
                self.turn_towards(self.heading * WALK_TURN, delta);
                if (self.yaw - self.heading * WALK_TURN).abs() < 0.05 {
                    self.phase = Phase::Walking;
                }
                0.0
            }
            Phase::Walking => {
                let step = self.remaining.min(self.speed * per_metre * delta);
                self.remaining -= step;
                if self.remaining <= 0.0 {
                    self.phase = Phase::Returning;
                }
                step * self.heading
            }
            Phase::Returning => {
                self.turn_towards(0.0, delta);
                if self.yaw.abs() < 0.01 {
                    self.yaw = 0.0;
                    self.phase = Phase::Done;
                }
                0.0
            }
            Phase::Done => 0.0,
        }
    }

    fn turn_towards(&mut self, target: f64, delta: f64) {
        let step = TURN_SPEED * delta;
        self.yaw += (target - self.yaw).min(step).max(-step);
    }
}

/// Where to walk: towards the side with more room, a random distance (`roll`,
/// from 0 to 1) that fits, `scale` times as far for a longer outing. `range` is
/// how far the window's left edge may go; `at` is where it is. Returns pixels
/// (negative: left), or none when there is no room.
pub fn choose_walk(at: f64, range: [f64; 2], roll: impl FnOnce() -> f64, scale: f64) -> Option<f64> {
    let (left, right) = (at - range[0], range[1] - at);
    let room = left.max(right);
    if room < 80.0 {
        return None;
    }
    let distance = room.min((150.0 + roll() * 250.0) * scale);
    Some(if right >= left { distance } else { -distance })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_walks_all_the_way_and_turns_back() {
        let mut walker = Walker::default();
        walker.start(-100.0, WALK_SPEED);
        assert_eq!(walker.update(1.0 / 30.0, 300.0), 0.0);
        let (mut moved, mut furthest) = (0.0, 0.0f64);
        for _ in 0..600 {
            moved += walker.update(1.0 / 30.0, 300.0);
            furthest = furthest.min(walker.yaw);
        }
        assert!((moved + 100.0).abs() < 1e-9);
        assert!((furthest + WALK_TURN).abs() < 0.05);
        assert!(!walker.active() && walker.yaw == 0.0);
    }

    #[test]
    fn stopped_it_goes_no_further() {
        let mut walker = Walker::default();
        walker.start(1000.0, WALK_SPEED);
        while walker.phase != Phase::Walking {
            walker.update(0.1, 300.0);
        }
        walker.stop();
        assert_eq!((0..100).map(|_| walker.update(0.1, 300.0)).sum::<f64>(), 0.0);
        assert!(!walker.active());
    }

    #[test]
    fn it_walks_to_the_side_with_more_room_within_it() {
        assert_eq!(choose_walk(100.0, [0.0, 1000.0], || 0.0, 1.0), Some(150.0));
        assert_eq!(choose_walk(900.0, [0.0, 1000.0], || 1.0, 1.0), Some(-400.0));
        assert_eq!(choose_walk(900.0, [0.0, 1000.0], || 1.0, 9.0), Some(-900.0));
        assert_eq!(choose_walk(50.0, [0.0, 100.0], || 0.5, 1.0), None);
    }
}
