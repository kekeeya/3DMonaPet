//! Draws the effects over the cat: hearts, the marks over its head, and the whirl it
//! runs on.

use super::card::Card;
use super::paint::{Colour, Painter, rgb};
use super::pictures;
use crate::app::icons::Step;
use crate::pet::effects::{Anchor, Effects, Kind, Shown, Whirl};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, ID3D11Texture2D};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows::core::{Interface, Result, w};
use windows_numerics::Matrix3x2;

const PINK: Colour = rgb(0xff6f91);
const WHITE: Colour = rgb(0xffffff);
/// How big the outlines below are, for one drawn a pixel big to be stretched from.
const DRAWN: f32 = 100.0;

/// What the effects are drawn with, on one card.
#[derive(Default)]
pub struct Marks {
    /// The whirl's picture, as many pixels wide as it is drawn at most.
    whirl: Option<(ID2D1Bitmap, u32)>,
    heart: Option<ID2D1PathGeometry1>,
    /// The anger mark's four strokes.
    vein: Option<ID2D1PathGeometry1>,
    question: Option<ID2D1PathGeometry1>,
    exclaim: Option<ID2D1PathGeometry1>,
    round: Option<ID2D1StrokeStyle1>,
}

/// Turned, stretched, then moved.
fn placed(shown: &Shown, scale: f32) -> Matrix3x2 {
    let (sin, cos) = (shown.turn as f32).sin_cos();
    let k = scale * shown.scale as f32;
    Matrix3x2 { M11: cos * k, M12: sin * k, M21: -sin * k, M22: cos * k, M31: shown.at.x as f32, M32: shown.at.y as f32 }
}

fn kept<'a, T>(slot: &'a mut Option<T>, make: impl FnOnce() -> Result<T>) -> Result<&'a T> {
    if slot.is_none() {
        *slot = Some(make()?);
    }
    slot.as_ref().ok_or_else(windows::core::Error::empty)
}

impl Marks {
    pub fn draw(&mut self, painter: &mut Painter, scale: f32, effects: &Effects, anchor: &Anchor) -> Result<()> {
        if let Some(whirl) = effects.whirl(anchor) {
            self.whirl(painter, scale, &whirl)?;
        }
        for particle in &effects.particles {
            self.mark(painter, particle.kind, &particle.shown())?;
        }
        Ok(())
    }

    fn mark(&mut self, painter: &Painter, kind: Kind, shown: &Shown) -> Result<()> {
        let kit = &*painter.kit;
        let round = kept(&mut self.round, || kit.stroke(true, true, None))?.clone();
        // What is drawn, how wide it is lined with which colour, and what is drawn over.
        let (shape, line, fill, over) = match kind {
            Kind::Hearts => (kept(&mut self.heart, || kit.outline(&heart()))?, None, Some(PINK), Some((12.0, WHITE))),
            Kind::Anger => (kept(&mut self.vein, || kit.outline(&vein()))?, Some((34.0, WHITE)), None, Some((20.0, rgb(0xff3b3b)))),
            Kind::Question => (kept(&mut self.question, || letter(painter, '?'))?, Some((16.0, WHITE)), Some(rgb(0x4a90e2)), None),
            Kind::Exclaim => (kept(&mut self.exclaim, || letter(painter, '!'))?, Some((16.0, WHITE)), Some(rgb(0xffb020)), None),
            Kind::Whirl | Kind::Dust => return Ok(()),
        };
        let faded = |colour: Colour| Colour { a: colour.a * shown.opacity as f32, ..colour };
        let was = painter.moved(placed(shown, shown.size as f32 / DRAWN));
        // SAFETY: drawn between `BeginDraw` and `EndDraw`.
        unsafe {
            if let Some((width, colour)) = line {
                painter.on.DrawGeometry(shape, &painter.brush(faded(colour))?, width, &round);
            }
            if let Some(colour) = fill {
                painter.on.FillGeometry(shape, &painter.brush(faded(colour))?, None);
            }
            if let Some((width, colour)) = over {
                painter.on.DrawGeometry(shape, &painter.brush(faded(colour))?, width, &round);
            }
        }
        painter.back_to(was);
        Ok(())
    }

