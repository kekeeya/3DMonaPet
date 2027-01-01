//! Every so often, while nothing else is going on, Mona does something on its
//! own: walks a few steps, dashes off, or crosses its arms, pleased with itself.
//! It does not sit down of its own accord (its scratching keeps a beat of its
//! own: see the pet).

use super::random::{random, within};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleAction {
    Walk,
    Proud,
    Scratch,
    Run,
    SitUp,
    Dance,
}

/// Seconds between actions, at least and at most.
pub const ACTION_EVERY: [f64; 2] = [20.0, 60.0];

pub struct IdleActions {
    next_at: f64,
}

impl IdleActions {
    pub fn new(now: f64) -> IdleActions {
        IdleActions { next_at: now + within(ACTION_EVERY) }
    }

    /// The action to start at `now`, if one is due. Asked while the pet idles;
    /// `postpone` is for whenever something else is going on. `can_walk`: the
    /// pet may move, not locked in place.
    pub fn due(&mut self, now: f64, can_walk: bool) -> Option<IdleAction> {
        if now < self.next_at {
            return None;
        }
        self.next_at = now + within(ACTION_EVERY);
        let choices = [(IdleAction::Walk, if can_walk { 1.5 } else { 0.0 }), (IdleAction::Proud, 1.0), (IdleAction::Run, if can_walk { 0.8 } else { 0.0 })];
        let mut roll = random() * choices.iter().map(|(_, weight)| weight).sum::<f64>();
        for (action, weight) in choices {
            roll -= weight;
            if roll < 0.0 {
                return Some(action);
            }
        }
        Some(IdleAction::Proud)
    }

    /// Something else is happening: the next action waits a full interval.
    pub fn postpone(&mut self, now: f64) {
        self.next_at = self.next_at.max(now + ACTION_EVERY[0]);
    }
}

#[cfg(test)]
mod tests {
    use super::super::random::start_from;
    use super::*;

    #[test]
    fn one_comes_after_a_wait_and_then_another_wait() {
        start_from(1);
        let mut actions = IdleActions::new(0.0);
        assert_eq!(actions.due(ACTION_EVERY[0] - 0.1, true), None);
        assert!(actions.due(ACTION_EVERY[1], true).is_some());
        assert_eq!(actions.due(ACTION_EVERY[1] + ACTION_EVERY[0] - 0.1, true), None);
    }

    #[test]
    fn something_else_going_on_puts_it_off() {
        start_from(2);
        let mut actions = IdleActions::new(0.0);
        actions.postpone(1000.0);
        assert_eq!(actions.due(1000.0 + ACTION_EVERY[0] - 0.1, true), None);
        assert!(actions.due(1000.0 + ACTION_EVERY[0], true).is_some());
    }

    #[test]
    fn locked_in_place_it_never_walks_and_it_never_sits_by_itself() {
        start_from(3);
        let mut actions = IdleActions::new(0.0);
        let mut seen = Vec::new();
        for i in 1..400 {
            let free = i % 2 == 0;
            let action = actions.due(f64::from(i) * 100.0, free).unwrap();
            assert!(free || action == IdleAction::Proud);
            seen.push(action);
        }
        assert!([IdleAction::Walk, IdleAction::Run, IdleAction::Proud].iter().all(|a| seen.contains(a)));
        assert!(!seen.contains(&IdleAction::SitUp) && !seen.contains(&IdleAction::Scratch));
    }
}
