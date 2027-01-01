//! Mona's tail and ears, and the bow of its scarf.
//!
//! The tail is swished from its root: raised, and swept from side to side; the
//! springs down the tail whip after it, as they do when the body moves. Or it is
//! held up in an S, as a cat's is when it is content: back and down from the
//! bottom, up behind the back, the tip curling back. The S is made the rest shape
//! of the springs down the tail, so they settle into it and still swing about it.
//!
//! One ear flicks, twice every so often: it swivels about its own length so its
//! opening turns away, dipping a little, and opens again.

use super::math::{DEG, Quat, V3, sign, v3};
use super::model::{Bone, Model};
use super::random::within;
use super::scene::NodeId;
use std::f64::consts::PI;

/// How a swish goes: lift and sweep in degrees, swishes a second, and how much
/// it lingers at each side before snapping across (1: not at all).
struct Swish {
    lift: f64,
    sweep: f64,
    rate: f64,
    linger: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TailMood {
    Idle,
    Proud,
    Happy,
    Agitated,
}

impl TailMood {
    fn swish(self) -> Swish {
        match self {
            // A slow, lazy sway, just alive.
            TailMood::Idle => Swish { lift: 12.0, sweep: 24.0, rate: 0.3, linger: 1.0 },
            // Lazy and smug.
            TailMood::Proud => Swish { lift: 25.0, sweep: 32.0, rate: 0.8, linger: 0.6 },
            // Quick and pleased, being petted.
            TailMood::Happy => Swish { lift: 35.0, sweep: 26.0, rate: 2.2, linger: 0.8 },
            // Lashing, being pulled about.
            TailMood::Agitated => Swish { lift: 20.0, sweep: 40.0, rate: 1.6, linger: 0.5 },
        }
    }
}

/// How fast a swish comes and goes, per second.
const EASE: f64 = 3.0;
/// How far an ear swivels and dips in a flick, in degrees; how long a flick takes
/// and how long between bursts of two, in seconds.
const FLICK_SWIVEL: f64 = 70.0;
const FLICK_DIP: f64 = 15.0;
const FLICK: f64 = 0.18;
const FLICK_EVERY: f64 = 1.1;

/// How many bones the tail has.
const TAIL_BONES: usize = 10;
type Curve = [V3; TAIL_BONES];

/// The S of a raised tail: where each of its bones points, root first, in the
/// body's frame (+Z front, +Y up).
const S_CURVE: Curve = [
    v3(0.0, -0.6, -1.0),
    v3(0.0, -0.2, -1.0),
    v3(0.0, 0.2, -1.0),
    v3(0.0, 0.7, -0.7),
    v3(0.0, 1.0, -0.2),
    v3(0.0, 1.0, 0.3),
    v3(0.0, 0.9, 0.5),
    v3(0.0, 0.9, 0.1),
    v3(0.0, 0.6, -0.8),
    v3(0.0, 0.3, -1.0),
];
/// Running, the tail streams out behind as in the game: level from the root,
/// bending smoothly up to some 20° along its middle, and easing level again to
/// the tip. How far up each bone points as seen (degrees from level, root first);
/// the body leans into the run and the springs lift it, some 14° in all, which
/// the rest shape leaves out.
const STREAM_SEEN: [f64; TAIL_BONES] = [0.0, 0.0, 3.0, 10.0, 18.0, 22.0, 20.0, 12.0, 6.0, 4.0];
const STREAM_LIFTED: f64 = 14.0;
/// Sitting, how far the body leans back, in degrees (as the motion has it).
const SIT_LEAN: f64 = 45.0;
/// Sitting on the floor, the tail lies along it: the root sits at the floor with
/// the seat, so it goes straight back, level, then round to the left (+X) and
/// forward in a curve; as seen upright, turned for the body leaning back as it
/// sits.
const FLOOR_SEEN: Curve = [
    v3(0.0, 0.0, -1.0),
    v3(0.05, 0.0, -1.0),
    v3(0.1, 0.0, -1.0),
    v3(0.3, 0.0, -1.0),
    v3(0.6, 0.0, -0.8),
    v3(0.9, 0.0, -0.45),
    v3(1.0, 0.0, 0.0),
    v3(0.9, 0.0, 0.45),
    v3(0.6, 0.0, 0.8),
    v3(0.3, 0.0, 1.0),
];
/// Sitting, now and then the tail flicks up off the floor and drops back: the
/// root stays down, and past it each bone rises more, up to this many degrees at
/// the tip.
const FLOOR_FLICK_RISE: f64 = 70.0;
/// Seconds between flicks, at least and at most.
const FLOOR_FLICK_EVERY: [f64; 2] = [3.0, 7.0];
/// Seconds the flick takes up, and back down.
const FLOOR_FLICK_UP: f64 = 0.18;
const FLOOR_FLICK_DOWN: f64 = 0.75;

fn stream() -> Curve {
    STREAM_SEEN.map(|seen| {
        let rise = (seen - STREAM_LIFTED) * PI / 180.0;
        v3(0.0, rise.sin(), -rise.cos())
    })
}

fn leaned(at: V3) -> V3 {
    let (sin, cos) = (SIT_LEAN * DEG).sin_cos();
    v3(at.x, at.y * cos - at.z * sin, at.y * sin + at.z * cos)
}

fn floor() -> Curve {
    FLOOR_SEEN.map(leaned)
}

fn floor_flick() -> Curve {
    std::array::from_fn(|i| {
        let V3 { x, z, .. } = FLOOR_SEEN[i];
        let rise = (i.saturating_sub(2) as f64 / (TAIL_BONES - 3) as f64) * FLOOR_FLICK_RISE * DEG;
        let flat = x.hypot(z);
        leaned(v3((x / flat) * rise.cos(), rise.sin(), (z / flat) * rise.cos()))
    })
}

/// How fast the tail goes up into its S and comes down, per second.
const CURL_EASE: f64 = 2.5;
/// Up in its S, the tip of the tail never rests: the last few bones' rest turns
/// wander, side to side and in and out, by up to this many degrees at the very
/// tip; the springs smooth it into a lazy, restless twitch.
const TIP_FIDGET: f64 = 28.0;
/// How many bones at the end of the tail fidget.
const TIP_BONES: usize = 4;

/// Standing in its game's pose, as the cat does there: the right ear turned out
/// and down, its side to the front; the left ear upright and turned a little in,
/// so it shows narrow and pointed. Each as a turn of its root and of the bones
/// down it (degrees about its own X, Y, Z: matched by eye to the game from the
/// front, from above and from behind).
const GAME_EAR_RIGHT: [V3; 3] = [v3(-40.0, 18.0, -8.0), v3(-10.0, -26.0, 0.0), v3(-18.0, -15.0, 10.0)];
const GAME_EAR_LEFT: [V3; 2] = [v3(0.0, 0.0, 0.0), v3(0.0, -28.0, 0.0)];
/// Turned out like that, the right ear's base stands up on top of the head, back
/// from the face; moved (metres, in the head's frame, whose y runs back and z up)
/// in a little, forward and down, it sits on the head's side just above the eye.
const GAME_EAR_RIGHT_SHIFT: V3 = v3(0.01, -0.025, -0.015);
/// Scratching its bottom, both ears alike: the left as it stands about, tipped
/// out to its side about the head's front, in degrees; the right its mirror image.
const SCRATCH_EAR_OUT: f64 = 28.0;
/// Tipped out that far about its root, the left ear's inner corner lifts off the
/// head and leaves a notch; set in and down a little it sits back in.
const SCRATCH_EAR_SHIFT: V3 = v3(-0.022, 0.0, -0.026);
/// Once the paw gets going, the upper half of each ear springs up twice, a fifth
/// of a second apart, then once more a little: when each comes after the
/// scratching starts and how big, in seconds and as a share of the full turn, in
/// degrees; how long one spring takes and how fast it dies away.
const SCRATCH_EAR_SPRINGS: [(f64, f64); 3] = [(0.7, 1.0), (0.9, 1.0), (1.15, 0.4)];
const SCRATCH_EAR_BOUNCE: f64 = 15.0;
const SCRATCH_SPRING: f64 = 0.24;
const SCRATCH_DAMP: f64 = 0.12;
/// Every four seconds or so both ears twitch together: each flicks up from its
/// middle (a turn of its second bone, in degrees) and springs back, bouncing a
/// little past where it rests before it settles; then, a moment later, it rises
/// once more, slowly, nearly as high, and sinks back. How long one quick bounce
/// takes and how fast they die away; when the slow rise starts, how long it takes
/// and how high it goes, as a share of the full turn.
const GAME_TWITCH_RIGHT: f64 = 14.0;
const GAME_TWITCH_LEFT: f64 = 18.0;
const GAME_TWITCH: f64 = 0.22;
const GAME_TWITCH_DAMP: f64 = 0.16;
const GAME_SWELL_AT: f64 = 0.85;
const GAME_SWELL: f64 = 1.0;
const GAME_SWELL_HEIGHT: f64 = 0.6;
/// Till the slow rise has sunk back.
const GAME_TWITCH_LASTS: f64 = GAME_SWELL_AT + GAME_SWELL;
const GAME_TWITCH_EVERY: [f64; 2] = [3.5, 5.0];
/// The first twitch after scratching comes this long after, in seconds.
const TWITCH_AFTER_SCRATCH: f64 = 1.5;
/// Startled, the tail jerks from side to side once, hard, and settles: degrees
/// about the body's up, one swing's seconds, how fast it dies away.
const STARTLE_JERK: f64 = 40.0;
const STARTLE_SWING: f64 = 0.3;
const STARTLE_DAMP: f64 = 0.2;
const STARTLE_LASTS: f64 = 0.9;
/// The tail in its S sways from side to side, mostly out to the right, where it
/// shows past the body from the front (degrees about the body's up, over a period
/// in seconds).
const GAME_SWAY_BIAS: f64 = 14.0;
const GAME_SWAY: f64 = 22.0;
const GAME_SWAY_PERIOD: f64 = 4.2;

/// The scarf's bow rises and falls all the time, as if in a breeze: its upper
/// wing turned about its own Z, by degrees, a flutter so many seconds; its loose
/// end bobs up and down as seen from the front (about the body's front), less and
/// slower.
const SCARF_FLUTTER: f64 = 12.0;
const SCARF_PERIOD: f64 = 0.9;
const SCARF_END_BOB: f64 = 5.0;
const SCARF_END_PERIOD: f64 = 2.2;

/// A bone of the tail with a spring, its rest as loaded, in the S, streaming out
/// behind, along the floor and flicked up off it.
struct CurlJoint {
    spring: usize,
    rest: Quat,
    curled: Quat,
    streamed: Quat,
    floored: Quat,
    flicked: Quat,
    gravity: f64,
}

/// A bone and how it is at rest.
#[derive(Clone, Copy)]
struct Resting {
    bone: NodeId,
    turn: Quat,
    position: V3,
}

/// Whether the ears are as in the cat's game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsInGame {
    No,
    Yes,
    /// And never twitch.
    Still,
}

