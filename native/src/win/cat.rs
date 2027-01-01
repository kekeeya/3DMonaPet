//! Draws the cat on the graphics card.

use super::card::Card;
use crate::core::eyes::{LID_COLOR, Lids};
use crate::core::math::Mat4;
use crate::core::model::{Eye, Model};
use crate::pet::Looks;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Error, Result, s};

/// How many joints the shader takes.
const JOINTS: usize = 244;
/// How opaque a pixel is, of 255, for a click on it to be on the cat.
const HIT_ALPHA: u8 = 16;
/// How many samples a pixel's edges are smoothed over.
const SAMPLES: u32 = 4;

#[repr(C)]
struct Corner {
    at: [f32; 3],
    uv: [f32; 2],
    joints: [u16; 4],
    weights: [f32; 4],
}

/// As `Seen` in the shader.
#[repr(C)]
struct Seen {
    clip: [f32; 16],
    lid_line_frame: [f32; 16],
    lid_plane: [f32; 4],
    lid_line: [f32; 4],
    lid_line_bend: [f32; 4],
    lid_color: [f32; 4],
}

/// One mesh: where its corners are in the lot, and how it is drawn.
struct Part {
    from: u32,
    count: u32,
    picture: ID3D11ShaderResourceView,
    sharp: bool,
    eye: Option<Eye>,
    /// The lids are drawn over it.
    lidded: bool,
    both_sides: bool,
}

/// What it is drawn on, and the depth.
struct Paper {
    size: (u32, u32),
    drawn: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
    depth: ID3D11DepthStencilView,
}

pub struct Cat {
    parts: Vec<Part>,
    corners: ID3D11Buffer,
    order: ID3D11Buffer,
    layout: ID3D11InputLayout,
    vertex: ID3D11VertexShader,
    plain: ID3D11PixelShader,
    lidded: ID3D11PixelShader,
    seen: ID3D11Buffer,
    bones: ID3D11Buffer,
    sharp: ID3D11SamplerState,
    smooth: ID3D11SamplerState,
    one_side: ID3D11RasterizerState,
    both_sides: ID3D11RasterizerState,
    /// By the part a mesh plays in the eyes: none, a white, an iris.
    depths: [ID3D11DepthStencilState; 3],
    pixel: ID3D11Texture2D,
    paper: Option<Paper>,
    worlds: Vec<Mat4>,
    moves: Vec<[f32; 4]>,
}

/// What a call fills in, once it has.
fn made<T>(call: impl FnOnce(*mut Option<T>) -> Result<()>) -> Result<T> {
    let mut out = None;
    call(&mut out)?;
    out.ok_or_else(Error::empty)
}

