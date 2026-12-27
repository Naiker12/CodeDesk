// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Native D3D11 NV12 zero-copy renderer for the hardware video pipeline.
//! Opens shared NV12 textures created by the video worker on the same GPU adapter.
use crate::renderer::viewport;
use std::{sync::Arc, time::Instant};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
                D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D11_SRV_DIMENSION_TEXTURE2D,
                Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile},
                ID3DBlob,
            },
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, s},
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

const NV12_HLSL: &str = r#"
struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};
VSOut vs_main(uint id : SV_VertexID) {
    // Clockwise in clip space (+Y up) so default D3D11 back-face culling keeps the triangle.
    float2 positions[3] = {
        float2(-1.0, -1.0),
        float2(-1.0,  3.0),
        float2( 3.0, -1.0)
    };
    float2 p = positions[id];
    VSOut o;
    o.pos = float4(p, 0.0, 1.0);
    o.uv = float2((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return o;
}
Texture2D<float> yTex : register(t0);
Texture2D<float2> uvTex : register(t1);
SamplerState samp : register(s0);
float4 ps_nv12(VSOut i) : SV_TARGET {
    float y = (yTex.Sample(samp, i.uv).r * 255.0 - 16.0) / 219.0;
    float2 uv = (uvTex.Sample(samp, i.uv).rg * 255.0 - 128.0) / 224.0;
    float3 rgb = saturate(float3(
        y + 1.402 * uv.y,
        y - 0.344136 * uv.x - 0.714136 * uv.y,
        y + 1.772 * uv.x
    ));
    return float4(rgb, 1.0);
}
"#;

struct SharedSlot {
    _texture: ID3D11Texture2D,
    y_srv: ID3D11ShaderResourceView,
    uv_srv: ID3D11ShaderResourceView,
    mutex: IDXGIKeyedMutex,
}
struct OpenedPool {
    pool_id: u64,
    size: (u32, u32),
    slots: [SharedSlot; 3],
}

pub struct D3d11Renderer {
    pub window: Arc<Window>,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    width: u32,
    height: u32,
    pool: Option<OpenedPool>,
    pub adapter_name: String,
}

impl D3d11Renderer {
    pub fn new(window: Arc<Window>, adapter_luid: i64) -> Result<Self, String> {
        let handle = window.window_handle().map_err(|e| e.to_string())?;
        let RawWindowHandle::Win32(raw_hwnd) = handle.as_raw() else {
            return Err("No se obtuvo HWND Win32".into());
        };
        let hwnd = HWND(raw_hwnd.hwnd.get() as *mut std::ffi::c_void);
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        unsafe {
            let factory: IDXGIFactory2 =
                CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
            let adapter = find_adapter(&factory, adapter_luid)?;
            let adesc = adapter.GetDesc1().map_err(|e| e.to_string())?;
            let end = adesc
                .Description
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(adesc.Description.len());
            let adapter_name = format!(
                "{} (D3D11)",
                String::from_utf16_lossy(&adesc.Description[..end])
            );

            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| format!("D3D11CreateDevice renderer: {e}"))?;
            let device = device.ok_or("ID3D11Device renderer nulo")?;
            let context = context.ok_or("ID3D11DeviceContext renderer nulo")?;

            if let Ok(dxgi_dev1) = device.cast::<IDXGIDevice1>() {
                let _ = dxgi_dev1.SetMaximumFrameLatency(1);
            }

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
            };
            let swap_chain = factory
                .CreateSwapChainForHwnd(&device, hwnd, &sc_desc, None, None)
                .map_err(|e| format!("CreateSwapChainForHwnd: {e}"))?;
            let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            let rtv = Some(create_backbuffer_rtv(&device, &swap_chain)?);

            let vs_blob = compile_shader("vs_main", "vs_5_0")?;
            let ps_blob = compile_shader("ps_nv12", "ps_5_0")?;
            let mut vs = None;
            device
                .CreateVertexShader(blob_bytes(&vs_blob), None, Some(&mut vs))
                .map_err(|e| format!("CreateVertexShader: {e}"))?;
            let mut ps = None;
            device
                .CreatePixelShader(blob_bytes(&ps_blob), None, Some(&mut ps))
                .map_err(|e| format!("CreatePixelShader: {e}"))?;
            let sampler_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                ..Default::default()
            };
            let mut sampler = None;
            device
                .CreateSamplerState(&sampler_desc, Some(&mut sampler))
                .map_err(|e| format!("CreateSamplerState: {e}"))?;

            Ok(Self {
                window,
                device,
                context,
                swap_chain,
                rtv,
                vs: vs.ok_or("Vertex shader nulo")?,
                ps: ps.ok_or("Pixel shader nulo")?,
                sampler: sampler.ok_or("Sampler nulo")?,
                width,
                height,
                pool: None,
                adapter_name,
            })
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.width = width;
        self.height = height;
        self.rtv = None;
        unsafe {
            if self
                .swap_chain
                .ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
                .is_ok()
            {
                if let Ok(rtv) = create_backbuffer_rtv(&self.device, &self.swap_chain) {
                    self.rtv = Some(rtv);
                }
            }
        }
    }

    pub fn ensure_pool(
        &mut self,
        pool_id: u64,
        handles: [usize; 3],
        size: (u32, u32),
    ) -> Result<bool, String> {
        if self.pool.as_ref().is_some_and(|p| p.pool_id == pool_id) {
            return Ok(false);
        }
        self.pool = None;
        let mut slots = Vec::with_capacity(3);
        let y_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R8_UNORM,
            ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let uv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R8G8_UNORM,
            ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        unsafe {
            for handle in handles {
                let mut texture: Option<ID3D11Texture2D> = None;
                self.device
                    .OpenSharedResource(HANDLE(handle as *mut std::ffi::c_void), &mut texture)
                    .map_err(|e| format!("OpenSharedResource NV12: {e}"))?;
                let texture = texture.ok_or("Textura compartida abierta nula")?;
                let mut y_srv = None;
                let mut uv_srv = None;
                self.device
                    .CreateShaderResourceView(&texture, Some(&y_desc), Some(&mut y_srv))
                    .map_err(|e| format!("CreateShaderResourceView Y: {e}"))?;
                self.device
                    .CreateShaderResourceView(&texture, Some(&uv_desc), Some(&mut uv_srv))
                    .map_err(|e| format!("CreateShaderResourceView UV: {e}"))?;
                let mutex: IDXGIKeyedMutex = texture.cast().map_err(|e| e.to_string())?;
                slots.push(SharedSlot {
                    _texture: texture,
                    y_srv: y_srv.ok_or("SRV Y nulo")?,
                    uv_srv: uv_srv.ok_or("SRV UV nulo")?,
                    mutex,
                });
            }
        }
        self.pool = Some(OpenedPool {
            pool_id,
            size,
            slots: [slots.remove(0), slots.remove(0), slots.remove(0)],
        });
        Ok(true)
    }

    pub fn clear(&mut self) {
        self.pool = None;
        self.window.request_redraw();
    }

    /// Renders a shared NV12 slot directly from VRAM (zero CPU copy) and always releases mutex key 0.
    pub fn draw_slot(
        &mut self,
        slot_info: Option<(usize, u64)>,
        new_frame_captured_at: Option<Instant>,
    ) -> Result<Option<f64>, String> {
        let Some(rtv) = self.rtv.as_ref() else {
            return Ok(None);
        };
        let clear = [0.025f32, 0.06, 0.035, 1.0];
        unsafe {
            self.context
                .OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context.ClearRenderTargetView(rtv, &clear);
            if let (Some(pool), Some((slot_index, expected_key))) = (&self.pool, slot_info) {
                let slot = &pool.slots[slot_index];
                let hr = (Interface::vtable(&slot.mutex).AcquireSync)(
                    Interface::as_raw(&slot.mutex),
                    expected_key,
                    1000,
                );
                if hr.0 != 0 {
                    return Err(format!(
                        "KeyedMutex AcquireSync renderer falló o expiró en slot {slot_index}: 0x{:08x}",
                        hr.0 as u32
                    ));
                }
                self.draw_nv12_quad(slot, pool.size, (self.width, self.height));
                self.context.Flush();
                let _ = slot.mutex.ReleaseSync(0);
            }
            let age = new_frame_captured_at.map(|at| at.elapsed().as_secs_f64() * 1000.0);
            let hr = self.swap_chain.Present(1, DXGI_PRESENT(0));
            if hr.is_err() {
                return Err(format!("Present D3D11 falló: {hr:?}"));
            }
            Ok(age)
        }
    }

    fn draw_nv12_quad(&self, slot: &SharedSlot, image_size: (u32, u32), target_size: (u32, u32)) {
        let (x, y, w, h) = viewport(target_size, image_size);
        let vp = D3D11_VIEWPORT {
            TopLeftX: x,
            TopLeftY: y,
            Width: w,
            Height: h,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            self.context.RSSetViewports(Some(&[vp]));
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.IASetInputLayout(None);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context.PSSetShaderResources(
                0,
                Some(&[Some(slot.y_srv.clone()), Some(slot.uv_srv.clone())]),
            );
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context.Draw(3, 0);
            // Unbind SRVs immediately so no hazard persists across frames/resizes.
            self.context.PSSetShaderResources(0, Some(&[None, None]));
        }
    }

    /// Offscreen 64x64 verification reachable ONLY with --test-pattern --verify-render.
    pub fn verify_pattern(&self, slot_index: usize, expected_key: u64) -> Result<(), String> {
        let pool = self.pool.as_ref().ok_or("No hay pool NV12 abierto")?;
        let slot = &pool.slots[slot_index];
        unsafe {
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: 64,
                Height: 64,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let st_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..rt_desc
            };
            let mut rt = None;
            let mut st = None;
            self.device
                .CreateTexture2D(&rt_desc, None, Some(&mut rt))
                .map_err(|e| e.to_string())?;
            self.device
                .CreateTexture2D(&st_desc, None, Some(&mut st))
                .map_err(|e| e.to_string())?;
            let rt = rt.ok_or("RT verificación nula")?;
            let st = st.ok_or("Staging verificación nulo")?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&rt, None, Some(&mut rtv))
                .map_err(|e| e.to_string())?;
            let rtv = rtv.ok_or("RTV verificación nulo")?;

            let hr = (Interface::vtable(&slot.mutex).AcquireSync)(
                Interface::as_raw(&slot.mutex),
                expected_key,
                1000,
            );
            if hr.0 != 0 {
                return Err(format!(
                    "KeyedMutex AcquireSync verificación falló o expiró: 0x{:08x}",
                    hr.0 as u32
                ));
            }
            self.context
                .OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context
                .ClearRenderTargetView(&rtv, &[0.0, 0.0, 0.0, 1.0]);
            self.draw_nv12_quad(slot, pool.size, (64, 64));
            self.context.CopyResource(&st, &rt);
            self.context.Flush();
            let _ = slot.mutex.ReleaseSync(0);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| e.to_string())?;
            let pitch = mapped.RowPitch as usize;
            let data = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * 64);
            let (vx, vy, vw, vh) = viewport((64, 64), pool.size);
            let mut failure = None;
            for (u, v, expected_bgra) in [
                (0.25, 0.25, [30u8, 30, 240, 255]), // Red
                (0.75, 0.25, [30, 220, 30, 255]),   // Green
                (0.25, 0.75, [240, 30, 30, 255]),   // Blue
                (0.75, 0.75, [80, 240, 210, 255]),  // Yellow
            ] {
                let x = (vx + vw * u) as usize;
                let y = (vy + vh * v) as usize;
                let actual = &data[y * pitch + x * 4..y * pitch + x * 4 + 4];
                if actual
                    .iter()
                    .zip(expected_bgra)
                    .any(|(a, e)| a.abs_diff(e) > 12)
                {
                    failure = Some(format!(
                        "Verificación GPU D3D11 fallida en ({x},{y}): {actual:?}, se esperaba BGRA {expected_bgra:?}"
                    ));
                    break;
                }
            }
            self.context.Unmap(&st, 0);
            if let Some(err) = failure {
                return Err(err);
            }
        }
        Ok(())
    }

    /// Offscreen check of the top-left synthetic latency probe marker.
    /// Reachable ONLY with --test-pattern --measure-latency; never reads real monitor pixels.
    pub fn verify_probe_marker(
        &self,
        slot_index: usize,
        expected_key: u64,
        probe_id: u16,
    ) -> Result<bool, String> {
        let pool = self.pool.as_ref().ok_or("No hay pool NV12 abierto")?;
        let slot = &pool.slots[slot_index];
        unsafe {
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: 64,
                Height: 64,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let st_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..rt_desc
            };
            let mut rt = None;
            let mut st = None;
            self.device
                .CreateTexture2D(&rt_desc, None, Some(&mut rt))
                .map_err(|e| e.to_string())?;
            self.device
                .CreateTexture2D(&st_desc, None, Some(&mut st))
                .map_err(|e| e.to_string())?;
            let rt = rt.ok_or("RT sonda nulo")?;
            let st = st.ok_or("Staging sonda nulo")?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&rt, None, Some(&mut rtv))
                .map_err(|e| e.to_string())?;
            let rtv = rtv.ok_or("RTV sonda nulo")?;
            let hr = (Interface::vtable(&slot.mutex).AcquireSync)(
                Interface::as_raw(&slot.mutex),
                expected_key,
                1000,
            );
            if hr.0 != 0 {
                return Err(format!(
                    "KeyedMutex AcquireSync sonda falló o expiró: 0x{:08x}",
                    hr.0 as u32
                ));
            }
            self.context
                .OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context
                .ClearRenderTargetView(&rtv, &[0.0, 0.0, 0.0, 1.0]);
            self.draw_nv12_quad(slot, pool.size, (64, 64));
            self.context.CopyResource(&st, &rt);
            self.context.Flush();
            let _ = slot.mutex.ReleaseSync(0);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| e.to_string())?;
            let pitch = mapped.RowPitch as usize;
            let data = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * 64);
            let (vx, vy, vw, vh) = viewport((64, 64), pool.size);
            let x = (vx + vw * 0.04) as usize;
            let y = (vy + vh * 0.07) as usize;
            let pixel = &data[y * pitch + x * 4..y * pitch + x * 4 + 4];
            let matched = crate::metrics::matches_probe_color(pixel, probe_id, true);
            self.context.Unmap(&st, 0);
            Ok(matched)
        }
    }
}

