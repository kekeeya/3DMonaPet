//! The effects over the cat: hearts, the marks over its head, and the whirl it runs
//! on. Each is drawn once, as a picture, and the graphics card lays that over the cat.

use super::card::{Card, Encoder, Texture};
use super::paint::{self, Colour, rgb};
use super::pictures;
use crate::app::icons::Step;
use crate::core::math::{V2, v2};
use crate::pet::effects::{Anchor, Effects, Kind};
use objc2_core_foundation::{CFRetained, CGAffineTransform};
use objc2_core_graphics::{CGContext, CGLineCap, CGLineJoin, CGPath};
use objc2_core_text::CTFont;
use objc2_metal::{MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder};
use std::ptr::NonNull;

const PINK: Colour = rgb(0xff6f91);
const WHITE: Colour = rgb(0xffffff);
/// How big the outlines below are, for a mark a pixel big to be stretched from.
const DRAWN: f64 = 100.0;
/// A picture is so many times as wide as its mark is big, to have all of it in.
const ROOM: f64 = 2.0;

/// How big a letter over the head is, of how big the head is.
const LETTER: f64 = 0.45;

/// A picture, as many pixels wide as told.
type Picture = Option<(Texture, u32)>;

#[derive(Default)]
pub struct Marks {
    whirl: Picture,
    hearts: Picture,
    anger: Picture,
    question: Picture,
    exclaim: Picture,
}

/// As `Mark` in the shader.
#[repr(C)]
struct Mark {
    corners: [[f32; 4]; 2],
    opacity: [f32; 4],
}

impl Marks {
    fn of(&mut self, kind: Kind) -> Option<&mut Picture> {
        Some(match kind {
            Kind::Hearts => &mut self.hearts,
            Kind::Anger => &mut self.anger,
            Kind::Question => &mut self.question,
            Kind::Exclaim => &mut self.exclaim,
            Kind::Whirl => &mut self.whirl,
            Kind::Dust => return None,
        })
    }

    /// Makes what pictures are needed and not there yet, or too small to look sharp.
    pub fn make_ready(&mut self, card: &Card, scale: f64, effects: &Effects, anchor: &Anchor) -> Result<(), String> {
        let whirl = effects.whirl(anchor).map(|whirl| (Kind::Whirl, 2.0 * whirl.radius));
        let marks = effects.particles.iter().map(|particle| (particle.kind, particle.shown().size * ROOM));
        for (kind, across) in whirl.into_iter().chain(marks) {
            let across = (across * scale).ceil() as u32;
            let Some(slot) = self.of(kind) else { continue };
            // Growing, it is made again but now and then.
            if slot.as_ref().is_some_and(|&(_, had)| had >= across && had <= across.max(1) * 6) {
                continue;
            }
            // Popping up, a mark is yet to grow to its full size.
            let room = if kind == Kind::Whirl { 1.25 } else { 2.0 };
            let side = ((f64::from(across) * room) as u32).clamp(16, 1024);
            let pixels = if kind == Kind::Whirl {
                let picture = pictures::decode(include_bytes!("../../../assets/effects/whirl.png")).ok_or("no picture of the whirl")?;
                // Blue first, as the others are.
                pictures::shrink(&picture, (side, side)).chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
            } else {
                paint::drawn((side, side), |on| draw(on, kind, f64::from(side), anchor.scale * LETTER))
            };
            *slot = Some((card.picture(MTLPixelFormat::BGRA8Unorm, (side, side), &pixels)?, side.max(across)));
        }
        Ok(())
    }

    /// Lays them over what is drawn, in a window `size` points big.
    pub fn encode(&self, on: &Encoder, size: V2, effects: &Effects, anchor: &Anchor) {
        if let (Some((picture, _)), Some(whirl)) = (&self.whirl, effects.whirl(anchor)) {
            // The drawing laid flat, and spun round on the ground.
            let (sin, cos) = whirl.turn.sin_cos();
            let (r, flat) = (whirl.radius, whirl.flat);
            lay(on, picture, size, whirl.at, v2(cos * r, sin * flat * r), v2(-sin * r, cos * flat * r), whirl.opacity);
        }
        for particle in &effects.particles {
            let picture = match particle.kind {
                Kind::Hearts => &self.hearts,
                Kind::Anger => &self.anger,
                Kind::Question => &self.question,
                Kind::Exclaim => &self.exclaim,
                Kind::Whirl | Kind::Dust => continue,
            };
            let Some((picture, _)) = picture else { continue };
            let shown = particle.shown();
            let (sin, cos) = shown.turn.sin_cos();
            let r = shown.size * shown.scale * ROOM / 2.0;
            lay(on, picture, size, shown.at, v2(cos * r, sin * r), v2(-sin * r, cos * r), shown.opacity);
        }
    }
}

