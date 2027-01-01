//! The app as macOS has it: in the Dock or the menu bar, its menus, and what the
//! system tells it.

use super::app::{self, VERSION};
use super::home::{self, Event, Word, happened_now};
use super::{assets, hotkeys, panel, sys};
use crate::app::keys;
use crate::app::settings::{IconPlace, Language, Shortcuts};
use crate::app::words::{CREDITS, Words, words};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::RefCell;

/// How the menus and icons were last made.
#[derive(Clone, PartialEq)]
struct Shown {
    place: IconPlace,
    keys: Shortcuts,
    language: Language,
    visible: bool,
}

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
    static ICON: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: a plain object with nothing to be dropped.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MonaPetDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        /// Opened again, from the Finder or the Dock.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopened(&self, _app: &NSApplication, _windows: bool) -> bool {
            if app::is_visible() {
                panel::open();
            } else {
                app::set_visible(true);
            }
            false
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn ends_with_its_windows(&self, _app: &NSApplication) -> bool {
            false
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn restores_securely(&self, _app: &NSApplication) -> bool {
            true
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn ends(&self, _told: &NSNotification) {
            app::finish();
        }
    }

    impl Delegate {
        #[unsafe(method(toggleShown:))]
        fn toggle_shown(&self, _from: Option<&AnyObject>) {
            app::set_visible(!app::is_visible());
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _from: Option<&AnyObject>) {
            panel::open();
        }

        #[unsafe(method(showAbout:))]
        fn show_about(&self, _from: Option<&AnyObject>) {
            about();
        }

        #[unsafe(method(windowMoved:))]
        fn window_moved(&self, _told: &NSNotification) {
            happened_now(Event::Screens);
        }

        #[unsafe(method(sightChanged:))]
        fn sight_changed(&self, _told: &NSNotification) {
            happened_now(Event::Sight);
        }

        #[unsafe(method(recoloured:))]
        fn recoloured(&self, _told: &NSNotification) {
            // The app itself has yet to hear of it.
            // SAFETY: a method of this very object's, that takes one thing.
            unsafe { self.performSelector_withObject_afterDelay(sel!(recolour:), None, 0.0) };
        }

        #[unsafe(method(recolour:))]
        fn recolour(&self, _nothing: Option<&AnyObject>) {
            panel::changed();
            home::tell(Word::Recoloured);
        }

        #[unsafe(method(tidy:))]
        fn tidy(&self, _nothing: Option<&AnyObject>) {
            panel::let_go();
            sys::tidy();
        }

        #[unsafe(method(toFront:))]
        fn to_front(&self, _nothing: Option<&AnyObject>) {
            panel::to_front();
        }
    }
);

/// Has the system tell this app what it needs to know.
pub fn make() {
    let main = sys::main_thread();
    let app = NSApplication::sharedApplication(main);
    let delegate: Retained<Delegate> = {
        let made: Allocated<Delegate> = Delegate::alloc(main);
        // SAFETY: an object's plain beginning.
        unsafe { msg_send![super(made.set_ivars(())), init] }
    };
    app.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(&*delegate)));
    // SAFETY: names the system has, and methods this object has, each taking the one
    // thing; it is there as long as the app runs.
    unsafe {
        let center = NSNotificationCenter::defaultCenter();
        let hear = |what: Sel, name: &NSNotificationName| center.addObserver_selector_name_object(&delegate, what, Some(name), None);
        hear(sel!(windowMoved:), NSWindowDidMoveNotification);
        hear(sel!(windowMoved:), NSWindowDidChangeScreenNotification);
        hear(sel!(windowMoved:), NSWindowDidChangeBackingPropertiesNotification);
        hear(sel!(windowMoved:), NSApplicationDidChangeScreenParametersNotification);
        hear(sel!(sightChanged:), NSWindowDidChangeOcclusionStateNotification);
        NSDistributedNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(recoloured:), Some(ns_string!("AppleInterfaceThemeChangedNotification")), None);
    }
    DELEGATE.set(Some(delegate));
}

/// The settings changed, or whether the pet is shown.
pub fn changed() {
    as_set();
    panel::changed();
}

pub fn open_settings() {
    // Not from in the midst of the pet's own doings.
    later(sel!(openSettings:), 0.0);
}

