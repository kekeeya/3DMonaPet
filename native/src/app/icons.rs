//! The icons, all drawn alike: the user's cat and the gear's bold strokes. The same
//! thing has the same icon, on the same colour, at the pet's feet and in the
//! settings. They are the other version's own drawings (SVG), read here into plain
//! shapes: only as much of SVG as they use.

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Dance,
    Nod,
    Off,
    Stand,
    Sit,
    Hide,
    Gear,
    Screen,
    Size,
    Pin,
    Lock,
    Through,
    Full,
    Paw,
    Moon,
    Keys,
    Power,
    Dock,
    Lang,
}

impl Icon {
    fn source(self) -> &'static str {
        macro_rules! drawn {
            ($name:literal) => {
                include_str!(concat!("../../../app/src/ui/icons/", $name, ".svg"))
            };
        }
        match self {
            Icon::Dance => drawn!("music-dance"),
            Icon::Nod => drawn!("music-nod"),
            Icon::Off => drawn!("music-off"),
            Icon::Stand => drawn!("stand"),
            Icon::Sit => drawn!("sit"),
            Icon::Hide => drawn!("hide"),
            Icon::Gear => drawn!("settings"),
            Icon::Screen => drawn!("set-screen"),
            Icon::Size => drawn!("set-size"),
            Icon::Pin => drawn!("set-pin"),
            Icon::Lock => drawn!("set-lock"),
            Icon::Through => drawn!("set-through"),
            Icon::Full => drawn!("set-full"),
            Icon::Paw => drawn!("set-paw"),
            Icon::Moon => drawn!("set-moon"),
            Icon::Keys => drawn!("set-keys"),
            Icon::Power => drawn!("set-power"),
            Icon::Dock => drawn!("set-dock"),
            Icon::Lang => drawn!("set-lang"),
        }
    }

    pub fn drawing(self) -> Drawing {
        read(self.source())
    }
}

/// How wide and tall the icons are drawn.
pub const SIDE: f64 = 48.0;

type Point = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub colour: u32,
    pub width: f64,
    pub round_ends: bool,
    pub round_corners: bool,
    /// How long its dashes and the gaps between them are, if it has any.
    pub dashes: Option<[f64; 2]>,
}

/// An outline, its own places turned and moved by `by` onto the icon, and how it is
/// filled (a colour, and how opaque) and stroked.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub by: Move,
    pub steps: Vec<Step>,
    pub fill: Option<(u32, f64)>,
    pub stroke: Option<Stroke>,
    /// The drawing's cut goes through it.
    pub cut: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub shapes: Vec<Shape>,
    /// A line, so wide, with round ends, that the shapes said to be are cut through by.
    pub cut: Option<(Vec<Step>, f64)>,
}

/// A place moved: x' = a x + c y + e, y' = b x + d y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move(pub [f64; 6]);

