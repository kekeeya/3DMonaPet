//! Shortcuts: kept as `Ctrl+Alt+KeyM` (the key by its place on the keyboard, as a
//! web page tells it), shown as Ctrl+Alt+M, or ⌃⌥M on a Mac, and read off the keys pressed.

use super::settings::Shortcuts;

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Visible,
    ClickThrough,
    Sit,
    Music,
}

impl Action {
    pub const ALL: [Action; 4] = [Action::Visible, Action::ClickThrough, Action::Sit, Action::Music];

    pub fn of(self, keys: &Shortcuts) -> Option<&str> {
        match self {
            Action::Visible => &keys.visible,
            Action::ClickThrough => &keys.click_through,
            Action::Sit => &keys.sit,
            Action::Music => &keys.music,
        }
        .as_deref()
    }

    pub fn set(self, keys: &mut Shortcuts, key: Option<String>) {
        *match self {
            Action::Visible => &mut keys.visible,
            Action::ClickThrough => &mut keys.click_through,
            Action::Sit => &mut keys.sit,
            Action::Music => &mut keys.music,
        } = key;
    }
}

/// The modifiers of a shortcut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

/// `Ctrl+Alt+KeyM`: its modifiers and its key's place. None if it is not one that
/// could be a shortcut: a key anyone types needs Ctrl, Alt or Win with it.
pub fn parse(shortcut: &str) -> Option<(Modifiers, &str)> {
    let mut modifiers = Modifiers::default();
    let (before, key) = shortcut.rsplit_once('+').unwrap_or(("", shortcut));
    for modifier in before.split('+').filter(|m| !m.is_empty()) {
        match modifier {
            "Ctrl" => modifiers.ctrl = true,
            "Alt" => modifiers.alt = true,
            "Shift" => modifiers.shift = true,
            "Cmd" => modifiers.win = true,
            _ => return None,
        }
    }
    let typed = !(modifiers.ctrl || modifiers.alt || modifiers.win);
    (!key.is_empty() && !(typed && !is_function_key(key))).then_some((modifiers, key))
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('F').is_some_and(|n| n.parse::<u32>().is_ok_and(|n| (1..=12).contains(&n)))
}

/// The scan code of a key, by its place on the keyboard.
const ROWS: [(u32, &[&str]); 8] = [
    (0x02, &["Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0", "Minus", "Equal"]),
    (0x0F, &["Tab", "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP", "BracketLeft", "BracketRight", "Enter"]),
    (0x1E, &["KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote", "Backquote"]),
    (0x2B, &["Backslash", "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM", "Comma", "Period", "Slash"]),
    (0x39, &["Space"]),
    (0x3B, &["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10"]),
    (0x57, &["F11", "F12"]),
    (0xE047, &["Home", "ArrowUp"]),
];
const OTHERS: [(&str, u32); 3] = [("ArrowLeft", 0xE04B), ("ArrowRight", 0xE04D), ("ArrowDown", 0xE050)];

pub fn scan_code(key: &str) -> Option<u32> {
    let in_rows = ROWS.iter().find_map(|(first, row)| row.iter().position(|name| *name == key).map(|i| first + i as u32));
    in_rows.or_else(|| OTHERS.iter().find(|(name, _)| *name == key).map(|&(_, code)| code))
}

/// The key with a scan code, if it can be in a shortcut.
pub fn key_at(code: u32) -> Option<&'static str> {
    let in_rows = ROWS.iter().find_map(|(first, row)| code.checked_sub(*first).and_then(|i| row.get(i as usize)).copied());
    in_rows.or_else(|| OTHERS.iter().find(|(_, own)| *own == code).map(|&(name, _)| name))
}

/// The signs a Mac has for keys, and Windows has names for.
#[cfg(target_os = "macos")]
const SIGNS: [(&str, &str); 8] = [("Ctrl", "⌃"), ("Alt", "⌥"), ("Shift", "⇧"), ("Cmd", "⌘"), ("Enter", "↩"), ("Tab", "⇥"), ("Space", "␣"), ("Home", "↖")];
#[cfg(not(target_os = "macos"))]
const SIGNS: [(&str, &str); 1] = [("Cmd", "Win")];
/// What stands between two keys.
const BETWEEN: &str = if cfg!(target_os = "macos") { "" } else { "+" };

pub fn shown(shortcut: &str) -> String {
    let part = |part: &str| -> String {
        if let Some((_, sign)) = SIGNS.iter().find(|(name, _)| *name == part) {
            return sign.to_string();
        }
        match part {
            "Equal" => "=",
            "Minus" => "-",
            "BracketLeft" => "[",
            "BracketRight" => "]",
            "Quote" => "'",
            "Semicolon" => ";",
            "Backslash" => "\\",
            "Comma" => ",",
            "Slash" => "/",
            "Period" => ".",
            "Backquote" => "`",
            "ArrowLeft" => "←",
            "ArrowRight" => "→",
            "ArrowDown" => "↓",
            "ArrowUp" => "↑",
            other => other.strip_prefix("Key").or(other.strip_prefix("Digit")).unwrap_or(other),
        }
        .into()
    };
    shortcut.split('+').map(part).collect::<Vec<_>>().join(BETWEEN)
}

