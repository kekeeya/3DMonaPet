//! The graphics card: Direct3D for the cat, Direct2D over it for everything drawn
//! flat, and DirectComposition to put them in see-through windows.

use std::cell::OnceCell;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_MULTI_THREADED,
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, CreateDXGIFactory1, IDXGIDevice1, IDXGIFactory1, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{Interface, Result};

pub struct Card {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    dxgi: IDXGIDevice1,
    pub composition: IDCompositionDevice,
    flat: OnceCell<ID2D1DeviceContext>,
    /// Windows itself drawing in place of a card: where cards are listed.
    stand_in: Option<IDXGIFactory1>,
}

/// The thread's one Direct2D factory; shapes made by it can be drawn on any card.
pub fn shapes() -> Result<ID2D1Factory1> {
    thread_local! {
        static SHAPES: OnceCell<ID2D1Factory1> = const { OnceCell::new() };
    }
    SHAPES.with(|shapes| {
        if let Some(made) = shapes.get() {
            return Ok(made.clone());
        }
        // SAFETY: a plain call.
        let made: ID2D1Factory1 = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, Some(&D2D1_FACTORY_OPTIONS::default())) }?;
        Ok(shapes.get_or_init(|| made).clone())
    })
}

impl Card {
    pub fn open() -> Result<Card> {
        // Windows' own drawing in place of a card, where there is none that will do.
        let ((device, context), real) = match Card::device(D3D_DRIVER_TYPE_HARDWARE) {
            Ok(made) => (made, true),
            Err(_) => (Card::device(D3D_DRIVER_TYPE_WARP)?, false),
        };
        let dxgi: IDXGIDevice1 = device.cast()?;
        // SAFETY: plain calls on the device just made.
        unsafe {
            // Never frames ahead of the screen: what is drawn is where the window is.
            let _ = dxgi.SetMaximumFrameLatency(1);
            let composition = DCompositionCreateDevice(&dxgi)?;
            let stand_in = if real { None } else { CreateDXGIFactory1().ok() };
            Ok(Card { device, context, dxgi, composition, flat: OnceCell::new(), stand_in })
        }
    }

    fn device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
        let (mut device, mut context) = (None, None);
        let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
        // SAFETY: both are filled in where it succeeds.
        unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&levels), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))? };
        Ok((device.expect("a device"), context.expect("a device's context")))
    }

    /// Direct2D on this card, made once something flat is to be drawn.
    pub fn painter(&self) -> Result<ID2D1DeviceContext> {
        if let Some(made) = self.flat.get() {
            return Ok(made.clone());
        }
        // SAFETY: plain calls.
        let made = unsafe { shapes()?.CreateDevice(&self.dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }?;
        Ok(self.flat.get_or_init(|| made).clone())
    }

    /// Whether the card is still there: a driver restarted, everything on it is gone.
    pub fn is_lost(&self) -> bool {
        // SAFETY: a plain query.
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }

    /// Whether Windows draws in place of a card, and there are others now than when it
    /// began to: a driver being put in, there is none for a moment.
    pub fn is_outdone(&self) -> bool {
        // SAFETY: a plain query.
        self.stand_in.as_ref().is_some_and(|cards| !unsafe { cards.IsCurrent() }.as_bool())
    }

    /// Lets go of what drawing left lying about, nothing being drawn for a while.
    pub fn trim(&self) {
        if let Ok(device) = self.dxgi.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice3>() {
            // SAFETY: plain calls; no state is relied on between frames.
            unsafe {
                self.context.ClearState();
                device.Trim();
            }
        }
    }
}

/// Whether an error says the card is gone.
pub fn lost(error: &windows::core::Error) -> bool {
    [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, windows::Win32::Foundation::D2DERR_RECREATE_TARGET].contains(&error.code())
}

/// The picture a see-through window shows.
pub struct Sheet {
    chain: IDXGISwapChain1,
    target: Option<IDCompositionTarget>,
    visual: IDCompositionVisual,
    pub size: (u32, u32),
}

impl Sheet {
    pub fn new(card: &Card, window: HWND, size: (u32, u32)) -> Result<Sheet> {
        let size = (size.0.max(1), size.1.max(1));
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        // SAFETY: plain calls on the app's own window and card.
        unsafe {
            let factory: IDXGIFactory2 = card.dxgi.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForComposition(&card.device, &desc, None)?;
            let target = card.composition.CreateTargetForHwnd(window, true)?;
            let visual = card.composition.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            card.composition.Commit()?;
            Ok(Sheet { chain, target: Some(target), visual, size })
        }
    }

    /// Made as big as its window. Nothing may be held of it meanwhile.
    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        let size = (size.0.max(1), size.1.max(1));
        if size == self.size {
            return Ok(());
        }
        // SAFETY: nobody else holds its buffers.
        unsafe { self.chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)) }?;
        self.size = size;
        Ok(())
    }

    /// Lets go of its window, for another to take it.
    pub fn let_go(&mut self) {
        self.target = None;
    }

    /// What is drawn on next.
    pub fn buffer<T: Interface>(&self) -> Result<T> {
        // SAFETY: a plain call.
        unsafe { self.chain.GetBuffer(0) }
    }

    /// Has `painter` draw on it, at `scale` pixels to a logical one.
    pub fn paint(&self, painter: &ID2D1DeviceContext, scale: f32, draw: impl FnOnce(&ID2D1DeviceContext) -> Result<()>) -> Result<()> {
        // SAFETY: the target is let go of before anything else is done with the buffer.
        unsafe {
            let bitmap = onto(painter, &self.buffer::<IDXGISurface>()?, scale)?;
            painter.SetTarget(&bitmap);
            painter.SetDpi(96.0 * scale, 96.0 * scale);
            painter.BeginDraw();
            let drawn = draw(painter);
            let ended = painter.EndDraw(None, None);
            painter.SetTarget(None);
            drawn.and(ended)
        }
    }

    /// Has it fade in or out, from so opaque to so opaque in so many seconds, slower
    /// towards the end. Windows does so by itself.
    pub fn fade(&self, card: &Card, from: f32, to: f32, seconds: f32) -> Result<()> {
        let far = to - from;
        // SAFETY: plain calls on this window's own.
        unsafe {
            let way = card.composition.CreateAnimation()?;
            // A page's `ease-out`, as near as a cubic comes to it.
            way.AddCubic(0.0, from, far * 1.724 / seconds, far * -0.448 / (seconds * seconds), far * -0.276 / (seconds * seconds * seconds))?;
            way.End(f64::from(seconds), to)?;
            let group = card.composition.CreateEffectGroup()?;
            group.SetOpacity(&way)?;
            self.visual.SetEffect(&group)?;
            card.composition.Commit()
        }
    }

    pub fn show(&self) -> Result<()> {
        // SAFETY: a plain call.
        unsafe { self.chain.Present(0, DXGI_PRESENT(0)) }.ok()
    }
}

/// A picture on the card, for Direct2D to draw on.
fn onto(painter: &ID2D1DeviceContext, surface: &IDXGISurface, scale: f32) -> Result<ID2D1Bitmap1> {
    let how = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0 * scale,
        dpiY: 96.0 * scale,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        ..Default::default()
    };
    // SAFETY: a plain call.
    unsafe { painter.CreateBitmapFromDxgiSurface(surface, Some(&how)) }
}