fn bytes<T>(all: &[T]) -> D3D11_SUBRESOURCE_DATA {
    D3D11_SUBRESOURCE_DATA { pSysMem: all.as_ptr().cast(), ..Default::default() }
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

impl Cat {
    pub fn new(card: &Card, model: &Model) -> Result<Cat> {
        assert!(model.joints.len() <= JOINTS);
        let device = &card.device;
        // SAFETY: everything handed over outlives the calls, and is as they are told.
        unsafe {
            let mut pictures: Vec<Option<ID3D11ShaderResourceView>> = Vec::new();
            for texture in &model.textures {
                let same = model.textures.iter().position(|other| other.image == texture.image).filter(|&i| i < pictures.len());
                let view = match same {
                    Some(i) => pictures[i].clone(),
                    None => Some(picture(card, &texture.png)?),
                };
                pictures.push(view);
            }
            // Drawn as three.js sorts them: the whites after the rest, the irises after
            // them; and by material.
            let whites = |mesh: &&crate::core::model::Mesh| mesh.eye == Some(Eye::Mask);
            let white_names: Vec<&str> = model.meshes.iter().filter(whites).map(|mesh| base_name(&model.materials[mesh.material].name)).collect();
            let mut order: Vec<usize> = (0..model.meshes.len()).filter(|&i| model.materials[model.meshes[i].material].opacity > 0.0).collect();
            order.sort_by_key(|&i| {
                let mesh = &model.meshes[i];
                (mesh.eye.map_or(0, |eye| 1 + eye as usize), mesh.material, i)
            });
            let (mut corners, mut indices, mut parts) = (Vec::new(), Vec::new(), Vec::new());
            for mesh in order.iter().map(|&i| &model.meshes[i]) {
                let material = &model.materials[mesh.material];
                let (first, from) = (corners.len() as u32, indices.len() as u32);
                for i in 0..mesh.positions.len() {
                    corners.push(Corner { at: mesh.positions[i], uv: mesh.uvs[i], joints: mesh.joints[i], weights: mesh.weights[i] });
                }
                indices.extend(mesh.indices.iter().map(|i| (first + i) as u16));
                parts.push(Part {
                    from,
                    count: mesh.indices.len() as u32,
                    picture: pictures[material.texture].clone().ok_or_else(Error::empty)?,
                    sharp: model.textures[material.texture].sharp,
                    eye: mesh.eye,
                    lidded: mesh.eye.is_some() || white_names.contains(&base_name(&material.name)),
                    both_sides: material.double_sided,
                });
            }
            assert!(corners.len() <= usize::from(u16::MAX));

            let buffer = |size: usize, bind: D3D11_BIND_FLAG, data: Option<D3D11_SUBRESOURCE_DATA>| {
                let (usage, access) = if data.is_some() { (D3D11_USAGE_IMMUTABLE, 0) } else { (D3D11_USAGE_DYNAMIC, D3D11_CPU_ACCESS_WRITE.0 as u32) };
                let desc = D3D11_BUFFER_DESC { ByteWidth: size as u32, Usage: usage, BindFlags: bind.0 as u32, CPUAccessFlags: access, ..Default::default() };
                made(|out| device.CreateBuffer(&desc, data.as_ref().map(|d| d as *const _), Some(out)))
            };
            let vertex_code = include_bytes!("../../shaders/corner.cso");
            let element = |name, format, offset| D3D11_INPUT_ELEMENT_DESC { SemanticName: name, Format: format, AlignedByteOffset: offset, InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA, ..Default::default() };
            let elements = [
                element(s!("POSITION"), DXGI_FORMAT_R32G32B32_FLOAT, 0),
                element(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 12),
                element(s!("BLENDINDICES"), DXGI_FORMAT_R16G16B16A16_UINT, 20),
                element(s!("BLENDWEIGHT"), DXGI_FORMAT_R32G32B32A32_FLOAT, 28),
            ];
            let sampler = |filter| {
                let desc = D3D11_SAMPLER_DESC {
                    Filter: filter,
                    AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
                    AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
                    AddressW: D3D11_TEXTURE_ADDRESS_WRAP,
                    MaxLOD: D3D11_FLOAT32_MAX,
                    ..Default::default()
                };
                made(|out| device.CreateSamplerState(&desc, Some(out)))
            };
            let sides = |cull| {
                let desc = D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: cull, FrontCounterClockwise: true.into(), DepthClipEnable: true.into(), MultisampleEnable: true.into(), ..Default::default() };
                made(|out| device.CreateRasterizerState(&desc, Some(out)))
            };
            let depth = |eye: Option<Eye>| {
                let (test, pass) = match eye {
                    Some(Eye::Clipped) => (D3D11_COMPARISON_EQUAL, D3D11_STENCIL_OP_KEEP),
                    Some(Eye::Mask) => (D3D11_COMPARISON_ALWAYS, D3D11_STENCIL_OP_REPLACE),
                    None => (D3D11_COMPARISON_ALWAYS, D3D11_STENCIL_OP_KEEP),
                };
                let face = D3D11_DEPTH_STENCILOP_DESC { StencilFailOp: D3D11_STENCIL_OP_KEEP, StencilDepthFailOp: D3D11_STENCIL_OP_KEEP, StencilPassOp: pass, StencilFunc: test };
                let desc = D3D11_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D11_COMPARISON_LESS_EQUAL,
                    StencilEnable: eye.is_some().into(),
                    StencilReadMask: 0xff,
                    StencilWriteMask: 0xff,
                    FrontFace: face,
                    BackFace: face,
                };
                made(|out| device.CreateDepthStencilState(&desc, Some(out)))
            };
            let pixel = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..plane((1, 1), DXGI_FORMAT_B8G8R8A8_UNORM) };
            Ok(Cat {
                parts,
                corners: buffer(size_of_val(&corners[..]), D3D11_BIND_VERTEX_BUFFER, Some(bytes(&corners)))?,
                order: buffer(size_of_val(&indices[..]), D3D11_BIND_INDEX_BUFFER, Some(bytes(&indices)))?,
                layout: made(|out| device.CreateInputLayout(&elements, vertex_code, Some(out)))?,
                vertex: made(|out| device.CreateVertexShader(vertex_code, None, Some(out)))?,
                plain: made(|out| device.CreatePixelShader(include_bytes!("../../shaders/plain.cso"), None, Some(out)))?,
                lidded: made(|out| device.CreatePixelShader(include_bytes!("../../shaders/lidded.cso"), None, Some(out)))?,
                seen: buffer(size_of::<Seen>(), D3D11_BIND_CONSTANT_BUFFER, None)?,
                bones: buffer(JOINTS * 3 * 16, D3D11_BIND_CONSTANT_BUFFER, None)?,
                sharp: sampler(D3D11_FILTER_MIN_MAG_POINT_MIP_LINEAR)?,
                smooth: sampler(D3D11_FILTER_MIN_MAG_MIP_LINEAR)?,
                one_side: sides(D3D11_CULL_BACK)?,
                both_sides: sides(D3D11_CULL_NONE)?,
                depths: [depth(None)?, depth(Some(Eye::Mask))?, depth(Some(Eye::Clipped))?],
                pixel: made(|out| device.CreateTexture2D(&pixel, None, Some(out)))?,
                paper: None,
                worlds: Vec::new(),
                moves: Vec::new(),
            })
        }
    }

    fn paper(&mut self, card: &Card, size: (u32, u32)) -> Result<&Paper> {
        if self.paper.as_ref().is_none_or(|paper| paper.size != size) {
            self.paper = None;
            let sampled = |format, bind: D3D11_BIND_FLAG| D3D11_TEXTURE2D_DESC { SampleDesc: DXGI_SAMPLE_DESC { Count: SAMPLES, Quality: 0 }, BindFlags: bind.0 as u32, ..plane(size, format) };
            // SAFETY: plain calls, each checked.
            unsafe {
                let drawn = made(|out| card.device.CreateTexture2D(&sampled(DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET), None, Some(out)))?;
                let deep: ID3D11Texture2D = made(|out| card.device.CreateTexture2D(&sampled(DXGI_FORMAT_D24_UNORM_S8_UINT, D3D11_BIND_DEPTH_STENCIL), None, Some(out)))?;
                let target = made(|out| card.device.CreateRenderTargetView(&drawn, None, Some(out)))?;
                let depth = made(|out| card.device.CreateDepthStencilView(&deep, None, Some(out)))?;
                self.paper = Some(Paper { size, drawn, target, depth });
            }
        }
        self.paper.as_ref().ok_or_else(Error::empty)
    }

    /// Nothing to be drawn for a while: lets go of what it is drawn on.
    pub fn rest(&mut self) {
        self.paper = None;
    }

    /// Draws the cat onto `onto`, `size` big.
    pub fn draw(&mut self, card: &Card, looks: &Looks, onto: &ID3D11Texture2D, size: (u32, u32)) -> Result<()> {
        self.paper(card, size)?;
        let Some(paper) = &self.paper else { return Ok(()) };
        let context = &card.context;
        let model = looks.model;
        model.scene.all_worlds(&mut self.worlds);
        self.moves.clear();
        for (&joint, back) in model.joints.iter().zip(&model.joints_back) {
            let m = (&self.worlds[joint] * back).0;
            self.moves.extend((0..3).map(|row| [m[row], m[row + 4], m[row + 8], m[row + 12]].map(|v| v as f32)));
        }
        let lids = looks.lids.copied().unwrap_or(Lids { plane: [0.0, 1.0, 0.0, 1e9], line_frame: Mat4::IDENTITY, line: [0.0, 1.0, 0.0, 0.0], line_bend: [0.0; 2] });
        let seen = Seen {
            clip: single(&looks.view.clip()),
            lid_line_frame: single(&lids.line_frame),
            lid_plane: lids.plane.map(|v| v as f32),
            lid_line: lids.line.map(|v| v as f32),
            lid_line_bend: [lids.line_bend[0] as f32, lids.line_bend[1] as f32, 0.0, 0.0],
            lid_color: [LID_COLOR.x as f32, LID_COLOR.y as f32, LID_COLOR.z as f32, 1.0],
        };
        // SAFETY: the buffers are as big as what is written into them; everything set
        // is this card's own.
        unsafe {
            fill(context, &self.seen, std::slice::from_ref(&seen))?;
            fill(context, &self.bones, &self.moves)?;
            context.ClearRenderTargetView(&paper.target, &[0.0; 4]);
            context.ClearDepthStencilView(&paper.depth, (D3D11_CLEAR_DEPTH.0 | D3D11_CLEAR_STENCIL.0) as u32, 1.0, 0);
            context.OMSetRenderTargets(Some(&[Some(paper.target.clone())]), &paper.depth);
            context.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            context.IASetInputLayout(&self.layout);
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.IASetVertexBuffers(0, 1, Some(&Some(self.corners.clone())), Some(&(size_of::<Corner>() as u32)), Some(&0));
            context.IASetIndexBuffer(&self.order, DXGI_FORMAT_R16_UINT, 0);
            context.VSSetShader(&self.vertex, None);
            context.VSSetConstantBuffers(0, Some(&[Some(self.seen.clone()), Some(self.bones.clone())]));
            context.PSSetConstantBuffers(0, Some(&[Some(self.seen.clone())]));
            for part in &self.parts {
                if looks.irises_hidden && part.eye == Some(Eye::Clipped) {
                    continue;
                }
                context.PSSetShader(if part.lidded { &self.lidded } else { &self.plain }, None);
                context.PSSetShaderResources(0, Some(&[Some(part.picture.clone())]));
                context.PSSetSamplers(0, Some(&[Some(if part.sharp { self.sharp.clone() } else { self.smooth.clone() })]));
                context.RSSetState(if part.both_sides { &self.both_sides } else { &self.one_side });
                context.OMSetDepthStencilState(&self.depths[part.eye.map_or(0, |eye| 1 + eye as usize)], 1);
                context.DrawIndexed(part.count, part.from, 0);
            }
            context.OMSetRenderTargets(None, None);
            context.ResolveSubresource(onto, 0, &paper.drawn, 0, DXGI_FORMAT_B8G8R8A8_UNORM);
        }
        Ok(())
    }

    /// Whether the cat, as drawn on `on`, shows at a pixel of it.
    pub fn shows_at(&self, card: &Card, on: &ID3D11Texture2D, size: (u32, u32), at: (i32, i32)) -> Result<bool> {
        if at.0 < 0 || at.1 < 0 || at.0 as u32 >= size.0 || at.1 as u32 >= size.1 {
            return Ok(false);
        }
        let (x, y) = (at.0 as u32, at.1 as u32);
        let from = D3D11_BOX { left: x, top: y, front: 0, right: x + 1, bottom: y + 1, back: 1 };
        // SAFETY: the pixel is within the picture; what is mapped is four bytes at least.
        unsafe {
            card.context.CopySubresourceRegion(&self.pixel, 0, 0, 0, 0, on, 0, Some(&from));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            card.context.Map(&self.pixel, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let alpha = *mapped.pData.cast::<u8>().add(3);
            card.context.Unmap(&self.pixel, 0);
            Ok(alpha >= HIT_ALPHA)
        }
    }
}

