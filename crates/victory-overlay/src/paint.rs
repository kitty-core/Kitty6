//! egui's triangles drawn with D3D12 onto the swap chain's back buffer, in
//! the present's own command list (after the title's frame is copied in,
//! before Present).
//!
//! egui hands premultiplied sRGB colours and textures and blends in gamma
//! space; the back buffer is an 8- or 10-bit UNORM one (gamma values, so
//! drawn as they are) or a 16-bit float one (linear: the pixel shader turns
//! the colour linear first).
//!
//! Nothing here waits for the card: vertex and index memory is a ring of
//! [`RING`] slots (a slot is used again eight overlay frames later, by then
//! the swap chain has long shown the frame that read it), and textures and
//! upload memory let go of are kept as long before they are released.

use std::collections::HashMap;

use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{ImageData, TextureId, TexturesDelta};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, s};

const RING: usize = 8;
const SRVS: u32 = 256;

const SOURCE: &str = r#"
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL), StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP, visibility=SHADER_VISIBILITY_PIXEL)"
cbuffer C : register(b0) { float2 screen; float linear_out; float unused; };
Texture2D<float4> tex : register(t0);
SamplerState smp : register(s0);
struct VI { float2 pos : POSITION; float2 uv : TEXCOORD0; float4 col : COLOR0; };
struct VO { float4 pos : SV_Position; float2 uv : TEXCOORD0; float4 col : COLOR0; };
[RootSignature(RS)]
VO vs(VI i) {
    VO o;
    o.pos = float4(i.pos.x / screen.x * 2.0 - 1.0, 1.0 - i.pos.y / screen.y * 2.0, 0.0, 1.0);
    o.uv = i.uv;
    o.col = i.col;
    return o;
}
float3 to_linear(float3 c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}
[RootSignature(RS)]
float4 ps(VO i) : SV_Target {
    float4 c = i.col * tex.Sample(smp, i.uv);
    if (linear_out > 0.5 && c.a > 0.0) {
        c.rgb = to_linear(saturate(c.rgb / c.a)) * c.a;
    }
    return c;
}
"#;

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<ID3DBlob> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call.
    let r = unsafe {
        D3DCompile(SOURCE.as_ptr().cast(), SOURCE.len(), s!("k6-overlay"), None, None, entry, target, 0, 0, &mut code, Some(&mut errors))
    };
    if let Err(e) = r {
        if let Some(err) = errors {
            // SAFETY: the blob's own bytes.
            let text = unsafe { std::slice::from_raw_parts(err.GetBufferPointer().cast::<u8>(), err.GetBufferSize()) };
            tracing::warn!(error = %String::from_utf8_lossy(text), "overlay shader not compiled");
        }
        return Err(e);
    }
    code.ok_or_else(windows::core::Error::empty)
}

fn transition(resource: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer; the barrier never releases it.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

fn buffer(device: &ID3D12Device, size: usize) -> windows::core::Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut out = None;
    // SAFETY: plain descriptions; the out pointer is ours.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &desc,
            D3D12_RESOURCE_STATE_GENERIC_READ,
            None,
            &mut out,
        )?;
    }
    out.ok_or_else(windows::core::Error::empty)
}

struct Tex {
    res: ID3D12Resource,
    slot: u32,
    size: [usize; 2],
}

/// Vertex or index memory of a ring slot, mapped for good.
struct Mapped {
    res: ID3D12Resource,
    at: *mut u8,
    cap: usize,
}

impl Mapped {
    fn ensure(slot: &mut Option<Mapped>, device: &ID3D12Device, need: usize) -> windows::core::Result<()> {
        if slot.as_ref().is_some_and(|m| m.cap >= need) {
            return Ok(());
        }
        let cap = need.next_power_of_two().max(64 * 1024);
        let res = buffer(device, cap)?;
        let mut at = std::ptr::null_mut();
        // SAFETY: an upload buffer stays mapped while it lives.
        unsafe { res.Map(0, None, Some(&mut at))? };
        *slot = Some(Mapped { res, at: at.cast(), cap });
        Ok(())
    }
}

