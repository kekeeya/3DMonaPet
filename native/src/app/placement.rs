//! Where the pet window goes: its first spot, resizing around its feet, and
//! staying reachable when screens come and go. All in logical pixels.

use super::settings::Position;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// Gap kept between a newly placed pet and the screen's edges.
const MARGIN: f64 = 24.0;

/// Share of the window's height below the pet's feet, kept for the whirl
/// it runs on; it may hang down over the taskbar.
const UNDER_FEET: f64 = 0.107;

/// First launch: bottom-right of the main screen's usable area, standing on
/// the taskbar.
pub fn first_spot(work_area: Rect, width: f64, height: f64) -> (f64, f64) {
    (
        work_area.x + work_area.width - width - MARGIN,
        work_area.y + work_area.height - height * (1.0 - UNDER_FEET),
    )
}

/// A new size for the window that keeps the pet standing where it stood:
/// the bottom centre does not move.
pub fn resize_around_feet(window: Rect, width: f64, height: f64) -> Rect {
    Rect {
        x: window.x + (window.width - width) / 2.0,
        y: window.y + window.height - height,
        width,
        height,
    }
}

/// The point that must stay on some screen: the middle of the pet's body.
/// The rest may hang off an edge, as people like to tuck pets into corners.
fn anchor(window: Rect) -> (f64, f64) {
    (window.x + window.width / 2.0, window.y + window.height * 0.6)
}

/// Where the window should move so it can still be seen and grabbed, or
/// `None` if it is fine where it is. `work_areas[0]` is the main screen.
pub fn keep_reachable(window: Rect, work_areas: &[Rect]) -> Option<(f64, f64)> {
    let (ax, ay) = anchor(window);
    if work_areas.iter().any(|area| area.contains(ax, ay)) {
        return None;
    }
    let main = work_areas.first()?;
    Some(first_spot(*main, window.width, window.height))
}

/// The place the pet was left at, on the screens there were then (`S` tells them
/// apart). Screens waking up can be small, or of another scale, for a moment: the
/// system then moves the pet's window about. That is not where it was left, and it goes
/// back once the screens are as they were.
pub struct Left<S> {
    at: Option<Position>,
    /// None: opened with that place out of reach, on screens not known.
    screens: Option<S>,
    astray: bool,
}

impl<S: PartialEq> Left<S> {
    /// Opened with the pet last left `at`, that being in reach on these screens or not.
    pub fn new(at: Option<Position>, in_reach: bool, screens: S) -> Self {
        let astray = at.is_some() && !in_reach;
        Left { at, screens: (!astray).then_some(screens), astray }
    }

    /// Moved by no doing of the pet's or its user's.
    pub fn stray(&mut self) {
        self.astray = self.at.is_some();
    }

    /// Put somewhere by the user: that is its place, whatever the screens.
    pub fn put(&mut self, screens: S) {
        (self.screens, self.astray) = (Some(screens), false);
    }

    /// The pet's window went to `at` by the app's doing. Whether that is its place now.
    pub fn went(&mut self, at: Position, screens: &S) -> bool {
        if self.screens.as_ref() != Some(screens) {
            self.stray();
        }
        if !self.astray {
            self.at = Some(at);
        }
        !self.astray
    }

    /// Astray, where it is to go back to, if it can by now.
    pub fn back(&self, screens: &S, in_reach: impl FnOnce(Position) -> bool) -> Option<Position> {
        let as_then = self.screens.as_ref().is_none_or(|then| then == screens);
        self.at.filter(|&at| self.astray && as_then && in_reach(at))
    }
}

/// Let go of with its feet at (`x`, `y`), which window the pet lands on if
/// one lies under it (its index): the nearest whose top edge is below its
/// feet, no further than `reach`, that its feet are over and that no window
/// in front hides. `windows` run front to back.
pub fn ledge_below(windows: &[Rect], x: f64, y: f64, reach: f64) -> Option<usize> {
    windows
        .iter()
        .enumerate()
        .filter(|(_, w)| x >= w.x && x < w.x + w.width && w.y >= y - 1.0 && w.y <= y + reach)
        .filter(|(i, w)| !windows[..*i].iter().any(|front| front.contains(x, w.y + 1.0)))
        .min_by(|(_, a), (_, b)| a.y.total_cmp(&b.y))
        .map(|(i, _)| i)
}

