//! Draws the cat on the graphics card, with the effects over it.

use super::card::{Buffer, Card, Device, Encoder, PIXEL, Sheet, Texture};
use super::marks::Marks;
use crate::core::eyes::{LID_COLOR, Lids};
use crate::core::math::{Mat4, V2};
use crate::core::model::{Eye, Mesh, Model};
use crate::pet::Looks;
use crate::pet::effects::{Anchor, Effects};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use std::ffi::c_void;
use std::ptr::NonNull;

/// How opaque a pixel is, of 255, for a click on it to be on the cat.
const HIT_ALPHA: u8 = 16;
/// How many samples a pixel's edges are smoothed over.
const SAMPLES: usize = 4;
/// Places for the bones: one drawn from while the next is written.
const TURNS: usize = 3;

/// As `Corner` in the shader.
#[repr(C)]
struct Corner {
    at: [f32; 3],
    uv: [f32; 2],
    joints: [u16; 4],
    weights: [f32; 4],
}

/// As `Seen` in the shader.
#[repr(C)]
#[derive(Default)]
struct Seen {
    clip: [f32; 16],
    lid_line_frame: [f32; 16],
    lid_plane: [f32; 4],
    lid_line: [f32; 4],
    lid_line_bend: [f32; 4],
    lid_color: [f32; 4],
}

type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
type Sampler = Retained<ProtocolObject<dyn MTLSamplerState>>;
type Depth = Retained<ProtocolObject<dyn MTLDepthStencilState>>;

/// One mesh, or some drawn alike: where its corners are in the lot, and how it is drawn.
struct Part {
    from: usize,
    count: usize,
    /// Which picture.
    picture: usize,
    sharp: bool,
    eye: Option<Eye>,
    /// The lids are drawn over it.
    lidded: bool,
    both_sides: bool,
}

/// The piece of a picture that is made use of: the rest takes no memory on the card.
#[derive(Clone, Copy)]
struct Cut {
    whole: (u32, u32),
    from: (u32, u32),
    size: (u32, u32),
}

impl Cut {
    /// In steps of so many pixels, for the smaller ones of the piece to be pieces of the
    /// smaller ones of the picture; and at least so many more on each side, which those
    /// blend in at its edges.
    const STEP: u32 = 64;
    const MORE: f32 = 16.0;

    fn for_all(whole: (u32, u32), uvs: &[[f32; 2]]) -> Cut {
        let along = |axis: usize, whole: u32| {
            let (least, most) = uvs.iter().fold((f32::MAX, f32::MIN), |(least, most), uv| (least.min(uv[axis]), most.max(uv[axis])));
            // Past its edge a picture starts over: then it is all needed.
            if least < 0.0 || most > 1.0 {
                return (0, whole);
            }
            let from = (least * whole as f32 - Cut::MORE).max(0.0) as u32 / Cut::STEP * Cut::STEP;
            let to = ((most * whole as f32 + Cut::MORE) as u32).next_multiple_of(Cut::STEP).min(whole);
            (from, to - from)
        };
        let ((x, width), (y, height)) = (along(0, whole.0), along(1, whole.1));
        Cut { whole, from: (x, y), size: (width, height) }
    }

    /// Where a place in the picture is in the piece.
    fn place(&self, uv: [f32; 2]) -> [f32; 2] {
        let along = |uv: f32, whole: u32, from: u32, size: u32| (uv * whole as f32 - from as f32) / size as f32;
        [along(uv[0], self.whole.0, self.from.0, self.size.0), along(uv[1], self.whole.1, self.from.1, self.size.1)]
    }

    /// Its pixels, of four bytes each, out of the picture's.
    fn of(&self, pixels: &[u8]) -> Vec<u8> {
        let row = |y: u32| &pixels[((y * self.whole.0 + self.from.0) * 4) as usize..][..(self.size.0 * 4) as usize];
        (self.from.1..self.from.1 + self.size.1).flat_map(row).copied().collect()
    }
}

/// What it is drawn on before its edges are smoothed, and the depth.
struct Paper {
    size: (usize, usize),
    drawn: Texture,
    depth: Texture,
}

pub struct Cat {
    parts: Vec<Part>,
    pictures: Vec<Texture>,
    corners: Buffer,
    order: Buffer,
    plain: Pipeline,
    lidded: Pipeline,
    marked: Pipeline,
    sharp: Sampler,
    smooth: Sampler,
    /// By the part a mesh plays in the eyes: none, a white, an iris.
    depths: [Depth; 3],
    /// For the effects, which have none.
    flat: Depth,
    depth_format: MTLPixelFormat,
    bones: [Buffer; TURNS],
    turn: usize,
    seen: Seen,
    irises_hidden: bool,
    paper: Option<Paper>,
    /// One pixel, and what it is copied to, to see whether the cat shows there.
    spot: (Paper, Texture, Buffer),
    pub marks: Marks,
    worlds: Vec<Mat4>,
}

