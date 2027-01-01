//! Drawing flat things: boxes, words and icons, with Direct2D and DirectWrite.

use super::card::shapes;
use crate::app::icons::{Icon, SIDE, Step, Stroke};
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

/// Red, green, blue and how opaque, each up to 1.
pub type Colour = D2D1_COLOR_F;

pub const fn rgba(rgb: u32, a: f32) -> Colour {
    D2D1_COLOR_F { r: ((rgb >> 16) & 0xff) as f32 / 255.0, g: ((rgb >> 8) & 0xff) as f32 / 255.0, b: (rgb & 0xff) as f32 / 255.0, a }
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

/// A rectangle by its top left and its size.
pub fn area(x: f32, y: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + width, bottom: y + height }
}

pub fn inset(of: D2D_RECT_F, by: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: of.left + by, top: of.top + by, right: of.right - by, bottom: of.bottom - by }
}

pub fn rounded(rect: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }
}

/// Outlines made ready to be drawn, with how each is drawn.
struct Outline {
    shape: ID2D1PathGeometry1,
    by: Matrix3x2,
    fill: Option<Colour>,
    stroke: Option<(Colour, f32, ID2D1StrokeStyle1)>,
    cut: bool,
}

/// An icon ready to be drawn, and what of it shows where a line cuts it.
struct Drawn {
    outlines: Vec<Outline>,
    kept: Option<ID2D1PathGeometry1>,
}

/// What drawing takes that belongs to no window.
pub struct Kit {
    pub shapes: ID2D1Factory1,
    pub write: IDWriteFactory,
    /// Has Chinese set in the face it has beside Windows' own.
    chinese: Option<IDWriteFontFallback>,
    icons: HashMap<Icon, Drawn>,
}

/// How words are set: how big, how bold (400 plain, 700 bold).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub weight: i32,
}

pub const fn set_in(size: f32, weight: i32) -> Type {
    Type { size, weight }
}

/// Words laid out in a line, and how wide they are.
pub struct Line {
    layout: IDWriteTextLayout,
    pub width: f32,
    /// How far below its top the letters stand.
    baseline: f32,
    size: f32,
    /// There is Chinese in it.
    chinese: bool,
}

/// How far the two faces reach over and under the line letters stand on, for each
/// pixel of their size.
const LATIN: (f32, f32) = (1.079, 0.251);
const CHINESE: (f32, f32) = (1.058, 0.262);

impl Line {
    /// Has a line drawn under it.
    pub fn underlined(self) -> Line {
        // SAFETY: a plain call.
        let _ = unsafe { self.layout.SetUnderline(true, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX }) };
        self
    }
}