/// Gives memory back, once a window that closes is really gone.
pub fn tidy_soon() {
    later(sel!(tidy:), 1.0);
}

fn later(what: Sel, seconds: f64) {
    DELEGATE.with_borrow(|delegate| {
        if let Some(delegate) = delegate {
            // SAFETY: one of the delegate's own, that takes one thing.
            unsafe { delegate.performSelector_withObject_afterDelay(what, None, seconds) };
        }
    });
}

/// Brings the icons, the menus and the shortcuts up to the settings.
pub fn as_set() {
    let settings = app::settings();
    let now = Shown { place: settings.icon_place, keys: settings.shortcuts.clone(), language: app::language(&settings), visible: app::is_visible() };
    let was = SHOWN.replace(Some(now.clone()));
    if was.as_ref() == Some(&now) {
        return;
    }
    if was.as_ref().is_none_or(|was| was.keys != now.keys) {
        hotkeys::listen(&now.keys);
    }
    let (main, s) = (sys::main_thread(), words(now.language));
    let app = NSApplication::sharedApplication(main);
    if was.as_ref().is_none_or(|was| was.place != now.place) {
        let in_dock = now.place == IconPlace::Dock;
        app.setActivationPolicy(if in_dock { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory });
        if in_dock {
            if let Some(icon) = ICON.take() {
                NSStatusBar::systemStatusBar().removeStatusItem(&icon);
            }
        } else {
            ICON.set(menu_bar_icon());
        }
        // Its windows go behind others', the app being of another kind now.
        if panel::is_open() {
            later(sel!(toFront:), 0.15);
        }
    }
    app.setMainMenu(Some(&main_menu(s, &now)));
    ICON.with_borrow(|icon| {
        if let Some(icon) = icon {
            icon.setMenu(Some(&icon_menu(s, &now)));
        }
    });
}

// --- The menus -----------------------------------------------------------------------

fn menu_bar_icon() -> Option<Retained<NSStatusItem>> {
    let icon = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let picture = NSImage::initWithData(<NSImage as objc2::AnyThread>::alloc(), &NSData::with_bytes(assets::TRAY))?;
    let size = picture.size();
    // As tall as the menu bar has them.
    picture.setSize(NSSize::new(size.width * ICON_HEIGHT / size.height, ICON_HEIGHT));
    picture.setTemplate(true);
    let button = icon.button(sys::main_thread())?;
    button.setImage(Some(&picture));
    button.setToolTip(Some(ns_string!("MonaPet")));
    Some(icon)
}

const ICON_HEIGHT: f64 = 18.0;

type Item<'a> = (&'a str, Option<Sel>, &'a str);

/// A menu of so many, each with what it does and the key for it, with Command (none:
/// a line between).
fn menu(title: &str, items: &[Item]) -> Retained<NSMenu> {
    let main = sys::main_thread();
    let menu = NSMenu::initWithTitle(NSMenu::alloc(main), &sys::text(title));
    for &(name, what, key) in items {
        if name.is_empty() {
            menu.addItem(&NSMenuItem::separatorItem(main));
            continue;
        }
        // SAFETY: methods the app, its delegate or whatever is written in has.
        unsafe { menu.addItemWithTitle_action_keyEquivalent(&sys::text(name), what, &sys::text(key)) };
    }
    menu
}

fn show_or_hide(s: &Words, now: &Shown) -> &'static str {
    if now.visible { s.hide } else { s.show }
}

/// Has the first item that shows or hides the pet say by which keys that is done.
fn with_its_keys(menu: &NSMenu, now: &Shown) {
    let Some((held, key)) = now.keys.visible.as_deref().and_then(keys::parse) else { return };
    let Some(key) = equivalent(key) else { return };
    let items = menu.itemArray();
    let Some(item) = items.iter().find(|item| item.action() == Some(sel!(toggleShown:))) else { return };
    let mut flags = NSEventModifierFlags::empty();
    flags.set(NSEventModifierFlags::Command, held.win);
    flags.set(NSEventModifierFlags::Shift, held.shift);
    flags.set(NSEventModifierFlags::Option, held.alt);
    flags.set(NSEventModifierFlags::Control, held.ctrl);
    item.setKeyEquivalent(&sys::text(&key));
    item.setKeyEquivalentModifierMask(flags);
}