fn single(m: &Mat4) -> [f32; 16] {
    m.0.map(|v| v as f32)
}

/// The name a material had before it was numbered (`_1`, `.001` or both).
fn base_name(name: &str) -> &str {
    let without = |name: &str, mark: char| match name.rsplit_once(mark) {
        Some((base, number)) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => base.len(),
        _ => name.len(),
    };
    let name = &name[..without(name, '.')];
    &name[..without(name, '_')]
}

fn bytes_of<T>(of: &T) -> NonNull<c_void> {
    NonNull::from(of).cast()
}

const NOTHING: MTLClearColor = MTLClearColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 };

impl Cat {
    pub fn new(card: &Card, model: &Model) -> Result<Cat, String> {
        let device = &card.device;
        let shown = |mesh: &Mesh| model.materials[mesh.material].opacity > 0.0;
        let mut pictures: Vec<Texture> = Vec::new();
        // Which of them each of the model's is, and what of it that is: some are the same
        // image twice, and some two images just alike.
        let mut which: Vec<Option<(usize, Cut)>> = vec![None; model.textures.len()];
        let alike = |a: usize, b: usize| model.textures[a].image == model.textures[b].image || model.textures[a].png == model.textures[b].png;
        for i in 0..model.textures.len() {
            if which[i].is_some() {
                continue;
            }
            let used = model.meshes.iter().filter(|mesh| shown(mesh) && alike(i, model.materials[mesh.material].texture));
            let uvs: Vec<[f32; 2]> = used.flat_map(|mesh| mesh.uvs.iter().copied()).collect();
            if uvs.is_empty() {
                continue;
            }
            let (size, pixels) = super::pictures::decode(&model.textures[i].png).ok_or("a picture of the model's cannot be read")?;
            let cut = Cut::for_all(size, &uvs);
            pictures.push(card.picture(MTLPixelFormat::RGBA8Unorm_sRGB, cut.size, &cut.of(&pixels))?);
            (i..which.len()).filter(|&other| alike(i, other)).for_each(|other| which[other] = Some((pictures.len() - 1, cut)));
        }
        // Drawn as three.js sorts them: the whites after the rest, the irises after
        // them; and by material.
        let whites = |mesh: &&Mesh| mesh.eye == Some(Eye::Mask);
        let white_names: Vec<&str> = model.meshes.iter().filter(whites).map(|mesh| base_name(&model.materials[mesh.material].name)).collect();
        let mut order: Vec<usize> = (0..model.meshes.len()).filter(|&i| shown(&model.meshes[i])).collect();
        order.sort_by_key(|&i| {
            let mesh = &model.meshes[i];
            (mesh.eye.map_or(0, |eye| 1 + eye as usize), mesh.material, i)
        });
        let (mut corners, mut indices, mut parts) = (Vec::new(), Vec::<u16>::new(), Vec::<Part>::new());
        for mesh in order.iter().map(|&i| &model.meshes[i]) {
            let material = &model.materials[mesh.material];
            let (picture, cut) = which[material.texture].ok_or("a mesh without its picture")?;
            let first = corners.len() as u32;
            for i in 0..mesh.positions.len() {
                corners.push(Corner { at: mesh.positions[i], uv: cut.place(mesh.uvs[i]), joints: mesh.joints[i], weights: mesh.weights[i] });
            }
            let part = Part {
                from: indices.len(),
                count: mesh.indices.len(),
                picture,
                sharp: model.textures[material.texture].sharp,
                eye: mesh.eye,
                lidded: mesh.eye.is_some() || white_names.contains(&base_name(&material.name)),
                both_sides: material.double_sided,
            };
            indices.extend(mesh.indices.iter().map(|i| (first + i) as u16));
            // Drawn just as the last one, it goes with it in one.
            let as_ = |p: &Part| (p.picture, p.sharp, p.eye.map(|eye| eye as usize), p.lidded, p.both_sides);
            match parts.last_mut() {
                Some(last) if as_(last) == as_(&part) => last.count += part.count,
                _ => parts.push(part),
            }
        }
        assert!(corners.len() <= usize::from(u16::MAX));

        let depth_format = if device.isDepth24Stencil8PixelFormatSupported() { MTLPixelFormat::Depth24Unorm_Stencil8 } else { MTLPixelFormat::Depth32Float_Stencil8 };
        // Compiled by the system, which keeps what comes of it for the next time.
        let source = NSString::from_str(include_str!("../../shaders/cat.metal"));
        let library = device.newLibraryWithSource_options_error(&source, None).map_err(|e| e.localizedDescription().to_string())?;
        let pipeline = |vertex: &str, fragment: &str, blended: bool| {
            let function = |name: &str| library.newFunctionWithName(&NSString::from_str(name)).ok_or_else(|| format!("no shader {name}"));
            let how = MTLRenderPipelineDescriptor::new();
            how.setVertexFunction(Some(&*function(vertex)?));
            how.setFragmentFunction(Some(&*function(fragment)?));
            how.setRasterSampleCount(SAMPLES);
            how.setDepthAttachmentPixelFormat(depth_format);
            how.setStencilAttachmentPixelFormat(depth_format);
            // SAFETY: there is a first of them.
            let onto = unsafe { how.colorAttachments().objectAtIndexedSubscript(0) };
            onto.setPixelFormat(PIXEL);
            if blended {
                onto.setBlendingEnabled(true);
                onto.setSourceRGBBlendFactor(MTLBlendFactor::One);
                onto.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                onto.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                onto.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            }
            device.newRenderPipelineStateWithDescriptor_error(&how).map_err(|e| e.localizedDescription().to_string())
        };
        let sampler = |near: MTLSamplerMinMagFilter| {
            let how = MTLSamplerDescriptor::new();
            how.setMinFilter(near);
            how.setMagFilter(near);
            how.setMipFilter(MTLSamplerMipFilter::Linear);
            how.setSAddressMode(MTLSamplerAddressMode::Repeat);
            how.setTAddressMode(MTLSamplerAddressMode::Repeat);
            device.newSamplerStateWithDescriptor(&how).ok_or("no sampler")
        };
        let depth = |eye: Option<Eye>, deep: bool| {
            let how = MTLDepthStencilDescriptor::new();
            how.setDepthCompareFunction(if deep { MTLCompareFunction::LessEqual } else { MTLCompareFunction::Always });
            how.setDepthWriteEnabled(deep);
            if let Some(eye) = eye {
                let face = MTLStencilDescriptor::new();
                match eye {
                    Eye::Clipped => face.setStencilCompareFunction(MTLCompareFunction::Equal),
                    Eye::Mask => face.setDepthStencilPassOperation(MTLStencilOperation::Replace),
                }
                how.setFrontFaceStencil(Some(&face));
                how.setBackFaceStencil(Some(&face));
            }
            device.newDepthStencilStateWithDescriptor(&how).ok_or("no depth")
        };
        let filled = |from: *const u8, size: usize| {
            let room = card.room(size)?;
            // SAFETY: as big as what is written into it.
            unsafe { std::ptr::copy_nonoverlapping(from, room.contents().as_ptr().cast(), size) };
            Ok::<_, String>(room)
        };
        let bones = || card.room(model.joints.len() * 3 * 16);
        Ok(Cat {
            corners: filled(corners.as_ptr().cast(), size_of_val(&corners[..]))?,
            order: filled(indices.as_ptr().cast(), size_of_val(&indices[..]))?,
            parts,
            pictures,
            plain: pipeline("corner", "plain", false)?,
            lidded: pipeline("corner", "lidded", false)?,
            marked: pipeline("mark", "marked", true)?,
            sharp: sampler(MTLSamplerMinMagFilter::Nearest)?,
            smooth: sampler(MTLSamplerMinMagFilter::Linear)?,
            depths: [depth(None, true)?, depth(Some(Eye::Mask), true)?, depth(Some(Eye::Clipped), true)?],
            flat: depth(None, false)?,
            depth_format,
            bones: [bones()?, bones()?, bones()?],
            turn: 0,
            seen: Seen::default(),
            irises_hidden: false,
            paper: None,
            spot: (
                paper(device, (1, 1), depth_format)?,
                target(device, (1, 1), PIXEL, 1)?,
                device.newBufferWithLength_options(256, MTLResourceOptions::StorageModeShared).ok_or("no memory for the graphics card")?,
            ),
            marks: Marks::default(),
            worlds: Vec::new(),
        })
    }

