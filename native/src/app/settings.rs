//! The pet's settings, kept as JSON in the app's data folder.
//!
//! Launch at login is not here: Windows' own list of them is the truth
//! for that, so it can never disagree with them.

use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::time::Duration;

pub const SCHEMA_VERSION: u32 = 1;

/// How much bigger than it first is the pet may be, and by what steps: the
/// slider's.
pub const SCALES: (f64, f64) = (0.5, 2.0);
pub const SCALE_STEP: f64 = 0.1;

/// The window's top-left corner, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

/// What the pet does to music the computer plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Music {
    /// Dances to it.
    Dance,
    /// Arms crossed, sways its head to the beat.
    Sway,
    /// Takes no notice of it, and nothing is listened to.
    Off,
}

impl Music {
    /// What its button goes on to.
    pub fn next(self) -> Music {
        match self {
            Music::Dance => Music::Sway,
            Music::Sway => Music::Off,
            Music::Off => Music::Dance,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IconPlace {
    /// A button in the taskbar.
    Dock,
    /// An icon in the tray.
    MenuBar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Language {
    Zh,
    En,
}

/// The keys that work whatever app is in front, each as `Ctrl+Alt+KeyM` (the
/// key by its place on the keyboard); none: no such key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shortcuts {
    pub visible: Option<String>,
    pub click_through: Option<String>,
    pub sit: Option<String>,
    pub music: Option<String>,
}

impl Default for Shortcuts {
    fn default() -> Self {
        let key = |code: &str| Some(format!("Ctrl+Alt+{code}"));
        Self { visible: key("KeyM"), click_through: key("KeyP"), sit: key("KeyS"), music: key("KeyN") }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema_version: u32,
    /// How much bigger than it first is the pet is.
    pub scale: f64,
    pub always_on_top: bool,
    /// The pet cannot be dragged.
    pub lock_position: bool,
    /// The pet takes no clicks at all; only the tray, the taskbar and the
    /// shortcuts reach it.
    pub click_through: bool,
    /// The pet keeps out of sight while an app fills its screen.
    pub hide_in_full_screen: bool,
    pub music: Music,
    /// Minutes without any input before the pet falls asleep; 0 never.
    pub sleep_after_minutes: f64,
    pub shortcuts: Shortcuts,
    pub icon_place: IconPlace,
    /// The language chosen; none: the system's.
    pub language: Option<Language>,
    /// Where the pet's window, as wide as usual, was last left; none on first
    /// launch.
    pub position: Option<Position>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            scale: 1.0,
            always_on_top: true,
            lock_position: false,
            click_through: false,
            hide_in_full_screen: true,
            // To hear what plays, macOS asks the user's leave: not before the pet is told to.
            music: if cfg!(target_os = "macos") { Music::Off } else { Music::Dance },
            sleep_after_minutes: 5.0,
            shortcuts: Shortcuts::default(),
            icon_place: IconPlace::MenuBar,
            language: None,
            position: None,
        }
    }
}

/// The choices offered for falling asleep, in minutes (0: never).
pub const SLEEP_CHOICES: [f64; 5] = [1.0, 5.0, 15.0, 30.0, 0.0];

/// What is in a file, if there is one. Another program may have it for a moment (one
/// looking for viruses, or making copies): that is waited for a little.
fn read(path: &Path) -> Option<Vec<u8>> {
    for _ in 0..10 {
        match std::fs::read(path) {
            Ok(text) => return Some(text),
            Err(e) if e.kind() == ErrorKind::NotFound => return None,
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    None
}

impl Settings {
    /// Reads the settings, falling back to the defaults for a missing or
    /// unreadable file, and to the default of any field that is missing.
    pub fn load(path: &Path) -> Self {
        let Some(text) = read(path) else { return Self::default() };
        match serde_json::from_slice::<Settings>(&text) {
            Ok(settings) => settings.sanitized(),
            Err(e) => {
                eprintln!("MonaPet: ignoring unreadable settings {}: {e}", path.display());
                // Kept aside: the next save writes over them.
                let _ = std::fs::copy(path, path.with_extension("unreadable"));
                Self::default()
            }
        }
    }

    /// Writes aside and renames, so a crash mid-write never leaves half a file; and has it
    /// on the disk first, so neither does the power going.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let partial = path.with_extension("partial");
        let mut file = std::fs::File::create(&partial)?;
        file.write_all(&serde_json::to_vec_pretty(self).expect("settings serialize"))?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&partial, path)
    }

    /// Kept to what the settings window offers.
    pub fn sanitized(mut self) -> Self {
        self.schema_version = SCHEMA_VERSION;
        self.scale = if self.scale.is_finite() {
            // Rounded to the slider's steps, and to the tenth they are.
            let stepped = (self.scale.clamp(SCALES.0, SCALES.1) / SCALE_STEP).round() * SCALE_STEP;
            (stepped * 10.0).round() / 10.0
        } else {
            Settings::default().scale
        };
        if !SLEEP_CHOICES.contains(&self.sleep_after_minutes) {
            self.sleep_after_minutes = Settings::default().sleep_after_minutes;
        }
        if self.position.is_some_and(|p| !p.x.is_finite() || !p.y.is_finite()) {
            self.position = None;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("monapet-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("settings.json")
    }

    fn written(name: &str, text: &str) -> Settings {
        let path = temp_path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        Settings::load(&path)
    }

    #[test]
    fn round_trips() {
        let path = temp_path("round");
        let settings = Settings {
            scale: 1.3,
            lock_position: true,
            sleep_after_minutes: 0.0,
            position: Some(Position { x: 12.5, y: 40.0 }),
            music: Music::Sway,
            icon_place: IconPlace::Dock,
            language: Some(Language::En),
            shortcuts: Shortcuts { sit: None, ..Shortcuts::default() },
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn missing_file_gives_defaults() {
        assert_eq!(Settings::load(&temp_path("missing")), Settings::default());
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let settings = written("partial", r#"{"lockPosition":true,"shortcuts":{"visible":null}}"#);
        assert!(settings.lock_position && settings.always_on_top);
        assert_eq!(settings.sleep_after_minutes, 5.0);
        assert_eq!(settings.shortcuts, Shortcuts { visible: None, ..Shortcuts::default() });
    }

    #[test]
    fn unknown_sleep_delay_falls_back() {
        assert_eq!(written("sleep", r#"{"sleepAfterMinutes":7}"#).sleep_after_minutes, 5.0);
    }

    #[test]
    fn corrupt_file_gives_defaults() {
        assert_eq!(written("corrupt", "{not json"), Settings::default());
    }

    #[test]
    fn a_corrupt_file_is_kept_aside() {
        let path = temp_path("aside");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{not json").unwrap();
        Settings::load(&path).save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(path.with_extension("unreadable")).unwrap(), "{not json");
        assert_eq!(Settings::load(&path), Settings::default());
    }

    #[test]
    fn keeps_the_scale_on_the_slider() {
        let scale = |s: f64| Settings { scale: s, ..Settings::default() }.sanitized().scale;
        assert_eq!((scale(9.0), scale(0.1), scale(0.77)), (2.0, 0.5, 0.8));
        for size in [0.5, 1.0, 1.1, 1.3, 1.9, 2.0] {
            assert_eq!(scale(size), size);
        }
    }

    #[test]
    fn the_music_button_goes_round() {
        assert_eq!(Music::Dance.next().next().next(), Music::Dance);
    }
}
