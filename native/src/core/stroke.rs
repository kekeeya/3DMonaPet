//! Turns cursor positions into "a hand is stroking the pet's head".
//!
//! Hover-based on purpose: pressing and rubbing is the same input as dragging
//! the pet, so stroking is done without a button held, and the two never
//! compete for the same motion. Side to side and up and down both count, and a
//! hand may swing past the edge of the head for a moment.

use super::math::sign;

/// Travel along one axis, in pixels, that counts as one pass of a hand.
const PASS_TRAVEL: f64 = 8.0;
/// A single step longer than this is the cursor being warped, not a hand.
const MAX_STEP: f64 = 150.0;
/// Direction changes needed within `WINDOW` seconds to start stroking.
const REVERSALS_TO_START: usize = 2;
const WINDOW: f64 = 0.9;
/// The sweep that carries the cursor onto the head is travel, not a stroke.
const ENTRY_GRACE: f64 = 0.2;
/// A rubbing hand goes back and forth without getting anywhere: its net travel
/// stays under this share of the distance covered.
const MAX_NET_SHARE: f64 = 0.5;
/// Stroking continues as long as a pass lands this often.
const LAPSE: f64 = 1.0;
/// Seconds the cursor may stray off the head without breaking a stroke.
const OFF_HEAD_GRACE: f64 = 0.6;

struct Pass {
    way: f64,
    length: f64,
    at: f64,
}

/// Passes back and forth along one axis.
struct Axis {
    travel: f64,
    passes: Vec<Pass>,
    last_pass_at: f64,
}

impl Default for Axis {
    fn default() -> Axis {
        Axis { travel: 0.0, passes: Vec::new(), last_pass_at: f64::NEG_INFINITY }
    }
}

impl Axis {
    /// `count_new`: whether a change of direction may start a new pass yet.
    fn step(&mut self, step: f64, now: f64, count_new: bool) {
        if step == 0.0 {
            return;
        }
        let way = sign(step);
        // Travel builds up while the direction holds; a reversal starts afresh.
        if self.travel != 0.0 && sign(self.travel) != way {
            self.travel = 0.0;
        }
        self.travel += step;
        if self.travel.abs() < PASS_TRAVEL {
            return;
        }
        match self.passes.last_mut() {
            Some(last) if last.way == way => {
                last.length += self.travel.abs();
                last.at = now;
            }
            _ if count_new => {
                self.passes.push(Pass { way, length: self.travel.abs(), at: now });
                self.last_pass_at = now;
            }
            _ => {}
        }
        self.travel = 0.0;
    }

    /// Enough reversals lately, without the hand getting anywhere.
    fn is_rubbing(&mut self, now: f64) -> bool {
        self.passes.retain(|pass| now - pass.at <= WINDOW);
        if self.passes.len() < REVERSALS_TO_START + 1 {
            return false;
        }
        let covered: f64 = self.passes.iter().map(|pass| pass.length).sum();
        let net = self.passes.iter().map(|pass| pass.way * pass.length).sum::<f64>().abs();
        net <= covered * MAX_NET_SHARE
    }
}

#[derive(Default)]
pub struct Stroke {
    stroking: bool,
    last: Option<(f64, f64)>,
    axes: [Axis; 2],
    on_head_since: Option<f64>,
    off_head_since: Option<f64>,
}

impl Stroke {
    /// Feeds one cursor position. `on_head`: the cursor is over the pet's head;
    /// `button_held`: a mouse button is down (a drag, never a stroke).
    pub fn feed(&mut self, x: f64, y: f64, on_head: bool, button_held: bool, now: f64) -> bool {
        if button_held {
            *self = Stroke::default();
            return false;
        }
        if on_head {
            self.off_head_since = None;
            self.on_head_since.get_or_insert(now);
        } else {
            let since = *self.off_head_since.get_or_insert(now);
            if self.on_head_since.is_none() || now - since > OFF_HEAD_GRACE {
                *self = Stroke::default();
                return false;
            }
        }
        if let Some((last_x, last_y)) = self.last {
            let (dx, dy) = (x - last_x, y - last_y);
            if dx.hypot(dy) > MAX_STEP {
                *self = Stroke::default();
                if on_head {
                    self.on_head_since = Some(now);
                }
            } else {
                let count_new = now - self.on_head_since.unwrap_or(now) >= ENTRY_GRACE;
                self.axes[0].step(dx, now, count_new);
                self.axes[1].step(dy, now, count_new);
            }
        }
        self.last = Some((x, y));
        self.tick(now)
    }

    /// Called on every frame, so stroking ends when the hand stops.
    pub fn tick(&mut self, now: f64) -> bool {
        let rubbing = [0, 1].map(|axis: usize| self.axes[axis].is_rubbing(now));
        if self.stroking {
            let last_pass_at = self.axes[0].last_pass_at.max(self.axes[1].last_pass_at);
            self.stroking = now - last_pass_at <= LAPSE;
        } else {
            self.stroking = rubbing.contains(&true);
        }
        self.stroking
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rubs to and fro along x (or y) from `from`, for `seconds`; whether it was
    /// ever taken for stroking.
    fn rub(s: &mut Stroke, up_down: bool, from: f64, seconds: f64, on_head: bool, held: bool) -> bool {
        let mut stroked = false;
        for i in 0..(seconds * 60.0) as u32 {
            let t = f64::from(i) / 60.0;
            let off = 25.0 * (t * 12.0).sin();
            let (x, y) = if up_down { (100.0, 100.0 + off) } else { (100.0 + off, 100.0) };
            stroked |= s.feed(x, y, on_head, held, from + t);
        }
        stroked
    }

    #[test]
    fn rubbing_the_head_is_stroking_either_way() {
        assert!(rub(&mut Stroke::default(), false, 0.0, 1.5, true, false));
        assert!(rub(&mut Stroke::default(), true, 0.0, 1.5, true, false));
    }

    #[test]
    fn off_the_head_or_with_the_button_down_it_is_not() {
        assert!(!rub(&mut Stroke::default(), false, 0.0, 1.5, false, false));
        assert!(!rub(&mut Stroke::default(), false, 0.0, 1.5, true, true));
    }

    #[test]
    fn crossing_the_head_is_not() {
        let mut s = Stroke::default();
        assert!(!(0..120).any(|i| s.feed(f64::from(i) * 3.0, 100.0, true, false, f64::from(i) / 60.0)));
    }

    #[test]
    fn it_ends_when_the_hand_stops() {
        let mut s = Stroke::default();
        assert!(rub(&mut s, false, 0.0, 1.5, true, false));
        assert!(!s.tick(1.5 + LAPSE + 0.1));
    }

    #[test]
    fn a_warped_cursor_starts_afresh() {
        let mut s = Stroke::default();
        assert!(rub(&mut s, false, 0.0, 1.5, true, false));
        assert!(!s.feed(900.0, 100.0, true, false, 1.52));
    }
}
