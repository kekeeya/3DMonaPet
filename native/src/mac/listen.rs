//! Music mode: listens to whatever the computer plays and tells the pet how
//! loud it is, its tempo, and each beat as it falls, to dance to.
//! The beat is aubio's (GPL-3.0, as this app is); whether it is music, or
//! someone talking, Google's YAMNet's (Apache-2.0, see `models/`); the sound
//! comes from the system (see `audio`), only while music mode is on.

use super::audio::SystemAudio;
use super::home::{self, Word};
use crate::pet::music::{Heard, Sound};
use aubio::{OnsetMode, Tempo};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Samples aubio looks at at once, and steps by.
const WINDOW: usize = 1024;
const HOP: usize = 512;
/// Loudness (root mean square) above which there is something to hear, and
/// how far back it is measured.
const SOUND: f32 = 0.004;
const LOUDNESS_OVER: Duration = Duration::from_millis(500);
/// Quiet this long, a new piece starts afresh: its tempo found anew.
const FRESH_AFTER: Duration = Duration::from_secs(2);
/// Quiet this long, listening rests till there is something to hear again: by
/// then the pet has let go of the music too.
const REST_AFTER: Duration = Duration::from_secs(8);
/// Never more than so many samples (ten seconds) behind, should analysis stall.
const MOST_BEHIND: usize = 480_000;
/// How often the pet is told how things stand, beats aside.
const TELL_EVERY: Duration = Duration::from_millis(250);

/// What YAMNet takes: a second at 16 kHz, looked at every half second.
const CLASSIFY_RATE: f64 = 16_000.0;
const CLASSIFY_WINDOW: usize = 15_360;
const CLASSIFY_EVERY: Duration = Duration::from_millis(480);
/// Told apart, every other look will do: still nothing goes unheard.
const SETTLED_LOOKS: u32 = 2;
/// Quiet this long, the model (some 20 MB) is let go of till it is needed.
const KEEP_MODEL: Duration = Duration::from_secs(60);
/// YAMNet's classes for music (music, singing, song, rapping) and for talk
/// (speech, conversation).
const MUSIC_CLASSES: [usize; 4] = [132, 24, 261, 31];
const SPEECH_CLASSES: [usize; 2] = [0, 2];
/// How fast the scores are eased, a share a look (about 1.5 s to settle), and
/// what makes music, or talk alone.
const CLASSIFY_EASE: f32 = 0.3;
const MUSIC_FROM: f32 = 0.3;
const SPEECH_FROM: f32 = 0.5;
const SPEECH_MUSIC_UNDER: f32 = 0.2;

/// What has come in and is yet to be looked at, and whether to go on.
#[derive(Default)]
struct Ear {
    samples: Mutex<Vec<f32>>,
    more: Condvar,
    stop: AtomicBool,
    /// Nothing to hear for a while: only sound is taken in, not silence.
    resting: AtomicBool,
}

impl Ear {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Takes in what the system plays, on the system's own audio thread.
    fn hear(&self, mono: &[f32]) {
        if self.resting.load(Ordering::Relaxed) && mono.iter().all(|&x| x == 0.0) {
            return;
        }
        let mut samples = self.samples.lock().unwrap();
        let room = MOST_BEHIND.saturating_sub(samples.len());
        samples.extend_from_slice(&mono[..mono.len().min(room)]);
        drop(samples);
        self.more.notify_one();
    }

    /// Waits for something to come in and puts it into `into`: nothing, if
    /// nothing has for a while (however long, resting) or it is over.
    fn next(&self, into: &mut Vec<f32>) {
        into.clear();
        let resting = self.resting.load(Ordering::Relaxed);
        let mut samples = self.samples.lock().unwrap();
        while samples.is_empty() && !self.stopped() {
            if resting {
                samples = self.more.wait(samples).unwrap();
            } else {
                let (woken, waited) = self.more.wait_timeout(samples, LOUDNESS_OVER).unwrap();
                samples = woken;
                if waited.timed_out() {
                    break;
                }
            }
        }
        std::mem::swap(&mut *samples, into);
    }

    fn finish(&self) {
        // Under the lock: not between a look at it and the wait.
        let _samples = self.samples.lock().unwrap();
        self.stop.store(true, Ordering::Relaxed);
        self.more.notify_all();
    }
}

