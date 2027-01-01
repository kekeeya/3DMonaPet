//! Drawing flat things: boxes, words and icons, with Core Graphics and Core Text.
//! Places are in points from the top left, as a page has them.

use crate::app::icons::{Drawing, Icon, SIDE, Step, Stroke};
use objc2::rc::Retained;
use objc2_app_kit::{NSFont, NSFontAttributeName};
use objc2_core_foundation::{CFRetained, CGAffineTransform, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_core_text::CTLine;
use objc2_foundation::{NSAttributedString, NSDictionary, NSNumber, NSString};
use std::collections::HashMap;
use std::ptr::null;

/// Red, green, blue and how opaque, each up to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colour {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

pub const fn rgba(rgb: u32, a: f64) -> Colour {
    Colour { r: ((rgb >> 16) & 0xff) as f64 / 255.0, g: ((rgb >> 8) & 0xff) as f64 / 255.0, b: (rgb & 0xff) as f64 / 255.0, a }
}

pub const fn rgb(rgb: u32) -> Colour {
    rgba(rgb, 1.0)
}

/// The colours of the buttons and the settings, light or dark.
pub struct Theme {
    pub button: Colour,
    pub button_edge: Colour,
    pub button_over: Colour,
    pub button_text: Colour,
    pub title: Colour,
    pub back: Colour,
    pub card: Colour,
    pub line: Colour,
    pub card_edge: Colour,
    pub accent: Colour,
    pub text: Colour,
    pub text_soft: Colour,
    pub ink: Colour,
    pub off: Colour,
    pub well: Colour,
    pub bad: Colour,
    badges: [u32; 11],
}

/// What an icon's badge is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Yellow,
    Blue,
    Mint,
    Matcha,
    Pink,
    Peach,
    Lav,
    Gray,
    Hush,
    Sky,
    Sun,
}

impl Theme {
    pub fn badge(&self, badge: Badge) -> Colour {
        rgb(self.badges[badge as usize])
    }

    pub fn of(dark: bool) -> &'static Theme {
        if dark { &DARK } else { &LIGHT }
    }
}

static LIGHT: Theme = Theme {
    button: rgba(0xfffef9, 0.98),
    button_edge: rgb(0xcfc9f0),
    button_over: rgb(0xf0edff),
    button_text: rgb(0x353754),
    title: rgb(0xf4f0e9),
    back: rgb(0xfffcf6),
    card: rgb(0xfffefc),
    line: rgb(0xece6de),
    card_edge: rgb(0xe4ddd4),
    accent: rgb(0x756fd8),
    text: rgba(0x000000, 0.92),
    text_soft: rgba(0x000000, 0.6),
    ink: rgb(0x262833),
    off: rgb(0xe4ddd4),
    well: rgb(0xf1ece4),
    bad: rgb(0xd0342c),
    badges: [0xf9d77e, 0xbcddf3, 0xbce3d7, 0xd8e6a4, 0xf8c7c7, 0xffd3be, 0xd5d0fa, 0xd9dae1, 0xddc6cf, 0xc7e6f7, 0xffe49b],
};

static DARK: Theme = Theme {
    button: rgba(0x292b34, 0.98),
    button_edge: rgb(0x626078),
    button_over: rgb(0x47435f),
    button_text: rgb(0xf4f1fa),
    title: rgb(0x2b2c34),
    back: rgb(0x23242b),
    card: rgb(0x2d2f38),
    line: rgb(0x454753),
    card_edge: rgb(0x4b4d59),
    accent: rgb(0x9289f0),
    text: rgba(0xffffff, 0.95),
    text_soft: rgba(0xffffff, 0.66),
    ink: rgb(0xf1f0f5),
    off: rgb(0x4b4d59),
    well: rgb(0x3b3d47),
    bad: rgb(0xff8a80),
    badges: [0xd8b969, 0x8eb5d4, 0x89c4b2, 0xaabd72, 0xd79b9f, 0xdca58d, 0xa7a0dc, 0x8b8d99, 0xa88894, 0x8eb5d4, 0xd8b969],
};

/// A rectangle by its edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// A rectangle by its top left and its size.
pub fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
    Area { left: x, top: y, right: x + width, bottom: y + height }
}

pub fn inset(of: Area, by: f64) -> Area {
    Area { left: of.left + by, top: of.top + by, right: of.right - by, bottom: of.bottom - by }
}

impl Area {
    pub fn rect(self) -> CGRect {
        CGRect::new(CGPoint::new(self.left, self.top), CGSize::new(self.right - self.left, self.bottom - self.top))
    }

