//! Little drawn effects around the pet's head: hearts, an exclamation or
//! question mark, an anger mark; and, running, a cartoon whirl for legs with
//! puffs of dust left behind. Here is what there is and where; drawing it is the
//! window's.

use crate::core::math::V2;
use crate::core::random::random;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hearts,
    Exclaim,
    Question,
    Anger,
    Whirl,
    Dust,
}

/// Puffs of dust as in the game: none for the first quarter second of a run,
/// then one under the pet each time it has gone a whirl's width, some three
/// behind it at a time.
const DUST_DELAY: f64 = 0.25;
const DUST_APART: f64 = 1.0;
/// Hearts a second (Mona's face cannot smile: more of them make up for it), and
/// how long till the first.
const HEARTS_EVERY: f64 = 1.0 / (2.2 * 2.0);
const HEARTS_AFTER: f64 = 0.5;
/// How flat the whirl lies, seen from a little above; it swells this much taller
/// and back, every so many seconds, as in the game.
const WHIRL_FLAT: f64 = 0.497;
const WHIRL_SWELL: f64 = 0.09;
const WHIRL_SWELL_EVERY: f64 = 0.31;
/// How long a puff of dust lasts, in seconds.
pub const PUFF_LIFE: f64 = 1.1;
/// How many times a puff turns round as it goes.
const PUFF_TURNS: f64 = 1.0;

impl Kind {
    /// How long one lasts, in seconds.
    fn life(self) -> f64 {
        match self {
            Kind::Hearts | Kind::Question => 1.6,
            Kind::Exclaim => 0.9,
            Kind::Anger => 1.4,
            Kind::Whirl => 0.0,
            Kind::Dust => PUFF_LIFE,
        }
    }

    /// Marks over the head that say how the pet feels: never two at once.
    fn is_mark(self) -> bool {
        matches!(self, Kind::Exclaim | Kind::Question | Kind::Anger)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub kind: Kind,
    at: V2,
    velocity: V2,
    age: f64,
    size: f64,
    spin: f64,
}

/// How to draw a particle now: where, turned and stretched how, how big and how
/// opaque.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub at: V2,
    pub turn: f64,
    pub scale: f64,
    pub size: f64,
    pub opacity: f64,
}

impl Particle {
    pub fn shown(&self) -> Shown {
        let t = self.age / self.kind.life();
        // Pop in, then fade out over the last third.
        let pop = (self.age / 0.12).min(1.0);
        let size = self.size * (0.6 + 0.4 * pop);
        let mut shown = Shown { at: self.at, turn: self.spin * t, scale: 1.0, size, opacity: ((1.0 - t) * 3.0).min(1.0) };
        match self.kind {
            Kind::Question => {
                // Pops up, then tilts from side to side, puzzled.
                let pop = (self.age / 0.2).min(1.0);
                shown.turn += (self.age * 6.0).sin() * 0.25 * pop;
                shown.scale = 0.6 + 0.4 * pop;
            }
            // Jumps up once, then stays.
            Kind::Exclaim => shown.at.y -= ((self.age / 0.25).min(1.0) * PI).sin() * size * 0.25,
            // Pulsing.
            Kind::Anger => shown.scale = 1.0 + (self.age * 14.0).sin() * 0.08,
            _ => {}
        }
        shown
    }
}

/// Where effects come from, in window pixels: above the head, and the head's size
/// on screen, which sizes them.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub at: V2,
    pub scale: f64,
    /// Where the legs are: the middle of them, and how long they are on screen.
    pub legs: V2,
    pub leg_length: f64,
    /// Which way the pet is running on the screen: 1 right, -1 left.
    pub heading: f64,
}

impl Anchor {
    /// How wide the running whirl is either side of the legs.
    fn whirl_width(&self) -> f64 {
        self.leg_length * 2.4
    }

    /// The middle of the whirl: its top edge at the belt, its bottom well below
    /// the feet.
    fn whirl_at(&self) -> V2 {
        V2 { x: self.legs.x, y: self.legs.y + self.leg_length * 0.3 }
    }
}

/// A puff of dust left on the ground, where and how big: in window pixels, or on
/// the screen once handed on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Puff {
    pub at: V2,
    pub size: f64,
    pub spin: f64,
}