/// The sound, what takes it in, and the thread telling music from talk.
type Listening = (SystemAudio, Arc<Ear>, std::thread::Thread);
static LISTENING: Mutex<Option<Listening>> = Mutex::new(None);
/// When something was last heard playing, loud enough.
static HEARD_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// Heard this lately, it is still playing: a soft bar, or a breath between
/// lines, is not the end of it.
const STILL_PLAYING: Duration = Duration::from_secs(3);

/// Music (not talk) is playing, as last told apart.
static HEARING_MUSIC: AtomicBool = AtomicBool::new(false);

/// Whether music (not talk, nor quiet) is playing now.
pub fn hearing_music() -> bool {
    HEARING_MUSIC.load(Ordering::Relaxed) && sounding()
}

/// Seconds since something was last heard playing, if ever (in music mode).
pub fn quiet_for() -> Option<f64> {
    HEARD_AT.lock().unwrap().map(|at| at.elapsed().as_secs_f64())
}

/// Whether music mode hears something playing now, or did a moment ago.
pub fn sounding() -> bool {
    HEARD_AT.lock().unwrap().is_some_and(|at| at.elapsed() < STILL_PLAYING)
}
/// Whether music mode is wanted on, and how often that has changed: a start
/// that finishes after a later change is let go of.
static WANTED: Mutex<(bool, u64)> = Mutex::new((false, 0));

/// Whether the listening begun as the `generation`th is still wanted; it stays so for as
/// long as what is returned is held.
fn still_wanted(generation: u64) -> Option<MutexGuard<'static, (bool, u64)>> {
    let wanted = WANTED.lock().unwrap();
    (*wanted == (true, generation)).then_some(wanted)
}

/// Starts or stops listening. Starting is done on a thread of its own, never
/// holding anything else up.
pub fn set(on: bool) {
    let (generation, over) = {
        let mut wanted = WANTED.lock().unwrap();
        if wanted.0 == on {
            return;
        }
        *wanted = (on, wanted.1 + 1);
        if !on {
            // The last word of it: what still goes on listening says nothing after this.
            *HEARD_AT.lock().unwrap() = None;
            HEARING_MUSIC.store(false, Ordering::Relaxed);
            home::tell(Word::Heard(Heard::default()));
        }
        (wanted.1, LISTENING.lock().unwrap().take())
    };
    if let Some((audio, ear, classifier)) = over {
        ear.finish();
        classifier.unpark();
        // A device that is going, or waking, can take seconds to let go of: not for the
        // pet, nor its windows, to wait for.
        std::thread::spawn(move || drop(audio));
    }
    if on {
        std::thread::spawn(move || start(generation));
    }
}

fn start(generation: u64) {
    let ear = Arc::new(Ear::default());
    let hearing = ear.clone();
    let audio = SystemAudio::start(Box::new(move |mono: &[f32]| hearing.hear(mono)));
    let audio = match audio {
        Ok(audio) => audio,
        Err(e) => return eprintln!("MonaPet: cannot listen to what plays: {e}"),
    };
    // Turned off, or off and on again, meanwhile: this one is not wanted.
    let Some(_wanted) = still_wanted(generation) else { return };
    let kind = Arc::new(Mutex::new(Sound::Unknown));
    let heard = Arc::new(Mutex::new(Vec::<f32>::new()));
    let rate = audio.rate;
    let (listening, gathered, telling) = (ear.clone(), heard.clone(), kind.clone());
    let classifier = std::thread::spawn(move || classify(generation, rate, &gathered, &listening, &telling)).thread().clone();
    let (listening, waking) = (ear.clone(), classifier.clone());
    std::thread::spawn(move || analyse(generation, rate as u32, &listening, &kind, &heard, &waking));
    *LISTENING.lock().unwrap() = Some((audio, ear, classifier));
}

type Model = tract_onnx::prelude::TypedRunnableModel<tract_onnx::prelude::TypedModel>;

