//! The keys that work whatever app is in front: having the system listen for them, by
//! Carbon's hot keys, still its own way to hear one key from any app without the
//! user's leave to hear them all. All on the main thread.

use super::{app, sys};
use crate::app::keys::{self, Action};
use crate::app::settings::Shortcuts;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(target: *mut c_void, handler: Handler, count: usize, types: *const EventType, context: *mut c_void, made: *mut *mut c_void) -> i32;
    fn GetEventParameter(event: *mut c_void, name: u32, kind: u32, found: *mut u32, size: usize, given: *mut usize, data: *mut c_void) -> i32;
    fn RegisterEventHotKey(key: u32, modifiers: u32, id: HotKeyId, target: *mut c_void, options: u32, made: *mut *mut c_void) -> i32;
    fn UnregisterEventHotKey(hot_key: *mut c_void) -> i32;
}

const fn four(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

const SIGNATURE: u32 = four(b"Mona");

/// One the app is told of, until dropped.
struct HotKey(*mut c_void);

impl HotKey {
    /// None where there is no such key, or another app has it.
    fn register(action: Action, shortcut: &str) -> Option<HotKey> {
        let (held, key) = keys::parse(shortcut)?;
        let code = sys::key_code(key)?;
        if !handles() {
            return None;
        }
        // `cmdKey`, `shiftKey`, `optionKey` and `controlKey`.
        let held = [(held.win, 0x100), (held.shift, 0x200), (held.alt, 0x800), (held.ctrl, 0x1000)];
        let held = held.iter().filter(|(on, _)| *on).fold(0, |all, (_, bit)| all | bit);
        let id = HotKeyId { signature: SIGNATURE, id: action as u32 + 1 };
        let mut made = std::ptr::null_mut();
        // SAFETY: registers one key for this app; what is made is let go of on drop.
        let status = unsafe { RegisterEventHotKey(code.into(), held, id, GetApplicationEventTarget(), 0, &mut made) };
        (status == 0 && !made.is_null()).then_some(HotKey(made))
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        // SAFETY: registered above, and let go of just this once.
        unsafe { UnregisterEventHotKey(self.0) };
    }
}

thread_local! {
    static LISTENING: RefCell<Vec<HotKey>> = const { RefCell::new(Vec::new()) };
    static HANDLED: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Has the system tell this app of its hot keys, the first time asked.
fn handles() -> bool {
    extern "C" fn handle(_: *mut c_void, event: *mut c_void, _: *mut c_void) -> i32 {
        let mut pressed = HotKeyId::default();
        // SAFETY: the event's own parameter, into room of its size.
        let status = unsafe { GetEventParameter(event, four(b"----"), four(b"hkid"), std::ptr::null_mut(), size_of::<HotKeyId>(), std::ptr::null_mut(), (&raw mut pressed).cast()) };
        if status == 0
            && pressed.signature == SIGNATURE
            && let Some(&action) = Action::ALL.iter().find(|&&action| action as u32 + 1 == pressed.id)
        {
            app::act(action);
        }
        0
    }
    HANDLED.get().unwrap_or_else(|| {
        // `kEventClassKeyboard`, `kEventHotKeyPressed`.
        let kind = EventType { class: four(b"keyb"), kind: 5 };
        // SAFETY: a handler of this app's own, there for as long as it runs.
        let handled = unsafe { InstallEventHandler(GetApplicationEventTarget(), handle, 1, &kind, std::ptr::null_mut(), std::ptr::null_mut()) == 0 };
        HANDLED.set(Some(handled));
        handled
    })
}

/// Listens for none of the shortcuts: another is asked for, and any key is to be heard.
pub fn listen_to_none() {
    LISTENING.with_borrow_mut(Vec::clear);
}

/// Listens for `keys`, and no others; notes which are not to be had, some other app
/// having them.
pub fn listen(keys: &Shortcuts) {
    // The old ones first: a new one may be the same key.
    listen_to_none();
    let mut taken = Vec::new();
    for action in Action::ALL {
        let Some(key) = action.of(keys) else { continue };
        match HotKey::register(action, key) {
            Some(made) => LISTENING.with_borrow_mut(|all| all.push(made)),
            None => taken.push(action),
        }
    }
    app::set_taken(taken);
}

/// Why a shortcut is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No shortcut at all.
    Invalid,
    /// One of the pet's others.
    Used,
    /// Another app's.
    Taken,
}

/// Gives `action` the shortcut `key`, or none. Refused, the old one stays.
pub fn set(action: Action, key: Option<String>) -> Result<(), Refused> {
    let old = app::settings().shortcuts;
    let mut keys = old.clone();
    if let Some(key) = &key {
        if keys::parse(key).is_none_or(|(_, key)| sys::key_code(key).is_none()) {
            return Err(Refused::Invalid);
        }
        if Action::ALL.iter().any(|&other| other != action && other.of(&old) == Some(key)) {
            return Err(Refused::Used);
        }
    }
    action.set(&mut keys, key);
    listen(&keys);
    if app::taken().contains(&action) {
        listen(&old);
        return Err(Refused::Taken);
    }
    app::update(|s| s.shortcuts = keys);
    Ok(())
}