/// Writes afresh what a shader reads.
unsafe fn fill<T>(context: &ID3D11DeviceContext, buffer: &ID3D11Buffer, with: &[T]) -> Result<()> {
    // SAFETY: the caller's: the buffer is at least as big as `with`.
    unsafe {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
        std::ptr::copy_nonoverlapping(with.as_ptr(), mapped.pData.cast(), with.len());
        context.Unmap(buffer, 0);
    }
    Ok(())
}

fn plane(size: (u32, u32), format: DXGI_FORMAT) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC { Width: size.0, Height: size.1, MipLevels: 1, ArraySize: 1, Format: format, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..Default::default() }
}

/// A picture of the model's, with smaller ones of it for when it is seen small.
fn picture(card: &Card, png: &[u8]) -> Result<ID3D11ShaderResourceView> {
    let (size, pixels) = super::pictures::decode(png).ok_or_else(Error::empty)?;
    let desc = D3D11_TEXTURE2D_DESC {
        MipLevels: 0,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..plane(size, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB)
    };
    // SAFETY: there are as many pixels as the size says.
    unsafe {
        let texture: ID3D11Texture2D = made(|out| card.device.CreateTexture2D(&desc, None, Some(out)))?;
        card.context.UpdateSubresource(&texture, 0, None, pixels.as_ptr().cast(), size.0 * 4, 0);
        let view = made(|out| card.device.CreateShaderResourceView(&texture, None, Some(out)))?;
        card.context.GenerateMips(&view);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
    use windows::core::PCSTR;

    const SHADERS: [(&str, PCSTR, PCSTR); 3] = [("corner", s!("corner"), s!("vs_4_0")), ("plain", s!("plain"), s!("ps_4_0")), ("lidded", s!("lidded"), s!("ps_4_0"))];

    fn compiled(entry: PCSTR, kind: PCSTR) -> Vec<u8> {
        let source = include_bytes!("../../shaders/cat.hlsl");
        let (mut code, mut errors) = (None, None);
        unsafe {
            if let Err(e) = D3DCompile(source.as_ptr().cast(), source.len(), None, None, None, entry, kind, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut errors)) {
                let said = errors.map(|e| std::slice::from_raw_parts(e.GetBufferPointer().cast::<u8>(), e.GetBufferSize()).to_vec()).unwrap_or_default();
                panic!("{e}: {}", String::from_utf8_lossy(&said));
            }
            let code = code.unwrap();
            std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize()).to_vec()
        }
    }

    /// The program carries its shaders compiled: compiled afresh into `SHADERS_TO`, if
    /// that is set.
    #[test]
    fn the_shaders_are_those_in_the_source() {
        for (name, entry, kind) in SHADERS {
            let code = compiled(entry, kind);
            if let Ok(to) = std::env::var("SHADERS_TO") {
                std::fs::write(format!("{to}/{name}.cso"), &code).unwrap();
            } else {
                let kept: &[u8] = match name {
                    "corner" => include_bytes!("../../shaders/corner.cso"),
                    "plain" => include_bytes!("../../shaders/plain.cso"),
                    _ => include_bytes!("../../shaders/lidded.cso"),
                };
                assert!(code == kept, "{name} is not as in cat.hlsl");
            }
        }
    }
}