    /// Nothing to be drawn for a while: lets go of what it is drawn on.
    pub fn rest(&mut self) {
        self.paper = None;
        self.marks = Marks::default();
    }

    /// Notes how it stands now, to be drawn so.
    pub fn stand(&mut self, looks: &Looks) {
        let model = looks.model;
        model.scene.all_worlds(&mut self.worlds);
        self.turn = (self.turn + 1) % TURNS;
        let to = self.bones[self.turn].contents().as_ptr().cast::<[f32; 4]>();
        for (i, (&joint, back)) in model.joints.iter().zip(&model.joints_back).enumerate() {
            let m = (&self.worlds[joint] * back).0;
            for row in 0..3 {
                // SAFETY: there is room for three rows for each joint, and nothing drawn
                // is still read from it: no more than two frames are under way.
                unsafe { to.add(i * 3 + row).write([m[row], m[row + 4], m[row + 8], m[row + 12]].map(|v| v as f32)) };
            }
        }
        let lids = looks.lids.copied().unwrap_or(Lids { plane: [0.0, 1.0, 0.0, 1e9], line_frame: Mat4::IDENTITY, line: [0.0, 1.0, 0.0, 0.0], line_bend: [0.0; 2] });
        self.seen = Seen {
            clip: single(&looks.view.clip()),
            lid_line_frame: single(&lids.line_frame),
            lid_plane: lids.plane.map(|v| v as f32),
            lid_line: lids.line.map(|v| v as f32),
            lid_line_bend: [lids.line_bend[0] as f32, lids.line_bend[1] as f32, 0.0, 0.0],
            lid_color: [LID_COLOR.x as f32, LID_COLOR.y as f32, LID_COLOR.z as f32, 1.0],
        };
        self.irises_hidden = looks.irises_hidden;
    }