impl Move {
    const NONE: Move = Move([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// First `then`, then this.
    fn after(self, then: Move) -> Move {
        let ([a, b, c, d, e, f], [p, q, r, s, t, u]) = (self.0, then.0);
        Move([a * p + c * q, b * p + d * q, a * r + c * s, b * r + d * s, a * t + c * u + e, b * t + d * u + f])
    }

    fn read(text: &str) -> Move {
        let mut all = Move::NONE;
        for one in text.split(')') {
            let Some((name, values)) = one.split_once('(') else { continue };
            let v = numbers(values);
            let at = |i: usize, other: f64| v.get(i).copied().unwrap_or(other);
            all = all.after(match name.trim() {
                "translate" => Move([1.0, 0.0, 0.0, 1.0, at(0, 0.0), at(1, 0.0)]),
                "scale" => Move([at(0, 1.0), 0.0, 0.0, at(1, at(0, 1.0)), 0.0, 0.0]),
                "rotate" => {
                    let (sin, cos) = at(0, 0.0).to_radians().sin_cos();
                    let (x, y) = (at(1, 0.0), at(2, 0.0));
                    Move([cos, sin, -sin, cos, x - cos * x + sin * y, y - sin * x - cos * y])
                }
                _ => Move::NONE,
            });
        }
        all
    }
}

/// The numbers in a list, however they are run together: `4.600 -12.900Q0`, `.3-.5`.
fn numbers(text: &str) -> Vec<f64> {
    let (mut all, mut one) = (Vec::new(), String::new());
    for c in text.chars().chain([' ']) {
        let ends = !(c.is_ascii_digit() || c == '.') || (c == '.' && one.contains('.'));
        if ends {
            all.extend(one.parse::<f64>());
            one.clear();
        }
        if c.is_ascii_digit() || c == '.' || c == '-' {
            one.push(c);
        }
    }
    all
}

/// A path's own shorthand, into steps.
fn steps(path: &str) -> Vec<Step> {
    let mut all = Vec::new();
    let (mut at, mut start, mut bend) = ([0.0; 2], [0.0; 2], None);
    let mut rest = path.trim();
    while let Some(letter) = rest.chars().next() {
        let end = rest[1..].find(|c: char| c.is_ascii_alphabetic()).map_or(rest.len(), |i| i + 1);
        let v = numbers(&rest[1..end]);
        rest = rest[end..].trim_start();
        let small = letter.is_ascii_lowercase();
        let from = |at: Point, x: f64, y: f64| if small { [at[0] + x, at[1] + y] } else { [x, y] };
        // More places than the letter takes are more of the same.
        let mut line = |at: &mut Point, to: Point, first: bool| {
            all.push(if first { Step::Move(to) } else { Step::Line(to) });
            *at = to;
        };
        match letter.to_ascii_uppercase() {
            'M' => {
                for (i, p) in v.chunks_exact(2).enumerate() {
                    let to = from(at, p[0], p[1]);
                    if i == 0 {
                        start = to;
                    }
                    line(&mut at, to, i == 0);
                }
            }
            'L' => v.chunks_exact(2).for_each(|p| {
                let to = from(at, p[0], p[1]);
                line(&mut at, to, false);
            }),
            'H' => v.iter().for_each(|&x| {
                let to = [if small { at[0] + x } else { x }, at[1]];
                line(&mut at, to, false);
            }),
            'V' => v.iter().for_each(|&y| {
                let to = [at[0], if small { at[1] + y } else { y }];
                line(&mut at, to, false);
            }),
            'C' => {
                for p in v.chunks_exact(6) {
                    let [a, b, to] = [0, 2, 4].map(|i| from(at, p[i], p[i + 1]));
                    all.push(Step::Curve(a, b, to));
                    (at, bend) = (to, Some(b));
                }
                continue;
            }
            'S' => {
                for p in v.chunks_exact(4) {
                    let [b, to] = [0, 2].map(|i| from(at, p[i], p[i + 1]));
                    let a = bend.map_or(at, |bend: Point| [2.0 * at[0] - bend[0], 2.0 * at[1] - bend[1]]);
                    all.push(Step::Curve(a, b, to));
                    (at, bend) = (to, Some(b));
                }
                continue;
            }
            'Q' => {
                for p in v.chunks_exact(4) {
                    let [q, to] = [0, 2].map(|i| from(at, p[i], p[i + 1]));
                    let towards = |end: Point| [end[0] + (q[0] - end[0]) * 2.0 / 3.0, end[1] + (q[1] - end[1]) * 2.0 / 3.0];
                    all.push(Step::Curve(towards(at), towards(to), to));
                    at = to;
                }
            }
            'A' => {
                for p in v.chunks_exact(7) {
                    let to = from(at, p[5], p[6]);
                    arc(&mut all, at, to, p[0], p[3] != 0.0, p[4] != 0.0);
                    at = to;
                }
            }
            'Z' => {
                all.push(Step::Close);
                at = start;
            }
            _ => {}
        }
        bend = None;
    }
    all
}

/// Part of a circle, from one place on it to another.
fn arc(steps: &mut Vec<Step>, from: Point, to: Point, radius: f64, long: bool, clockwise: bool) {
    let (dx, dy) = ((to[0] - from[0]) / 2.0, (to[1] - from[1]) / 2.0);
    let half = dx.hypot(dy);
    let r = radius.max(half);
    let off = (r * r - half * half).max(0.0).sqrt() / half * if long == clockwise { -1.0 } else { 1.0 };
    let middle = [from[0] + dx - dy * off, from[1] + dy + dx * off];
    let angle = |p: Point| (p[1] - middle[1]).atan2(p[0] - middle[0]);
    let mut sweep = angle(to) - angle(from);
    if clockwise && sweep < 0.0 {
        sweep += 2.0 * PI;
    } else if !clockwise && sweep > 0.0 {
        sweep -= 2.0 * PI;
    }
    round(steps, middle, [r, r], angle(from), sweep);
}

/// Along an ellipse, from an angle on, by curves of a quarter at most.
fn round(steps: &mut Vec<Step>, middle: Point, radii: Point, from: f64, sweep: f64) {
    let parts = (sweep.abs() / (PI / 2.0) - 1e-9).ceil().max(1.0);
    let part = sweep / parts;
    let k = 4.0 / 3.0 * (part / 4.0).tan();
    for i in 0..parts as usize {
        let (a, b) = (from + part * i as f64, from + part * (i + 1) as f64);
        let on = |angle: f64, out: f64| {
            let (sin, cos) = angle.sin_cos();
            [middle[0] + radii[0] * (cos - out * sin), middle[1] + radii[1] * (sin + out * cos)]
        };
        steps.push(Step::Curve(on(a, k), on(b, -k), on(b, 0.0)));
    }
}

fn ellipse(x: f64, y: f64, rx: f64, ry: f64) -> Vec<Step> {
    let mut steps = vec![Step::Move([x + rx, y])];
    round(&mut steps, [x, y], [rx, ry], 0.0, 2.0 * PI);
    steps.push(Step::Close);
    steps
}

/// A rectangle with its corners rounded.
fn rectangle(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<Step> {
    let mut steps = vec![Step::Move([x + r, y])];
    for (corner, to, from) in [([x + w - r, y + r], [x + w - r, y], -0.5), ([x + w - r, y + h - r], [x + w, y + h - r], 0.0), ([x + r, y + h - r], [x + r, y + h], 0.5), ([x + r, y + r], [x, y + r], 1.0)] {
        steps.push(Step::Line(to));
        if r > 0.0 {
            round(&mut steps, corner, [r, r], from * PI, 0.5 * PI);
        }
    }
    steps.push(Step::Close);
    steps
}

/// What an element's shapes take from those it is in.
#[derive(Clone, Copy)]
struct Within<'a> {
    by: Move,
    fill: Option<&'a str>,
    cut: bool,
}

fn read(svg: &str) -> Drawing {
    let mut drawing = Drawing::default();
    let mut within = vec![Within { by: Move::NONE, fill: None, cut: false }];
    let mut masking = false;
    for element in svg.split('<').skip(1) {
        let Some((element, _)) = element.split_once('>') else { continue };
        let (closed, element) = (element.ends_with('/'), element.trim_end_matches('/'));
        let (name, attributes) = element.split_once(' ').unwrap_or((element, ""));
        let value = |of: &str| attributes.split_once(&format!("{of}=\"")).filter(|(before, _)| before.is_empty() || before.ends_with(' ')).and_then(|(_, after)| after.split_once('"')).map(|(value, _)| value);
        let number = |of: &str| value(of).and_then(|v| v.parse::<f64>().ok());
        let outer = *within.last().expect("the drawing itself");
        let inner = Within {
            by: value("transform").map_or(outer.by, |by| outer.by.after(Move::read(by))),
            fill: value("fill").or(outer.fill),
            cut: outer.cut || value("mask").is_some(),
        };
        let steps = match name {
            "mask" => {
                masking = true;
                continue;
            }
            "/mask" => {
                masking = false;
                continue;
            }
            "g" | "svg" => {
                if !closed {
                    within.push(inner);
                }
                continue;
            }
            "/g" | "/svg" => {
                within.pop();
                continue;
            }
            "path" => steps(value("d").unwrap_or_default()),
            "circle" | "ellipse" => {
                let r = number("r");
                ellipse(number("cx").unwrap_or(0.0), number("cy").unwrap_or(0.0), r.or(number("rx")).unwrap_or(0.0), r.or(number("ry")).unwrap_or(0.0))
            }
            "rect" => rectangle(number("x").unwrap_or(0.0), number("y").unwrap_or(0.0), number("width").unwrap_or(0.0), number("height").unwrap_or(0.0), number("rx").unwrap_or(0.0)),
            _ => continue,
        };
        let width = number("stroke-width").unwrap_or(1.0);
        if masking {
            // All of it but a line drawn over it.
            if name == "path" {
                drawing.cut = Some((steps, width));
            }
            continue;
        }
        let stroke = value("stroke").and_then(colour).map(|colour| Stroke {
            colour,
            width,
            round_ends: value("stroke-linecap") == Some("round"),
            round_corners: value("stroke-linejoin") == Some("round"),
            dashes: value("stroke-dasharray").map(numbers).filter(|d| d.len() == 2).map(|d| [d[0], d[1]]),
        });
        let fill = colour(inner.fill.unwrap_or("#000000")).map(|colour| (colour, number("fill-opacity").unwrap_or(1.0)));
        drawing.shapes.push(Shape { by: inner.by, steps, fill, stroke, cut: inner.cut });
    }
    drawing
}

fn colour(text: &str) -> Option<u32> {
    text.strip_prefix('#').and_then(|hex| u32::from_str_radix(hex, 16).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 19] = [
        Icon::Dance, Icon::Nod, Icon::Off, Icon::Stand, Icon::Sit, Icon::Hide, Icon::Gear, Icon::Screen, Icon::Size, Icon::Pin, Icon::Lock, Icon::Through, Icon::Full, Icon::Paw, Icon::Moon, Icon::Keys,
        Icon::Power, Icon::Dock, Icon::Lang,
    ];

    #[test]
    fn numbers_run_together_are_told_apart() {
        assert_eq!(numbers("-9.500 -15.500 .3-.5 45.099999999999994"), [-9.5, -15.5, 0.3, -0.5, 45.099999999999994]);
        assert_eq!(numbers("M1.5.5"), [1.5, 0.5]);
    }

    #[test]
    fn every_icon_is_drawn_within_its_square() {
        for icon in ALL {
            let drawing = icon.drawing();
            assert!(!drawing.shapes.is_empty(), "{icon:?}");
            assert_eq!(drawing.cut.is_some(), icon == Icon::Off);
            for shape in &drawing.shapes {
                assert!(shape.fill.is_some() || shape.stroke.is_some(), "{icon:?}");
                assert!(matches!(shape.steps[0], Step::Move(_)), "{icon:?}");
                for step in &shape.steps {
                    let (Step::Move([x, y]) | Step::Line([x, y]) | Step::Curve(_, _, [x, y])) = *step else { continue };
                    let [a, b, c, d, e, f] = shape.by.0;
                    let (x, y) = (a * x + c * y + e, b * x + d * y + f);
                    assert!((0.0..=SIDE).contains(&x) && (0.0..=SIDE).contains(&y), "{icon:?}: {x} {y}");
                }
            }
        }
    }

    #[test]
    fn an_arc_ends_where_it_is_to_and_stays_on_its_circle() {
        let steps = steps("M16 22V16.500A8 8 0 0 1 32 16.500V22");
        let Step::Curve(_, _, top) = steps[2] else { panic!("{steps:?}") };
        assert!((top[0] - 24.0).abs() < 1e-9 && (top[1] - 8.5).abs() < 1e-9, "{top:?}");
        let Step::Curve(_, _, end) = steps[3] else { panic!("{steps:?}") };
        assert!((end[0] - 32.0).abs() < 1e-9 && (end[1] - 16.5).abs() < 1e-9, "{end:?}");
    }

    #[test]
    fn turned_about_a_place_that_place_stays() {
        let Move([a, b, c, d, e, f]) = Move::read("rotate(-18 -9.600 -1.300)");
        let (x, y) = (-9.6, -1.3);
        assert!((a * x + c * y + e - x).abs() < 1e-9 && (b * x + d * y + f - y).abs() < 1e-9);
    }
}
