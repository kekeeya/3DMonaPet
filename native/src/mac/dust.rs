//! The puffs of dust a running pet leaves behind, in a window of their own: a band
//! across the pet's screen, see-through and never clicked. They stay where they were
//! left while the pet's window moves on, so they cannot be drawn in it.
//!
//! There is one picture of a puff; how each turns, shrinks and fades away is told to
//! macOS all at once, which then does it by itself.

use super::glass::{self, Glass, Which};
use super::{pictures, sys};
use crate::app::placement::Rect;
use crate::pet::effects::{PUFF_LIFE, Puff};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSWindowOrderingMode;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_foundation::{NSArray, NSNumber, NSString};
use objc2_quartz_core::*;
use std::f64::consts::PI;

/// No puff for so long, in milliseconds, the run is over: the window is put away, not
/// left across the screen, over whatever else is there.
const OVER_AFTER: f64 = 3000.0;
/// How wide and tall the puff's picture is.
const PUFF: (f64, f64) = (360.0, 410.0);

#[derive(Default)]
pub struct Dust {
    window: Option<(Retained<Glass>, Retained<CALayer>)>,
    /// How tall it is.
    height: f64,
    /// The picture, and how many pixels tall it is.
    picture: Option<(CFRetained<CGImage>, f64)>,
    /// Those there are, and when each is gone.
    puffs: Vec<(Retained<CALayer>, f64)>,
    over_at: Option<f64>,
}

impl Dust {
    /// Lays the window across the screen the pet is on, right under the pet's.
    pub fn place(&mut self, at: Rect, under: &Glass, over_full_screen: bool) {
        let (window, _) = self.window.get_or_insert_with(|| {
            let root = CALayer::new();
            (glass::make(Which::Trail, at, &root), root)
        });
        self.height = at.height;
        glass::layer(window, under.level() > 0, over_full_screen);
        window.setFrame_display(sys::flipped(at), false);
        window.orderWindow_relativeTo(NSWindowOrderingMode::Below, under.windowNumber());
        self.over_at = Some(sys::now() + OVER_AFTER);
    }

    /// A puff left at a place in the window, on a screen `scale` pixels to the point.
    pub fn leave(&mut self, puff: Puff, scale: f64) {
        let Some((_, root)) = &self.window else { return };
        let tall = puff.size * scale;
        // A little bigger or smaller, the same picture will do.
        if self.picture.as_ref().is_none_or(|&(_, had)| !(0.9..1.4).contains(&(had / tall))) {
            self.picture = picture(tall).map(|picture| (picture, tall));
        }
        let Some((picture, _)) = &self.picture else { return };
        let layer = CALayer::new();
        layer.setBounds(CGRect::new(CGPoint::ZERO, CGSize::new(puff.size * PUFF.0 / PUFF.1, puff.size)));
        layer.setPosition(CGPoint::new(puff.at.x, self.height - puff.at.y));
        // As it is once it is gone, till it is taken away.
        layer.setOpacity(0.0);
        let number = |v: f64| NSNumber::new_f64(v);
        let change = |of: &str, from: f64, to: f64| {
            let change = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(of)));
            // SAFETY: numbers, as these take.
            unsafe {
                change.setFromValue(Some(&number(from)));
                change.setToValue(Some(&number(to)));
            }
            change.setDuration(PUFF_LIFE);
            change
        };
        // As `Puff::shown` has it. Up is up here: it turns the other way about.
        let way = if puff.spin < 0.0 { -1.0 } else { 1.0 };
        let turn = change("transform.rotation.z", -puff.spin, -puff.spin - way * 2.0 * PI);
        // Faster and faster, just as the square of how long it has been.
        turn.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0 / 3.0)));
        let shrink = change("transform.scale", 1.0, 0.0);
        let fade = change("opacity", 1.0, 0.0);
        fade.setBeginTime(PUFF_LIFE * 2.0 / 3.0);
        fade.setDuration(PUFF_LIFE / 3.0);
        // SAFETY: a name the system has; and a picture, as a layer takes.
        unsafe {
            fade.setFillMode(kCAFillModeBackwards);
            layer.setContents(Some(&*CFRetained::as_ptr(picture).as_ptr().cast::<AnyObject>()));
        }
        let all = CAAnimationGroup::animation();
        let parts: [Retained<CAAnimation>; 3] = [Retained::into_super(Retained::into_super(turn)), Retained::into_super(Retained::into_super(shrink)), Retained::into_super(Retained::into_super(fade))];
        all.setAnimations(Some(&NSArray::from_retained_slice(&parts)));
        all.setDuration(PUFF_LIFE);
        layer.addAnimation_forKey(&all, None);
        quietly(|| root.insertSublayer_atIndex(&layer, 0));
        let gone_at = sys::now() + PUFF_LIFE * 1000.0;
        self.puffs.push((layer, gone_at));
        self.over_at = Some(gone_at + OVER_AFTER);
    }

    /// When there is next something to be seen to.
    pub fn next(&self) -> Option<f64> {
        self.puffs.first().map(|puff| puff.1).or(self.over_at)
    }

    pub fn tidy(&mut self) {
        let now = sys::now();
        if self.puffs.first().is_some_and(|puff| puff.1 <= now) {
            quietly(|| self.puffs.extract_if(.., |puff| puff.1 <= now).for_each(|(layer, _)| layer.removeFromSuperlayer()));
        }
        if self.puffs.is_empty() && self.over_at.is_some_and(|at| at <= now) {
            self.put_away();
        }
    }

    /// Lets go of it all: the next run makes it again.
    pub fn put_away(&mut self) {
        if let Some((window, _)) = &self.window {
            glass::show(window, false);
        }
        *self = Dust::default();
    }

    pub fn window(&self) -> Option<&Glass> {
        self.window.as_ref().map(|(window, _)| &**window)
    }
}

/// Changes layers at once, without the ease the system would put in.
pub fn quietly(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

/// The puff, so many pixels tall.
fn picture(tall: f64) -> Option<CFRetained<CGImage>> {
    let size = ((tall * PUFF.0 / PUFF.1).ceil().max(1.0) as u32, tall.ceil().max(1.0) as u32);
    let whole = pictures::decode(include_bytes!("../../../assets/effects/puff.png"))?;
    image(size, &pictures::shrink(&whole, size), CGImageAlphaInfo::PremultipliedLast.0)
}

/// A picture out of pixels of four bytes each, ordered as told.
pub fn image((width, height): (u32, u32), pixels: &[u8], order: u32) -> Option<CFRetained<CGImage>> {
    let (width, height) = (width as usize, height as usize);
    assert_eq!(pixels.len(), width * height * 4);
    // SAFETY: the pixels are copied, and as many as told.
    unsafe {
        let data = objc2_core_foundation::CFData::new(None, pixels.as_ptr(), pixels.len() as isize)?;
        let from = CGDataProvider::with_cf_data(Some(&data))?;
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB))?;
        CGImage::new(width, height, 8, 32, width * 4, Some(&space), CGBitmapInfo(order), Some(&from), std::ptr::null(), true, CGColorRenderingIntent::RenderingIntentDefault)
    }
}