/// What the tail and ears are to do this frame.
#[derive(Clone, Copy, Debug)]
pub struct Doing {
    /// Swishes the tail in this mood, or rests it.
    pub tail: Option<TailMood>,
    /// Flicks the left ear.
    pub flick: bool,
    /// The tail up in its S.
    pub curl: bool,
    /// Ears and tail held as in the cat's game.
    pub game: AsInGame,
    /// The ears as it scratches its bottom there, this much of the way.
    pub scratch: f64,
    /// The tail streaming out behind (running).
    pub stream: bool,
    /// The tail along the floor (sitting).
    pub floor: bool,
}

fn smooth(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}

/// Towards 1 while `on`, or else 0, at `rate` a second.
fn eased(now: f64, on: bool, rate: f64, delta: f64) -> f64 {
    (now + if on { rate * delta } else { -rate * delta }).clamp(0.0, 1.0)
}

pub struct CatParts {
    hips: NodeId,
    tail: Resting,
    /// The bones of each ear, root first.
    left_ear: Vec<Resting>,
    right_ear: Vec<Resting>,
    /// The bow's upper wing, and its loose end; the end's turn at rest in the frame
    /// of what the scarf hangs from: it keeps that, whatever the knot does.
    scarf_bow: Resting,
    scarf_end: NodeId,
    scarf_end_rest: Quat,
    scarf_anchor: NodeId,
    curl_root: Quat,
    stream_root: Quat,
    floor_root: Quat,
    joints: Vec<CurlJoint>,

