//! What the pet does to music: dances, sways its head to the beat arms crossed, or
//! takes no notice.
//!
//! Music starting, it poses proudly till the tempo is found; then it dances a dance
//! made at about that tempo, played at the music's pace, its steps carrying the
//! window. After a couple of rounds it goes on to another.

use super::actions::PROUD_HOLD;
use super::dance::{Dance, MUSIC_FADE};
use super::music::{Heard, STOP_AFTER, Sound};
use super::{DanceCarry, Host, IdleAction, Later, Pet, Timer, ToMusic};
use crate::core::behavior::PetState;
use crate::core::clip::Clip;
use crate::core::head_sway::{SWAY_ROUND, sway_beats, sway_slip, sway_speed};
use crate::core::math::{DEG, V2, eased};
use crate::core::player::Play;
use crate::core::random::random;
use std::rc::Rc;

/// A dance played this much faster or slower, at most, to meet the music.
const STRETCH: f64 = 0.15;
/// Rounds of a dance before another is picked.
const ROUNDS: u32 = 2;
/// How much of a beat's slip from the dance's own beat is made up at once.
const CATCH_UP: f64 = 0.3;
/// Posing to talk this long, in seconds, it falls asleep, as when the user is away.
/// To music, it poses on.
const POSED_SLEEP: f64 = 30.0;
/// Music stopped mid-spin, it dances on till it faces the front again (within this
/// much, in radians), this long at most, then stands about.
const STOP_TURNED: f64 = 30.0 * DEG;
const STOP_WAIT: f64 = 2.0;
/// Within this share of its room from a side of the screen, the next round heads
/// back.
const EDGE: f64 = 0.15;
/// Seconds the head's sway takes to come to a new pace; and it, or a dance, to slip onto
/// the beat: at once, it would jerk on every one.
const SWAY_PACE_LAG: f64 = 0.5;
const CATCH_UP_LAG: f64 = 0.15;
/// The arms are crossed, and the head sways, from here in the pose on.
const SWAY_FROM: f64 = 0.5;
/// A dance's name's ending for its mirror image.
const MIRRORED: &str = ":mirrored";

/// Dancing: which dance, its own beats a minute, and rounds danced.
#[derive(Clone)]
struct Dancing {
    id: String,
    file: String,
    bpm: f64,
    rounds: u32,
    ending: bool,
}

/// What it does to the music sounding.
#[derive(Clone)]
enum Doing {
    /// The proud pose, till a tempo is found, or when no dance fits.
    Posing,
    Dancing(Dancing),
}

/// The next dance, or round of it, to come.
pub enum Next {
    Round { again: bool },
    Dance { file: String, bpm: f64, stops: u32 },
}

/// Swaying its head to the beat, arms crossed: how many beats a sway takes and the
/// tempo (none till one is found: it sways at its own pace), how fast the pose plays
/// now, and how far behind the beat it still is, in seconds of it.
struct HeadSway {
    beats: Option<f64>,
    bpm: f64,
    speed: f64,
    behind: f64,
}

pub struct Musical {
    /// The dances there are, by the tempo each was danced at.
    dances: Vec<(String, f64)>,
    doing: Option<Doing>,
    /// The dance the "dance" action does.
    pub clip: Option<String>,
    /// Posing proudly to music coming from a dance, not from standing about.
    pub from_dance: bool,
    /// Changing what it dances to the music, not to be started again meanwhile.
    changing: bool,
    /// When what it does to music was last changed.
    pub chosen_at: f64,
    /// How often the music has stopped the dancing.
    stops: u32,
    /// Which way the last round of dancing went, in metres, to the right.
    drift: f64,
    posed_at: f64,
    /// Since when it has been talk on end (none: not talk).
    talk_since: Option<f64>,
    asked_to_sleep_at: f64,
    sway: HeadSway,
    /// How far the dance is yet to be moved on to be on the beat, in seconds of it.
    behind: f64,
}

