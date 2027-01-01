//! Swaying the head to music, arms crossed: which sway goes with a tempo, and
//! how far off the beat it is. The proud pose's motion sways the head; played
//! faster or slower, it keeps the music's time.

/// One sway in the motion, to one side and to the other, in seconds; and when
/// in it the head is furthest to a side the first time.
pub const SWAY_ROUND: f64 = 2.5;
pub const SWAY_TURN: f64 = SWAY_ROUND / 4.0;
/// A sway as long as this, in seconds, looks best: easy, not frantic.
const LIKED: f64 = 1.9;
/// Going at one number of beats a sway, it changes to the other only once that
/// comes this many times nearer to what looks best: a tempo on the edge must
/// not have it change to and fro.
const STICK: f64 = 1.25;

/// How many beats of music at `bpm` one sway takes, 2 or 4: a turn of the head
/// on each beat, or on every other one if the music is quick. `was`: as it is
/// now, if it sways to a tempo already.
pub fn sway_beats(bpm: f64, was: Option<f64>) -> f64 {
    let off = |beats: f64| (beats * 60.0 / bpm / LIKED).ln().abs();
    let best = if off(2.0) <= off(4.0) { 2.0 } else { 4.0 };
    match was {
        Some(was) if was != best && off(was) < off(best) + STICK.ln() => was,
        _ => best,
    }
}

/// How fast the motion plays for one sway to take `beats` beats at `bpm`.
pub fn sway_speed(bpm: f64, beats: f64) -> f64 {
    SWAY_ROUND / (beats * 60.0 / bpm)
}

/// A beat falls, the motion `time` seconds in: how far past the nearest of its
/// own beats it is (before it: less than 0), in seconds of the motion. Its own
/// beats are where the head is furthest to a side and, four to a sway, halfway
/// between too.
pub fn sway_slip(time: f64, beats: f64) -> f64 {
    let step = SWAY_ROUND / beats;
    let past = (time - SWAY_TURN) / step;
    // Halves up, as JavaScript rounds.
    (past - (past + 0.5).floor()) * step
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} is not {b}");
    }

    #[test]
    fn a_turn_on_each_beat_or_on_every_other_one_to_quick_music() {
        assert_eq!(sway_beats(70.0, None), 2.0);
        assert_eq!(sway_beats(150.0, None), 4.0);
    }

    #[test]
    fn a_tempo_on_the_edge_does_not_have_it_change_to_and_fro() {
        for bpm in [86.0, 88.0, 90.0, 92.0, 94.0] {
            assert_eq!(sway_beats(bpm, Some(2.0)), 2.0);
            assert_eq!(sway_beats(bpm, Some(4.0)), 4.0);
        }
        assert_eq!(sway_beats(150.0, Some(2.0)), 4.0);
        assert_eq!(sway_beats(60.0, Some(4.0)), 2.0);
    }

    #[test]
    fn a_sway_takes_as_long_as_its_beats() {
        near(SWAY_ROUND / sway_speed(120.0, 4.0), 2.0);
        near(SWAY_ROUND / sway_speed(60.0, 2.0), 2.0);
    }

    #[test]
    fn slips_are_counted_from_the_nearest_of_its_own_beats() {
        for beats in [2.0, 4.0] {
            near(sway_slip(SWAY_TURN, beats), 0.0);
            near(sway_slip(SWAY_TURN + SWAY_ROUND / 2.0, beats), 0.0);
            near(sway_slip(SWAY_TURN + 0.1, beats), 0.1);
            near(sway_slip(SWAY_TURN - 0.1, beats), -0.1);
        }
    }
}
