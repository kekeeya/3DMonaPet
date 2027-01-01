//! The graphics card, and what a window shows of it.

use super::dust::quietly;
use crate::core::math::V2;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained};
use objc2_core_graphics::kCGColorSpaceSRGB;
use objc2_io_surface::*;
use objc2_metal::*;
use objc2_quartz_core::CALayer;

pub type Device = Retained<ProtocolObject<dyn MTLDevice>>;
pub type Queue = Retained<ProtocolObject<dyn MTLCommandQueue>>;
pub type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;
pub type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
pub type Encoder = ProtocolObject<dyn MTLRenderCommandEncoder>;

/// What a pixel is made of: as the screen has it, blended as it shows.
pub const PIXEL: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;

pub struct Card {
    pub device: Device,
    pub queue: Queue,
}

impl Card {
    /// The card there is, or, of two, the one that takes less power: the pet asks
    /// little of it, and the other would be woken for it alone.
    pub fn open() -> Result<Card, String> {
        let all = MTLCopyAllDevices();
        let device = all.iter().find(|device| device.isLowPower() || device.hasUnifiedMemory()).or_else(|| MTLCreateSystemDefaultDevice()).ok_or("no graphics card for Metal")?;
        let queue = device.newCommandQueueWithMaxCommandBufferCount(4).ok_or("no queue to the graphics card")?;
        Ok(Card { device, queue })
    }

    /// Memory for `size` bytes, which both write and read.
    pub fn room(&self, size: usize) -> Result<Buffer, String> {
        self.device.newBufferWithLength_options(size, MTLResourceOptions::StorageModeShared | MTLResourceOptions::CPUCacheModeWriteCombined).ok_or_else(|| "no memory for the graphics card".into())
    }

    /// A picture on the card, out of pixels of four bytes each, with smaller ones of it
    /// for when it is seen small.
    pub fn picture(&self, format: MTLPixelFormat, (width, height): (u32, u32), pixels: &[u8]) -> Result<Texture, String> {
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        let (wide, high) = (width as usize, height as usize);
        let from = self.room(pixels.len())?;
        // SAFETY: the buffer is as big as what is written into it and copied from it,
        // and is kept by the copying till that is done.
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), from.contents().as_ptr().cast(), pixels.len());
            let how = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, wide, high, true);
            how.setStorageMode(MTLStorageMode::Private);
            let picture = self.device.newTextureWithDescriptor(&how).ok_or("no memory for a picture")?;
            let work = self.queue.commandBuffer().ok_or("the graphics card takes no work")?;
            let copy = work.blitCommandEncoder().ok_or("the graphics card takes no work")?;
            copy.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                &from,
                0,
                wide * 4,
                pixels.len(),
                MTLSize { width: wide, height: high, depth: 1 },
                &picture,
                0,
                0,
                MTLOrigin { x: 0, y: 0, z: 0 },
            );
            if width > 1 || height > 1 {
                copy.generateMipmapsForTexture(&picture);
            }
            copy.endEncoding();
            work.commit();
            // Its pixels are not kept, once they are on the card.
            work.waitUntilCompleted();
            from.setPurgeableState(MTLPurgeableState::Empty);
            Ok(picture)
        }
    }
}

/// What a window shows, drawn by the card: a layer with one of a few surfaces in it,
/// each drawn on while the screen has another. (A layer of Metal's own does the same,
/// and takes half as much work again over it.)
pub struct Sheet {
    pub layer: Retained<CALayer>,
    pixels: (usize, usize),
    surfaces: Vec<(CFRetained<IOSurfaceRef>, Texture)>,
    /// The one put into the layer last.
    last: usize,
}

/// The one shown, the one about to be, and one to draw on; and one more, made only once
/// the screen is late to let go of the others.
const SURFACES: usize = 4;

impl Sheet {
    pub fn new() -> Sheet {
        let layer = CALayer::new();
        layer.setOpaque(false);
        Sheet { layer, pixels: (0, 0), surfaces: Vec::new(), last: 0 }
    }

    /// Has it as many pixels as it needs, `size` points big.
    pub fn fit(&mut self, size: V2, scale: f64) {
        self.layer.setContentsScale(scale);
        let pixels = ((size.x * scale).round() as usize, (size.y * scale).round() as usize);
        if self.pixels != pixels {
            self.pixels = pixels;
            self.surfaces.clear();
        }
    }

    pub fn pixels(&self) -> (usize, usize) {
        self.pixels
    }

    /// Lets go of what it shows, not seen for now.
    pub fn clear(&mut self) {
        self.surfaces.clear();
        // SAFETY: nothing, as a layer may show.
        unsafe { self.layer.setContents(None) };
    }

    /// One to draw on, that the screen has not; none: it still has them all.
    pub fn free(&mut self, card: &Card) -> Result<Option<(usize, Texture)>, String> {
        let free = self.surfaces.iter().enumerate().position(|(i, (surface, _))| i != self.last && !surface.is_in_use());
        let i = match free {
            Some(i) => i,
            None if self.surfaces.len() < SURFACES => {
                self.surfaces.push(surface(card, self.pixels)?);
                self.surfaces.len() - 1
            }
            None => return Ok(None),
        };
        Ok(Some((i, self.surfaces[i].1.clone())))
    }

    /// Shows one, all that is drawn on it being on its way to the card.
    pub fn show(&mut self, i: usize) {
        self.last = i;
        // SAFETY: a surface, as a layer takes.
        quietly(|| unsafe { self.layer.setContents(Some(&*CFRetained::as_ptr(&self.surfaces[i].0).as_ptr().cast::<AnyObject>())) });
    }
}

/// A picture of so many pixels that the card draws on and the screen shows.
fn surface(card: &Card, (width, height): (usize, usize)) -> Result<(CFRetained<IOSurfaceRef>, Texture), String> {
    /// "BGRA", as [`PIXEL`] is.
    const BGRA: i64 = 0x4247_5241;
    let number = CFNumber::new_i64;
    // SAFETY: names the system has, each with a number, as asked for; the texture is
    // of the same size and kind as the surface it is on.
    unsafe {
        let how = CFDictionary::from_slices(
            &[kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfacePixelFormat],
            &[&*number(width as i64), &*number(height as i64), &*number(4), &*number(BGRA)],
        );
        let surface = IOSurfaceRef::new(how.as_opaque()).ok_or("no memory for what is shown")?;
        surface.set_value(kIOSurfaceColorSpace, kCGColorSpaceSRGB);
        let how = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(PIXEL, width, height, false);
        how.setUsage(MTLTextureUsage::RenderTarget);
        let texture = card.device.newTextureWithDescriptor_iosurface_plane(&how, &surface, 0).ok_or("no memory for what is shown")?;
        Ok((surface, texture))
    }
}