impl Musical {
    pub fn new(dances: Vec<(String, f64)>) -> Musical {
        Musical {
            dances,
            doing: None,
            clip: None,
            from_dance: false,
            changing: false,
            chosen_at: f64::NEG_INFINITY,
            stops: 0,
            drift: 0.0,
            posed_at: 0.0,
            talk_since: None,
            asked_to_sleep_at: f64::NEG_INFINITY,
            sway: HeadSway { beats: None, bpm: 0.0, speed: 1.0, behind: 0.0 },
            behind: 0.0,
        }
    }

    /// Dancing, or posing, to music.
    pub fn on(&self) -> bool {
        self.doing.is_some()
    }

    fn dancing(&self) -> Option<&Dancing> {
        match &self.doing {
            Some(Doing::Dancing(dancing)) => Some(dancing),
            _ => None,
        }
    }

    pub fn poses(&self) -> bool {
        matches!(self.doing, Some(Doing::Posing))
    }

    /// Whether the hips go straight into each next round or dance, or out of a dance
    /// into the proud pose still coming on, `shown` so far.
    pub fn hands_over(&self, shown: f64) -> bool {
        self.dancing().is_some() || (self.poses() && self.from_dance && shown < 1.0)
    }

    /// A dance for `bpm`, played at the music's pace within `STRETCH` (at half or twice
    /// its own, too): one of the nearest, not the file `but`. Its file and its own beats
    /// a minute.
    fn pick(&self, bpm: f64, but: Option<&str>) -> Option<(String, f64)> {
        let mut fits: Vec<(&str, f64, f64)> = Vec::new();
        for (file, base) in &self.dances {
            for own in [base / 2.0, *base, base * 2.0] {
                let off = (bpm / own).ln().abs();
                if off <= (1.0 + STRETCH).ln() && but != Some(file) {
                    fits.push((file, own, off));
                }
            }
        }
        fits.sort_by(|a, b| a.2.total_cmp(&b.2));
        let near = fits.iter().filter(|fit| fit.2 <= fits[0].2 + 0.04).count();
        let (file, own, _) = fits.get((random() * near as f64) as usize)?;
        Some((file.to_string(), *own))
    }
}

/// Whether a dance of its own beats a minute fits music at `bpm`, or at half or
/// twice that.
fn fits(bpm: f64, own: f64) -> bool {
    [0.5, 1.0, 2.0].iter().any(|k| (bpm / (own * k)).ln().abs() <= (1.0 + STRETCH).ln())
}

impl Pet {
    /// To music, held by the hand it goes on with it, the hand on top. Picked up, it
    /// stops.
    pub(super) fn music_through(&self, state: PetState) -> bool {
        self.musical.on() && matches!(state, PetState::Held | PetState::BreakFree)
    }

    /// The dance showing, if one is, and how far into it it is.
    fn dance_shown(&self) -> Option<(&Dance, f64)> {
        let clip = self.player.current()?;
        let dance = self.dances.values().find(|dance| Rc::ptr_eq(&dance.clip, clip))?;
        Some((dance, self.player.time_of(clip)))
    }

    /// Whether the dance showing turns fast just now.
    pub(super) fn spins_fast(&self) -> bool {
        self.dance_shown().is_some_and(|(dance, t)| dance.spins_fast(t))
    }

    /// Whether the dance showing faces well away from the way it began.
    fn turned_aside(&self) -> bool {
        self.dance_shown().is_some_and(|(dance, t)| dance.turned_aside(t) > STOP_TURNED)
    }