impl Kit {
    pub fn new() -> Result<Kit> {
        // SAFETY: plain calls.
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // Windows 8.1 and later; before, whatever Windows sees fit.
            let chinese = write.cast::<IDWriteFactory2>().and_then(|write| {
                let builder = write.CreateFontFallbackBuilder()?;
                let ranges = [(0x2e80, 0x9fff), (0xf900, 0xfaff), (0xfe30, 0xfe4f), (0xff00, 0xffef)].map(|(first, last)| DWRITE_UNICODE_RANGE { first, last });
                builder.AddMapping(&ranges, &[w!("Microsoft YaHei UI").as_ptr()], None, None, None, 1.0)?;
                builder.AddMappings(&write.GetSystemFontFallback()?)?;
                builder.CreateFontFallback()
            });
            Ok(Kit { shapes: shapes()?, write, chinese: chinese.ok(), icons: HashMap::new() })
        }
    }

    pub fn line(&self, text: &str, set: Type) -> Result<Line> {
        // SAFETY: plain calls; the text is copied.
        unsafe {
            let format = self.write.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT(set.weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, set.size, w!("zh-CN"))?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if let (Some(chinese), Ok(format)) = (&self.chinese, format.cast::<IDWriteTextFormat1>()) {
                let _ = format.SetFontFallback(chinese);
            }
            let chinese = text.chars().any(|c| c >= '\u{2e80}');
            let text: Vec<u16> = text.encode_utf16().collect();
            let layout = self.write.CreateTextLayout(&text, &format, 10000.0, 1000.0)?;
            let (mut size, mut first, mut count) = (DWRITE_TEXT_METRICS::default(), [DWRITE_LINE_METRICS::default(); 1], 0);
            layout.GetMetrics(&mut size)?;
            layout.GetLineMetrics(Some(&mut first), &mut count)?;
            Ok(Line { layout, width: size.widthIncludingTrailingWhitespace, baseline: first[0].baseline, size: set.size, chinese })
        }
    }

    /// An outline, out of the steps along it.
    pub fn outline(&self, steps: &[Step]) -> Result<ID2D1PathGeometry1> {
        let at = |[x, y]: [f64; 2]| Vector2 { X: x as f32, Y: y as f32 };
        // SAFETY: each figure is begun before it is drawn, and ended before the next.
        unsafe {
            let shape = self.shapes.CreatePathGeometry()?;
            let sink = shape.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            let mut open = false;
            for step in steps {
                match *step {
                    Step::Move(to) => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        sink.BeginFigure(at(to), D2D1_FIGURE_BEGIN_FILLED);
                        open = true;
                    }
                    Step::Line(to) if open => sink.AddLine(at(to)),
                    Step::Curve(a, b, to) if open => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: at(a), point2: at(b), point3: at(to) }),
                    Step::Close if open => {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                    _ => {}
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            sink.Close()?;
            Ok(shape)
        }
    }

    /// How a line is drawn: its ends and corners round or not, in dashes (so long, and
    /// so far apart, in widths of it) or not.
    pub fn stroke(&self, round_ends: bool, round_corners: bool, dashes: Option<[f32; 2]>) -> Result<ID2D1StrokeStyle1> {
        let cap = if round_ends { D2D1_CAP_STYLE_ROUND } else { D2D1_CAP_STYLE_FLAT };
        let how = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: cap,
            endCap: cap,
            dashCap: cap,
            lineJoin: if round_corners { D2D1_LINE_JOIN_ROUND } else { D2D1_LINE_JOIN_MITER },
            miterLimit: 4.0,
            dashStyle: if dashes.is_some() { D2D1_DASH_STYLE_CUSTOM } else { D2D1_DASH_STYLE_SOLID },
            ..Default::default()
        };
        // SAFETY: a plain call.
        unsafe { self.shapes.CreateStrokeStyle(&how, dashes.as_ref().map(|d| &d[..])) }
    }

    fn drawn(&mut self, icon: Icon) -> Result<&Drawn> {
        if !self.icons.contains_key(&icon) {
            let drawing = icon.drawing();
            let styled = |s: &Stroke| {
                let width = s.width as f32;
                Ok::<_, windows::core::Error>((rgb(s.colour), width, self.stroke(s.round_ends, s.round_corners, s.dashes.map(|d| d.map(|d| d as f32 / width)))?))
            };
            let mut outlines = Vec::new();
            for shape in &drawing.shapes {
                let [a, b, c, d, e, f] = shape.by.0.map(|v| v as f32);
                outlines.push(Outline {
                    shape: self.outline(&shape.steps)?,
                    by: Matrix3x2 { M11: a, M12: b, M21: c, M22: d, M31: e, M32: f },
                    fill: shape.fill.map(|(colour, opacity)| rgba(colour, opacity as f32)),
                    stroke: shape.stroke.as_ref().map(styled).transpose()?,
                    cut: shape.cut,
                });
            }
            let kept = drawing.cut.as_ref().map(|(steps, width)| self.all_but(steps, *width as f32)).transpose()?;
            self.icons.insert(icon, Drawn { outlines, kept });
        }
        Ok(&self.icons[&icon])
    }

    /// The whole of an icon but for a line across it.
    fn all_but(&self, steps: &[Step], width: f32) -> Result<ID2D1PathGeometry1> {
        // SAFETY: plain calls, each sink closed before its shape is used.
        unsafe {
            let line = self.shapes.CreatePathGeometry()?;
            let sink = line.Open()?;
            self.outline(steps)?.Widen(width, &self.stroke(true, true, None)?, None, 0.01, &sink)?;
            sink.Close()?;
            let whole = self.shapes.CreateRectangleGeometry(&area(-4.0, -4.0, SIDE as f32 + 8.0, SIDE as f32 + 8.0))?;
            let kept = self.shapes.CreatePathGeometry()?;
            let sink = kept.Open()?;
            whole.CombineWithGeometry(&line, D2D1_COMBINE_MODE_EXCLUDE, None, 0.01, &sink)?;
            sink.Close()?;
            Ok(kept)
        }
    }
}

