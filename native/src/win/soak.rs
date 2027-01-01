//! The pet lived with for hours, in moments: clicked, carried, pulled about, played to,
//! left alone, hidden, its computer asleep, in an order made up by chance. Whatever
//! happens it stays whole, in sight, and lets go of what is let go of.

use super::assets;
use super::home::size;
use crate::core::math::{V2, v2};
use crate::core::model::Model;
use crate::core::random::{random, start_from, within};
use crate::pet::effects::{Anchor, Effects, Puff};
use crate::pet::music::{Heard, Sound};
use crate::pet::{Host, Looks, Perch, Pet, Pointer, Settings, ToMusic};
use std::collections::VecDeque;

const SCREENS: [[f64; 4]; 2] = [[0.0, 0.0, 1920.0, 1040.0], [1920.0, 0.0, 2560.0, 1400.0]];

enum Told {
    Moved,
    Refit,
    Buttons(bool),
    PerchLost,
}

/// A desk with nothing on it but in numbers.
struct Desk {
    at: V2,
    size: V2,
    scale: f64,
    cursor: V2,
    down: bool,
    carry: Option<V2>,
    grabbing: bool,
    perch: Option<Perch>,
    windows: Vec<(isize, [f64; 4])>,
    buttons: bool,
    shifted: bool,
    asleep: bool,
    told: VecDeque<Told>,
    drawn: u64,
    when: String,
}

impl Desk {
    fn go(&mut self, to: V2) {
        assert!(to.x.is_finite() && to.y.is_finite(), "sent nowhere: {}", self.when);
        self.at = to;
    }
}

impl Host for Desk {
    fn unit_scale(&self) -> f64 {
        1.5
    }
    fn position(&mut self) -> V2 {
        self.at
    }
    fn place(&mut self, to: V2) {
        self.go(to);
        self.told.push_back(Told::Moved);
    }
    fn shift(&mut self, to: V2) {
        self.go(to);
        self.shifted = true;
    }
    fn settle(&mut self) {
        if std::mem::take(&mut self.shifted) {
            self.told.push_back(Told::Moved);
        }
    }
    fn widen(&mut self, wide: f64) {
        let (width, height) = size(self.scale, wide);
        self.at.x += (self.size.x - width) / 2.0;
        self.size = v2(width, height);
        self.told.push_back(Told::Refit);
    }
    fn walk_range(&mut self) -> Option<[f64; 2]> {
        let middle = self.at.x + self.size.x / 2.0;
        let on = SCREENS.iter().find(|s| middle >= s[0] && middle < s[0] + s[2]).unwrap_or(&SCREENS[0]);
        let over = self.size.x * 0.3;
        Some([on[0] - over, on[0] + on[2] - self.size.x + over])
    }
    fn work_areas(&mut self) -> Vec<[f64; 4]> {
        SCREENS.to_vec()
    }
    fn ledge_below(&mut self, at: V2, reach: f64) -> Option<(isize, [f64; 4])> {
        self.windows.iter().find(|(_, w)| at.x >= w[0] && at.x < w[0] + w[2] && w[1] >= at.y && w[1] <= at.y + reach).copied()
    }
    fn perch_on(&mut self, perch: Perch) {
        self.perch = Some(perch);
    }
    fn perch_off(&mut self) {
        self.perch = None;
    }
    fn perch_head(&mut self, top: f64) {
        assert!(top.is_finite());
    }
    fn carry_start(&mut self) {
        self.carry = Some(v2(self.cursor.x - self.at.x, self.cursor.y - self.at.y));
    }
    fn carry_end(&mut self) -> Option<V2> {
        self.carry.take()?;
        self.told.push_back(Told::Moved);
        Some(self.at)
    }
    fn hang(&mut self, at: V2) {
        self.go(v2(self.cursor.x - at.x, self.cursor.y - at.y));
        self.told.push_back(Told::Moved);
    }
    fn grabbing(&mut self, on: bool) {
        self.grabbing = on;
    }
    fn hit(&mut self, _: bool) {}
    fn touched(&mut self) {
        self.asleep = false;
    }
    fn fall_asleep(&mut self, _: f64) {
        self.asleep = true;
    }
    fn toggle_buttons(&mut self, x: f64, feet: f64, head: f64) {
        assert!((x + feet + head).is_finite());
        self.buttons = !self.buttons;
        self.told.push_back(Told::Buttons(self.buttons));
    }
    fn hide_buttons(&mut self) {
        self.buttons = false;
        self.told.push_back(Told::Buttons(false));
    }
    fn sitting(&mut self, _: bool) {}
    fn place_trail(&mut self) -> Option<V2> {
        Some(v2(0.0, self.at.y))
    }
    fn puff(&mut self, puff: Puff) {
        assert!((puff.at.x + puff.at.y + puff.size + puff.spin).is_finite());
    }
    fn draw(&mut self, looks: Looks) {
        self.drawn += 1;
        let nodes = &looks.model.scene.nodes;
        for node in nodes {
            let (p, q) = (node.position, node.turn);
            let long = q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w;
            assert!((p.x + p.y + p.z).is_finite() && p.x.abs().max(p.y.abs()).max(p.z.abs()) < 1e3, "{} is torn off: {p:?}, {}", node.name, self.when);
            assert!((long - 1.0).abs() < 1e-3, "{} is bent out of shape: {q:?}, {}", node.name, self.when);
        }
    }
    fn shows_at(&mut self, at: V2) -> bool {
        (at.x - self.size.x / 2.0).abs() < self.size.x * 0.25 && at.y > self.size.y * 0.2
    }
    fn show(&mut self, _: &Effects, _: &Anchor) {}
    fn motion(&mut self, file: &str) -> Vec<u8> {
        assets::motion(file).to_vec()
    }
}