impl Puff {
    /// How it is drawn `age` seconds after it was left: out at once as tall as the
    /// whirl, then spinning away to nothing, slowly at first and faster as it goes,
    /// a turn in all, fading over the last third.
    pub fn shown(&self, age: f64) -> Shown {
        let t = age / PUFF_LIFE;
        let way = if self.spin < 0.0 { -1.0 } else { 1.0 };
        Shown { at: self.at, turn: self.spin + way * PUFF_TURNS * PI * 2.0 * t * t, scale: 1.0 - t, size: self.size, opacity: ((1.0 - t) * 3.0).min(1.0) }
    }
}

/// The whirl as drawn now: its middle, how wide it is either side, how flat, how
/// far round it has turned, and how opaque it is.
#[derive(Clone, Copy, Debug)]
pub struct Whirl {
    pub at: V2,
    pub radius: f64,
    pub flat: f64,
    pub turn: f64,
    pub opacity: f64,
}

#[derive(Default)]
pub struct Effects {
    pub particles: Vec<Particle>,
    /// Seconds till the next heart, while they come.
    hearts: Option<f64>,
    /// The whirl of running legs: whether it is on, and how far it has turned and
    /// grown.
    whirl_on: bool,
    whirl_turn: f64,
    whirl_clock: f64,
    whirl_grow: f64,
    /// How far the window moved since the last frame.
    scrolled: f64,
    /// Running: the wait before the first puff, and how far the pet has gone since
    /// the last one (none yet: none).
    dust_on: bool,
    dust_wait: f64,
    dust_gone: Option<f64>,
}

impl Effects {
    /// The window moved `dx` pixels across the screen.
    pub fn scroll(&mut self, dx: f64) {
        self.scrolled += dx.abs();
    }

    /// The effects a state shows, starting now: marks appear at once.
    pub fn start(&mut self, kinds: &[Kind], anchor: &Anchor) {
        let has = |kind: Kind| kinds.contains(&kind);
        self.dust_on = has(Kind::Dust);
        self.dust_wait = DUST_DELAY;
        self.dust_gone = None;
        self.whirl_on = has(Kind::Whirl);
        // One mark over the head at a time: a new one replaces the last.
        if kinds.iter().any(|kind| kind.is_mark()) {
            self.particles.retain(|p| !p.kind.is_mark());
        }
        self.hearts = has(Kind::Hearts).then_some(HEARTS_AFTER);
        for &kind in kinds.iter().filter(|kind| kind.is_mark()) {
            self.spawn(kind, anchor);
        }
    }

    pub fn busy(&self) -> bool {
        self.shows() || self.hearts.is_some() || self.dust_on
    }

    /// Whether there is anything to draw now.
    pub fn shows(&self) -> bool {
        !self.particles.is_empty() || self.whirl_grow > 0.0
    }

    /// Moves them on. Returns a puff of dust left behind now, if one is.
    pub fn update(&mut self, delta: f64, anchor: &Anchor) -> Option<Puff> {
        let puff = self.update_dust(delta, anchor);
        self.scrolled = 0.0;
        self.whirl_turn += delta * 30.0;
        self.whirl_clock += delta;
        self.whirl_grow = (self.whirl_grow + if self.whirl_on { 8.0 } else { -6.0 } * delta).clamp(0.0, 1.0);
        if let Some(due) = self.hearts {
            let mut next = due - delta;
            while next <= 0.0 {
                self.spawn(Kind::Hearts, anchor);
                next += HEARTS_EVERY;
            }
            self.hearts = Some(next);
        }
        for p in &mut self.particles {
            p.age += delta;
            p.at = p.at + p.velocity * delta;
        }
        self.particles.retain(|p| p.age < p.kind.life());
        puff
    }