fn load_model() -> tract_onnx::prelude::TractResult<Model> {
    use tract_onnx::prelude::*;
    static MODEL: &[u8] = include_bytes!("../../../app/src-tauri/models/yamnet.onnx");
    tract_onnx::onnx()
        .model_for_read(&mut std::io::Cursor::new(MODEL))?
        .with_input_fact(0, f32::fact([CLASSIFY_WINDOW]).into())?
        .into_optimized()?
        .into_runnable()
}

/// Tells music from talk, every half second, from what `heard` has gathered
/// (at `rate`), into `kind`.
fn classify(generation: u64, rate: f64, heard: &Mutex<Vec<f32>>, ear: &Ear, kind: &Mutex<Sound>) {
    use tract_onnx::prelude::*;
    let mut model: Option<Model> = None;
    let mut fresh: Vec<f32> = Vec::new();
    // The last second, at 16 kHz.
    let mut window: std::collections::VecDeque<f32> = std::collections::VecDeque::with_capacity(CLASSIFY_WINDOW);
    let step = rate / CLASSIFY_RATE;
    let mut along = 0.0;
    let (mut music, mut speech) = (0.0f32, 0.0f32);
    let mut looks = 1;
    while !ear.stopped() {
        // Nothing playing: nothing to tell apart till woken by a sound.
        if !sounding() {
            // What comes next is told afresh, not taken for more of the last.
            window.clear();
            (music, speech, looks) = (0.0, 0.0, 1);
            *kind.lock().unwrap() = Sound::Unknown;
            match still_wanted(generation) {
                Some(_wanted) => HEARING_MUSIC.store(false, Ordering::Relaxed),
                None => break,
            }
            if model.is_some() {
                std::thread::park_timeout(KEEP_MODEL);
                if !sounding() {
                    model = None;
                }
            } else {
                std::thread::park();
            }
            continue;
        }
        if model.is_none() {
            match load_model() {
                Ok(loaded) => model = Some(loaded),
                Err(e) => return eprintln!("MonaPet: cannot tell music from talk: {e}"),
            }
        }
        let Some(model) = &model else { continue };
        std::thread::sleep(CLASSIFY_EVERY * looks);
        fresh.clear();
        std::mem::swap(&mut *heard.lock().unwrap(), &mut fresh);
        // Down to 16 kHz: each new sample the average of those it stands for.
        let mut i = along;
        while (i + step) as usize <= fresh.len() {
            let (from, to) = (i as usize, ((i + step) as usize).max(i as usize + 1));
            window.push_back(fresh[from..to.min(fresh.len())].iter().sum::<f32>() / (to - from) as f32);
            if window.len() > CLASSIFY_WINDOW {
                window.pop_front();
            }
            i += step;
        }
        along = i - fresh.len() as f64;
        if window.len() < CLASSIFY_WINDOW {
            continue;
        }
        let input: Tensor = tract_ndarray::Array1::from_iter(window.iter().copied()).into();
        let Ok(out) = model.run(tvec!(input.into())) else { continue };
        let Ok(scores) = out[0].to_array_view::<f32>() else { continue };
        let row = scores.index_axis(tract_ndarray::Axis(0), 0);
        let now_music = MUSIC_CLASSES.iter().map(|&c| row[c]).fold(0.0, f32::max);
        let now_speech = SPEECH_CLASSES.iter().map(|&c| row[c]).fold(0.0, f32::max);
        let ease = 1.0 - (1.0 - CLASSIFY_EASE).powi(looks as i32);
        music += (now_music - music) * ease;
        speech += (now_speech - speech) * ease;
        let now = if music >= MUSIC_FROM {
            Sound::Music
        } else if speech >= SPEECH_FROM && music < SPEECH_MUSIC_UNDER {
            Sound::Speech
        } else {
            Sound::Unknown
        };
        looks = if now == Sound::Unknown { 1 } else { SETTLED_LOOKS };
        *kind.lock().unwrap() = now;
        let Some(_wanted) = still_wanted(generation) else { break };
        HEARING_MUSIC.store(now == Sound::Music, Ordering::Relaxed);
    }
}