    fn encode(&self, on: &Encoder) {
        // SAFETY: the buffers are as the shader has them, and there as long as they are
        // drawn from; every part is within them.
        unsafe {
            on.setFrontFacingWinding(MTLWinding::CounterClockwise);
            on.setStencilReferenceValue(1);
            on.setVertexBuffer_offset_atIndex(Some(&self.corners), 0, 0);
            on.setVertexBytes_length_atIndex(bytes_of(&self.seen), size_of::<Seen>(), 1);
            on.setVertexBuffer_offset_atIndex(Some(&self.bones[self.turn]), 0, 2);
            on.setFragmentBytes_length_atIndex(bytes_of(&self.seen), size_of::<Seen>(), 0);
            let mut was: Option<&Part> = None;
            for part in &self.parts {
                if self.irises_hidden && part.eye == Some(Eye::Clipped) {
                    continue;
                }
                let differs = |what: fn(&Part) -> usize| was.is_none_or(|was| what(was) != what(part));
                if differs(|p| p.lidded.into()) {
                    on.setRenderPipelineState(if part.lidded { &self.lidded } else { &self.plain });
                }
                if differs(|p| p.picture) {
                    on.setFragmentTexture_atIndex(Some(&self.pictures[part.picture]), 0);
                }
                if differs(|p| p.sharp.into()) {
                    on.setFragmentSamplerState_atIndex(Some(if part.sharp { &self.sharp } else { &self.smooth }), 0);
                }
                if differs(|p| p.both_sides.into()) {
                    on.setCullMode(if part.both_sides { MTLCullMode::None } else { MTLCullMode::Back });
                }
                if differs(|p| p.eye.map_or(0, |eye| 1 + eye as usize)) {
                    on.setDepthStencilState(Some(&self.depths[part.eye.map_or(0, |eye| 1 + eye as usize)]));
                }
                on.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset(MTLPrimitiveType::Triangle, part.count, MTLIndexType::UInt16, &self.order, part.from * 2);
                was = Some(part);
            }
        }
    }

    /// Shows the cat as it stands on a window's sheet, `size` points big, the effects
    /// over it.
    pub fn show(&mut self, card: &Card, sheet: &mut Sheet, size: V2, effects: &Effects, anchor: &Anchor) -> Result<(), String> {
        let pixels = sheet.pixels();
        if self.paper.as_ref().is_none_or(|paper| paper.size != pixels) {
            self.paper = None;
            self.paper = Some(paper(&card.device, pixels, self.depth_format)?);
        }
        let scale = pixels.0 as f64 / size.x;
        self.marks.make_ready(card, scale, effects, anchor)?;
        autoreleasepool(|_| {
            let Some(paper) = &self.paper else { return Ok(()) };
            // None to be had: the screen is behind. The next will do.
            let Some((next, onto)) = sheet.free(card)? else { return Ok(()) };
            let work = card.queue.commandBuffer().ok_or("the graphics card takes no work")?;
            let how = pass(paper, &onto);
            let on = work.renderCommandEncoderWithDescriptor(&how).ok_or("the graphics card takes no work")?;
            self.encode(&on);
            if effects.shows() {
                on.setRenderPipelineState(&self.marked);
                on.setDepthStencilState(Some(&self.flat));
                on.setCullMode(MTLCullMode::None);
                // SAFETY: the sampler is there as long as it is drawn with.
                unsafe { on.setFragmentSamplerState_atIndex(Some(&self.smooth), 0) };
                self.marks.encode(&on, size, effects, anchor);
            }
            on.endEncoding();
            work.commit();
            // From then on whoever shows the surface waits for what is drawn on it.
            work.waitUntilScheduled();
            sheet.show(next);
            Ok(())
        })
    }