/// What a key pressed while a shortcut is asked for means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    /// Left as it was.
    Cancel,
    /// None any more.
    Clear,
    Shortcut(String),
    /// Nothing yet: a key no shortcut can have, or one with no modifier.
    Nothing,
}

/// `key`: its place on the keyboard, none for one that no shortcut can have.
pub fn pressed(key: Option<&str>, escape: bool, delete: bool, held: Modifiers) -> Pressed {
    if held == Modifiers::default() {
        if escape {
            return Pressed::Cancel;
        }
        if delete {
            return Pressed::Clear;
        }
    }
    let Some(key) = key else { return Pressed::Nothing };
    let names = [(held.ctrl, "Ctrl+"), (held.alt, "Alt+"), (held.shift, "Shift+"), (held.win, "Cmd+")];
    let shortcut = names.iter().filter(|(on, _)| *on).map(|(_, name)| *name).chain([key]).collect::<String>();
    if parse(&shortcut).is_some() { Pressed::Shortcut(shortcut) } else { Pressed::Nothing }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers { ctrl: false, alt: false, shift: false, win: false };

    #[test]
    fn parses_modifiers_and_key() {
        assert_eq!(parse("Ctrl+Alt+KeyM"), Some((Modifiers { ctrl: true, alt: true, ..NONE }, "KeyM")));
        assert_eq!(parse("Shift+Cmd+F5"), Some((Modifiers { shift: true, win: true, ..NONE }, "F5")));
    }

    #[test]
    fn a_key_anyone_types_is_no_shortcut() {
        for no in ["KeyM", "Shift+KeyM", "Ctrl+", "Hyper+KeyM"] {
            assert_eq!(parse(no), None);
        }
        assert!(parse("F5").is_some());
    }

    #[test]
    fn the_default_shortcuts_are_real_keys() {
        for action in Action::ALL {
            let keys = Shortcuts::default();
            assert!(scan_code(parse(action.of(&keys).unwrap()).unwrap().1).is_some());
        }
    }

    #[test]
    fn keys_go_by_their_place() {
        assert_eq!((scan_code("KeyM"), scan_code("KeyP"), scan_code("Digit0"), scan_code("Slash")), (Some(0x32), Some(0x19), Some(0x0B), Some(0x35)));
        assert_eq!((scan_code("Enter"), scan_code("Backquote"), scan_code("F12"), scan_code("ArrowUp")), (Some(0x1C), Some(0x29), Some(0x58), Some(0xE048)));
        assert_eq!(scan_code("Escape"), None);
        for (first, row) in ROWS {
            for (i, key) in row.iter().enumerate() {
                assert_eq!(key_at(first + i as u32), Some(*key));
            }
        }
        assert_eq!((key_at(0x01), key_at(0x0E), key_at(0x1D), key_at(0x2A), key_at(0xE04B)), (None, None, None, None, Some("ArrowLeft")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn are_shown_as_a_mac_shows_them() {
        assert_eq!(shown("Ctrl+Alt+KeyM"), "⌃⌥M");
        assert_eq!(shown("Shift+Cmd+Digit1"), "⇧⌘1");
        assert_eq!(shown("Ctrl+Space"), "⌃␣");
        assert_eq!(shown("Alt+ArrowUp"), "⌥↑");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn are_shown_as_windows_shows_them() {
        assert_eq!(shown("Ctrl+Alt+KeyM"), "Ctrl+Alt+M");
        assert_eq!(shown("Shift+Cmd+Digit1"), "Shift+Win+1");
        assert_eq!(shown("Ctrl+Space"), "Ctrl+Space");
        assert_eq!(shown("Alt+ArrowUp"), "Alt+↑");
    }

    #[test]
    fn are_read_off_the_keys_pressed() {
        let held = Modifiers { ctrl: true, alt: true, ..NONE };
        assert_eq!(pressed(Some("KeyM"), false, false, held), Pressed::Shortcut("Ctrl+Alt+KeyM".into()));
        assert_eq!(pressed(Some("F5"), false, false, NONE), Pressed::Shortcut("F5".into()));
        assert_eq!(pressed(None, false, false, held), Pressed::Nothing);
        assert_eq!(pressed(Some("KeyM"), false, false, NONE), Pressed::Nothing);
        assert_eq!(pressed(Some("KeyM"), false, false, Modifiers { shift: true, ..NONE }), Pressed::Nothing);
        assert_eq!(pressed(None, true, false, NONE), Pressed::Cancel);
        assert_eq!(pressed(None, false, true, NONE), Pressed::Clear);
    }
}