    /// Moves the window with the dance's steps sideways since last frame, as far as the
    /// screen goes.
    pub(super) fn carry_dance(&mut self, state: PetState, host: &mut impl Host) {
        let Some(carry) = &mut self.dance_carry else { return };
        // Carried by the cursor meanwhile: its steps do not move the window, and it goes
        // on from wherever it is put down. So too sliding back into sight.
        if state == PetState::Drag || self.falling.is_some() || self.coming_back.is_some() {
            carry.was = None;
            carry.pos = None;
            return;
        }
        let loaded = self.dances.values().any(|dance| Rc::ptr_eq(dance, &carry.dance));
        // Danced no more, nor about to be: picked up, it may have been left before it began
        // again.
        let wanted = self.musical.clip.as_ref().and_then(|id| self.dances.get(id)).is_some_and(|dance| Rc::ptr_eq(dance, &carry.dance));
        let t = self.player.time_of(&carry.dance.clip);
        let x = carry.dance.stepped(t).filter(|_| loaded);
        let Some(x) = x.filter(|_| self.player.is_current(&carry.dance.clip)) else {
            // Over, once it has started.
            if carry.was.is_some() || x.is_none() || !wanted {
                self.dance_carry = None;
                host.settle();
            }
            return;
        };
        // Started afresh (another round), it carries on from where it was.
        let was = carry.was.filter(|_| t >= carry.at).unwrap_or(x);
        carry.was = Some(x);
        carry.at = t;
        // Kept in its place, it dances on the spot.
        let Some(at) = self.window_at.filter(|_| !self.settings.lock_position) else { return };
        // Its own reckoning of where the window is, to the fraction: it is told back
        // rounded, which, a fraction a frame, would carry it off one way.
        let mut to = carry.pos.unwrap_or(at.x) + (x - was) / self.view.per_pixel();
        if let Some([left, right]) = carry.range {
            to = to.min(right).max(left);
        }
        carry.pos = Some(to);
        if (to - at.x).abs() < 0.01 {
            return;
        }
        // Less than a pixel on, there is nothing to move.
        let scale = host.unit_scale();
        let moves = (to * scale + 0.5).floor() != (at.x * scale + 0.5).floor();
        let to = V2 { x: to, y: at.y };
        self.window_at = Some(to);
        if moves {
            host.shift(to);
        }
    }

    /// Loads a dance once, or its mirror image; its name.
    fn load_dance(&mut self, file: &str, mirrored: bool, host: &mut impl Host) -> String {
        let id = format!("{file}{}", if mirrored { MIRRORED } else { "" });
        if self.dances.contains_key(&id) {
            return id;
        }
        let dance = if mirrored {
            let made = self.load_dance(file, false, host);
            self.dances.get(&made).map(|dance| dance.mirrored())
        } else {
            Clip::load(&host.motion(&format!("dances/{file}")), &self.model, file).ok().map(Dance::new)
        };
        if let Some(dance) = dance {
            self.dances.insert(id.clone(), Rc::new(dance));
        }
        id
    }

    /// Lets go of a dance loaded before, and of its mirror image, unless still showing.
    pub(super) fn unload_dance(&mut self, id: &str) {
        let mut showing = false;
        let file = id.strip_suffix(MIRRORED).unwrap_or(id);
        for id in [file.to_string(), format!("{file}{MIRRORED}")] {
            let shows = self.dances.get(&id).is_some_and(|dance| self.player.weight_of(&dance.clip) != 0.0);
            if self.musical.clip.as_ref() == Some(&id) {
                continue;
            }
            if shows {
                showing = true;
            } else {
                self.dances.remove(&id);
            }
        }
        // Once it shows no more, then.
        if showing {
            self.after(1000.0, Timer::Unload(id.into()));
        }
    }

    /// The dance `file` going the way the next round should: as made, or its mirror
    /// image.
    fn facing_way(&mut self, file: &str, host: &mut impl Host) -> String {
        let made = self.load_dance(file, false, host);
        let goes_right = self.dances.get(&made).is_none_or(|dance| dance.net_step() >= 0.0);
        self.load_dance(file, goes_right != self.head_right(), host)
    }

    /// Whether the next round should go right: away from a side of the screen it is
    /// near, or else back the other way from the last round.
    fn head_right(&self) -> bool {
        if let (Some([left, right]), Some(at)) = (self.dance_carry.as_ref().and_then(|carry| carry.range), self.window_at) {
            let near = (right - left) * EDGE;
            if at.x - left < near {
                return true;
            }
            if right - at.x < near {
                return false;
            }
        }
        self.musical.drift <= 0.0
    }