    /// Whether the cat, as it stands, shows at a place in its window, `size` points big.
    pub fn shows_at(&self, card: &Card, size: V2, scale: f64, at: V2) -> Result<bool, String> {
        if at.x < 0.0 || at.y < 0.0 || at.x >= size.x || at.y >= size.y {
            return Ok(false);
        }
        let (paper, onto, read) = &self.spot;
        let pixel = |v: f64| (v * scale).floor();
        autoreleasepool(|_| {
            let work = card.queue.commandBuffer().ok_or("the graphics card takes no work")?;
            let on = work.renderCommandEncoderWithDescriptor(&pass(paper, onto)).ok_or("the graphics card takes no work")?;
            // The whole window, only that pixel of it on the paper.
            on.setViewport(MTLViewport { originX: -pixel(at.x), originY: -pixel(at.y), width: (size.x * scale).round(), height: (size.y * scale).round(), znear: 0.0, zfar: 1.0 });
            on.setScissorRect(MTLScissorRect { x: 0, y: 0, width: 1, height: 1 });
            self.encode(&on);
            on.endEncoding();
            let copy = work.blitCommandEncoder().ok_or("the graphics card takes no work")?;
            // SAFETY: one pixel, into a buffer bigger than it; read once it is there.
            unsafe {
                copy.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                    onto,
                    0,
                    0,
                    MTLOrigin { x: 0, y: 0, z: 0 },
                    MTLSize { width: 1, height: 1, depth: 1 },
                    read,
                    0,
                    256,
                    256,
                );
                copy.endEncoding();
                work.commit();
                work.waitUntilCompleted();
                Ok(read.contents().cast::<u8>().add(3).read() >= HIT_ALPHA)
            }
        })
    }
}

/// Something to draw on that is the card's alone.
fn target(device: &Device, (width, height): (usize, usize), format: MTLPixelFormat, samples: usize) -> Result<Texture, String> {
    // SAFETY: a size there may be, and as many samples as every card takes.
    let how = unsafe {
        let how = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, width.max(1), height.max(1), false);
        if samples > 1 {
            how.setTextureType(MTLTextureType::Type2DMultisample);
            how.setSampleCount(samples);
        }
        how
    };
    how.setUsage(MTLTextureUsage::RenderTarget);
    // Never kept from one picture to the next: where the card can, it takes no memory.
    let passing = samples > 1 && device.supportsFamily(MTLGPUFamily::Apple1);
    how.setStorageMode(if passing { MTLStorageMode::Memoryless } else { MTLStorageMode::Private });
    device.newTextureWithDescriptor(&how).ok_or_else(|| "no memory to draw on".into())
}

fn paper(device: &Device, size: (usize, usize), depth: MTLPixelFormat) -> Result<Paper, String> {
    Ok(Paper { size, drawn: target(device, size, PIXEL, SAMPLES)?, depth: target(device, size, depth, SAMPLES)? })
}

fn pass(paper: &Paper, onto: &ProtocolObject<dyn MTLTexture>) -> Retained<MTLRenderPassDescriptor> {
    let how = MTLRenderPassDescriptor::new();
    // SAFETY: there is a first of them.
    let color = unsafe { how.colorAttachments().objectAtIndexedSubscript(0) };
    color.setTexture(Some(&paper.drawn));
    color.setResolveTexture(Some(onto));
    color.setClearColor(NOTHING);
    color.setLoadAction(MTLLoadAction::Clear);
    color.setStoreAction(MTLStoreAction::MultisampleResolve);
    let depth = how.depthAttachment();
    depth.setTexture(Some(&paper.depth));
    depth.setClearDepth(1.0);
    depth.setLoadAction(MTLLoadAction::Clear);
    depth.setStoreAction(MTLStoreAction::DontCare);
    let stencil = how.stencilAttachment();
    stencil.setTexture(Some(&paper.depth));
    stencil.setClearStencil(0);
    stencil.setLoadAction(MTLLoadAction::Clear);
    stencil.setStoreAction(MTLStoreAction::DontCare);
    how
}
