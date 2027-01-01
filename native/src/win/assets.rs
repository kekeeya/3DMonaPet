//! What the program carries inside it: the model, its motions and its dances.

use crate::pet::MotionFile;
use serde_json::Value;

pub static MODEL: &[u8] = include_bytes!("../../../app/src-tauri/models/mona.vrm");
pub static TRAY: &[u8] = include_bytes!("../../../app/src-tauri/icons/tray.png");

include!(concat!(env!("OUT_DIR"), "/motions.rs"));

/// A motion, by its file among the app's; nothing if there is none.
pub fn motion(file: &str) -> &'static [u8] {
    MOTIONS.iter().find(|(name, _)| *name == file).map_or(&[], |&(_, bytes)| bytes)
}

fn list(json: &str) -> Vec<Value> {
    serde_json::from_str(json).unwrap_or_default()
}

pub fn motions() -> Vec<MotionFile> {
    let one = |m: &Value| Some(MotionFile { name: m["name"].as_str()?.into(), owns_gaze: m["ownsGaze"].as_bool()? });
    list(include_str!("../../../assets/motions/index.json")).iter().filter_map(one).collect()
}

/// The dances, each with how many beats a minute it is danced to.
pub fn dances() -> Vec<(String, f64)> {
    let one = |d: &Value| Some((d["file"].as_str()?.to_string(), d["bpm"].as_f64()?));
    list(include_str!("../../../assets/dances/index.json")).iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_there_is_to_do_is_inside() {
        assert_eq!(motions().len(), 7);
        assert!(motions().iter().all(|m| !motion(&format!("motions/{}.vrma", m.name)).is_empty()));
        assert!(dances().len() > 50 && dances().iter().all(|(file, bpm)| *bpm > 0.0 && !motion(&format!("dances/{file}")).is_empty()));
        assert!(!motion("imported/falling-idle.vrma").is_empty());
    }
}
