//! The puffs of dust a running pet leaves behind, in a window of their own: a band
//! across the pet's screen, see-through and never clicked. They stay where they were
//! left while the pet's window moves on, so they cannot be drawn in it.
//!
//! There is one picture of a puff; how each turns, shrinks and fades away is told to
//! Windows all at once, which then does it by itself.

use super::card::Card;
use super::glass;
use super::marks::{self, PUFF};
use super::sys;
use crate::app::placement::Rect;
use crate::pet::effects::{PUFF_LIFE, Puff};
use std::f32::consts::PI;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};

/// No puff for so long, in milliseconds, the run is over: the window is put away, not
/// left across the screen, over whatever else is there.
const OVER_AFTER: f64 = 3000.0;

/// What is on the card for them, while there are any.
struct Shown {
    _target: IDCompositionTarget,
    root: IDCompositionVisual,
    picture: IDCompositionSurface,
    /// How tall it is, in pixels.
    tall: f32,
    wide: f32,
}

#[derive(Default)]
pub struct Dust {
    window: Option<HWND>,
    shown: Option<Shown>,
    /// Those there are, and when each is gone.
    puffs: Vec<(IDCompositionVisual, f64)>,
    over_at: Option<f64>,
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: windows::Win32::Foundation::WPARAM, lparam: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    // SAFETY: handed on as it came.
    unsafe {
        match message {
            WM_MOUSEACTIVATE => windows::Win32::Foundation::LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

impl Dust {
    /// Lays the window across the screen the pet is on, right under the pet's.
    pub fn place(&mut self, at: Rect, under: HWND) {
        if self.window.is_none() {
            self.window = glass::make(w!("MonaPetTrail"), w!("MonaPet trail"), Some(procedure), (0, 0), (1, 1)).ok();
        }
        let Some(window) = self.window else { return };
        let to = |v: f64| sys::round(v * sys::scale());
        // SAFETY: the app's own live windows.
        let _ = unsafe { SetWindowPos(window, Some(under), to(at.x), to(at.y), to(at.width), to(at.height), SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        self.over_at = Some(sys::now() + OVER_AFTER);
    }

    /// A puff left at a place in the window.
    pub fn leave(&mut self, card: &Card, puff: Puff) -> Result<()> {
        let (Some(window), scale) = (self.window, sys::scale()) else { return Ok(()) };
        let tall = (puff.size * scale) as f32;
        let device = &card.composition;
        // SAFETY: plain calls on the app's own window and card.
        unsafe {
            // A little bigger or smaller, the same picture will do.
            if self.shown.as_ref().is_none_or(|shown| !(0.9..1.4).contains(&(shown.tall / tall))) {
                self.clear();
                self.shown = Some(Shown::new(card, window, tall)?);
            }
            let Some(shown) = &self.shown else { return Ok(()) };
            let (life, k) = (PUFF_LIFE as f32, tall / shown.tall);
            let along = |parts: &[(f32, [f32; 3])], end: f32| {
                let way = device.CreateAnimation()?;
                for &(from, [start, by, faster]) in parts {
                    way.AddCubic(f64::from(from), start, by, faster, 0.0)?;
                }
                way.End(f64::from(life), end)?;
                Ok::<_, windows::core::Error>(way)
            };
            // As `Puff::shown` has it.
            let way = if puff.spin < 0.0 { -1.0 } else { 1.0 };
            let turn = along(&[(0.0, [puff.spin as f32 * 180.0 / PI, 0.0, way * 360.0 / (life * life)])], 0.0)?;
            let shrink = along(&[(0.0, [k, -k / life, 0.0])], 0.0)?;
            let fade = along(&[(0.0, [1.0, 0.0, 0.0]), (life * 2.0 / 3.0, [1.0, -3.0 / life, 0.0])], 0.0)?;
            let (middle_x, middle_y) = (shown.wide / 2.0, shown.tall / 2.0);
            let turning = device.CreateRotateTransform()?;
            turning.SetAngle(&turn)?;
            turning.SetCenterX2(middle_x)?;
            turning.SetCenterY2(middle_y)?;
            let shrinking = device.CreateScaleTransform()?;
            shrinking.SetScaleX(&shrink)?;
            shrinking.SetScaleY(&shrink)?;
            shrinking.SetCenterX2(middle_x)?;
            shrinking.SetCenterY2(middle_y)?;
            let there = device.CreateTranslateTransform()?;
            there.SetOffsetX2((puff.at.x * scale) as f32 - middle_x)?;
            there.SetOffsetY2((puff.at.y * scale) as f32 - middle_y)?;
            let all = device.CreateTransformGroup(&[Some(shrinking.cast()?), Some(turning.cast()?), Some(there.cast()?)])?;
            let fading = device.CreateEffectGroup()?;
            fading.SetOpacity(&fade)?;
            let visual = device.CreateVisual()?;
            visual.SetContent(&shown.picture)?;
            visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            visual.SetTransform(&all)?;
            visual.SetEffect(&fading)?;
            shown.root.AddVisual(&visual, true, None::<&IDCompositionVisual>)?;
            device.Commit()?;
            let gone_at = sys::now() + PUFF_LIFE * 1000.0;
            self.puffs.push((visual, gone_at));
            self.over_at = Some(gone_at + OVER_AFTER);
        }
        Ok(())
    }

    /// When there is next something to be seen to.
    pub fn next(&self) -> Option<f64> {
        self.puffs.first().map(|puff| puff.1).or(self.over_at)
    }

    pub fn tidy(&mut self, card: &Card) {
        let now = sys::now();
        if let Some(shown) = &self.shown
            && self.puffs.first().is_some_and(|puff| puff.1 <= now)
        {
            for (visual, _) in self.puffs.extract_if(.., |puff| puff.1 <= now) {
                // SAFETY: added to it above.
                let _ = unsafe { shown.root.RemoveVisual(&visual) };
            }
            // SAFETY: a plain call.
            let _ = unsafe { card.composition.Commit() };
        }
        if self.puffs.is_empty() && self.over_at.is_some_and(|at| at <= now) {
            self.put_away();
        }
    }

    pub fn put_away(&mut self) {
        self.over_at = None;
        self.clear();
        if let Some(window) = self.window {
            glass::show(window, false);
        }
    }

    /// Lets go of all there is on the card.
    pub fn clear(&mut self) {
        self.puffs.clear();
        self.shown = None;
    }

    pub fn window(&self) -> Option<HWND> {
        self.window
    }
}

impl Shown {
    unsafe fn new(card: &Card, window: HWND, tall: f32) -> Result<Shown> {
        let wide = (f64::from(tall) * PUFF.0 / PUFF.1).ceil().max(1.0) as u32;
        let tall = tall.ceil().max(1.0) as u32;
        // SAFETY: plain calls; the picture is drawn between its `BeginDraw` and
        // `EndDraw`, and no bigger than it is.
        unsafe {
            let device = &card.composition;
            let picture = device.CreateSurface(wide, tall, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
            let mut at = POINT::default();
            let surface: IDXGISurface = picture.BeginDraw(None, &mut at)?;
            marks::puff(card, &surface, (at.x, at.y), (wide, tall))?;
            picture.EndDraw()?;
            let target = device.CreateTargetForHwnd(window, true)?;
            let root = device.CreateVisual()?;
            target.SetRoot(&root)?;
            Ok(Shown { _target: target, root, picture, tall: tall as f32, wide: wide as f32 })
        }
    }
}