    pub fn has(self, x: f64, y: f64) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// A rectangle's outline, its corners so round.
pub fn rounded(of: Area, radius: f64) -> CFRetained<CGPath> {
    let rect = of.rect();
    let radius = radius.min(rect.size.width / 2.0).min(rect.size.height / 2.0).max(0.0);
    // SAFETY: nothing turns it.
    unsafe { CGPath::with_rounded_rect(rect, radius, radius, null()) }
}

/// An outline, out of the steps along it, each moved by `by`.
pub fn outline(steps: &[Step], by: Option<&CGAffineTransform>) -> CFRetained<CGPath> {
    let path = CGMutablePath::new();
    let by = by.map_or(null(), std::ptr::from_ref);
    for step in steps {
        // SAFETY: a path of this function's own, and what turns it outlives the calls.
        unsafe {
            match *step {
                Step::Move([x, y]) => CGMutablePath::move_to_point(Some(&path), by, x, y),
                Step::Line([x, y]) => CGMutablePath::add_line_to_point(Some(&path), by, x, y),
                Step::Curve(a, b, to) => CGMutablePath::add_curve_to_point(Some(&path), by, a[0], a[1], b[0], b[1], to[0], to[1]),
                Step::Close => CGMutablePath::close_subpath(Some(&path)),
            }
        }
    }
    CFRetained::from(&*path)
}

/// How words are set: how big, how bold (400 plain, 700 bold).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f64,
    pub weight: i32,
    /// How much further apart than usual the letters are.
    pub apart: f64,
    /// Each digit is as wide as any other.
    pub even: bool,
}

pub const fn set_in(size: f64, weight: i32) -> Type {
    Type { size, weight, apart: 0.0, even: false }
}

fn heavy(weight: i32) -> f64 {
    match weight {
        ..=400 => 0.0,
        ..=500 => 0.23,
        ..=600 => 0.3,
        ..=700 => 0.4,
        _ => 0.62,
    }
}

pub fn font(size: f64, weight: i32) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, heavy(weight))
}

/// Words laid out in a line, and how wide they are.
pub struct Line {
    line: CFRetained<CTLine>,
    pub width: f64,
    size: f64,
    /// There is Chinese in it.
    chinese: bool,
}

/// How far the two faces reach over and under the line letters stand on, for each
/// point of their size.
const LATIN: (f64, f64) = (0.967, 0.211);
const CHINESE: (f64, f64) = (1.06, 0.34);

pub fn line(text: &str, set: Type) -> Line {
    let font = if set.even { NSFont::monospacedDigitSystemFontOfSize_weight(set.size, heavy(set.weight)) } else { font(set.size, set.weight) };
    let kern = NSNumber::new_f64(set.apart);
    // SAFETY: names the system has; and a line's words, `NSAttributedString` being
    // what Core Text takes.
    unsafe {
        let mut names: Vec<&NSString> = vec![NSFontAttributeName, objc2_foundation::ns_string!("CTForegroundColorFromContext")];
        let taken = NSNumber::new_bool(true);
        let mut values: Vec<&objc2::runtime::AnyObject> = vec![&font, &taken];
        if set.apart != 0.0 {
            names.push(objc2_app_kit::NSKernAttributeName);
            values.push(&kern);
        }
        let how = NSDictionary::from_slices(&names, &values);
        let words = NSAttributedString::new_with_attributes(&NSString::from_str(text), &how);
        let line = CTLine::with_attributed_string(&*Retained::as_ptr(&words).cast());
        let width = line.typographic_bounds(std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        Line { line, width, size: set.size, chinese: text.chars().any(|c| c >= '\u{2e80}') }
    }
}

/// Icons read out of their files.
#[derive(Default)]
pub struct Kit {
    icons: HashMap<Icon, Drawing>,
}

/// Draws on something whose y goes down the page.
pub struct Painter<'a> {
    pub kit: &'a mut Kit,
    pub on: &'a CGContext,
    /// How many pixels a point is.
    pub scale: f64,
}