    /// Into the proud pose, looping, or the dance for the tempo found, if it is to
    /// dance.
    fn music_step(&mut self) {
        if self.musical.changing {
            return;
        }
        let now = self.clock.elapsed;
        let dancing = self.musical.dancing().cloned();
        // A round just danced: which way it went.
        let current = dancing.as_ref().and_then(|dancing| self.dances.get(&dancing.id));
        if let Some(dance) = current {
            self.musical.drift = dance.net_step();
        }
        let danced = current.is_some();
        let another = dancing.as_ref().is_none_or(|dancing| dancing.rounds >= ROUNDS);
        let dances = self.settings.music == ToMusic::Dance;
        let found = self.music.tempo_found(now);
        let pick = if dances && another && found { self.musical.pick(self.music.bpm, dancing.as_ref().map(|dancing| dancing.file.as_str())) } else { None };
        if let Some((file, bpm)) = pick {
            self.musical.changing = true;
            self.later.push_back(Later::MusicNext(Next::Dance { file, bpm, stops: self.musical.stops }));
            return;
        }
        // Another round of this one: when its rounds are not done, or no other dance fits
        // the tempo, or the tempo is unsure for now but the music still at a pace this one
        // fits.
        let still_fits = |dancing: &Dancing| self.music.kind == Sound::Music && self.music.bpm > 0.0 && fits(self.music.bpm, dancing.bpm);
        if dances && danced && dancing.as_ref().is_some_and(|dancing| found || still_fits(dancing)) {
            self.musical.changing = true;
            self.later.push_back(Later::MusicNext(Next::Round { again: another }));
            return;
        }
        if self.musical.poses() {
            return;
        }
        let musical = &mut self.musical;
        musical.from_dance = dancing.is_some();
        musical.posed_at = now;
        musical.talk_since = (self.music.kind == Sound::Speech).then_some(now);
        musical.doing = Some(Doing::Posing);
        musical.sway = HeadSway { beats: None, bpm: 0.0, speed: 1.0, behind: 0.0 };
        musical.clip = None;
        if let Some(dancing) = dancing {
            self.after(MUSIC_FADE * 1000.0 + 100.0, Timer::Unload(dancing.id));
        }
        self.start_action(IdleAction::Proud);
        self.motion_state = None;
    }

    /// Starts the next dance, or the next round of this one.
    pub(super) fn music_next(&mut self, next: Next, host: &mut impl Host) {
        (self.musical.changing, self.musical.behind) = (false, 0.0);
        let before = self.musical.dancing().cloned();
        let id = match next {
            Next::Round { again } => {
                let Some(was) = &before else { return };
                let id = self.facing_way(&was.file, host);
                let Some(dance) = self.dances.get(&id).cloned() else { return };
                self.musical.doing = Some(Doing::Dancing(Dancing { id: id.clone(), rounds: if again { 0 } else { was.rounds }, ending: false, ..was.clone() }));
                self.musical.clip = Some(id.clone());
                self.action.motion = Some(dance.clip.clone());
                self.player.play(&dance.clip, Play { looping: true, fade: MUSIC_FADE, restart: true, from: dance.start, tell: false });
                if let Some(carry) = &mut self.dance_carry {
                    (carry.dance, carry.was) = (dance, None);
                }
                id
            }
            Next::Dance { file, bpm, stops } => {
                let id = self.facing_way(&file, host);
                // Stopped meanwhile, or to do something else to music, or to sit: not started
                // after all.
                if self.musical.stops != stops || self.seated || self.settings.music != ToMusic::Dance || !self.dances.contains_key(&id) {
                    return;
                }
                self.musical.doing = Some(Doing::Dancing(Dancing { id: id.clone(), file, bpm, rounds: 0, ending: false }));
                self.musical.clip = Some(id.clone());
                self.start_action(IdleAction::Dance);
                // From one dance to the next, the state stays the same: started anew.
                self.motion_state = None;
                // The window starts going with the dance's steps sideways, on from where the
                // dance before left it, if one did.
                let at = host.position();
                self.window_at.get_or_insert(at);
                let pos = self.dance_carry.as_ref().and_then(|carry| carry.pos);
                self.dance_carry = Some(DanceCarry { dance: self.dances[&id].clone(), was: None, at: 0.0, range: host.walk_range(), pos });
                id
            }
        };
        if let Some(before) = before.filter(|before| before.id != id) {
            self.after(MUSIC_FADE * 1000.0 + 100.0, Timer::Unload(before.id));
        }
    }