    tail_weight: f64,
    ear_weight: f64,
    curl_weight: f64,
    game_weight: f64,
    scratch_weight: f64,
    stream_weight: f64,
    floor_weight: f64,
    mirror_weight: f64,
    scratch_at: f64,
    floor_flick_at: f64,
    next_floor_flick: f64,
    time: f64,
    /// Seconds since the parts were found.
    clock: f64,
    mood: TailMood,
    /// When the next idle twitch comes, and when the last began.
    next_twitch: f64,
    twitch_at: f64,
    startled_at: f64,

    /// Seconds till the pet next scratches its bottom: a twitch that would not be
    /// over by then waits till after.
    pub scratch_in: f64,
    /// How far the hips are tipped back (radians): the tail's root turns forward
    /// as much, so the tail stands as it would on the body upright.
    pub tail_lean: f64,
    /// How much wider than standing about the tail in its S sways (1: as wide).
    pub sway_scale: f64,
    /// Whether the left ear mirrors the right, as sitting up in the game: the right
    /// as standing about, flopped out, the left the same the other way. Eased.
    pub mirror_ears: bool,
    /// How many times as often as standing about the ears twitch.
    pub twitch_pace: f64,
    /// How far the ears are flicked up in the game's twitch now, at most about
    /// 0.75; above 0 all the while it lasts.
    pub twitch: f64,
}