fn find_adapter(factory: &IDXGIFactory2, target_luid: i64) -> Result<IDXGIAdapter1, String> {
    unsafe {
        let mut index = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(index) {
            if let Ok(desc) = adapter.GetDesc1() {
                let luid = ((desc.AdapterLuid.HighPart as i64) << 32)
                    | (desc.AdapterLuid.LowPart as u32 as i64);
                if luid == target_luid {
                    return Ok(adapter);
                }
            }
            index += 1;
        }
    }
    Err("No se encontró el mismo adaptador GPU que usa el pipeline de video D3D11".into())
}

fn create_backbuffer_rtv(
    device: &ID3D11Device,
    swap_chain: &IDXGISwapChain1,
) -> Result<ID3D11RenderTargetView, String> {
    unsafe {
        let backbuffer: ID3D11Texture2D = swap_chain
            .GetBuffer(0)
            .map_err(|e| format!("GetBuffer(0): {e}"))?;
        let mut rtv = None;
        device
            .CreateRenderTargetView(&backbuffer, None, Some(&mut rtv))
            .map_err(|e| format!("CreateRenderTargetView: {e}"))?;
        rtv.ok_or("RTV backbuffer nulo".into())
    }
}

fn compile_shader(entry: &str, target: &str) -> Result<ID3DBlob, String> {
    let entry_c = std::ffi::CString::new(entry).map_err(|e| e.to_string())?;
    let target_c = std::ffi::CString::new(target).map_err(|e| e.to_string())?;
    let mut blob = None;
    let mut errors = None;
    unsafe {
        let res = D3DCompile(
            NV12_HLSL.as_ptr().cast(),
            NV12_HLSL.len(),
            s!("codedesk_nv12.hlsl"),
            None,
            None,
            windows::core::PCSTR(entry_c.as_ptr().cast()),
            windows::core::PCSTR(target_c.as_ptr().cast()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut blob,
            Some(&mut errors),
        );
        if let Err(err) = res {
            let msg = errors
                .map(|b| String::from_utf8_lossy(blob_bytes(&b)).trim().to_string())
                .unwrap_or_else(|| err.to_string());
            return Err(format!("Error compilando shader {entry}: {msg}"));
        }
        blob.ok_or_else(|| format!("Shader {entry} devolvió blob nulo"))
    }
}

fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    }
}