struct Life {
    pet: Pet,
    desk: Desk,
    ms: f64,
    rate: f64,
    music: Option<(f64, f64)>,
}

impl Life {
    fn begin(seed: u32) -> Life {
        start_from(seed);
        let (width, height) = size(1.0, 1.0);
        let mut desk = Desk {
            at: v2(800.0, 500.0),
            size: v2(width, height),
            scale: 1.0,
            cursor: v2(100.0, 100.0),
            down: false,
            carry: None,
            grabbing: false,
            perch: None,
            windows: vec![(1, [500.0, 700.0, 900.0, 300.0]), (2, [2300.0, 900.0, 1200.0, 400.0])],
            buttons: false,
            shifted: false,
            asleep: false,
            told: VecDeque::new(),
            drawn: 0,
            when: String::new(),
        };
        let model = Model::load(assets::MODEL).unwrap();
        let settings = Settings { lock_position: false, scale: 1.0, music: ToMusic::Dance };
        let mut pet = Pet::new(model, desk.size, settings, &assets::motions(), assets::dances(), &mut desk).unwrap();
        pet.forget_looks();
        Life { pet, desk, ms: 1e7, rate: 30.0, music: None }
    }

    fn see_to(&mut self) {
        let mut turns = 0;
        while let Some(told) = self.desk.told.pop_front() {
            turns += 1;
            assert!(turns < 1000, "it goes round and round: {}", self.desk.when);
            match told {
                Told::Moved => self.pet.window_moved(self.ms, self.desk.at, &mut self.desk),
                Told::Refit => self.pet.resize(self.desk.size),
                Told::Buttons(up) => self.pet.buttons(up),
                Told::PerchLost => self.pet.perch_lost(self.ms, Some(self.desk.at), &mut self.desk),
            }
        }
    }

    /// The cursor goes somewhere, and what hangs from it goes along.
    fn point(&mut self, to: V2) {
        self.desk.cursor = to;
        if let Some(by) = self.desk.carry.filter(|_| self.desk.down) {
            let at = v2(to.x - by.x, to.y - by.y);
            self.desk.go(at);
            self.pet.window_moved(self.ms, at, &mut self.desk);
        }
        let at = v2(to.x - self.desk.at.x, to.y - self.desk.at.y);
        if self.desk.down {
            self.pet.mouse_moved(self.ms, at, to, &mut self.desk);
        }
        self.see_to();
        let at = v2(to.x - self.desk.at.x, to.y - self.desk.at.y);
        let inside = at.x >= 0.0 && at.y >= 0.0 && at.x < self.desk.size.x && at.y < self.desk.size.y;
        self.pet.pointed(self.ms, Pointer { at, inside, pressed: Some(self.desk.down) }, &mut self.desk);
        self.see_to();
    }