impl CatParts {
    /// For the model at rest; none if it is not Mona's.
    pub fn find(model: &Model) -> Option<CatParts> {
        let scene = &model.scene;
        let named = |start: &str| scene.nodes.iter().position(|node| node.name.starts_with(start));
        let resting = |bone: NodeId| Resting { bone, turn: scene.turn(bone), position: scene.nodes[bone].position };
        let chain = |names: &[String]| names.iter().map(|name| named(name)).collect::<Option<Vec<_>>>();
        let tail = chain(&(1..=TAIL_BONES).map(|i| format!("b___tail{i:02}_")).collect::<Vec<_>>())?;
        let ear = |side: char| Some(chain(&(1..=3).map(|i| format!("b___{side}___ear{i:02}_")).collect::<Vec<_>>())?.into_iter().map(resting).collect::<Vec<_>>());
        let hips = model.rig(Bone::Hips);
        let shapes = [S_CURVE, stream(), floor(), floor_flick()].map(|curve| shape(model, hips, &tail, &curve));
        let [curled, streamed, floored, flicked] = &shapes;
        let joints = tail
            .iter()
            .enumerate()
            .skip(1)
            .filter_map(|(i, &bone)| {
                let spring = model.springs.iter().position(|spring| spring.bone == bone)?;
                Some(CurlJoint {
                    spring,
                    rest: model.springs[spring].rest,
                    curled: curled[i],
                    streamed: streamed[i],
                    floored: floored[i],
                    flicked: flicked[i],
                    gravity: model.springs[spring].gravity,
                })
            })
            .collect();
        let scarf_end = named("b___scarf06_")?;
        // What the scarf hangs from: its end turns with it, not with the hips,
        // which part ways with the chest sitting up.
        let mut scarf_anchor = scene.nodes[scarf_end].parent?;
        while scene.nodes[scarf_anchor].name.contains("scarf") {
            scarf_anchor = scene.nodes[scarf_anchor].parent?;
        }
        Some(CatParts {
            hips,
            tail: resting(tail[0]),
            left_ear: ear('l')?,
            right_ear: ear('r')?,
            scarf_bow: resting(named("b___scarf04_")?),
            scarf_end,
            scarf_end_rest: scene.world_turn(scarf_anchor).invert() * scene.world_turn(scarf_end),
            scarf_anchor,
            curl_root: curled[0],
            stream_root: streamed[0],
            floor_root: floored[0],
            joints,
            tail_weight: 0.0,
            ear_weight: 0.0,
            curl_weight: 0.0,
            game_weight: 0.0,
            scratch_weight: 0.0,
            stream_weight: 0.0,
            floor_weight: 0.0,
            mirror_weight: 0.0,
            scratch_at: f64::NEG_INFINITY,
            floor_flick_at: f64::NEG_INFINITY,
            next_floor_flick: 0.0,
            time: 0.0,
            clock: 0.0,
            mood: TailMood::Proud,
            next_twitch: GAME_TWITCH_EVERY[0],
            twitch_at: f64::NEG_INFINITY,
            startled_at: f64::NEG_INFINITY,
            scratch_in: f64::INFINITY,
            tail_lean: 0.0,
            sway_scale: 1.0,
            mirror_ears: false,
            twitch_pace: 1.0,
            twitch: 0.0,
        })
    }