    pub(super) fn stop_music(&mut self, host: &mut impl Host) {
        let Some(doing) = self.musical.doing.take() else { return };
        self.musical.stops += 1;
        if let Doing::Dancing(dancing) = doing {
            // Where the dance left the window is told before anything asks it.
            host.settle();
            self.after(1000.0, Timer::Unload(dancing.id));
        }
        if matches!(self.current_action, Some(IdleAction::Dance | IdleAction::Proud)) {
            self.end_action(host);
        }
        self.musical.clip = None;
        // It stands about a while before it does anything else.
        self.idle_actions.postpone(self.clock.elapsed);
    }

    /// The proud pose's sway kept to the music's tempo, and on its beats.
    fn sway_head(&mut self, delta: f64) {
        let proud = self.motions.proud.clone();
        if !self.player.is_current(&proud) {
            return;
        }
        let in_time = self.settings.music == ToMusic::Sway && self.music.kind != Sound::Speech;
        let found = in_time && self.music.tempo_found(self.clock.elapsed);
        let sway = &mut self.musical.sway;
        if found {
            sway.beats = Some(sway_beats(self.music.bpm, sway.beats));
            sway.bpm = self.music.bpm;
        }
        let speed = sway.beats.filter(|_| in_time).map_or(1.0, |beats| sway_speed(sway.bpm, beats));
        sway.speed += (speed - sway.speed) * eased(delta, SWAY_PACE_LAG);
        self.player.set_speed(&proud, sway.speed);
        if sway.behind == 0.0 || self.player.time() < SWAY_FROM {
            return;
        }
        let mut step = sway.behind * eased(delta, CATCH_UP_LAG);
        sway.behind = if (sway.behind - step).abs() < 0.001 { 0.0 } else { sway.behind - step };
        // Taken back to before the arms were crossed: a whole sway on instead, where the
        // head is just the same.
        if self.player.time() + step < SWAY_FROM {
            step += SWAY_ROUND;
        }
        self.player.shift(&proud, step);
    }