impl Painter<'_> {
    pub fn colour(&self, colour: Colour) {
        CGContext::set_rgb_fill_color(Some(self.on), colour.r, colour.g, colour.b, colour.a);
    }

    pub fn line_colour(&self, colour: Colour) {
        CGContext::set_rgb_stroke_color(Some(self.on), colour.r, colour.g, colour.b, colour.a);
    }

    /// Its edges at whole pixels, as a page has all its boxes.
    fn snapped(&self, of: Area) -> Area {
        Area { left: self.whole(of.left), top: self.whole(of.top), right: self.whole(of.right), bottom: self.whole(of.bottom) }
    }

    pub fn fill(&self, at: Area, radius: f64, colour: Colour) {
        self.fill_path(&rounded(self.snapped(at), radius), colour);
    }

    fn fill_path(&self, path: &CGPath, colour: Colour) {
        self.colour(colour);
        CGContext::add_path(Some(self.on), Some(path));
        CGContext::fill_path(Some(self.on));
    }

    /// A box and the edge round it, within it, as a page draws them.
    pub fn boxed(&self, at: Area, radius: f64, colour: Colour, edge: Colour, width: f64) {
        let at = self.snapped(at);
        self.fill_path(&rounded(at, radius), edge);
        // Its inside over the edge: seen through a little, it lets the edge show, so
        // that is left out of it first.
        let inner = rounded(inset(at, width), radius - width);
        CGContext::save_g_state(Some(self.on));
        CGContext::add_path(Some(self.on), Some(&inner));
        CGContext::clip(Some(self.on));
        CGContext::set_blend_mode(Some(self.on), CGBlendMode::Copy);
        self.fill_path(&rounded(at, 0.0), colour);
        CGContext::restore_g_state(Some(self.on));
    }

    pub fn edge(&self, of: Area, radius: f64, colour: Colour, width: f64) {
        self.line_colour(colour);
        CGContext::set_line_width(Some(self.on), width);
        CGContext::add_path(Some(self.on), Some(&rounded(of, radius)));
        CGContext::stroke_path(Some(self.on));
    }

    /// A line along so many steps, its ends and corners round.
    pub fn stroke(&self, steps: &[Step], colour: Colour, width: f64) {
        let on = Some(self.on);
        self.line_colour(colour);
        CGContext::set_line_width(on, width);
        CGContext::set_line_cap(on, CGLineCap::Round);
        CGContext::set_line_join(on, CGLineJoin::Round);
        CGContext::add_path(on, Some(&outline(steps, None)));
        CGContext::stroke_path(on);
    }

    /// A box with a soft shadow, `blur` out from it at most, as a page draws one.
    pub fn shadow(&self, of: Area, radius: f64, down: f64, blur: f64, colour: Colour) {
        let on = Some(self.on);
        CGContext::save_g_state(on);
        // Where it falls is in pixels, whichever way the page goes: up is up.
        let dark = CGColor::new_srgb(colour.r, colour.g, colour.b, colour.a);
        CGContext::set_shadow_with_color(on, CGSize::new(0.0, -down * self.scale), blur * self.scale, Some(&dark));
        self.fill(of, radius, rgb(0xffffff));
        CGContext::restore_g_state(on);
    }

    /// Where letters stand, in a line of a page whose middle is at `middle`.
    fn stand_at(&self, line: &Line, middle: f64) -> f64 {
        // A page has the line's own height round its middle, all in whole points.
        let whole = |v: f64| (v * line.size).round();
        let (mut over, mut under) = (whole(LATIN.0), whole(LATIN.1));
        if line.chinese {
            (over, under) = (over.max(whole(CHINESE.0)), under.max(whole(CHINESE.1)));
            // Of this size alone a page has it lower.
            if line.size == 14.0 {
                over += 1.0;
            }
        }
        self.whole(middle + (over - under) / 2.0)
    }

    /// A line under words drawn so.
    pub fn underline(&self, line: &Line, x: f64, middle: f64, colour: Colour) {
        self.fill(area(x, self.stand_at(line, middle) + 1.0, line.width, 1.0), 0.0, colour);
    }

    /// Words from `x` on, in a line of a page whose middle is at `middle`.
    pub fn words(&self, line: &Line, x: f64, middle: f64, colour: Colour) {
        let stands_at = self.stand_at(line, middle);
        self.colour(colour);
        let on = Some(self.on);
        CGContext::set_text_matrix(on, CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: 0.0 });
        CGContext::set_text_position(on, x, stands_at);
        // SAFETY: drawn on what it was given.
        unsafe { line.line.draw(self.on) };
    }

    /// To a whole pixel.
    pub fn whole(&self, v: f64) -> f64 {
        (v * self.scale).round() / self.scale
    }

    /// How wide an edge is drawn, as a page has it: whole pixels, no more than told,
    /// but one at least.
    pub fn hairline(&self, width: f64) -> f64 {
        (width * self.scale + 0.01).floor().max(1.0) / self.scale
    }

    /// Draws `what` stretched so much about a place.
    pub fn stretched(&mut self, by: f64, about: (f64, f64), what: impl FnOnce(&mut Self)) {
        let on = Some(self.on);
        CGContext::save_g_state(on);
        CGContext::translate_ctm(on, about.0, about.1);
        CGContext::scale_ctm(on, by, by);
        CGContext::translate_ctm(on, -about.0, -about.1);
        what(self);
        CGContext::restore_g_state(on);
    }

    /// An icon, so big, with its top left there.
    pub fn icon(&mut self, icon: Icon, x: f64, y: f64, side: f64) {
        let on = Some(self.on);
        let drawing = self.kit.icons.entry(icon).or_insert_with(|| icon.drawing());
        CGContext::save_g_state(on);
        CGContext::translate_ctm(on, (x * self.scale).round() / self.scale, (y * self.scale).round() / self.scale);
        CGContext::scale_ctm(on, side / SIDE, side / SIDE);
        for shape in &drawing.shapes {
            CGContext::save_g_state(on);
            if let (true, Some((steps, width))) = (shape.cut, &drawing.cut) {
                clip_to_all_but(self.on, steps, *width);
            }
            let [a, b, c, d, tx, ty] = shape.by.0;
            CGContext::concat_ctm(on, CGAffineTransform { a, b, c, d, tx, ty });
            let path = outline(&shape.steps, None);
            if let Some((colour, opacity)) = shape.fill {
                let of = rgba(colour, opacity);
                CGContext::set_rgb_fill_color(on, of.r, of.g, of.b, of.a);
                CGContext::add_path(on, Some(&path));
                CGContext::fill_path(on);
            }
            if let Some(stroke) = &shape.stroke {
                stroked(self.on, &path, stroke);
            }
            CGContext::restore_g_state(on);
        }
        CGContext::restore_g_state(on);
    }

    /// An icon in the middle of its round-cornered badge.
    pub fn badge(&mut self, icon: Icon, colour: Colour, at: Area, radius: f64, side: f64) {
        self.fill(at, radius, colour);
        // At a whole point, as a page puts it.
        self.icon(icon, ((at.left + at.right - side) / 2.0).round(), ((at.top + at.bottom - side) / 2.0).round(), side);
    }
}