    /// Startled: both ears twitch at once, and the tail jerks from side to side.
    pub fn startle(&mut self) {
        self.twitch_at = self.clock;
        self.next_twitch = self.clock + GAME_TWITCH_EVERY[0] / self.twitch_pace;
        self.startled_at = self.clock;
    }

    /// Moves them along, easing from what they did to what they are to do now.
    /// Called before the model's springs swing.
    pub fn update(&mut self, model: &mut Model, delta: f64, doing: Doing) {
        let Doing { tail, flick, curl, game, scratch, stream, floor } = doing;
        self.clock += delta;
        self.twitch = 0.0;
        self.game_weight = eased(self.game_weight, game != AsInGame::No, EASE, delta);
        if scratch > 0.0 && self.scratch_weight == 0.0 {
            self.scratch_at = self.clock;
        }
        self.scratch_weight = scratch;
        self.flutter_scarf(model);
        self.curl_weight = eased(self.curl_weight, curl, CURL_EASE, delta);
        self.stream_weight = eased(self.stream_weight, stream, CURL_EASE, delta);
        self.floor_weight = eased(self.floor_weight, floor, CURL_EASE, delta);
        // Sat a while, the tail flicks up now and then.
        if !floor || self.floor_weight < 1.0 {
            self.next_floor_flick = self.next_floor_flick.max(self.clock + FLOOR_FLICK_EVERY[0]);
        } else if self.clock >= self.next_floor_flick {
            self.floor_flick_at = self.clock;
            self.next_floor_flick = self.clock + within(FLOOR_FLICK_EVERY);
        }
        let since = self.clock - self.floor_flick_at;
        let flicked = if since < FLOOR_FLICK_UP {
            ((PI / 2.0) * (since / FLOOR_FLICK_UP)).sin()
        } else if since < FLOOR_FLICK_UP + FLOOR_FLICK_DOWN {
            0.5 + 0.5 * (PI * (since - FLOOR_FLICK_UP) / FLOOR_FLICK_DOWN).cos()
        } else {
            0.0
        };
        let (curled, streamed, floored) = (smooth(self.curl_weight), smooth(self.stream_weight), smooth(self.floor_weight));
        self.rest_curl(model, curled, streamed, floored, flicked);
        // Standing about, both ears twitch every so often; never while it scratches,
        // nor running into it, but soon after.
        let due = game == AsInGame::Yes && !flick && self.clock >= self.next_twitch;
        if scratch > 0.0 {
            self.next_twitch = self.clock + TWITCH_AFTER_SCRATCH;
        } else if game == AsInGame::Still {
            self.next_twitch = self.next_twitch.max(self.clock + GAME_TWITCH_EVERY[0]);
        } else if due && self.scratch_in < GAME_TWITCH_LASTS {
            self.next_twitch = self.clock + self.scratch_in + TWITCH_AFTER_SCRATCH;
        } else if due {
            self.twitch_at = self.clock;
            self.next_twitch = self.clock + within(GAME_TWITCH_EVERY) / self.twitch_pace;
        }
        self.mood = tail.unwrap_or(self.mood);
        self.tail_weight = eased(self.tail_weight, tail.is_some(), EASE, delta);
        self.ear_weight = eased(self.ear_weight, flick, EASE, delta);

        let root = self.tail.bone;
        *model.scene.turn_mut(root) = self.tail.turn.slerp(self.curl_root, curled).slerp(self.stream_root, streamed).slerp(self.floor_root, floored);
        for bone in self.left_ear.iter().chain(&self.right_ear) {
            *model.scene.turn_mut(bone.bone) = bone.turn;
        }
        for ear in [&self.left_ear[0], &self.right_ear[0]] {
            model.scene.nodes[ear.bone].position = ear.position;
        }
        if self.tail_weight == 0.0 && self.ear_weight == 0.0 && self.game_weight == 0.0 && self.scratch_weight == 0.0 {
            self.time = 0.0;
            return;
        }
        self.time += delta;
        let body = model.scene.world_turn(self.hips);
        let (side, up, front) = (V3::X.turned(body), V3::Y.turned(body), V3::Z.turned(body));

        let as_in_game = smooth(self.game_weight);
        if as_in_game > 0.0 {
            // The right ear flopped out, the left a little; both twitch together.
            let since = self.clock - self.twitch_at;
            let twitching = since < GAME_TWITCH_LASTS;
            let twitch = if !flick && twitching {
                let bounces = (PI * 2.0 * since / GAME_TWITCH).sin() * (-since / GAME_TWITCH_DAMP).exp();
                let swell = if since > GAME_SWELL_AT { GAME_SWELL_HEIGHT * (PI * (since - GAME_SWELL_AT) / GAME_SWELL).sin().powi(2) } else { 0.0 };
                bounces + swell
            } else {
                0.0
            };
            self.twitch = if twitching { (twitch * as_in_game).max(1e-3) } else { 0.0 };
            model.scene.nodes[self.right_ear[0].bone].position += GAME_EAR_RIGHT_SHIFT * as_in_game;
            let ears: [(&[Resting], &[V3], f64); 2] = [(&self.right_ear, &GAME_EAR_RIGHT, GAME_TWITCH_RIGHT), (&self.left_ear, &GAME_EAR_LEFT, GAME_TWITCH_LEFT)];
            for (bones, turns, flicked) in ears {
                for (i, (bone, turn)) in bones.iter().zip(turns).enumerate() {
                    // A twitch flicks the second bone up.
                    let at = if i == 1 { twitch } else { 0.0 };
                    turn_own(model, bone.bone, Quat::IDENTITY.slerp(Quat::euler(turn.x * DEG, turn.y * DEG, (turn.z + flicked * at) * DEG), as_in_game));
                }
            }
            if self.curl_weight > 0.0 {
                let sway = GAME_SWAY_BIAS + GAME_SWAY * self.sway_scale * (PI * 2.0 * self.clock / GAME_SWAY_PERIOD).sin();
                // Out to the right is a turn the right way round the body's up.
                model.scene.turn_in_world(root, Quat::about(up, sway * as_in_game * curled * DEG));
                let startled = self.clock - self.startled_at;
                if startled < STARTLE_LASTS {
                    let jerk = STARTLE_JERK * (PI * 2.0 * startled / STARTLE_SWING).sin() * (-startled / STARTLE_DAMP).exp();
                    model.scene.turn_in_world(root, Quat::about(up, jerk * as_in_game * curled * DEG));
                }
            }
            if self.tail_lean != 0.0 {
                model.scene.turn_in_world(root, Quat::about(side, self.tail_lean));
            }
        }
        if scratch > 0.0 {
            let ear = self.left_ear[0].bone;
            model.scene.nodes[ear].position += SCRATCH_EAR_SHIFT * scratch;
            for (bone, turn) in self.left_ear.iter().zip(GAME_EAR_LEFT) {
                turn_own(model, bone.bone, Quat::IDENTITY.slerp(Quat::euler(turn.x * DEG, turn.y * DEG, turn.z * DEG), scratch));
            }
            // The springs: the upper half up, and bouncing back.
            let since = self.clock - self.scratch_at;
            let bounce: f64 = SCRATCH_EAR_SPRINGS
                .iter()
                .map(|&(at, size)| (since - at, size))
                .filter(|&(t, _)| t > 0.0)
                .map(|(t, size)| size * (PI * 2.0 * t / SCRATCH_SPRING).sin() * (-t / SCRATCH_DAMP).exp())
                .sum();
            turn_own(model, self.left_ear[1].bone, Quat::about(V3::Z, SCRATCH_EAR_BOUNCE * bounce * scratch * DEG));
            // Tipped out to its side (the left ear is on +X) as a whole.
            model.scene.turn_in_world(ear, Quat::about(front, -SCRATCH_EAR_OUT * scratch * DEG));
            mirror_ear(model, &self.left_ear, &self.right_ear, scratch);
        }
        self.mirror_weight = eased(self.mirror_weight, self.mirror_ears, EASE, delta);
        if self.mirror_weight > 0.0 && scratch == 0.0 {
            mirror_ear(model, &self.right_ear, &self.left_ear, smooth(self.mirror_weight));
        }
        if self.tail_weight > 0.0 {
            let Swish { lift, sweep, rate, linger } = self.mood.swish();
            let w = smooth(self.tail_weight);
            // Held up in its S, the tail only sways a little from the root; in the
            // game's pose, only as the game has it.
            let raised = 1.0 - (0.7 + 0.3 * as_in_game) * curled;
            let s = (PI * 2.0 * rate * self.time).sin();
            let across = sweep * sign(s) * s.abs().powf(linger);
            model.scene.turn_in_world(root, Quat::about(up, across * w * raised * DEG) * Quat::about(side, lift * w * raised * DEG));
        }
        if flick && self.ear_weight > 0.0 {
            // Two quick flicks, then a rest, over and over.
            let t = self.time % FLICK_EVERY;
            let flicks = if t < 2.0 * FLICK { (PI * (t % FLICK) / FLICK).sin() } else { 0.0 };
            let amount = flicks * smooth(self.ear_weight) * DEG;
            let (ear, tip) = (self.left_ear[0].bone, self.left_ear[1].bone);
            let along = (model.scene.world_position(tip) - model.scene.world_position(ear)).normalize();
            // The opening turns back towards the head's middle.
            model.scene.turn_in_world(ear, Quat::about(side, FLICK_DIP * amount) * Quat::about(along, FLICK_SWIVEL * amount));
        }
    }

