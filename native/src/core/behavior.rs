//! What the pet is doing, from what is happening around it.
//!
//! Ongoing conditions (typing, asleep, being petted, dragged or held by the
//! hand, doing an idle action) are set from outside; taps, breaking free and
//! waking up are short reactions that play out on their own. The state is
//! whichever applies first, in this order:
//! drag › held › petting › break free › tap › wake › sleep › typing › action › idle.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PetState {
    Idle,
    Typing,
    Tap,
    Petting,
    Drag,
    Held,
    BreakFree,
    Sleep,
    Wake,
    Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapZone {
    Head,
    Body,
}

/// Seconds a tap reaction lasts.
pub const TAP_SECONDS: f64 = 1.2;
/// Seconds the waking-up reaction lasts.
pub const WAKE_SECONDS: f64 = 2.0;
/// Seconds of pouting after pulling a hand free.
pub const BREAK_FREE_SECONDS: f64 = 1.6;

pub struct Behavior {
    pub typing: bool,
    asleep: bool,
    pub petting: bool,
    pub dragging: bool,
    /// A hand is being held and pulled.
    pub held: bool,
    acting: bool,
    acting_over_typing: bool,
    tap_at: f64,
    wake_at: f64,
    break_free_at: f64,
    /// Where the latest tap landed.
    pub tap_zone: TapZone,
    current: PetState,
    entered_at: f64,
}

impl Default for Behavior {
    fn default() -> Behavior {
        Behavior {
            typing: false,
            asleep: false,
            petting: false,
            dragging: false,
            held: false,
            acting: false,
            acting_over_typing: false,
            tap_at: f64::NEG_INFINITY,
            wake_at: f64::NEG_INFINITY,
            break_free_at: f64::NEG_INFINITY,
            tap_zone: TapZone::Body,
            current: PetState::Idle,
            entered_at: 0.0,
        }
    }
}

impl Behavior {
    pub fn set_asleep(&mut self, asleep: bool, now: f64) {
        if self.asleep && !asleep {
            self.wake_at = now;
        }
        self.asleep = asleep;
    }

    /// An idle action (scratching, a short walk) is playing; one `over_typing`
    /// goes on while the user types too.
    pub fn set_acting(&mut self, acting: bool, over_typing: bool) {
        self.acting = acting;
        self.acting_over_typing = acting && over_typing;
    }

    pub fn tap(&mut self, zone: TapZone, now: f64) {
        self.tap_zone = zone;
        self.tap_at = now;
        // A tap restarts the reaction, even mid-tap.
        if self.current == PetState::Tap {
            self.entered_at = now;
        }
    }

    /// The hand was pulled too far, too slowly, and slipped free.
    pub fn break_free(&mut self, now: f64) {
        self.held = false;
        self.break_free_at = now;
    }

    /// The state at `now`, and how long it has lasted.
    pub fn update(&mut self, now: f64) -> (PetState, f64) {
        let next = self.resolve(now);
        if next != self.current {
            self.current = next;
            self.entered_at = now;
        }
        (self.current, now - self.entered_at)
    }

    fn resolve(&self, now: f64) -> PetState {
        if self.dragging {
            PetState::Drag
        } else if self.held {
            PetState::Held
        } else if self.petting {
            PetState::Petting
        } else if now - self.break_free_at < BREAK_FREE_SECONDS {
            PetState::BreakFree
        } else if now - self.tap_at < TAP_SECONDS {
            PetState::Tap
        } else if now - self.wake_at < WAKE_SECONDS {
            PetState::Wake
        } else if self.asleep {
            PetState::Sleep
        } else if self.acting && self.acting_over_typing {
            PetState::Action
        } else if self.typing {
            PetState::Typing
        } else if self.acting {
            PetState::Action
        } else {
            PetState::Idle
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(b: &mut Behavior, now: f64) -> PetState {
        b.update(now).0
    }

    #[test]
    fn a_tap_plays_out_and_ends() {
        let mut b = Behavior::default();
        b.tap(TapZone::Head, 1.0);
        assert_eq!((state(&mut b, 1.0), b.tap_zone), (PetState::Tap, TapZone::Head));
        assert_eq!(state(&mut b, 1.0 + TAP_SECONDS + 0.01), PetState::Idle);
    }

    #[test]
    fn a_tap_mid_tap_starts_it_over() {
        let mut b = Behavior::default();
        b.tap(TapZone::Head, 0.0);
        b.update(0.0);
        assert_eq!(b.update(1.0), (PetState::Tap, 1.0));
        b.tap(TapZone::Head, 1.0);
        assert_eq!(b.update(1.5), (PetState::Tap, 0.5));
    }

    #[test]
    fn what_comes_first_goes_first() {
        let mut b = Behavior { typing: true, ..Behavior::default() };
        assert_eq!(state(&mut b, 0.0), PetState::Typing);
        b.set_acting(true, false);
        assert_eq!(state(&mut b, 0.1), PetState::Typing);
        b.set_acting(true, true);
        assert_eq!(state(&mut b, 0.2), PetState::Action);
        b.set_asleep(true, 0.3);
        assert_eq!(state(&mut b, 0.3), PetState::Sleep);
        b.petting = true;
        assert_eq!(state(&mut b, 0.4), PetState::Petting);
        b.held = true;
        assert_eq!(state(&mut b, 0.5), PetState::Held);
        b.dragging = true;
        assert_eq!(state(&mut b, 0.6), PetState::Drag);
    }

    #[test]
    fn woken_it_wakes_a_while_and_never_from_being_awake() {
        let mut b = Behavior::default();
        b.set_asleep(false, 0.0);
        assert_eq!(state(&mut b, 0.0), PetState::Idle);
        b.set_asleep(true, 1.0);
        assert_eq!(state(&mut b, 1.0), PetState::Sleep);
        b.set_asleep(false, 2.0);
        assert_eq!(state(&mut b, 2.0), PetState::Wake);
        assert_eq!(state(&mut b, 2.0 + WAKE_SECONDS + 0.01), PetState::Idle);
    }

    #[test]
    fn breaking_free_ends_the_hold_and_pouts() {
        let mut b = Behavior { held: true, ..Behavior::default() };
        assert_eq!(state(&mut b, 0.0), PetState::Held);
        b.break_free(1.0);
        assert_eq!(state(&mut b, 1.0), PetState::BreakFree);
        assert_eq!(state(&mut b, 1.0 + BREAK_FREE_SECONDS + 0.01), PetState::Idle);
    }
}