    /// A puff under the running pet each time it has gone far enough.
    fn update_dust(&mut self, delta: f64, anchor: &Anchor) -> Option<Puff> {
        if !self.dust_on {
            return None;
        }
        self.dust_wait -= delta;
        if self.dust_wait > 0.0 {
            return None;
        }
        let apart = DUST_APART * 2.0 * anchor.whirl_width();
        let gone = self.dust_gone.map(|gone| gone + self.scrolled);
        self.dust_gone = gone;
        if gone.is_some_and(|gone| gone < apart) {
            return None;
        }
        self.dust_gone = Some(gone.map_or(0.0, |gone| gone - apart));
        // As in the game: each comes out of the back half of the whirl, as tall as
        // it, standing on the ground with it, and stays there.
        let (_side, _spin) = (random(), random());
        let r = anchor.whirl_width();
        let mut at = anchor.whirl_at();
        at.x -= anchor.heading * r * (0.4 + random() * 0.15);
        Some(Puff { at, size: 2.0 * r * WHIRL_FLAT, spin: (random() - 0.5) * 0.4 })
    }

    fn spawn(&mut self, kind: Kind, anchor: &Anchor) {
        let Anchor { at, scale: s, .. } = *anchor;
        let side = if random() < 0.5 { -1.0 } else { 1.0 };
        let spin = (random() - 0.5) * 0.6;
        let still = V2::default();
        let (off, velocity, size, spin) = match kind {
            Kind::Hearts => {
                let across = side * s * (0.3 + random() * 0.5);
                (V2 { x: across, y: s * 0.3 }, V2 { x: side * s * 0.15, y: -s * 0.6 }, s * (0.22 + random() * 0.1), spin)
            }
            Kind::Anger => (V2 { x: -s * 0.5, y: s * 0.05 }, still, s * 0.38, 0.0),
            _ => (V2 { x: s * 0.55, y: -s * 0.1 }, still, s * 0.45, 0.0),
        };
        self.particles.push(Particle { kind, at: at + off, velocity, age: 0.0, size, spin });
    }

    /// The legs as a cartoon whirl, as in the cat's game: a big disc lying on the
    /// ground under the body, spun round on it, swelling a little taller and back
    /// with the stride.
    pub fn whirl(&self, anchor: &Anchor) -> Option<Whirl> {
        let swell = 1.0 + WHIRL_SWELL * ((PI * 2.0 * self.whirl_clock) / WHIRL_SWELL_EVERY).sin();
        (self.whirl_grow > 0.0).then(|| Whirl {
            at: anchor.whirl_at(),
            radius: anchor.whirl_width() * (0.4 + 0.6 * self.whirl_grow),
            flat: WHIRL_FLAT * swell,
            turn: self.whirl_turn,
            opacity: self.whirl_grow,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor() -> Anchor {
        Anchor { at: V2 { x: 100.0, y: 50.0 }, scale: 60.0, legs: V2 { x: 100.0, y: 300.0 }, leg_length: 40.0, heading: 1.0 }
    }

    #[test]
    fn one_mark_at_a_time_and_it_goes() {
        let mut effects = Effects::default();
        effects.start(&[Kind::Exclaim], &anchor());
        effects.start(&[Kind::Question], &anchor());
        assert_eq!(effects.particles.iter().map(|p| p.kind).collect::<Vec<_>>(), [Kind::Question]);
        for _ in 0..60 {
            effects.update(1.0 / 30.0, &anchor());
        }
        assert!(!effects.busy());
    }

    #[test]
    fn hearts_come_as_long_as_they_are_on() {
        let mut effects = Effects::default();
        effects.start(&[Kind::Hearts], &anchor());
        for _ in 0..90 {
            effects.update(1.0 / 30.0, &anchor());
        }
        assert!((4..=9).contains(&effects.particles.len()));
        effects.start(&[], &anchor());
        for _ in 0..60 {
            effects.update(1.0 / 30.0, &anchor());
        }
        assert!(!effects.busy());
    }

    #[test]
    fn dust_is_left_a_whirls_width_apart() {
        let mut effects = Effects::default();
        effects.start(&[Kind::Whirl, Kind::Dust], &anchor());
        let (mut gone, mut left) = (0.0, Vec::new());
        for _ in 0..100 {
            effects.scroll(10.0);
            gone += 10.0;
            if effects.update(1.0 / 60.0, &anchor()).is_some() {
                left.push(gone);
            }
        }
        assert!(left[0] >= 150.0);
        assert!(left.windows(2).all(|two| (two[1] - two[0] - 192.0f64).abs() <= 10.0));
        assert!(left.len() >= 4);
    }
}