    fn flutter_scarf(&self, model: &mut Model) {
        // Turned about the body's front only, so seen from the front it goes up and
        // down and never towards or away.
        let bob = (PI * 2.0 * self.clock / SCARF_END_PERIOD).sin() * SCARF_END_BOB * DEG;
        let body = model.scene.world_turn(self.scarf_anchor);
        let turned = Quat::about(V3::Z.turned(body), bob) * body * self.scarf_end_rest;
        *model.scene.turn_mut(self.scarf_end) = model.scene.parent_turn(self.scarf_end).invert() * turned;
        let flutter = (PI * 2.0 * self.clock / SCARF_PERIOD).sin() * SCARF_FLUTTER * DEG;
        *model.scene.turn_mut(self.scarf_bow.bone) = self.scarf_bow.turn * Quat::about(V3::Z, flutter);
    }

    /// The tail's springs at rest `w` of the way into the S, then `out` of the way
    /// to streaming out behind, and `down` of the way to lying along the floor,
    /// flicked `up` of the way off it, gravity letting go of them as they rise.
    fn rest_curl(&self, model: &mut Model, w: f64, out: f64, down: f64, up: f64) {
        let t = self.clock;
        // Out of step sines: a wander that never visibly repeats.
        let across = (1.3 * t).sin() + 0.6 * (3.1 * t + 1.0).sin() + 0.35 * (7.3 * t + 2.0).sin();
        let curl = (0.9 * t + 3.0).sin() + 0.5 * (2.3 * t).sin();
        let first = self.joints.len() - TIP_BONES;
        for (i, joint) in self.joints.iter().enumerate() {
            let mut rest = joint.rest.slerp(joint.curled, w).slerp(joint.streamed, out).slerp(joint.floored.slerp(joint.flicked, up), down);
            if i >= first {
                // Most at the tip; streaming out behind, it is held straight.
                let share = ((i - first + 1) as f64 / TIP_BONES as f64) * w * (1.0 - out) * TIP_FIDGET * DEG * 0.5;
                rest = rest * (Quat::about(V3::Z, across * share) * Quat::about(V3::X, curl * share));
            }
            let spring = &mut model.springs[joint.spring];
            spring.rest = rest;
            spring.gravity = joint.gravity * (1.0 - w.max(out).max(down));
        }
    }
}