/// Lays a picture down, its middle at `at`, `right` to its right edge from there and
/// `down` to its bottom.
fn lay(on: &Encoder, picture: &Texture, size: V2, at: V2, right: V2, down: V2, opacity: f64) {
    let corner = |x: f64, y: f64| {
        let to = at + right * x + down * y;
        [(to.x / size.x * 2.0 - 1.0) as f32, (1.0 - to.y / size.y * 2.0) as f32]
    };
    let ([a, b], [c, d]) = ([corner(-1.0, -1.0), corner(1.0, -1.0)], [corner(-1.0, 1.0), corner(1.0, 1.0)]);
    let mark = Mark { corners: [[a[0], a[1], b[0], b[1]], [c[0], c[1], d[0], d[1]]], opacity: [opacity as f32; 4] };
    // SAFETY: as the shader has it, copied; the picture is kept as long as it is drawn.
    unsafe {
        on.setVertexBytes_length_atIndex(NonNull::from(&mark).cast(), size_of::<Mark>(), 0);
        on.setFragmentTexture_atIndex(Some(picture), 0);
        on.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
    }
}

/// A mark in the middle of a picture `side` pixels wide; `letters`: how big those are
/// on the screen, in points.
fn draw(on: &CGContext, kind: Kind, side: f64, letters: f64) {
    // What is drawn, how wide it is lined with which colour, and what is drawn over.
    let (shape, line, fill, over) = match kind {
        Kind::Hearts => (paint::outline(&heart(), None), None, Some(PINK), Some((12.0, WHITE))),
        Kind::Anger => (paint::outline(&vein(), None), Some((34.0, WHITE)), None, Some((20.0, rgb(0xff3b3b)))),
        Kind::Question => (letter('?', letters), Some((16.0, WHITE)), Some(rgb(0x4a90e2)), None),
        _ => (letter('!', letters), Some((16.0, WHITE)), Some(rgb(0xffb020)), None),
    };
    let context = Some(on);
    CGContext::translate_ctm(context, side / 2.0, side / 2.0);
    CGContext::scale_ctm(context, side / ROOM / DRAWN, side / ROOM / DRAWN);
    CGContext::set_line_cap(context, CGLineCap::Round);
    CGContext::set_line_join(context, CGLineJoin::Round);
    let stroke = |(width, colour): (f64, Colour)| {
        CGContext::set_rgb_stroke_color(context, colour.r, colour.g, colour.b, colour.a);
        CGContext::set_line_width(context, width);
        CGContext::add_path(context, Some(&shape));
        CGContext::stroke_path(context);
    };
    line.map(stroke);
    if let Some(colour) = fill {
        CGContext::set_rgb_fill_color(context, colour.r, colour.g, colour.b, colour.a);
        CGContext::add_path(context, Some(&shape));
        CGContext::fill_path(context);
    }
    over.map(stroke);
}

fn heart() -> [Step; 4] {
    let at = |x: f64, y: f64| [x * DRAWN, y * DRAWN];
    [
        Step::Move(at(0.0, 0.35)),
        Step::Curve(at(-0.9, -0.2), at(-0.45, -0.85), at(0.0, -0.35)),
        Step::Curve(at(0.45, -0.85), at(0.9, -0.2), at(0.0, 0.35)),
        Step::Close,
    ]
}

/// The manga anger mark: four curved strokes bulging out from a centre.
fn vein() -> Vec<Step> {
    let quarter = |i: u32| {
        let (sin, cos) = (std::f64::consts::FRAC_PI_4 + f64::from(i) * std::f64::consts::FRAC_PI_2).sin_cos();
        let at = |x: f64, y: f64| [(cos * x - sin * y) * DRAWN, (sin * x + cos * y) * DRAWN];
        // A curve towards (0.15, -0.15).
        let towards = |end: f64| end + (0.15 - end) * 2.0 / 3.0;
        [Step::Move(at(0.15, -0.45)), Step::Curve(at(0.15, -towards(0.45)), at(towards(0.45), -0.15), at(0.45, -0.15))]
    };
    (0..4).flat_map(quarter).collect()
}

/// A letter at its boldest, its middle and foot at nought, shaped as the font has it
/// `size` points big: each size has its own shapes.
fn letter(letter: char, size: f64) -> CFRetained<CGPath> {
    let (font, k) = (paint::font(size, 900), DRAWN / size);
    // SAFETY: `NSFont` is what Core Text calls a font too; one letter, which has a
    // glyph in it.
    let shape = unsafe {
        let font: &CTFont = &*objc2::rc::Retained::as_ptr(&font).cast();
        let (mut letter, mut glyph) = (letter as u16, 0u16);
        font.glyphs_for_characters(NonNull::from(&mut letter), NonNull::from(&mut glyph), 1);
        let width = font.advances_for_glyphs(objc2_core_text::CTFontOrientation::Default, NonNull::from(&mut glyph), std::ptr::null_mut(), 1);
        font.path_for_glyph(glyph, &CGAffineTransform { a: k, b: 0.0, c: 0.0, d: -k, tx: -width / 2.0 * k, ty: 0.0 })
    };
    shape.unwrap_or_else(|| paint::outline(&[], None))
}