/// Draws on something, between its `BeginDraw` and `EndDraw`.
pub struct Painter<'a> {
    pub kit: &'a mut Kit,
    pub on: &'a ID2D1RenderTarget,
}

impl Painter<'_> {
    pub fn brush(&self, colour: Colour) -> Result<ID2D1SolidColorBrush> {
        // SAFETY: a plain call.
        unsafe { self.on.CreateSolidColorBrush(&colour, None) }
    }

    /// Its edges at whole pixels, as a page has all its boxes.
    fn snapped(&self, of: D2D_RECT_F) -> D2D_RECT_F {
        D2D_RECT_F { left: self.whole(of.left), top: self.whole(of.top), right: self.whole(of.right), bottom: self.whole(of.bottom) }
    }

    pub fn fill(&self, what: D2D1_ROUNDED_RECT, colour: Colour) -> Result<()> {
        self.fill_as_is(D2D1_ROUNDED_RECT { rect: self.snapped(what.rect), ..what }, colour)
    }

    fn fill_as_is(&self, what: D2D1_ROUNDED_RECT, colour: Colour) -> Result<()> {
        // SAFETY: drawn between `BeginDraw` and `EndDraw`.
        unsafe { self.on.FillRoundedRectangle(&what, &self.brush(colour)?) };
        Ok(())
    }

    /// A box and the edge round it, within it, as a page draws them.
    pub fn boxed(&self, at: D2D_RECT_F, radius: f32, colour: Colour, edge: Colour, width: f32) -> Result<()> {
        let at = self.snapped(at);
        self.fill_as_is(rounded(inset(at, width / 2.0), radius - width / 2.0), colour)?;
        self.edge(rounded(inset(at, width / 2.0), radius - width / 2.0), edge, width)
    }

    pub fn edge(&self, of: D2D1_ROUNDED_RECT, colour: Colour, width: f32) -> Result<()> {
        // SAFETY: as above.
        unsafe { self.on.DrawRoundedRectangle(&of, &self.brush(colour)?, width, None) };
        Ok(())
    }

    /// A soft shadow of a box, `blur` out from it at most, as a page draws one.
    pub fn shadow(&self, of: D2D1_ROUNDED_RECT, down: f32, blur: f32, colour: Colour) -> Result<()> {
        // Boxes one in the other, from the outermost in, each making up what those
        // before it are short of: as dark as a blur leaves it so far from the edge.
        let step = 0.5;
        let spread = blur / 2.0;
        let mut so_far = 0.0;
        let mut out = blur;
        while out > -blur {
            let x = -(out - step / 2.0) / spread;
            let dark = colour.a / (1.0 + (-1.7 * x).exp());
            let more = (dark - so_far) / (1.0 - so_far);
            let mut at = inset(self.snapped(of.rect), -out);
            (at.top, at.bottom) = (at.top + down, at.bottom + down);
            self.fill_as_is(rounded(at, (of.radiusX + out).max(0.0)), Colour { a: more, ..colour })?;
            so_far = dark;
            out -= step;
        }
        Ok(())
    }

    /// Words from `x` on, in a line of a page whose middle is at `middle`.
    pub fn words(&self, line: &Line, x: f32, middle: f32, colour: Colour) -> Result<()> {
        // A page has the line's own height round its middle, all in whole pixels.
        let whole = |v: f32| (v * line.size * self.scale()).round();
        let (mut over, mut under) = (whole(LATIN.0), whole(LATIN.1));
        if line.chinese {
            (over, under) = (over.max(whole(CHINESE.0)), under.max(whole(CHINESE.1)));
        }
        let stands_at = self.whole(middle + (over - under) / 2.0 / self.scale());
        // SAFETY: as above.
        unsafe { self.on.DrawTextLayout(Vector2 { X: x, Y: stands_at - line.baseline }, &line.layout, &self.brush(colour)?, D2D1_DRAW_TEXT_OPTIONS_NONE) };
        Ok(())
    }

    /// How many pixels a logical one is.
    fn scale(&self) -> f32 {
        let (mut x, mut y) = (0.0, 0.0);
        // SAFETY: a plain query.
        unsafe { self.on.GetDpi(&mut x, &mut y) };
        y / 96.0
    }

    /// To a whole pixel.
    pub fn whole(&self, v: f32) -> f32 {
        (v * self.scale()).round() / self.scale()
    }

    /// How wide an edge is drawn, as a page has it: whole pixels, no more than told,
    /// but one at least.
    pub fn hairline(&self, width: f32) -> f32 {
        (width * self.scale() + 0.01).floor().max(1.0) / self.scale()
    }

    /// Has what is drawn next turned, stretched and moved by `by`, over what already
    /// is; returns that, to put it back after.
    pub fn moved(&self, by: Matrix3x2) -> Matrix3x2 {
        let mut was = Matrix3x2::identity();
        // SAFETY: plain calls.
        unsafe {
            self.on.GetTransform(&mut was);
            self.on.SetTransform(&(by * was));
        }
        was
    }

    pub fn back_to(&self, was: Matrix3x2) {
        // SAFETY: a plain call.
        unsafe { self.on.SetTransform(&was) };
    }

    /// An icon, so big, with its top left there.
    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, side: f32) -> Result<()> {
        let (on, x, y) = (self.on, self.whole(x), self.whole(y));
        let brush = self.brush(rgb(0))?;
        let drawn = self.kit.drawn(icon)?;
        let scale = side / SIDE as f32;
        // SAFETY: as above; the layer is let go of before it returns.
        unsafe {
            let mut was = Matrix3x2::identity();
            on.GetTransform(&mut was);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: x, M32: y } * was;
            let mut cutting = false;
            for outline in &drawn.outlines {
                if outline.cut != cutting {
                    if cutting {
                        on.PopLayer();
                    } else if let Some(kept) = &drawn.kept {
                        on.SetTransform(&base);
                        let layer = D2D1_LAYER_PARAMETERS {
                            contentBounds: area(-100.0, -100.0, 300.0, 300.0),
                            geometricMask: std::mem::ManuallyDrop::new(Some(kept.cast()?)),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: 1.0,
                            ..Default::default()
                        };
                        on.PushLayer(&layer, None);
                        drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
                    }
                    cutting = outline.cut;
                }
                on.SetTransform(&(outline.by * base));
                if let Some(fill) = outline.fill {
                    brush.SetColor(&fill);
                    on.FillGeometry(&outline.shape, &brush, None);
                }
                if let Some((colour, width, style)) = &outline.stroke {
                    brush.SetColor(colour);
                    on.DrawGeometry(&outline.shape, &brush, *width, style);
                }
            }
            if cutting {
                on.PopLayer();
            }
            on.SetTransform(&was);
        }
        Ok(())
    }

    /// An icon in the middle of its round-cornered badge.
    pub fn badge(&mut self, icon: Icon, colour: Colour, at: D2D_RECT_F, radius: f32, side: f32) -> Result<()> {
        self.fill(rounded(at, radius), colour)?;
        self.icon(icon, (at.left + at.right - side) / 2.0, (at.top + at.bottom - side) / 2.0, side)
    }
}