    /// Dancing or swaying, or not, to music, each frame: starts to, keeps in step with
    /// it, moves on to another dance, and stops once it is quiet.
    pub(super) fn update_music(&mut self, state: PetState, now: f64, delta: f64, host: &mut impl Host) {
        let sounding = self.music.sounding(now);
        let quiet = self.music.quiet(now);
        let dancing = self.musical.dancing().cloned();
        // Told to take no notice, or to sit: it stops at once, but for a spin, which it
        // first finishes.
        let facing_away = dancing.is_some() && self.current_action == Some(IdleAction::Dance) && now - self.musical.chosen_at < STOP_WAIT && self.turned_aside();
        if self.settings.music == ToMusic::Off || self.seated {
            if !facing_away || self.seated {
                self.stop_music(host);
            }
            return;
        }
        if !self.musical.on() {
            // Sitting up on a window, music playing: it stands up where it is, off the
            // window, and goes on to music as standing about.
            if state == PetState::Action && sounding && self.perch.is_some() && self.current_action == Some(IdleAction::SitUp) {
                self.stand_up(host);
            } else if state == PetState::Idle && sounding && self.perch.is_none() {
                self.music_step();
            }
            return;
        }
        let ours = match &dancing {
            Some(dancing) => self.current_action == Some(IdleAction::Dance) && self.musical.clip.as_ref() == Some(&dancing.id),
            None => self.current_action == Some(IdleAction::Proud),
        };
        // Quiet mid-spin: on till it faces the front, so it never turns about into
        // standing.
        if quiet && ours && state == PetState::Action && dancing.is_some() && now - self.music.changed_at < STOP_AFTER + STOP_WAIT && self.turned_aside() {
            return;
        }
        // Picked up, petted…: done dancing; it starts again once let be.
        if quiet || !ours || (state != PetState::Action && !self.music_through(state)) {
            return self.stop_music(host);
        }
        let dance = dancing.as_ref().and_then(|dancing| self.dances.get(&dancing.id)).cloned();
        let (Some(dancing), Some(dance)) = (dancing, dance) else {
            // Posing proudly till the tempo is found, and looping the pose; to talk a long
            // while (not music), it falls asleep, woken as ever.
            self.sway_head(delta);
            let posed = self.musical.talk_since.map(|since| now - since.max(self.musical.posed_at));
            if self.settings.music == ToMusic::Dance && self.music.tempo_found(now) {
                self.music_step();
            } else if posed.is_some_and(|posed| posed >= POSED_SLEEP) && now - self.musical.asked_to_sleep_at >= 1.0 {
                // Asked once a second: it is let sleep only once the user has not typed,
                // clicked or petted it for as long.
                self.musical.asked_to_sleep_at = now;
                host.fall_asleep(POSED_SLEEP);
            }
            return;
        };
        // Talk now, not music, or only to sway its head to it now: back to posing proudly.
        if self.music.kind == Sound::Speech || (self.settings.music == ToMusic::Sway && !facing_away) {
            return self.music_step();
        }
        if !self.player.is_current(&dance.clip) {
            return;
        }
        let speed = if self.music.bpm > 0.0 { self.music.bpm / dancing.bpm } else { 1.0 };
        self.player.set_speed(&dance.clip, speed);
        let step = self.musical.behind * eased(delta, CATCH_UP_LAG);
        self.musical.behind -= step;
        self.player.shift(&dance.clip, step);
        // Nearly round: into another round, which way it should go, or another dance,
        // cross-faded. Handed over right where it faces as it began (the hips go straight
        // into the next, the rest fading in after), just short of its end at the latest,
        // before it would go round by itself.
        if !dancing.ending && self.player.time_of(&dance.clip) >= dance.hand_over.min(dance.clip.duration - 0.1 * speed) {
            self.musical.doing = Some(Doing::Dancing(Dancing { ending: true, rounds: dancing.rounds + 1, ..dancing }));
            self.music_step();
        }
    }

    /// What is heard now.
    pub fn heard(&mut self, ms: f64, heard: Heard, host: &mut impl Host) {
        self.advance(ms, host);
        let now = self.clock.elapsed;
        self.music.hear(heard, now);
        // Talk on end: broken off by music, not by a pause between sentences (quiet a
        // while, the pose ends anyway).
        match heard.kind {
            Sound::Music => self.musical.talk_since = None,
            Sound::Speech => {
                self.musical.talk_since.get_or_insert(now);
            }
            Sound::Unknown => {}
        }
        if heard.beat {
            self.on_beat();
        }
    }

    /// A beat falls: the dance is nudged towards it, its own beats on the music's.
    fn on_beat(&mut self) {
        let proud = &self.motions.proud;
        if self.musical.poses() && self.settings.music == ToMusic::Sway && self.music.kind == Sound::Music && self.player.is_current(proud) {
            if let Some(beats) = self.musical.sway.beats {
                self.musical.sway.behind = -sway_slip(self.player.time(), beats) * CATCH_UP;
            }
            return;
        }
        let Some(dancing) = self.musical.dancing() else { return };
        let Some(dance) = self.dances.get(&dancing.id).filter(|dance| self.player.is_current(&dance.clip)) else { return };
        let period = 60.0 / dancing.bpm;
        let phase = self.player.time_of(&dance.clip) % period;
        let slip = if phase > period / 2.0 { phase - period } else { phase };
        self.musical.behind = -slip * CATCH_UP;
    }

    /// Posing proudly to music, the arms stay crossed: its sway goes round, the pose
    /// never let go of.
    pub(super) fn hold_pose(&mut self) {
        if self.musical.poses() && self.player.is_current(&self.motions.proud) && self.player.time() > PROUD_HOLD.0 {
            self.player.rewind(PROUD_HOLD.1);
        }
    }
}