#[derive(Default)]
struct Slot {
    vb: Option<Mapped>,
    ib: Option<Mapped>,
    /// Upload memory and textures retired while this slot was the frame's.
    graves: Vec<ID3D12Resource>,
    /// Descriptor slots of those textures (reused once the slot comes round).
    slots: Vec<u32>,
}

pub(crate) struct Painter {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    vs: ID3DBlob,
    ps: ID3DBlob,
    psos: HashMap<i32, ID3D12PipelineState>,
    srvs: ID3D12DescriptorHeap,
    srv_step: usize,
    free: Vec<u32>,
    rtv: ID3D12DescriptorHeap,
    textures: HashMap<TextureId, Tex>,
    ring: Vec<Slot>,
    frame: usize,
}

// SAFETY: D3D12 objects are free-threaded; the mapped pointers are only
// used under the overlay's lock.
unsafe impl Send for Painter {}

impl Painter {
    pub(crate) fn new(device: &ID3D12Device) -> windows::core::Result<Painter> {
        let (vs, ps) = (compile(s!("vs"), s!("vs_5_0"))?, compile(s!("ps"), s!("ps_5_0"))?);
        // SAFETY: the blob's bytes, alive through the calls; plain descriptions.
        unsafe {
            let bytes = std::slice::from_raw_parts(vs.GetBufferPointer().cast::<u8>(), vs.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let srvs: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: SRVS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            let rtv: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })?;
            Ok(Painter {
                device: device.clone(),
                root,
                vs,
                ps,
                psos: HashMap::new(),
                srv_step: device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize,
                srvs,
                free: (0..SRVS).rev().collect(),
                rtv,
                textures: HashMap::new(),
                ring: (0..RING).map(|_| Slot::default()).collect(),
                frame: 0,
            })
        }
    }

    fn pso(&mut self, format: DXGI_FORMAT) -> windows::core::Result<ID3D12PipelineState> {
        if let Some(p) = self.psos.get(&format.0) {
            return Ok(p.clone());
        }
        let layout = [
            D3D12_INPUT_ELEMENT_DESC {
                SemanticName: s!("POSITION"),
                Format: DXGI_FORMAT_R32G32_FLOAT,
                AlignedByteOffset: 0,
                InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
                ..Default::default()
            },
            D3D12_INPUT_ELEMENT_DESC {
                SemanticName: s!("TEXCOORD"),
                Format: DXGI_FORMAT_R32G32_FLOAT,
                AlignedByteOffset: 8,
                InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
                ..Default::default()
            },
            D3D12_INPUT_ELEMENT_DESC {
                SemanticName: s!("COLOR"),
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                AlignedByteOffset: 16,
                InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
                ..Default::default()
            },
        ];
        // SAFETY: descriptions of live blobs and a live root signature.
        let pso: ID3D12PipelineState = unsafe {
            let code = |b: &ID3DBlob| D3D12_SHADER_BYTECODE { pShaderBytecode: b.GetBufferPointer(), BytecodeLength: b.GetBufferSize() };
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&self.root),
                VS: code(&self.vs),
                PS: code(&self.ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                InputLayout: D3D12_INPUT_LAYOUT_DESC { pInputElementDescs: layout.as_ptr(), NumElements: layout.len() as u32 },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            let rt = &mut desc.BlendState.RenderTarget[0];
            rt.BlendEnable = true.into();
            rt.SrcBlend = D3D12_BLEND_ONE;
            rt.DestBlend = D3D12_BLEND_INV_SRC_ALPHA;
            rt.BlendOp = D3D12_BLEND_OP_ADD;
            rt.SrcBlendAlpha = D3D12_BLEND_ONE;
            rt.DestBlendAlpha = D3D12_BLEND_INV_SRC_ALPHA;
            rt.BlendOpAlpha = D3D12_BLEND_OP_ADD;
            rt.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            self.device.CreateGraphicsPipelineState(&desc)?
        };
        self.psos.insert(format.0, pso.clone());
        Ok(pso)
    }

    fn srv_cpu(&self, slot: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: our heap.
        let start = unsafe { self.srvs.GetCPUDescriptorHandleForHeapStart() };
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + slot as usize * self.srv_step }
    }

    fn srv_gpu(&self, slot: u32) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        // SAFETY: our heap.
        let start = unsafe { self.srvs.GetGPUDescriptorHandleForHeapStart() };
        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: start.ptr + slot as u64 * self.srv_step as u64 }
    }

    /// Makes or updates the textures egui asks for (recorded into `list`).
    fn set_textures(&mut self, list: &ID3D12GraphicsCommandList, delta: &TexturesDelta) -> windows::core::Result<()> {
        for (id, d) in &delta.set {
            let ImageData::Color(image) = &d.image;
            let [w, h] = image.size;
            if w == 0 || h == 0 {
                continue;
            }
            let pixels: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let (tex, fresh) = match (d.pos, self.textures.get(id)) {
                (Some(_), Some(_)) => (self.textures.remove(id).expect("checked"), false),
                (Some(_), None) => continue,
                (None, old) => {
                    if old.is_some() {
                        let old = self.textures.remove(id).expect("checked");
                        self.ring[self.frame % RING].slots.push(old.slot);
                        self.ring[self.frame % RING].graves.push(old.res);
                    }
                    (self.texture(w, h)?, true)
                }
            };
            let [x, y] = d.pos.unwrap_or([0, 0]);
            let pitch = (w * 4).next_multiple_of(256);
            let upload = buffer(&self.device, pitch * h)?;
            // SAFETY: a fresh upload buffer of pitch * h bytes; a live list.
            unsafe {
                let mut at = std::ptr::null_mut();
                upload.Map(0, None, Some(&mut at))?;
                for row in 0..h {
                    std::ptr::copy_nonoverlapping(pixels.as_ptr().add(row * w * 4), at.cast::<u8>().add(row * pitch), w * 4);
                }
                upload.Unmap(0, None);
                if !fresh {
                    list.ResourceBarrier(&[transition(&tex.res, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
                }
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&tex.res),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&upload),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                                Width: w as u32,
                                Height: h as u32,
                                Depth: 1,
                                RowPitch: pitch as u32,
                            },
                        },
                    },
                };
                list.CopyTextureRegion(&to, x as u32, y as u32, 0, &from, None);
                list.ResourceBarrier(&[transition(&tex.res, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
            }
            self.ring[self.frame % RING].graves.push(upload);
            self.textures.insert(*id, tex);
        }
        Ok(())
    }

    fn texture(&mut self, w: usize, h: usize) -> windows::core::Result<Tex> {
        let slot = self.free.pop().ok_or_else(windows::core::Error::empty)?;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: w as u64,
            Height: h as u32,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut res: Option<ID3D12Resource> = None;
        // SAFETY: plain descriptions; our heap slot.
        unsafe {
            self.device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut res,
            )?;
            let res = res.ok_or_else(windows::core::Error::empty)?;
            self.device.CreateShaderResourceView(&res, None, self.srv_cpu(slot));
            Ok(Tex { res, slot, size: [w, h] })
        }
    }

    /// Draws `prims` (in points; `ppp` pixels a point) over `back`, which is
    /// in `state` and is left in it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        state: D3D12_RESOURCE_STATES,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        ppp: f32,
        prims: &[ClippedPrimitive],
        delta: &TexturesDelta,
    ) -> windows::core::Result<()> {
        self.frame += 1;
        let slot_i = self.frame % RING;
        // What this slot retired eight frames ago has been read by now.
        self.ring[slot_i].graves.clear();
        let slots = std::mem::take(&mut self.ring[slot_i].slots);
        self.free.extend(slots);
        self.set_textures(list, delta)?;
        let pso = self.pso(format)?;
        // Every mesh into this slot's memory.
        let meshes: Vec<_> = prims
            .iter()
            .filter_map(|p| match &p.primitive {
                Primitive::Mesh(m) if !m.indices.is_empty() => Some((p.clip_rect, m)),
                _ => None,
            })
            .collect();
        let vcount: usize = meshes.iter().map(|(_, m)| m.vertices.len()).sum();
        let icount: usize = meshes.iter().map(|(_, m)| m.indices.len()).sum();
        if vcount > 0 {
            let device = self.device.clone();
            let slot = &mut self.ring[slot_i];
            Mapped::ensure(&mut slot.vb, &device, vcount * std::mem::size_of::<Vertex>())?;
            Mapped::ensure(&mut slot.ib, &device, icount * 4)?;
        }
        // SAFETY: an open list; the back buffer and our objects are live;
        // the slot's mapped memory holds what we write.
        unsafe {
            list.ResourceBarrier(&[transition(back, state, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            let rtv = self.rtv.GetCPUDescriptorHandleForHeapStart();
            self.device.CreateRenderTargetView(
                back,
                Some(&D3D12_RENDER_TARGET_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_RTV { MipSlice: 0, PlaneSlice: 0 } },
                }),
                rtv,
            );
            if vcount > 0 {
                let slot = &self.ring[slot_i];
                let (vb, ib) = (slot.vb.as_ref().expect("ensured"), slot.ib.as_ref().expect("ensured"));
                let (mut vat, mut iat) = (0usize, 0usize);
                list.OMSetRenderTargets(1, Some(&rtv), false, None);
                list.SetDescriptorHeaps(&[Some(self.srvs.clone())]);
                list.SetGraphicsRootSignature(&self.root);
                list.SetPipelineState(&pso);
                let screen = [width as f32 / ppp, height as f32 / ppp, if format == DXGI_FORMAT_R16G16B16A16_FLOAT { 1.0 } else { 0.0 }, 0.0];
                list.SetGraphicsRoot32BitConstants(0, 4, screen.as_ptr().cast(), 0);
                list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                list.RSSetViewports(&[D3D12_VIEWPORT { Width: width as f32, Height: height as f32, MaxDepth: 1.0, ..Default::default() }]);
                list.IASetVertexBuffers(
                    0,
                    Some(&[D3D12_VERTEX_BUFFER_VIEW {
                        BufferLocation: vb.res.GetGPUVirtualAddress(),
                        SizeInBytes: vb.cap as u32,
                        StrideInBytes: std::mem::size_of::<Vertex>() as u32,
                    }]),
                );
                list.IASetIndexBuffer(Some(&D3D12_INDEX_BUFFER_VIEW {
                    BufferLocation: ib.res.GetGPUVirtualAddress(),
                    SizeInBytes: ib.cap as u32,
                    Format: DXGI_FORMAT_R32_UINT,
                }));
                for (clip, mesh) in meshes {
                    std::ptr::copy_nonoverlapping(mesh.vertices.as_ptr(), vb.at.cast::<Vertex>().add(vat), mesh.vertices.len());
                    std::ptr::copy_nonoverlapping(mesh.indices.as_ptr(), ib.at.cast::<u32>().add(iat), mesh.indices.len());
                    let Some(tex) = self.textures.get(&mesh.texture_id) else {
                        vat += mesh.vertices.len();
                        iat += mesh.indices.len();
                        continue;
                    };
                    let rect = RECT {
                        left: (clip.min.x * ppp).round().clamp(0.0, width as f32) as i32,
                        top: (clip.min.y * ppp).round().clamp(0.0, height as f32) as i32,
                        right: (clip.max.x * ppp).round().clamp(0.0, width as f32) as i32,
                        bottom: (clip.max.y * ppp).round().clamp(0.0, height as f32) as i32,
                    };
                    if rect.right > rect.left && rect.bottom > rect.top {
                        list.RSSetScissorRects(&[rect]);
                        list.SetGraphicsRootDescriptorTable(1, self.srv_gpu(tex.slot));
                        list.DrawIndexedInstanced(mesh.indices.len() as u32, 1, iat as u32, vat as i32, 0);
                    }
                    vat += mesh.vertices.len();
                    iat += mesh.indices.len();
                }
            }
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, state)]);
        }
        for id in &delta.free {
            if let Some(t) = self.textures.remove(id) {
                self.ring[slot_i].slots.push(t.slot);
                self.ring[slot_i].graves.push(t.res);
            }
        }
        Ok(())
    }
}