/// What a menu calls a key, by its place on the keyboard.
fn equivalent(key: &str) -> Option<String> {
    if let Some(number) = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        // `NSF1FunctionKey` on.
        return char::from_u32(0xF703 + number).map(String::from);
    }
    Some(match key {
        "Enter" => "\r".into(),
        "Tab" => "\t".into(),
        "Space" => " ".into(),
        "ArrowUp" => "\u{F700}".into(),
        "ArrowDown" => "\u{F701}".into(),
        "ArrowLeft" => "\u{F702}".into(),
        "ArrowRight" => "\u{F703}".into(),
        "Home" => "\u{F729}".into(),
        _ => keys::shown(key).to_lowercase(),
    })
}

/// The icon's menu, kept short: whatever can be adjusted is in the settings.
fn icon_menu(s: &Words, now: &Shown) -> Retained<NSMenu> {
    let items: [Item; 5] =
        [(show_or_hide(s, now), Some(sel!(toggleShown:)), ""), (s.settings, Some(sel!(openSettings:)), ""), ("", None, ""), (s.about_app, Some(sel!(showAbout:)), ""), (s.quit, Some(sel!(terminate:)), "")];
    let menu = menu("MonaPet", &items);
    with_its_keys(&menu, now);
    menu
}

/// The menu bar while one of the app's own windows is in front.
fn main_menu(s: &Words, now: &Shown) -> Retained<NSMenu> {
    let own: [Item; 6] = [
        (s.about_app, Some(sel!(showAbout:)), ""),
        ("", None, ""),
        (s.settings, Some(sel!(openSettings:)), ","),
        (show_or_hide(s, now), Some(sel!(toggleShown:)), ""),
        ("", None, ""),
        (s.quit, Some(sel!(terminate:)), "q"),
    ];
    let zh = now.language == Language::Zh;
    let both = |chinese: &'static str, english: &'static str| if zh { chinese } else { english };
    let edit: [Item; 7] = [
        (both("撤销", "Undo"), Some(sel!(undo:)), "z"),
        (both("重做", "Redo"), Some(sel!(redo:)), "Z"),
        ("", None, ""),
        (both("剪切", "Cut"), Some(sel!(cut:)), "x"),
        (both("拷贝", "Copy"), Some(sel!(copy:)), "c"),
        (both("粘贴", "Paste"), Some(sel!(paste:)), "v"),
        (both("全选", "Select All"), Some(sel!(selectAll:)), "a"),
    ];
    let window: [Item; 1] = [(both("关闭窗口", "Close Window"), Some(sel!(performClose:)), "w")];
    let main = sys::main_thread();
    let bar = NSMenu::new(main);
    let own = menu("MonaPet", &own);
    with_its_keys(&own, now);
    for menu in [own, menu(both("编辑", "Edit"), &edit), menu(both("窗口", "Window"), &window)] {
        let item = NSMenuItem::new(main);
        item.setSubmenu(Some(&menu));
        bar.addItem(&item);
    }
    bar
}

/// Shows what the app is, in the system's own panel, in front.
pub fn about() {
    let app = NSApplication::sharedApplication(sys::main_thread());
    let credits = NSAttributedString::from_nsstring(&sys::text(CREDITS));
    let (name, version, build) = (sys::text("MonaPet"), sys::text(VERSION), sys::text(""));
    let keys = ["ApplicationName", "ApplicationVersion", "Version", "Credits"].map(sys::text);
    let values: [&AnyObject; 4] = [&name, &version, &build, &credits];
    let options = NSDictionary::from_slices(&keys.iter().map(|key| &**key).collect::<Vec<_>>(), &values);
    // SAFETY: a dictionary of these very options.
    unsafe {
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
        let _: () = msg_send![&*app, orderFrontStandardAboutPanelWithOptions: &*options];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::keys::Action;

    #[test]
    fn menus_have_a_name_for_every_key() {
        for action in Action::ALL {
            let keys = Shortcuts::default();
            assert_eq!(equivalent(keys::parse(action.of(&keys).unwrap()).unwrap().1).unwrap().chars().count(), 1);
        }
        assert_eq!((equivalent("KeyM"), equivalent("F1"), equivalent("Slash")), (Some("m".into()), Some("\u{F704}".into()), Some("/".into())));
    }
}
