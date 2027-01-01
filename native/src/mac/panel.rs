//! The settings window: every change takes at once, and the window then shows what has
//! become of it. Laid out and coloured as the web version's page of it.
//!
//! All that can be used with the mouse can be with the keyboard too: Tab goes from one
//! to the next, Space or Enter uses it, the arrows slide the size. And by whoever is
//! told what is on the screen, not shown it.

use super::hotkeys::{self, Refused};
use super::paint::{Area, Badge, Colour, Kit, Line, Painter, Theme, Type, area, inset, line, rgb, rgba, set_in};
use super::{app, host, login, policy, sys};
use crate::app::icons::{Icon, Step};
use crate::app::keys::{self, Action, Modifiers, Pressed};
use crate::app::settings::{IconPlace, Language, Music, SCALE_STEP, SCALES, SLEEP_CHOICES, Settings};
use crate::app::words::{Words, words};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_core_graphics::CGContext;
use objc2_foundation::*;
use std::cell::RefCell;

/// The window, its title bar the page's own.
const SIZE: (f64, f64) = (1010.0, 632.0);
const TITLE: f64 = 36.0;
/// Where the system's buttons are in the title bar: so far from its left, and from
/// its top to where the middle of them nearly is.
const LIGHTS: (f64, f64) = (13.0, 20.0);
const CARD: f64 = 472.0;
/// The app's own page, opened in the browser from the foot of the window.
const HOME: &str = "https://github.com/kekeeya/3DMonaPet";
const HEAD: f64 = 60.0;
const LINE: f64 = 53.0;
/// The size the pet first is, which has a dot by the slider.
const FIRST: f64 = 1.0;
const SLIDER: f64 = 200.0;
/// How long a switch takes to go over, in milliseconds, and how often it is drawn.
const SWITCHING: f64 = 180.0;
const TICK: f64 = 1.0 / 60.0;
/// How far left of a list's words the menu of it begins, for its own to be over them.
const MENU_LEFT: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Switch {
    OnTop,
    Lock,
    Through,
    FullScreen,
    Login,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    Sleep,
    Language,
}

/// Something that can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Size,
    Switch(Switch),
    Music(Music),
    Place(IconPlace),
    List(List),
    Shortcut(Action),
    Home,
    Policy,
    About,
}

impl Spot {
    /// Words underlined, with a hand for a cursor over them.
    fn is_link(self) -> bool {
        matches!(self, Spot::Home | Spot::Policy | Spot::About)
    }
}

const TO_MUSIC: [Music; 3] = [Music::Dance, Music::Sway, Music::Off];
const PLACES: [IconPlace; 2] = [IconPlace::Dock, IconPlace::MenuBar];
const LANGUAGES: [(Language, &str); 2] = [(Language::Zh, "简体中文"), (Language::En, "English")];

/// The window, and how it is being used.
struct Panel {
    window: Retained<NSWindow>,
    page: Retained<Page>,
    kit: Kit,
    /// What can be used, and where, as last drawn.
    spots: Vec<(Spot, Area)>,
    /// What the keyboard is on; and whether it shows, the keyboard being used.
    focus: Option<Spot>,
    by_keyboard: bool,
    /// What the mouse was pressed on, and is yet to be let go of.
    pressed: Option<Spot>,
    /// The slider is held by its knob, so far off its middle.
    sliding: Option<f64>,
    /// The shortcut asked for; and why the last one given is refused.
    asking: Option<Action>,
    refused: Option<Refused>,
    login: bool,
    /// Which switches show on, and since when.
    switched: Vec<(Switch, bool, f64)>,
    /// Drawn again soon, a switch being on its way.
    ticking: bool,
}