    fn on_pet(&self, x: f64, y: f64) -> V2 {
        v2(self.desk.at.x + self.desk.size.x * x, self.desk.at.y + self.desk.size.y * y)
    }

    fn press(&mut self, on: bool) {
        self.desk.down = on;
        if on {
            let c = self.desk.cursor;
            let at = v2(c.x - self.desk.at.x, c.y - self.desk.at.y);
            self.pet.pressed(self.ms, at, c, &mut self.desk);
        } else {
            self.pet.released(self.ms, &mut self.desk);
        }
        self.see_to();
        self.point(self.desk.cursor);
    }

    fn live(&mut self, seconds: f64) {
        let until = self.ms + seconds * 1000.0;
        while self.ms < until {
            self.ms += 1000.0 / self.rate + random() * 3.0;
            if let Some((bpm, next)) = &mut self.music {
                let beat = self.ms >= *next;
                if beat {
                    *next = self.ms + 60_000.0 / *bpm;
                }
                let heard = Heard { kind: Sound::Music, sound: true, bpm: *bpm, beat };
                self.pet.heard(self.ms, heard, &mut self.desk);
            }
            self.pet.activity(self.ms, false, self.desk.asleep, &mut self.desk);
            if self.pet.next_due().is_some_and(|due| due <= self.ms) {
                self.pet.advance(self.ms, &mut self.desk);
            }
            self.see_to();
            self.rate = self.pet.frame(self.ms, &mut self.desk);
            assert!((5.0..=120.0).contains(&self.rate));
            self.see_to();
        }
    }

    fn something(&mut self) {
        let what = (random() * 22.0) as u32;
        let (x, y) = (within([0.3, 0.7]), within([0.25, 0.98]));
        self.desk.when = format!("doing {what} at {x:.2} {y:.2}, {:.0} s in", self.ms / 1000.0 - 1e4);
        match what {
            // Clicked.
            0..=2 => {
                self.point(self.on_pet(x, y));
                self.press(true);
                self.live(within([0.0, 0.3]));
                self.press(false);
            }
            // Dragged off, or by a hand or its feet; dropped anywhere, off the screen too.
            3..=6 => {
                self.point(self.on_pet(x, y));
                self.press(true);
                let to = v2(within([-200.0, 4700.0]), within([-200.0, 1500.0]));
                let from = self.desk.cursor;
                let steps = 1 + (random() * 40.0) as u32;
                for i in 1..=steps {
                    let t = f64::from(i) / f64::from(steps);
                    self.point(v2(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t));
                    self.live(0.016);
                }
                self.live(within([0.0, 2.0]));
                // Now and then the release goes unheard.
                if random() < 0.2 {
                    self.desk.down = false;
                    self.point(to);
                } else {
                    self.press(false);
                }
            }
            // Petted.
            7 => {
                for i in 0..90 {
                    self.point(self.on_pet(0.5 + 0.1 * (f64::from(i) * 0.5).sin(), 0.35));
                    self.live(0.016);
                }
            }
            8 => self.pet.right_clicked(self.ms, &mut self.desk),
            9 => self.music = Some((within([60.0, 180.0]), self.ms)),
            10 => {
                self.music = None;
                self.pet.heard(self.ms, Heard::default(), &mut self.desk);
            }
            11 => self.pet.sit(self.ms, random() < 0.5, &mut self.desk),
            12 => {
                let scale = (within([5.0, 20.0])).round() / 10.0;
                let music = [ToMusic::Dance, ToMusic::Sway, ToMusic::Off][(random() * 3.0) as usize];
                if scale != self.desk.scale {
                    self.desk.scale = scale;
                    let (width, height) = size(scale, 1.0);
                    self.desk.at = v2(self.desk.at.x + (self.desk.size.x - width) / 2.0, self.desk.at.y + self.desk.size.y - height);
                    self.desk.size = v2(width, height);
                    self.pet.resize(self.desk.size);
                }
                self.pet.set_settings(self.ms, Settings { lock_position: random() < 0.2, scale, music }, &mut self.desk);
            }
            13 => self.desk.asleep = !self.desk.asleep,
            // Typed at.
            14 => self.pet.activity(self.ms, true, false, &mut self.desk),
            // Hidden, or the computer asleep, for minutes or hours.
            15 => {
                self.ms += within([1e4, 4e7]);
                if random() < 0.5 {
                    self.pet.shown_again(self.ms, &mut self.desk);
                }
            }
            // The window it sits on goes, closes, or another is there.
            16 | 17 => {
                if self.desk.perch.is_some() {
                    if random() < 0.5 {
                        self.desk.at = v2(self.desk.at.x + within([-300.0, 300.0]), self.desk.at.y);
                        self.desk.told.push_back(Told::Moved);
                    } else {
                        self.desk.told.push_back(Told::PerchLost);
                    }
                }
                self.desk.windows[0] = (3 + what as isize, [within([0.0, 1200.0]), within([300.0, 900.0]), within([200.0, 1200.0]), 300.0]);
            }
            18 => self.pet.rescaled(self.ms, [1.0, 1.25, 0.8][(random() * 3.0) as usize], &mut self.desk),
            // Looked past.
            19 => self.point(v2(within([0.0, 4400.0]), within([0.0, 1400.0]))),
            // Left to itself.
            _ => self.live(within([1.0, 60.0])),
        }
        self.see_to();
        self.live(within([0.0, 4.0]));
    }
}

