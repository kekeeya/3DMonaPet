//! Chance: numbers from 0 up to 1.

use std::cell::Cell;

thread_local! {
    static STATE: Cell<u32> = Cell::new(seed());
}

fn seed() -> u32 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    since.subsec_nanos() ^ (since.as_secs() as u32).rotate_left(16)
}

/// Starts the numbers on this thread afresh from `seed`: the same ones follow.
pub fn start_from(seed: u32) {
    STATE.set(seed);
}

pub fn random() -> f64 {
    let state = STATE.get().wrapping_add(0x6D2B_79F5);
    STATE.set(state);
    let mut t = (state ^ (state >> 15)).wrapping_mul(1 | state);
    t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
    f64::from(t ^ (t >> 14)) / 4_294_967_296.0
}

/// From `least` up to `most`.
pub fn within([least, most]: [f64; 2]) -> f64 {
    least + random() * (most - least)
}