thread_local! {
    /// Closed, to be let go of in a moment.
    static CLOSED: RefCell<Vec<(Retained<NSWindow>, Retained<Page>)>> = const { RefCell::new(Vec::new()) };
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Does something with it, if it is open and nothing else is being done with it.
fn with<T>(what: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANEL.with(|panel| panel.try_borrow_mut().ok()?.as_mut().map(what))
}


define_class!(
    // SAFETY: a view may be made a class of, and this one has nothing to be dropped.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MonaPetSettingsPage"]
    struct Page;

    unsafe impl NSObjectProtocol for Page {}

    unsafe impl NSWindowDelegate for Page {
        #[unsafe(method(windowDidBecomeKey:))]
        fn in_front(&self, _told: &NSNotification) {
            with(|panel| {
                // Turned on or off elsewhere meanwhile, maybe.
                panel.login = login::starts();
                panel.redraw();
            });
        }

        #[unsafe(method(windowDidResignKey:))]
        fn behind(&self, _told: &NSNotification) {
            with(Panel::stop_asking);
        }

        #[unsafe(method(windowWillClose:))]
        fn closes(&self, _told: &NSNotification) {
            with(Panel::stop_asking);
            let gone = PANEL.with(|panel| panel.try_borrow_mut().ok().and_then(|mut panel| panel.take()));
            if let Some(Panel { window, page, .. }) = gone {
                window.setDelegate(None);
                // Not from under what is being done with them right now.
                CLOSED.with_borrow_mut(|closed| closed.push((window, page)));
                host::tidy_soon();
            }
        }
    }

    impl Page {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_keys(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves_window(&self) -> bool {
            false
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            with(Panel::paint);
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn recoloured(&self) {
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            let links: Vec<Area> = with(|panel| panel.spots.iter().filter(|(spot, _)| spot.is_link()).map(|&(_, at)| at).collect()).unwrap_or_default();
            for at in links {
                self.addCursorRect_cursor(at.rect(), &NSCursor::pointingHandCursor());
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.place(event);
            let held = with(|panel| panel.press(at));
            if at.1 < TITLE
                && let Some(window) = self.window()
            {
                window.performWindowDragWithEvent(event);
            }
            carry_out(held.flatten());
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            carry_out(with(|panel| panel.slide(self.place(event))).flatten());
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            carry_out(with(|panel| panel.let_go(self.place(event))).flatten());
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            carry_out(with(|panel| panel.key(event)).flatten());
        }

        /// Any key at all may be one for a shortcut, before the menus have it.
        #[unsafe(method(performKeyEquivalent:))]
        fn key_with_command(&self, event: &NSEvent) -> bool {
            let asking = with(|panel| panel.asking.is_some()) == Some(true);
            if asking {
                carry_out(with(|panel| panel.key(event)).flatten());
            }
            asking
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _nothing: Option<&AnyObject>) {
            with(|panel| {
                panel.ticking = false;
                panel.redraw();
            });
        }

        #[unsafe(method(chose:))]
        fn chose(&self, item: &NSMenuItem) {
            chosen(item.tag());
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_told_of(&self) -> bool {
            false
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn told_of(&self) -> Option<Retained<NSArray>> {
            let all: Vec<Retained<AnyObject>> = with(|panel| panel.told_of(self)).unwrap_or_default();
            Some(NSArray::from_retained_slice(&all))
        }
    }
);

impl Page {
    /// Where on it something was done.
    fn place(&self, event: &NSEvent) -> (f64, f64) {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        (at.x, at.y)
    }
}

define_class!(
    // SAFETY: an element may be made a class of, and this one has nothing to be dropped.
    #[unsafe(super(NSAccessibilityElement))]
    #[name = "MonaPetSettingsSpot"]
    #[ivars = Spot]
    struct Told;

    unsafe impl NSObjectProtocol for Told {}

    impl Told {
        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            carry_out(with(|panel| panel.used(*self.ivars())).flatten());
            true
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn more(&self) -> bool {
            self.resize(SCALE_STEP)
        }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn less(&self) -> bool {
            self.resize(-SCALE_STEP)
        }
    }
);

impl Told {
    fn resize(&self, by: f64) -> bool {
        let slides = *self.ivars() == Spot::Size;
        if slides {
            app::update(|s| s.scale = stepped(s.scale + by));
        }
        slides
    }
}

/// Opens the settings, or brings them to the front.
pub fn open() {
    if !is_open() {
        make();
    }
    to_front();
}

/// Lets go of what is closed. The system itself keeps hold of the last window for long:
/// what it showed goes all the same.
pub fn let_go() {
    for (window, _page) in CLOSED.take() {
        window.setContentView(None);
    }
}

pub fn is_open() -> bool {
    with(|_| ()).is_some()
}

pub fn to_front() {
    let Some(window) = with(|panel| panel.window.clone()) else { return };
    let app = NSApplication::sharedApplication(sys::main_thread());
    // SAFETY: asks for the user's attention, who asked for the window.
    let _: () = unsafe { msg_send![&*app, activateIgnoringOtherApps: true] };
    window.makeKeyAndOrderFront(None);
}

fn is_on(settings: &Settings, login: bool, which: Switch) -> bool {
    match which {
        Switch::OnTop => settings.always_on_top,
        Switch::Lock => settings.lock_position,
        Switch::Through => settings.click_through,
        Switch::FullScreen => settings.hide_in_full_screen,
        Switch::Login => login,
    }
}

fn make() {
    let main = sys::main_thread();
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(SIZE.0, SIZE.1));
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: a window and a view made as their classes ask, the window never let go of
    // by closing; the view is its delegate as long as it is there.
    unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(main), frame, style, NSBackingStoreType::Buffered, false);
        window.setReleasedWhenClosed(false);
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        // Its colours are the page's, whatever the screen's are.
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
        let page: Retained<Page> = msg_send![super(Page::alloc(main).set_ivars(())), initWithFrame: frame];
        window.setContentView(Some(&page));
        window.setDelegate(Some(ProtocolObject::from_ref(&*page)));
        window.makeFirstResponder(Some(&page));
        window.center();
        PANEL.set(Some(Panel { window, page, kit: Kit::default(), spots: Vec::new(), focus: None, by_keyboard: false, pressed: None, sliding: None, asking: None, refused: None, login: login::starts(), switched: Vec::new(), ticking: false }));
    }
    changed();
}

/// Has the system's buttons where the page leaves room for them. The system puts them
/// back now and then.
fn place_lights(window: &NSWindow) {
    let buttons = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton].map(|which| window.standardWindowButton(which));
    let [Some(close), Some(small), Some(big)] = buttons else { return };
    // SAFETY: views that are there, of the window's own.
    let Some(bar) = (unsafe { close.superview().and_then(|around| around.superview()) }) else { return };
    let height = close.frame().size.height + LIGHTS.1;
    let mut to = bar.frame();
    (to.origin.y, to.size.height) = (window.frame().size.height - height, height);
    if bar.frame() != to {
        bar.setFrame(to);
    }
    let apart = small.frame().origin.x - close.frame().origin.x;
    for (i, button) in [close, small, big].iter().enumerate() {
        let to = NSPoint::new(LIGHTS.0 + i as f64 * apart, button.frame().origin.y);
        if button.frame().origin != to {
            button.setFrameOrigin(to);
        }
    }
}

/// The settings changed, here or elsewhere.
pub fn changed() {
    let Some(window) = with(|panel| {
        panel.redraw();
        panel.window.clone()
    }) else {
        return;
    };
    window.setTitle(&sys::text(words(app::language(&app::settings())).title));
}

/// What a click, or a key, comes to: done once the panel is let go of, as it may have
/// the system tell the panel something else.
enum Do {
    Change(Box<dyn FnOnce(&mut Settings)>),
    Login(bool),
    Home,
    About,
    Policy,
    Choose(List, Area),
}

fn carry_out(what: Option<Do>) {
    let Some(what) = what else { return };
    match what {
        Do::Change(change) => app::update(change),
        Do::Login(on) => {
            login::start(on);
            with(|panel| {
                panel.login = login::starts();
                panel.redraw();
            });
        }
        Do::Home => {
            if let Some(url) = NSURL::URLWithString(ns_string!(HOME)) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }
        Do::About => host::about(),
        Do::Policy => {
            if let Some(window) = with(|panel| panel.window.clone()) {
                policy::show(&window, app::language(&app::settings()));
            }
        }
        Do::Choose(list, at) => choose(list, at),
    }
}

/// Has one of a list chosen, from a menu over it.
fn choose(list: List, at: Area) {
    let now = app::settings();
    let language = app::language(&now);
    let options: Vec<(String, bool)> = match list {
        List::Sleep => SLEEP_CHOICES.iter().map(|&n| (words(language).minutes(language, n), n == now.sleep_after_minutes)).collect(),
        List::Language => LANGUAGES.iter().map(|&(which, name)| (name.to_string(), which == language)).collect(),
    };
    let Some(page) = with(|panel| panel.page.clone()) else { return };
    let menu = NSMenu::new(sys::main_thread());
    menu.setAutoenablesItems(false);
    let mut now = None;
    for (i, (name, on)) in options.iter().enumerate() {
        // SAFETY: a method the page has, taking the item; the page is there while the
        // menu is.
        let item = unsafe {
            let item = menu.addItemWithTitle_action_keyEquivalent(&sys::text(name), Some(sel!(chose:)), &sys::text(""));
            item.setTarget(Some(&page));
            item
        };
        item.setTag((list as usize * MANY + i) as isize);
        if *on {
            item.setState(NSControlStateValueOn);
            now = Some(item);
        }
    }
    menu.popUpMenuPositioningItem_atLocation_inView(now.as_deref(), NSPoint::new(at.left - MENU_LEFT, at.top + 5.0), Some(&page));
}

/// More than there is in any list.
const MANY: usize = 100;

/// One of a list was.
fn chosen(tag: isize) {
    let (list, i) = (tag as usize / MANY, tag as usize % MANY);
    if list == List::Sleep as usize {
        app::update(|s| s.sleep_after_minutes = SLEEP_CHOICES[i]);
    } else {
        app::update(|s| s.language = Some(LANGUAGES[i].0));
    }
}

/// How far along the slider a size is.
fn along(scale: f64) -> f64 {
    9.0 + ((scale - SCALES.0) / (SCALES.1 - SCALES.0)) * (SLIDER - 18.0)
}

/// The size so far along the slider, by its steps.
fn size_at(x: f64) -> f64 {
    let share = ((x - 9.0) / (SLIDER - 18.0)).clamp(0.0, 1.0);
    stepped(SCALES.0 + share * (SCALES.1 - SCALES.0))
}

fn stepped(scale: f64) -> f64 {
    let steps = 1.0 / SCALE_STEP;
    (scale.clamp(SCALES.0, SCALES.1) * steps).round() / steps
}

/// A page's `cubic-bezier`: how far on something is, `t` of the time gone.
fn eased(t: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
    let at = |s: f64, a: f64, b: f64| 3.0 * (1.0 - s).powi(2) * s * a + 3.0 * (1.0 - s) * s * s * b + s.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..30 {
        let middle = (low + high) / 2.0;
        if at(middle, x1, x2) < t { low = middle } else { high = middle }
    }
    at(low, y1, y2)
}

impl Panel {
    fn redraw(&mut self) {
        self.page.setNeedsDisplay(true);
    }

    fn spot_at(&self, at: (f64, f64)) -> Option<Spot> {
        self.spots.iter().find(|(_, area)| area.has(at.0, at.1)).map(|&(spot, _)| spot)
    }

    fn area_of(&self, spot: Spot) -> Area {
        self.spots.iter().find(|(own, _)| *own == spot).map(|&(_, area)| area).unwrap_or(area(0.0, 0.0, 0.0, 0.0))
    }

    fn press(&mut self, at: (f64, f64)) -> Option<Do> {
        let on = self.spot_at(at);
        // Clicked elsewhere, no shortcut is asked for any more.
        if !matches!(on, Some(Spot::Shortcut(_))) {
            self.stop_asking();
        }
        (self.focus, self.by_keyboard, self.pressed) = (on, false, on);
        self.redraw();
        match on {
            Some(Spot::Size) => {
                let x = at.0 - self.area_of(Spot::Size).left;
                let off = x - along(app::settings().scale);
                // Held by its knob it does not jump; beside it, it goes there.
                self.sliding = Some(if off.abs() <= 9.0 { off } else { 0.0 });
                self.slide(at)
            }
            // A list opens as it is pressed.
            Some(Spot::List(list)) => {
                self.pressed = None;
                self.used(Spot::List(list))
            }
            _ => None,
        }
    }

    fn slide(&mut self, at: (f64, f64)) -> Option<Do> {
        let to = size_at(at.0 - self.sliding? - self.area_of(Spot::Size).left);
        (to != app::settings().scale).then(|| Do::Change(Box::new(move |s| s.scale = to)))
    }

    fn let_go(&mut self, at: (f64, f64)) -> Option<Do> {
        self.sliding = None;
        let on = self.pressed.take()?;
        if self.spot_at(at) == Some(on) { self.used(on) } else { None }
    }

    /// Clicked, or used by its key.
    fn used(&mut self, spot: Spot) -> Option<Do> {
        self.redraw();
        match spot {
            Spot::Size => None,
            Spot::Switch(Switch::Login) => Some(Do::Login(!self.login)),
            Spot::Switch(which) => Some(Do::Change(Box::new(move |s| {
                let on = match which {
                    Switch::OnTop => &mut s.always_on_top,
                    Switch::Lock => &mut s.lock_position,
                    Switch::Through => &mut s.click_through,
                    Switch::FullScreen | Switch::Login => &mut s.hide_in_full_screen,
                };
                *on = !*on;
            }))),
            Spot::Music(music) => Some(Do::Change(Box::new(move |s| s.music = music))),
            Spot::Place(place) => Some(Do::Change(Box::new(move |s| s.icon_place = place))),
            Spot::List(list) => Some(Do::Choose(list, self.area_of(spot))),
            Spot::Home => Some(Do::Home),
            Spot::About => Some(Do::About),
            Spot::Policy => Some(Do::Policy),
            Spot::Shortcut(action) => {
                let again = self.asking == Some(action);
                self.stop_asking();
                if !again {
                    self.asking = Some(action);
                    // None is listened for meanwhile, for any key to be heard.
                    hotkeys::listen_to_none();
                }
                None
            }
        }
    }

    fn stop_asking(&mut self) {
        if self.asking.take().is_some() {
            self.refused = None;
            hotkeys::listen(&app::settings().shortcuts);
            self.redraw();
        }
    }

    /// A key pressed.
    fn key(&mut self, event: &NSEvent) -> Option<Do> {
        let (code, flags, repeated) = (event.keyCode(), event.modifierFlags(), event.isARepeat());
        let held = Modifiers {
            ctrl: flags.contains(NSEventModifierFlags::Control),
            alt: flags.contains(NSEventModifierFlags::Option),
            shift: flags.contains(NSEventModifierFlags::Shift),
            win: flags.contains(NSEventModifierFlags::Command),
        };
        if let Some(action) = self.asking {
            if !repeated {
                self.heard(action, code, held);
            }
            return None;
        }
        if held.ctrl || held.alt || held.win {
            return None;
        }
        let key = Key::of(code)?;
        if key == Key::Tab {
            let count = self.spots.len();
            let now = self.focus.and_then(|focus| self.spots.iter().position(|&(spot, _)| spot == focus));
            let next = match (now, held.shift) {
                (None, false) => 0,
                (None, true) => count.checked_sub(1)?,
                (Some(i), false) => (i + 1) % count,
                (Some(i), true) => (i + count - 1) % count,
            };
            (self.focus, self.by_keyboard) = (self.spots.get(next).map(|&(spot, _)| spot), true);
            self.redraw();
            return None;
        }
        let focus = self.focus?;
        if key == Key::Use || (matches!(focus, Spot::List(_)) && matches!(key, Key::Down | Key::Up)) {
            self.by_keyboard = true;
            return if repeated { None } else { self.used(focus) };
        }
        if focus != Spot::Size {
            return None;
        }
        let now = app::settings().scale;
        let to = stepped(match key {
            Key::Left | Key::Down => now - SCALE_STEP,
            Key::Right | Key::Up => now + SCALE_STEP,
            Key::PageUp => now + 2.0 * SCALE_STEP,
            Key::PageDown => now - 2.0 * SCALE_STEP,
            Key::Home => SCALES.0,
            Key::End => SCALES.1,
            Key::Tab | Key::Use | Key::Cancel | Key::Clear => return None,
        });
        self.by_keyboard = true;
        self.redraw();
        (to != now).then(|| Do::Change(Box::new(move |s: &mut Settings| s.scale = to)) as Do)
    }

    /// A key pressed while a shortcut is asked for.
    fn heard(&mut self, action: Action, code: u16, held: Modifiers) {
        let key = Key::of(code);
        let named = sys::key_at(code);
        let shortcut = match keys::pressed(named.as_deref(), key == Some(Key::Cancel), key == Some(Key::Clear), held) {
            Pressed::Cancel => return self.stop_asking(),
            Pressed::Clear => None,
            Pressed::Shortcut(shortcut) => Some(shortcut),
            // A key by itself: a modifier on its way to one is not told of.
            Pressed::Nothing => {
                self.refused = Some(Refused::Invalid);
                return self.redraw();
            }
        };
        match hotkeys::set(action, shortcut) {
            Ok(()) => (self.asking, self.refused) = (None, None),
            Err(why) => {
                self.refused = Some(why);
                // Trying it had the others listened for again: not yet.
                hotkeys::listen_to_none();
            }
        }
        self.redraw();
    }

    fn paint(&mut self) {
        let Some(on) = NSGraphicsContext::currentContext().map(|now| now.CGContext()) else { return };
        place_lights(&self.window);
        let settings = app::settings();
        self.follow_switches(&settings);
        // As a page's: thin, not made up for on a dark ground.
        CGContext::set_should_smooth_fonts(Some(&on), false);
        let look = Look {
            settings: &settings,
            language: app::language(&settings),
            taken: &app::taken(),
            theme: Theme::of(sys::apps_are_dark()),
            asking: self.asking,
            refused: self.refused,
            switched: &self.switched,
            ringed: self.focus.filter(|_| self.by_keyboard),
        };
        let painter = Painter { kit: &mut self.kit, on: &on, scale: self.window.backingScaleFactor() };
        let links = |spots: &[(Spot, Area)]| spots.iter().filter(|(spot, _)| spot.is_link()).copied().collect::<Vec<_>>();
        let spots = draw(painter, &look);
        let moved = links(&spots) != links(&self.spots);
        self.spots = spots;
        if moved {
            self.window.invalidateCursorRectsForView(&self.page);
        }
        // On till every switch has gone over.
        let moving = self.switched.iter().any(|(_, _, since)| sys::now() - since < SWITCHING + 20.0);
        if moving && !std::mem::replace(&mut self.ticking, true) {
            // SAFETY: a method of the page's own, that takes one thing.
            unsafe { self.page.performSelector_withObject_afterDelay(sel!(tick:), None, TICK) };
        }
    }

    /// All that can be used, for whoever is told of it.
    fn told_of(&self, page: &Page) -> Vec<Retained<AnyObject>> {
        let settings = app::settings();
        let w = words(app::language(&settings));
        let lit = |on: bool| NSNumber::new_bool(on);
        let all = self.spots.iter().map(|&(spot, at)| {
            // SAFETY: an element's plain beginning, and roles the system has.
            unsafe {
                let told: Retained<Told> = msg_send![super(<Told as objc2::AnyThread>::alloc().set_ivars(spot)), init];
                let (role, name, value): (_, &str, Retained<AnyObject>) = match spot {
                    Spot::Size => (NSAccessibilitySliderRole, w.size, sys::text(&percent(settings.scale)).into()),
                    Spot::Switch(which) => {
                        let name = match which {
                            Switch::OnTop => w.on_top,
                            Switch::Lock => w.lock,
                            Switch::Through => w.through,
                            Switch::FullScreen => w.full_screen,
                            Switch::Login => w.login,
                        };
                        (NSAccessibilityCheckBoxRole, name, lit(is_on(&settings, self.login, which)).into())
                    }
                    Spot::Music(music) => (NSAccessibilityRadioButtonRole, w.to_music[TO_MUSIC.iter().position(|&m| m == music).unwrap_or(0)], lit(music == settings.music).into()),
                    Spot::Place(place) => (NSAccessibilityRadioButtonRole, w.places[PLACES.iter().position(|&p| p == place).unwrap_or(0)], lit(place == settings.icon_place).into()),
                    Spot::List(List::Sleep) => (NSAccessibilityPopUpButtonRole, w.sleep, sys::text(&w.minutes(app::language(&settings), settings.sleep_after_minutes)).into()),
                    Spot::List(List::Language) => (NSAccessibilityPopUpButtonRole, w.language, sys::text(LANGUAGES.iter().find(|l| l.0 == app::language(&settings)).map_or("", |l| l.1)).into()),
                    Spot::Shortcut(action) => {
                        let name = match action {
                            Action::Visible => w.visible,
                            Action::ClickThrough => w.through,
                            Action::Sit => w.sit,
                            Action::Music => w.next_music,
                        };
                        (NSAccessibilityButtonRole, name, sys::text(&shown(&settings, w, self.asking, action).0).into())
                    }
                    Spot::Home => (NSAccessibilityLinkRole, "MonaPet", sys::text(app::VERSION).into()),
                    Spot::About => (NSAccessibilityButtonRole, w.about, sys::text("").into()),
                    Spot::Policy => (NSAccessibilityButtonRole, policy::name(app::language(&settings)), sys::text("").into()),
                };
                told.setAccessibilityRole(Some(role));
                told.setAccessibilityLabel(Some(&sys::text(name)));
                told.setAccessibilityValue(Some(&value));
                told.setAccessibilityParent(Some(page));
                // Counted up from the bottom of what it is on.
                told.setAccessibilityFrameInParentSpace(NSRect::new(NSPoint::new(at.left, SIZE.1 - at.bottom), NSSize::new(at.right - at.left, at.bottom - at.top)));
                Retained::into_super(Retained::into_super(Retained::into_super(told)))
            }
        });
        all.collect()
    }

    /// Notes which switches have gone over, and when.
    fn follow_switches(&mut self, settings: &Settings) {
        for which in [Switch::OnTop, Switch::Lock, Switch::Through, Switch::FullScreen, Switch::Login] {
            let on = is_on(settings, self.login, which);
            match self.switched.iter_mut().find(|(own, ..)| *own == which) {
                Some(was) if was.1 != on => (was.1, was.2) = (on, sys::now()),
                Some(_) => {}
                None => self.switched.push((which, on, f64::NEG_INFINITY)),
            }
        }
    }
}

/// The keys the window goes by, by their places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Tab,
    Use,
    Cancel,
    Clear,
    Left,
    Right,
    Down,
    Up,
    Home,
    End,
    PageUp,
    PageDown,
}

impl Key {
    fn of(code: u16) -> Option<Key> {
        Some(match code {
            48 => Key::Tab,
            36 | 49 | 76 => Key::Use,
            53 => Key::Cancel,
            51 | 117 => Key::Clear,
            123 => Key::Left,
            124 => Key::Right,
            125 => Key::Down,
            126 => Key::Up,
            115 => Key::Home,
            119 => Key::End,
            116 => Key::PageUp,
            121 => Key::PageDown,
            _ => return None,
        })
    }
}

/// How the page is to look.
struct Look<'a> {
    settings: &'a Settings,
    language: Language,
    taken: &'a [Action],
    theme: &'static Theme,
    asking: Option<Action>,
    refused: Option<Refused>,
    switched: &'a [(Switch, bool, f64)],
    /// What the keyboard is on.
    ringed: Option<Spot>,
}