/// Lives with it `times`, each otherwise, for so many doings.
fn live_with_it(times: std::ops::Range<u32>, doings: u32) {
    for seed in times {
        let mut life = Life::begin(seed);
        for _ in 0..doings {
            life.something();
        }
        // Left alone, it comes to rest: nothing held, on a screen, and calm.
        life.desk.when = "coming to rest".into();
        life.desk.asleep = false;
        life.music = None;
        life.pet.heard(life.ms, Heard::default(), &mut life.desk);
        life.pet.set_settings(life.ms, Settings { lock_position: true, scale: life.desk.scale, music: ToMusic::Off }, &mut life.desk);
        life.pet.sit(life.ms, false, &mut life.desk);
        life.point(v2(-5000.0, -5000.0));
        life.live(90.0);
        let mut rates = Vec::new();
        for _ in 0..300 {
            life.live(0.05);
            rates.push(life.rate);
        }
        assert!(!life.desk.grabbing && life.desk.carry.is_none(), "seed {seed}: still held");
        assert_eq!(life.pet.left_over(), 0, "seed {seed}: something is kept for good");
        assert!(rates.iter().any(|&rate| rate <= 15.0), "seed {seed}: never calm, {:?}", rates.last());
        let middle = v2(life.desk.at.x + life.desk.size.x / 2.0, life.desk.at.y + life.desk.size.y / 2.0);
        let on = SCREENS.iter().any(|s| middle.x >= s[0] - life.desk.size.x / 2.0 && middle.x <= s[0] + s[2] + life.desk.size.x / 2.0 && middle.y >= s[1] - life.desk.size.y / 2.0 && middle.y <= s[1] + s[3] + life.desk.size.y / 2.0);
        println!("seed {seed}: {:.1} h, {} frames, at {:.0} {:.0}", (life.ms - 1e7) / 3.6e6, life.desk.drawn, middle.x, middle.y);
        assert!(on, "seed {seed}: out of sight at {middle:?}");
    }
}

#[test]
fn whatever_is_done_to_it_it_stays_whole() {
    live_with_it(0..2, 60);
}

#[test]
#[ignore = "takes long"]
fn whatever_is_done_to_it_for_long_it_stays_whole() {
    let from = std::env::var("SOAK_FROM").ok().and_then(|n| n.parse().ok()).unwrap_or(100);
    live_with_it(from..from + 12, 400);
}
