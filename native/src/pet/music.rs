//! The music as the pet hears it: whether any sounds, what it is, and whether its
//! tempo is found.

/// Quiet this long, music is over.
pub const STOP_AFTER: f64 = 1.5;
/// Sounding this long, it has started.
const START_AFTER: f64 = 0.6;
/// The tempo is found once it has kept within this share for so long, and the
/// last beats fell this evenly (each gap within this share of theirs typically),
/// at it, or half or twice it: music, not talk.
const TEMPO_STEADY: f64 = 0.04;
const TEMPO_STEADY_FOR: f64 = 3.0;
const BEATS_TO_TRUST: usize = 6;
const BEATS_EVEN: f64 = 0.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    Music,
    Speech,
    #[default]
    Unknown,
}

/// What is heard now (see the listening).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heard {
    /// Music (or singing), someone talking, or not known yet.
    pub kind: Sound,
    pub sound: bool,
    pub bpm: f64,
    pub beat: bool,
}

pub struct Music {
    sound: bool,
    pub kind: Sound,
    /// Since when it sounds, or does not.
    pub changed_at: f64,
    pub bpm: f64,
    /// The tempo told lately, and the beats heard, with when.
    tempos: Vec<(f64, f64)>,
    beats: Vec<f64>,
}

impl Default for Music {
    fn default() -> Music {
        Music { sound: false, kind: Sound::Unknown, changed_at: f64::NEG_INFINITY, bpm: 0.0, tempos: Vec::new(), beats: Vec::new() }
    }
}

impl Music {
    pub fn hear(&mut self, heard: Heard, now: f64) {
        if heard.sound != self.sound {
            self.changed_at = now;
        }
        (self.sound, self.kind, self.bpm) = (heard.sound, heard.kind, heard.bpm);
        if heard.sound {
            self.tempos.push((now, heard.bpm));
            self.tempos.retain(|&(at, _)| now - at <= 10.0);
        } else if now - self.changed_at > STOP_AFTER {
            // Quiet a while, a new piece starts afresh.
            self.tempos.clear();
            self.beats.clear();
        }
        if heard.beat {
            self.beats.push(now);
            if self.beats.len() > 32 {
                self.beats.remove(0);
            }
        }
    }

    pub fn sounding(&self, now: f64) -> bool {
        self.sound && now - self.changed_at >= START_AFTER
    }

    pub fn quiet(&self, now: f64) -> bool {
        !self.sound && now - self.changed_at >= STOP_AFTER
    }

    pub fn tempo_found(&self, now: f64) -> bool {
        // Talk, or not known to be music yet: no tempo to dance to.
        if self.kind != Sound::Music || self.bpm <= 0.0 || self.tempos.first().is_none_or(|first| now - first.0 < TEMPO_STEADY_FOR) {
            return false;
        }
        let mut recent = self.tempos.iter().filter(|(at, _)| now - at <= TEMPO_STEADY_FOR).peekable();
        if recent.peek().is_none() || recent.any(|&(_, bpm)| bpm <= 0.0 || (bpm / self.bpm - 1.0).abs() > TEMPO_STEADY) {
            return false;
        }
        let Some(from) = self.beats.len().checked_sub(BEATS_TO_TRUST + 1) else { return false };
        let mut gaps: Vec<f64> = self.beats[from..].windows(2).map(|two| two[1] - two[0]).collect();
        gaps.sort_by(f64::total_cmp);
        let typical = gaps[gaps.len() / 2];
        if gaps.iter().any(|gap| (gap / typical - 1.0).abs() > BEATS_EVEN) {
            return false;
        }
        // The beats' own pace agrees with the tempo, or half or twice it.
        [0.5, 1.0, 2.0].iter().any(|k| ((60.0 / typical) / (self.bpm * k) - 1.0).abs() <= BEATS_EVEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hears `seconds` of music with a beat every `gap` seconds.
    fn hear(kind: Sound, bpm: f64, gap: f64, seconds: f64) -> Music {
        let mut music = Music::default();
        let mut next = 0.0;
        for i in 0..(seconds * 40.0) as u32 {
            let now = f64::from(i) / 40.0;
            let beat = now >= next;
            next += if beat { gap } else { 0.0 };
            music.hear(Heard { kind, sound: true, bpm, beat }, now);
        }
        music
    }

    #[test]
    fn a_steady_tempo_is_found_and_only_of_music() {
        assert!(hear(Sound::Music, 120.0, 0.5, 6.0).tempo_found(6.0));
        assert!(hear(Sound::Music, 120.0, 1.0, 9.0).tempo_found(9.0));
        assert!(!hear(Sound::Speech, 120.0, 0.5, 6.0).tempo_found(6.0));
        assert!(!hear(Sound::Music, 120.0, 0.5, 2.0).tempo_found(2.0));
        assert!(!hear(Sound::Music, 120.0, 0.7, 9.0).tempo_found(9.0));
        assert!(!hear(Sound::Music, 0.0, 0.5, 6.0).tempo_found(6.0));
    }

    #[test]
    fn quiet_a_while_it_starts_afresh() {
        let mut music = hear(Sound::Music, 120.0, 0.5, 6.0);
        assert!(music.sounding(6.0) && !music.quiet(6.0));
        music.hear(Heard::default(), 6.0);
        assert!(!music.sounding(6.5) && !music.quiet(6.5) && music.quiet(7.6));
        music.hear(Heard::default(), 7.6);
        assert!(music.beats.is_empty() && music.tempos.is_empty());
    }
}