fn percent(scale: f64) -> String {
    format!("{}%", (scale * 100.0).round())
}

/// What a shortcut's button says, and whether that is no shortcut.
fn shown(settings: &Settings, words: &Words, asking: Option<Action>, action: Action) -> (String, bool) {
    match action.of(&settings.shortcuts) {
        _ if asking == Some(action) => (words.ask.to_string(), true),
        Some(key) => (keys::shown(key), false),
        None => (words.none.to_string(), true),
    }
}

/// Draws the page. Returns what can be used on it, and where.
fn draw(painter: Painter, look: &Look) -> Vec<(Spot, Area)> {
    let edge = painter.hairline(1.0);
    let mut sheet = Sheet { words: words(look.language), theme: look.theme, spots: Vec::new(), edge, painter, look };
    sheet.draw();
    let ringed = sheet.spots.iter().find(|(spot, _)| look.ringed == Some(*spot));
    if let Some(&(spot, at)) = ringed {
        let radius = match spot {
            Spot::Switch(_) => 15.0,
            Spot::Shortcut(_) => 13.0,
            _ => 2.0,
        };
        sheet.painter.edge(inset(at, -3.0), radius, look.theme.ink, 2.0);
    }
    sheet.spots
}

/// The page being drawn.
struct Sheet<'a> {
    words: &'static Words,
    theme: &'static Theme,
    spots: Vec<(Spot, Area)>,
    /// How wide the edges of the cards and the lines between are.
    edge: f64,
    painter: Painter<'a>,
    look: &'a Look<'a>,
}