fn stroked(on: &CGContext, path: &CGPath, how: &Stroke) {
    let (on, colour) = (Some(on), rgb(how.colour));
    CGContext::set_rgb_stroke_color(on, colour.r, colour.g, colour.b, colour.a);
    CGContext::set_line_width(on, how.width);
    CGContext::set_line_cap(on, if how.round_ends { CGLineCap::Round } else { CGLineCap::Butt });
    CGContext::set_line_join(on, if how.round_corners { CGLineJoin::Round } else { CGLineJoin::Miter });
    CGContext::set_miter_limit(on, 4.0);
    let dashes: Vec<CGFloat> = how.dashes.iter().flatten().copied().collect();
    // SAFETY: as many as told, copied.
    unsafe { CGContext::set_line_dash(on, 0.0, if dashes.is_empty() { null() } else { dashes.as_ptr() }, dashes.len()) };
    CGContext::add_path(on, Some(path));
    CGContext::stroke_path(on);
}

/// Has only what is off a line across an icon drawn on.
fn clip_to_all_but(on: &CGContext, steps: &[Step], width: f64) {
    // SAFETY: plain calls; nothing turns the paths.
    unsafe {
        let Some(line) = CGPath::new_copy_by_stroking_path(Some(&outline(steps, None)), null(), width, CGLineCap::Round, CGLineJoin::Round, 4.0) else { return };
        CGContext::add_rect(Some(on), CGRect::new(CGPoint::new(-4.0, -4.0), CGSize::new(SIDE + 8.0, SIDE + 8.0)));
        CGContext::add_path(Some(on), Some(&line));
        CGContext::eo_clip(Some(on));
    }
}

/// Something of `size` pixels drawn in memory, its y going down and nothing on it to
/// begin with: blue, green, red and how opaque, a byte each, colours as far as they show.
pub fn drawn(size: (u32, u32), draw: impl FnOnce(&CGContext)) -> Vec<u8> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let mut pixels = vec![0u8; width * height * 4];
    // SAFETY: the pixels are as many as told, and there longer than what draws on them.
    unsafe {
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB));
        let how = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        if let Some(on) = CGBitmapContextCreate(pixels.as_mut_ptr().cast(), width, height, 8, width * 4, space.as_deref(), how) {
            CGContext::translate_ctm(Some(&on), 0.0, height as f64);
            CGContext::scale_ctm(Some(&on), 1.0, -1.0);
            // As a page's letters: thin, not made up for on a dark ground.
            CGContext::set_should_smooth_fonts(Some(&on), false);
            draw(&on);
        }
    }
    pixels
}