fn analyse(generation: u64, rate: u32, ear: &Ear, kind: &Mutex<Sound>, gathered: &Mutex<Vec<f32>>, classifier: &std::thread::Thread) {
    let fresh = || Tempo::new(OnsetMode::SpecFlux, WINDOW, HOP, rate).ok();
    let Some(mut tempo) = fresh() else { return };
    let mut incoming = Vec::new();
    let mut pending: Vec<f32> = Vec::new();
    // Loudness of each step lately, newest last.
    let mut loudness: std::collections::VecDeque<f32> = Default::default();
    let steps_over = (LOUDNESS_OVER.as_secs_f64() * f64::from(rate) / HOP as f64).ceil() as usize;
    let mut loud_at = Instant::now() - FRESH_AFTER;
    let mut told_at = Instant::now();
    let mut sounded = false;
    loop {
        ear.next(&mut incoming);
        if ear.stopped() {
            break;
        }
        if incoming.is_empty() {
            // The system hands on nothing at all: as good as silence.
            loudness.iter_mut().for_each(|level| *level = 0.0);
        }
        {
            // Handed on to be told music from talk: the last two seconds,
            // should that stall; quiet, only the last half.
            let mut gathered = gathered.lock().unwrap();
            let most = rate as usize * 2 / if sounding() { 1 } else { 4 };
            gathered.extend_from_slice(&incoming);
            let over = gathered.len().saturating_sub(most);
            gathered.drain(..over);
        }
        pending.extend_from_slice(&incoming);
        let mut beat = false;
        let mut steps = pending.chunks_exact(HOP);
        for step in &mut steps {
            loudness.push_back((step.iter().map(|x| x * x).sum::<f32>() / HOP as f32).sqrt());
            if loudness.len() > steps_over {
                loudness.pop_front();
            }
            if tempo.do_result(step).unwrap_or(0.0) > 0.0 {
                beat = true;
            }
        }
        let done = pending.len() - steps.remainder().len();
        pending.drain(..done);
        let level = loudness.iter().sum::<f32>() / loudness.len().max(1) as f32;
        let sound = level > SOUND;
        if sound {
            let Some(_wanted) = still_wanted(generation) else { break };
            *HEARD_AT.lock().unwrap() = Some(Instant::now());
        }
        if sound && !sounded {
            classifier.unpark();
        }
        sounded = sound;
        if sound {
            loud_at = Instant::now();
        } else if loud_at.elapsed() > FRESH_AFTER {
            // A new piece, when one comes, starts afresh.
            if tempo.get_bpm() > 0.0 {
                if let Some(new) = fresh() {
                    tempo = new;
                }
            }
        }
        let heard = Heard { kind: if sound { *kind.lock().unwrap() } else { Sound::Unknown }, sound, bpm: if sound { f64::from(tempo.get_bpm()) } else { 0.0 }, beat: beat && sound };
        if heard.beat || told_at.elapsed() >= TELL_EVERY {
            told_at = Instant::now();
            let Some(_wanted) = still_wanted(generation) else { break };
            home::tell(Word::Heard(heard));
        }
        let rest = !sound && loud_at.elapsed() > REST_AFTER;
        if rest && !ear.resting.load(Ordering::Relaxed) {
            // As if silent all along, when there is something to hear again.
            loudness.iter_mut().for_each(|level| *level = 0.0);
            gathered.lock().unwrap().clear();
        }
        ear.resting.store(rest, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn however_much_comes_at_once_no_more_than_ten_seconds_are_kept() {
        let ear = Ear::default();
        ear.hear(&[0.1; 1000]);
        ear.hear(&vec![0.1; 3 * MOST_BEHIND]);
        ear.hear(&[0.1; 1000]);
        let mut got = Vec::new();
        ear.next(&mut got);
        assert_eq!(got.len(), MOST_BEHIND);
        ear.hear(&[0.1; 1000]);
        ear.next(&mut got);
        assert_eq!(got.len(), 1000);
    }

    #[test]
    fn what_was_begun_before_a_later_change_is_not_wanted() {
        let was = WANTED.lock().unwrap().1;
        *WANTED.lock().unwrap() = (true, was + 1);
        assert!(still_wanted(was + 1).is_some() && still_wanted(was).is_none());
        *WANTED.lock().unwrap() = (false, was + 2);
        assert!(still_wanted(was + 1).is_none() && still_wanted(was + 2).is_none());
    }
}
