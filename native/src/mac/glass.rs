//! See-through windows with no frame, which never come to the front as the app's: a
//! click on one leaves the app the user is in as it is.

use super::home::{self, Event, Mouse};
use super::sys;
use crate::app::placement::Rect;
use crate::core::math::v2;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_graphics::CGEvent;
use objc2_foundation::{NSObjectProtocol, NSRect};
use objc2_quartz_core::CALayer;

/// Which of the windows it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Pet,
    Buttons,
    Trail,
}

define_class!(
    // SAFETY: a panel may be made a class of, and this one has nothing to be dropped.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "MonaPetGlass"]
    pub struct Glass;

    unsafe impl NSObjectProtocol for Glass {}

    impl Glass {
        // Wherever it is put, it goes: partly off the screen too.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _screen: Option<&NSScreen>) -> NSRect {
            frame
        }

        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            false
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }
    }
);

define_class!(
    // SAFETY: as above.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MonaPetPane"]
    #[ivars = Which]
    pub struct Pane;

    unsafe impl NSObjectProtocol for Pane {}

    impl Pane {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            // With Control held it is what a right click is.
            let right = event.modifierFlags().contains(NSEventModifierFlags::Control);
            self.tell(if right { Mouse::RightDown } else { Mouse::Down }, event);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.tell(Mouse::Moved, event);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.tell(Mouse::Up, event);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_down(&self, event: &NSEvent) {
            self.tell(Mouse::RightDown, event);
        }
    }
);

impl Pane {
    fn tell(&self, what: Mouse, event: &NSEvent) {
        let at = match event.CGEvent() {
            Some(event) => {
                let at = CGEvent::location(Some(&event));
                v2(at.x, at.y)
            }
            None => sys::cursor(),
        };
        home::happened_now(Event::Mouse(*self.ivars(), what, at));
    }
}

/// Makes one, hidden, that shows `layer`. Clicks go through it till told otherwise.
pub fn make(which: Which, at: Rect, layer: &CALayer) -> Retained<Glass> {
    let main = sys::main_thread();
    let frame = sys::flipped(at);
    // SAFETY: a panel made as its class asks, never let go of by closing; the view's
    // layer is its own before it is asked to have one, as one that hosts it must be.
    unsafe {
        let window: Retained<Glass> = msg_send![Glass::alloc(main), initWithContentRect: frame, styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel, backing: NSBackingStoreType::Buffered, defer: false];
        window.setReleasedWhenClosed(false);
        window.setHidesOnDeactivate(false);
        window.setBecomesKeyOnlyIfNeeded(true);
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setIgnoresMouseEvents(true);
        window.setMovable(false);
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        window.setExcludedFromWindowsMenu(true);
        let pane = Pane::alloc(main).set_ivars(which);
        let pane: Retained<Pane> = msg_send![super(pane), initWithFrame: NSRect::new(Default::default(), frame.size)];
        pane.setLayer(Some(layer));
        pane.setWantsLayer(true);
        window.setContentView(Some(&pane));
        window
    }
}

/// Over all other windows, or among them; and with apps that fill the screen, or not.
pub fn layer(window: &NSWindow, on_top: bool, over_full_screen: bool) {
    let level = if on_top { NSFloatingWindowLevel } else { NSNormalWindowLevel };
    if window.level() != level {
        window.setLevel(level);
    }
    let mut how = NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle;
    if over_full_screen {
        how |= NSWindowCollectionBehavior::FullScreenAuxiliary;
    }
    if window.collectionBehavior() != how {
        window.setCollectionBehavior(how);
    }
}

pub fn show(window: &NSWindow, on: bool) {
    if on { window.orderFrontRegardless() } else { window.orderOut(None::<&AnyObject>) }
}