/// Gap between the pet's feet, or its head, and the row of buttons.
const ROW_GAP: f64 = 6.0;
/// Room for a button's name under the row.
const ROW_NAMES: f64 = 30.0;

/// Where a row of buttons, `size` big, goes for a pet with its feet at (`x`,
/// `feet`) and the top of its head at `head`: under its feet, or, with no room
/// there in `area`, over its head; all of it in `area`. Its top left, and
/// whether it is over the head.
pub fn row_spot(size: (f64, f64), x: f64, feet: f64, head: f64, area: Rect) -> (f64, f64, bool) {
    let left = (x - size.0 / 2.0).min(area.x + area.width - size.0).max(area.x);
    let below = feet + ROW_GAP;
    let above = below + size.1 + ROW_NAMES > area.y + area.height;
    let top = if above { head - ROW_GAP - size.1 } else { below };
    (left, top.min(area.y + area.height - size.1).max(area.y), above)
}

/// The area of `areas` that (`x`, `y`) is in, or straight above or below; the
/// first (the main screen's) if none.
pub fn area_of(areas: &[Rect], x: f64, y: f64) -> Option<Rect> {
    let beside = |a: &&Rect| x >= a.x && x < a.x + a.width;
    let off = |a: &Rect| (a.y - y).max(y - a.y - a.height).max(0.0);
    areas.iter().filter(beside).min_by(|a, b| off(a).total_cmp(&off(b))).or(areas.first()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Rect = Rect { x: 0.0, y: 25.0, width: 1440.0, height: 800.0 };
    const ROW: (f64, f64) = (339.0, 48.0);

    #[test]
    fn the_buttons_go_under_the_feet_where_there_is_room() {
        assert_eq!(row_spot(ROW, 700.0, 500.0, 200.0, MAIN), (530.5, 506.0, false));
    }

    #[test]
    fn standing_on_the_dock_they_go_over_the_head() {
        assert_eq!(row_spot(ROW, 700.0, 825.0, 500.0, MAIN), (530.5, 446.0, true));
    }

    #[test]
    fn the_buttons_stay_on_the_screen() {
        assert_eq!(row_spot(ROW, 20.0, 500.0, 200.0, MAIN).0, 0.0);
        assert_eq!(row_spot(ROW, 1430.0, 500.0, 200.0, MAIN).0, 1440.0 - 339.0);
        // Filling the screen, its head under the menu bar.
        assert_eq!(row_spot(ROW, 700.0, 825.0, 40.0, MAIN).1, 25.0);
    }

    #[test]
    fn the_area_is_the_screen_the_feet_are_on() {
        let second = Rect { x: 1440.0, y: 0.0, width: 1920.0, height: 1080.0 };
        assert_eq!(area_of(&[MAIN, second], 2000.0, 500.0), Some(second));
        // Its feet over the Dock, just out of the usable area.
        assert_eq!(area_of(&[MAIN, second], 700.0, 850.0), Some(MAIN));
        assert_eq!(area_of(&[MAIN, second], -50.0, 500.0), Some(MAIN));
    }
    const SIDE: Rect = Rect { x: 1440.0, y: 0.0, width: 1920.0, height: 1080.0 };

    fn pet_at(x: f64, y: f64) -> Rect {
        Rect { x, y, width: 360.0, height: 520.0 }
    }

    #[test]
    fn first_spot_stands_bottom_right_on_the_work_area() {
        let (x, y) = first_spot(MAIN, 360.0, 582.0);
        assert_eq!(x, 1440.0 - 360.0 - MARGIN);
        // The room under the feet hangs below the work area.
        assert!((y + 582.0 * (1.0 - UNDER_FEET) - (25.0 + 800.0)).abs() < 1e-9);
    }

    #[test]
    fn resizing_keeps_the_feet_in_place() {
        let resized = resize_around_feet(pet_at(100.0, 200.0), 468.0, 676.0);
        assert_eq!(resized.x + resized.width / 2.0, 100.0 + 180.0);
        assert_eq!(resized.y + resized.height, 200.0 + 520.0);
    }

    #[test]
    fn a_pet_on_any_screen_stays() {
        assert_eq!(keep_reachable(pet_at(500.0, 200.0), &[MAIN, SIDE]), None);
        assert_eq!(keep_reachable(pet_at(2000.0, 300.0), &[MAIN, SIDE]), None);
    }

    #[test]
    fn a_pet_half_off_the_edge_stays() {
        // Body centre still on the main screen.
        assert_eq!(keep_reachable(pet_at(-150.0, 200.0), &[MAIN]), None);
    }

    #[test]
    fn a_pet_on_an_unplugged_screen_comes_back_to_the_main_one() {
        let spot = keep_reachable(pet_at(2000.0, 300.0), &[MAIN]);
        assert_eq!(spot, Some(first_spot(MAIN, 360.0, 520.0)));
    }

    const CORNER: Position = Position { x: 3167.0, y: 1389.0 };
    const ELSEWHERE: Position = Position { x: 455.0, y: 331.0 };

    #[test]
    fn moved_by_waking_screens_it_goes_back_and_the_place_is_kept() {
        let mut left = Left::new(Some(CORNER), true, "usual");
        assert!(left.went(CORNER, &"usual"));
        // The system moves it, then the app, for it to be seen: neither is its place.
        left.stray();
        assert!(!left.went(ELSEWHERE, &"small"));
        assert_eq!(left.back(&"small", |_| false), None);
        assert_eq!(left.back(&"small", |_| true), None);
        assert_eq!(left.back(&"usual", |_| true), Some(CORNER));
        left.put("usual");
        assert!(left.went(CORNER, &"usual"));
        assert_eq!(left.back(&"usual", |_| true), None);
    }

    #[test]
    fn moved_by_the_app_on_other_screens_is_no_place_either() {
        let mut left = Left::new(Some(CORNER), true, "usual");
        assert!(!left.went(ELSEWHERE, &"small"));
        assert_eq!(left.back(&"usual", |_| true), Some(CORNER));
    }

    #[test]
    fn moved_by_the_system_on_the_same_screens_it_goes_back_too() {
        let mut left = Left::new(Some(CORNER), true, "usual");
        left.stray();
        assert_eq!(left.back(&"usual", |_| true), Some(CORNER));
    }

    #[test]
    fn put_down_on_other_screens_it_stays() {
        let mut left = Left::new(Some(CORNER), true, "usual");
        left.stray();
        left.put("small");
        assert!(left.went(ELSEWHERE, &"small"));
        assert_eq!(left.back(&"small", |_| true), None);
    }

    #[test]
    fn opened_before_its_screen_is_there_it_waits_for_it() {
        let mut left = Left::new(Some(CORNER), false, "small");
        assert!(!left.went(ELSEWHERE, &"small"));
        assert_eq!(left.back(&"small", |_| false), None);
        assert_eq!(left.back(&"usual", |_| true), Some(CORNER));
    }

    #[test]
    fn first_opened_where_it_goes_is_its_place() {
        let mut left = Left::new(None, false, "usual");
        left.stray();
        assert!(left.went(CORNER, &"usual"));
    }

    #[test]
    fn no_screens_means_no_move() {
        assert_eq!(keep_reachable(pet_at(5000.0, 5000.0), &[]), None);
    }

    #[test]
    fn lands_on_the_nearest_window_top_below_the_feet() {
        let near = Rect { x: 100.0, y: 400.0, width: 500.0, height: 300.0 };
        let far = Rect { x: 0.0, y: 600.0, width: 800.0, height: 300.0 };
        assert_eq!(ledge_below(&[far, near], 300.0, 350.0, 300.0), Some(1));
        // Too far below, or not under the feet: nothing to land on.
        assert_eq!(ledge_below(&[far], 300.0, 100.0, 300.0), None);
        assert_eq!(ledge_below(&[near], 50.0, 350.0, 300.0), None);
        // A window whose top is above the feet is behind the pet, not under it.
        assert_eq!(ledge_below(&[near], 300.0, 450.0, 300.0), None);
    }

    #[test]
    fn never_lands_on_a_top_edge_another_window_hides() {
        let under = Rect { x: 0.0, y: 400.0, width: 800.0, height: 300.0 };
        let over = Rect { x: 200.0, y: 300.0, width: 300.0, height: 300.0 };
        // `over` is in front and covers `under`'s top edge at x = 300.
        assert_eq!(ledge_below(&[over, under], 300.0, 350.0, 300.0), None);
        assert_eq!(ledge_below(&[over, under], 600.0, 350.0, 300.0), Some(1));
    }
}