    /// The drawing laid flat, and spun round on the ground.
    fn whirl(&mut self, painter: &Painter, scale: f32, whirl: &Whirl) -> Result<()> {
        let r = whirl.radius as f32;
        let across = (2.0 * r * scale).ceil() as u32;
        // Made as big as it is drawn: growing, it is made again but now and then.
        if self.whirl.as_ref().is_none_or(|&(_, had)| had < across || had > across * 4) {
            let side = (across + across / 4).clamp(1, 1024);
            let picture = pictures::decode(include_bytes!("../../../assets/effects/whirl.png")).ok_or_else(windows::core::Error::empty)?;
            self.whirl = Some((bitmap(painter.on, &pictures::shrink(&picture, (side, side)), (side, side))?, side.max(across)));
        }
        let Some((picture, _)) = &self.whirl else { return Ok(()) };
        let (sin, cos) = (whirl.turn as f32).sin_cos();
        let flat = whirl.flat as f32;
        let was = painter.moved(Matrix3x2 { M11: cos, M12: sin * flat, M21: -sin, M22: cos * flat, M31: whirl.at.x as f32, M32: whirl.at.y as f32 });
        // SAFETY: as above.
        unsafe { painter.on.DrawBitmap(picture, Some(&D2D_RECT_F { left: -r, top: -r, right: r, bottom: r }), whirl.opacity as f32, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
        painter.back_to(was);
        Ok(())
    }
}

/// A picture on the card, out of premultiplied pixels.
pub fn bitmap(on: &ID2D1RenderTarget, pixels: &[u8], size: (u32, u32)) -> Result<ID2D1Bitmap> {
    let how = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_R8G8B8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
    // SAFETY: there are as many pixels as the size says.
    unsafe { on.CreateBitmap(D2D_SIZE_U { width: size.0, height: size.1 }, Some(pixels.as_ptr().cast()), size.0 * 4, &how) }
}

/// Puts a puff of dust, `size` pixels big, at a place in a picture.
pub fn puff(card: &Card, surface: &IDXGISurface, at: (i32, i32), size: (u32, u32)) -> Result<()> {
    let picture = pictures::decode(include_bytes!("../../../assets/effects/puff.png")).ok_or_else(windows::core::Error::empty)?;
    let pixels = pictures::shrink(&picture, size);
    // The surface keeps its pixels blue first.
    let pixels: Vec<u8> = pixels.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let on: ID3D11Texture2D = surface.cast()?;
    let (x, y) = (at.0 as u32, at.1 as u32);
    let to = D3D11_BOX { left: x, top: y, front: 0, right: x + size.0, bottom: y + size.1, back: 1 };
    // SAFETY: as many pixels as the box holds, which is within the surface.
    unsafe { card.context.UpdateSubresource(&on, 0, Some(&to), pixels.as_ptr().cast(), size.0 * 4, 0) };
    Ok(())
}

/// How wide and tall the puff's picture is.
pub const PUFF: (f64, f64) = (360.0, 410.0);

fn heart() -> [Step; 4] {
    let s = f64::from(DRAWN);
    let at = |x: f64, y: f64| [x * s, y * s];
    [
        Step::Move(at(0.0, 0.35)),
        Step::Curve(at(-0.9, -0.2), at(-0.45, -0.85), at(0.0, -0.35)),
        Step::Curve(at(0.45, -0.85), at(0.9, -0.2), at(0.0, 0.35)),
        Step::Close,
    ]
}

/// The manga anger mark: four curved strokes bulging out from a centre.
fn vein() -> Vec<Step> {
    let s = f64::from(DRAWN);
    let quarter = |i: u32| {
        let (sin, cos) = (std::f64::consts::FRAC_PI_4 + f64::from(i) * std::f64::consts::FRAC_PI_2).sin_cos();
        let at = |x: f64, y: f64| [(cos * x - sin * y) * s, (sin * x + cos * y) * s];
        // A curve towards (0.15, -0.15).
        let towards = |end: f64| end + (0.15 - end) * 2.0 / 3.0;
        [Step::Move(at(0.15, -0.45)), Step::Curve(at(0.15, -towards(0.45)), at(towards(0.45), -0.15), at(0.45, -0.15))]
    };
    (0..4).flat_map(quarter).collect()
}

/// A letter at its boldest, its middle and foot at nought.
fn letter(painter: &Painter, letter: char) -> Result<ID2D1PathGeometry1> {
    let kit = &*painter.kit;
    // SAFETY: plain calls; the one letter and all told of it outlive them.
    unsafe {
        let mut fonts = None;
        kit.write.GetSystemFontCollection(&mut fonts, false)?;
        let fonts = fonts.ok_or_else(windows::core::Error::empty)?;
        let (mut family, mut there) = (0, false.into());
        fonts.FindFamilyName(w!("Arial"), &mut family, &mut there)?;
        let family = fonts.GetFontFamily(if there.as_bool() { family } else { 0 })?;
        let face = family.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_BLACK, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?.CreateFontFace()?;
        let (mut glyph, mut size, mut metrics) = (0u16, DWRITE_GLYPH_METRICS::default(), DWRITE_FONT_METRICS::default());
        face.GetGlyphIndices(&u32::from(letter), 1, &mut glyph)?;
        face.GetDesignGlyphMetrics(&glyph, 1, &mut size, false)?;
        face.GetMetrics(&mut metrics);
        let width = size.advanceWidth as f32 / f32::from(metrics.designUnitsPerEm) * DRAWN;
        let drawn = kit.shapes.CreatePathGeometry()?;
        let sink = drawn.Open()?;
        face.GetGlyphRunOutline(DRAWN, &glyph, None, None, 1, false, false, &sink)?;
        sink.Close()?;
        // Moved over by half its width.
        let moved = kit.shapes.CreatePathGeometry()?;
        let sink = moved.Open()?;
        drawn.Simplify(D2D1_GEOMETRY_SIMPLIFICATION_OPTION_CUBICS_AND_LINES, Some(&Matrix3x2::translation(-width / 2.0, 0.0)), 0.01, &sink)?;
        sink.Close()?;
        Ok(moved)
    }
}