/// Turns a bone further, about its own axes.
fn turn_own(model: &mut Model, bone: NodeId, by: Quat) {
    let turn = model.scene.turn_mut(bone);
    *turn = *turn * by;
}

/// Each tail bone's turn for the tail to lie along `curve`, from the root down:
/// each swung from where its parent then carries it to where the curve points it.
fn shape(model: &Model, hips: NodeId, tail: &[NodeId], curve: &Curve) -> Vec<Quat> {
    let scene = &model.scene;
    let body = scene.world_turn(hips);
    let mut parent = scene.parent_turn(tail[0]);
    tail.iter()
        .enumerate()
        .map(|(i, &bone)| {
            let next = tail.get(i + 1).copied().unwrap_or(scene.nodes[bone].children[0]);
            let want = curve[i].normalize().turned(body);
            let along = scene.nodes[next].position.normalize().turned(parent * scene.turn(bone));
            let world = Quat::between(along, want) * parent * scene.turn(bone);
            let local = parent.invert() * world;
            parent = world;
            local
        })
        .collect()
}

/// Turns the ear `to` `w` of the way to the ear `from`'s mirror image. The two
/// ears' bones do not mirror each other at rest, though their meshes do, so each
/// bone takes its twin's turn away from rest, in the head's frame and mirrored
/// across its middle, onto its own rest.
fn mirror_ear(model: &mut Model, from: &[Resting], to: &[Resting], w: f64) {
    let (mut now, mut rest, mut own_rest, mut above) = (Quat::IDENTITY, Quat::IDENTITY, Quat::IDENTITY, Quat::IDENTITY);
    for (from, to) in from.iter().zip(to) {
        // Down the ear from the head: where each bone faces now and at rest.
        now = now * model.scene.turn(from.bone);
        rest = rest * from.turn;
        own_rest = own_rest * to.turn;
        // Its turn away from rest, mirrored across the head's x.
        let turn = now * rest.invert();
        let facing = Quat::new(turn.x, -turn.y, -turn.z, turn.w) * own_rest;
        let own = model.scene.turn_mut(to.bone);
        *own = own.slerp(above.invert() * facing, w);
        above = above * *own;
    }
    // The root set in and down as the other's, mirrored.
    let off = model.scene.nodes[from[0].bone].position - from[0].position;
    let own = &mut model.scene.nodes[to[0].bone].position;
    *own = own.lerp(v3(-off.x, off.y, off.z) + to[0].position, w);
}