impl Sheet<'_> {
    fn draw(&mut self) {
        use Badge::*;
        let w = self.words;
        self.painter.fill(area(0.0, 0.0, SIZE.0, SIZE.1), 0.0, self.theme.back);
        self.painter.fill(area(0.0, 0.0, SIZE.0, TITLE), 0.0, self.theme.title);
        self.painter.fill(area(0.0, TITLE - self.edge, SIZE.0, self.edge), 0.0, self.theme.line);
        let title = self.text(w.title, 13.0, 600);
        self.painter.words(&title, 82.0, (TITLE - self.edge) / 2.0, self.theme.text);
        let (left, right) = (24.0, 24.0 + CARD + 18.0);

        let mut y = self.card(left, TITLE + 26.0, 5, Icon::Screen, Blue, w.display);
        let middle = self.line(left, &mut y, Icon::Size, Peach, w.size);
        self.slider(left, middle);
        for (icon, badge, name, which) in [(Icon::Pin, Pink, w.on_top, Switch::OnTop), (Icon::Lock, Matcha, w.lock, Switch::Lock), (Icon::Through, Yellow, w.through, Switch::Through), (Icon::Full, Lav, w.full_screen, Switch::FullScreen)] {
            let middle = self.line(left, &mut y, icon, badge, name);
            self.switch(left, middle, which);
        }
        let mut y = self.card(left, y + self.edge + 18.0, 2, Icon::Paw, Mint, w.behaviour);
        let middle = self.line(left, &mut y, Icon::Dance, Lav, w.music);
        self.choices(left, middle, &TO_MUSIC.map(Spot::Music), &w.to_music, TO_MUSIC.iter().position(|&m| m == self.look.settings.music));
        let middle = self.line(left, &mut y, Icon::Moon, Blue, w.sleep);
        let delays: Vec<String> = SLEEP_CHOICES.iter().map(|&n| w.minutes(self.look.language, n)).collect();
        let chosen = SLEEP_CHOICES.iter().position(|&n| n == self.look.settings.sleep_after_minutes).unwrap_or(0);
        self.list(left, middle, List::Sleep, &delays, chosen);
        let foot = y + self.edge + 22.0 + 7.5;

        let mut y = self.card(right, TITLE + 26.0, 4, Icon::Keys, Lav, w.shortcuts);
        for (icon, badge, name, action) in [(Icon::Hide, Hush, w.visible, Action::Visible), (Icon::Through, Yellow, w.through, Action::ClickThrough), (Icon::Sit, Mint, w.sit, Action::Sit), (Icon::Dance, Lav, w.next_music, Action::Music)] {
            let middle = self.line(right, &mut y, icon, badge, name);
            self.shortcut(right, middle, action);
        }
        let mut y = self.card(right, y + self.edge + 18.0, 3, Icon::Gear, Yellow, w.general);
        let middle = self.line(right, &mut y, Icon::Power, Blue, w.login);
        self.switch(right, middle, Switch::Login);
        let middle = self.line(right, &mut y, Icon::Dock, Lav, w.place);
        self.choices(right, middle, &PLACES.map(Spot::Place), &w.places, PLACES.iter().position(|&p| p == self.look.settings.icon_place));
        let middle = self.line(right, &mut y, Icon::Lang, Mint, w.language);
        let names = LANGUAGES.map(|(_, name)| name.to_string());
        self.list(right, middle, List::Language, &names, LANGUAGES.iter().position(|l| l.0 == self.look.language).unwrap_or(0));

        let version = format!("MonaPet {}", app::VERSION);
        let between = "\u{2002}|\u{2002}";
        let parts: [(&str, Option<Spot>); 5] = [(&version, Some(Spot::Home)), (between, None), (policy::name(self.look.language), Some(Spot::Policy)), (between, None), (w.about, Some(Spot::About))];
        let parts = parts.map(|(words, spot)| (self.text(words, 12.0, 400), spot));
        let mut x = (SIZE.0 - parts.iter().map(|(line, _)| line.width).sum::<f64>()) / 2.0;
        for (line, spot) in &parts {
            self.painter.words(line, x, foot, self.theme.text_soft);
            if let Some(spot) = *spot {
                self.painter.underline(line, x, foot, self.theme.text_soft);
                self.spots.push((spot, area(x, foot - 7.5, line.width, 15.0)));
            }
            x += line.width;
        }
    }

    fn text(&self, text: &str, size: f64, weight: i32) -> Line {
        line(text, set_in(size, weight))
    }

    /// A card with room for so many lines, and its head. Returns where the lines begin.
    fn card(&mut self, x: f64, y: f64, lines: u8, icon: Icon, badge: Badge, name: &str) -> f64 {
        let top = y + self.edge;
        self.painter.boxed(area(x, y, CARD, HEAD + f64::from(lines) * LINE + 2.0 * self.edge), 18.0, self.theme.card, self.theme.card_edge, self.edge);
        let left = x + self.edge + 16.0;
        self.painter.badge(icon, self.theme.badge(badge), area(left, top + 11.0, 38.0, 38.0), 17.0, 30.0);
        let name = self.text(name, 17.0, 700);
        self.painter.words(&name, left + 50.0, top + HEAD / 2.0, self.theme.text);
        top + HEAD
    }

    /// The right end of a card's lines.
    fn end(&self, x: f64) -> f64 {
        x + CARD - self.edge - 16.0
    }

    /// A line of a card, and what it is about. Returns where its middle is.
    fn line(&mut self, x: f64, y: &mut f64, icon: Icon, badge: Badge, name: &str) -> f64 {
        let (left, top) = (x + self.edge + 16.0, *y);
        *y += LINE;
        self.painter.fill(area(left, top, self.end(x) - left, self.edge), 0.0, self.theme.line);
        let middle = top + self.edge + (LINE - self.edge) / 2.0;
        self.painter.badge(icon, self.theme.badge(badge), area(left, middle - 17.0, 34.0, 34.0), 15.3, 27.0);
        let name = self.text(name, 14.0, 500);
        self.painter.words(&name, left + 46.0, middle, self.theme.text);
        middle
    }

    fn slider(&mut self, x: f64, middle: f64) {
        let (end, scale) = (self.end(x), self.look.settings.scale);
        let left = end - 52.0 - SLIDER;
        let knob = left + along(scale);
        let theme = self.theme;
        self.painter.fill(area(left, middle - 1.0, SLIDER, 2.0), 1.0, theme.off);
        self.painter.fill(area(left, middle - 1.0, knob - left, 2.0), 1.0, theme.ink);
        let round = |x: f64, y: f64, r: f64, colour: Colour| self.painter.fill(area(x - r, y - r, 2.0 * r, 2.0 * r), r, colour);
        round(knob, middle, 12.0, theme.card);
        round(knob, middle, 9.0, theme.ink);
        // A dot where the pet is as big as it first was.
        round(left + along(FIRST), middle + 15.0, 2.0, theme.text_soft);
        let percent = line(&percent(scale), Type { even: true, ..set_in(13.0, 500) });
        self.painter.words(&percent, end - percent.width, middle, theme.text_soft);
        self.spots.push((Spot::Size, area(left, middle - 18.0, SLIDER, 36.0)));
    }

    fn switch(&mut self, x: f64, middle: f64, which: Switch) {
        let at = area(self.end(x) - 42.0, middle - 12.0, 42.0, 24.0);
        let (_, on, since) = self.look.switched.iter().find(|(own, ..)| *own == which).copied().unwrap_or((which, false, f64::NEG_INFINITY));
        let gone = ((sys::now() - since) / SWITCHING).clamp(0.0, 1.0);
        let towards = |t: f64| if on { t } else { 1.0 - t };
        // The knob goes a little too far, and back.
        let (colour, knob) = (towards(eased(gone, [0.25, 0.1, 0.25, 1.0])), towards(eased(gone, [0.3, 1.4, 0.6, 1.0])));
        let between = |a: Colour, b: Colour| Colour { r: a.r + (b.r - a.r) * colour, g: a.g + (b.g - a.g) * colour, b: a.b + (b.b - a.b) * colour, a: 1.0 };
        self.painter.fill(at, 12.0, between(self.theme.off, self.theme.ink));
        let round = area(at.left + 3.0 + 18.0 * knob, at.top + 3.0, 18.0, 18.0);
        self.painter.shadow(round, 9.0, 1.0, 2.0, rgba(0, 0.2));
        // White, off; as the card is, on, at once.
        self.painter.fill(round, 9.0, if on { self.theme.card } else { rgb(0xffffff) });
        self.spots.push((Spot::Switch(which), at));
    }

    fn choices(&mut self, x: f64, middle: f64, spots: &[Spot], names: &[&str], chosen: Option<usize>) {
        let mut lines = Vec::new();
        for (i, name) in names.iter().enumerate() {
            lines.push(self.text(name, 14.0, if chosen == Some(i) { 700 } else { 500 }));
        }
        let mut left = self.end(x) - lines.iter().map(|line| line.width).sum::<f64>() - 18.0 * (lines.len() - 1) as f64;
        for (i, line) in lines.iter().enumerate() {
            let on = chosen == Some(i);
            self.painter.words(line, left, middle, if on { self.theme.text } else { self.theme.text_soft });
            if on {
                self.painter.fill(area(left, middle + 12.0, line.width, 3.0), 1.5, self.theme.ink);
            }
            self.spots.push((spots[i], area(left, middle - 16.0, line.width, 32.0)));
            left += line.width + 18.0;
        }
    }

    fn list(&mut self, x: f64, middle: f64, list: List, names: &[String], chosen: usize) {
        let end = self.end(x);
        let mut widest = 0.0f64;
        for name in names {
            widest = widest.max(self.text(name, 14.0, 600).width);
        }
        let name = self.text(&names[chosen], 14.0, 600);
        self.painter.words(&name, end - 20.0 - name.width, middle, self.theme.text);
        let (left, top) = (end - 10.0, middle - 3.0);
        self.painter.stroke(&[Step::Move([left + 1.0, top + 1.0]), Step::Line([left + 5.0, top + 5.0]), Step::Line([left + 9.0, top + 1.0])], self.theme.text, 1.8);
        self.spots.push((Spot::List(list), area(end - 20.0 - widest, middle - 16.0, widest + 20.0, 32.0)));
    }

    fn shortcut(&mut self, x: f64, middle: f64, action: Action) {
        let asking = self.look.asking == Some(action);
        let (shown, plain) = shown(self.look.settings, self.words, self.look.asking, action);
        // Each sign has its space after it: the last one's is part of the margin.
        let (line, after) = if plain { (self.text(&shown, 12.0, 500), 12.0) } else { (line(&shown, Type { apart: 7.0, ..set_in(15.0, 600) }), 5.0) };
        let width = 12.0 + line.width + after;
        let at = area(self.end(x) - width, middle - 16.0, width, 32.0);
        if asking {
            self.painter.fill(inset(at, -2.0), 12.0, self.theme.ink);
        }
        self.painter.fill(at, 10.0, self.theme.well);
        self.painter.words(&line, at.left + 12.0, middle, if plain { self.theme.text_soft } else { self.theme.text });
        let wrong = match self.look.refused.filter(|_| asking) {
            Some(Refused::Invalid) => self.words.invalid,
            Some(Refused::Used) => self.words.used,
            Some(Refused::Taken) => self.words.taken,
            None if !asking && self.look.taken.contains(&action) => self.words.taken,
            None => "",
        };
        if !wrong.is_empty() {
            let line = self.text(wrong, 11.5, 500);
            self.painter.words(&line, at.left - 10.0 - line.width, middle, self.theme.bad);
        }
        self.spots.push((Spot::Shortcut(action), at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_goes_by_its_steps() {
        for i in 5..=20 {
            let scale = f64::from(i) / 10.0;
            assert_eq!(size_at(along(scale)), scale);
        }
        assert_eq!((size_at(-50.0), size_at(500.0)), (0.5, 2.0));
        assert_eq!((stepped(1.0 + SCALE_STEP), stepped(2.1)), (1.1, 2.0));
    }

    #[test]
    fn eased_it_begins_and_ends_where_it_should() {
        for curve in [[0.25, 0.1, 0.25, 1.0], [0.3, 1.4, 0.6, 1.0]] {
            assert!(eased(0.0, curve).abs() < 1e-6 && (eased(1.0, curve) - 1.0).abs() < 1e-6);
        }
        assert!(eased(0.5, [0.3, 1.4, 0.6, 1.0]) > 1.0);
    }
}
