// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use crate::pipeline::{Pixels, ProcessedFrame};
use codedesk_infra_capture::rgba_len;
use std::{sync::Arc, time::Instant};
use winit::window::Window;

/// Letterbox, with no stretching or cropping. Sizes must be nonzero.
pub fn viewport(window: (u32, u32), image: (u32, u32)) -> (f32, f32, f32, f32) {
    let scale = (window.0 as f32 / image.0 as f32).min(window.1 as f32 / image.1 as f32);
    let (w, h) = (image.0 as f32 * scale, image.1 as f32 * scale);
    (
        (window.0 as f32 - w) * 0.5,
        (window.1 as f32 - h) * 0.5,
        w,
        h,
    )
}
struct ScreenTexture {
    textures: Vec<wgpu::Texture>,
    i420: bool,
    bind_group: wgpu::BindGroup,
    size: (u32, u32),
}
pub struct Renderer {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    i420_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    screen: Option<ScreenTexture>,
    pending_at: Option<Instant>,
    pub adapter_name: String,
}
impl Renderer {
    pub async fn new(window: Arc<Window>) -> Result<Self, Box<dyn std::error::Error>> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .ok_or("No se encontró una GPU compatible")?;
        let adapter_name = format!(
            "{} ({:?})",
            adapter.get_info().name,
            adapter.get_info().backend
        );
        let limits = wgpu::Limits {
            max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
            ..Default::default()
        };
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    required_limits: limits,
                    ..Default::default()
                },
                None,
            )
            .await?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("La superficie no es compatible")?;
        if let Some(format) = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| f.is_srgb())
        {
            config.format = format;
        }
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);
        let mut entries = Vec::new();
        for binding in [0, 2, 3] {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
        }
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Native video quad"),
            source: wgpu::ShaderSource::Wgsl(include_str!("quad.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Native screen renderer"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: Default::default(),
                targets: &[Some(config.format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let i420_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Native screen renderer"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_i420"),
                compilation_options: Default::default(),
                targets: &[Some(config.format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: None,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Ok(Self {
            window,
            surface,
            device,
            queue,
            config,
            pipeline,
            i420_pipeline,
            layout,
            sampler,
            screen: None,
            pending_at: None,
            adapter_name,
        })
    }
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }
    pub fn upload(&mut self, frame: &ProcessedFrame) -> Result<(), String> {
        let size = frame.size();
        let i420 = matches!(&frame.pixels, Pixels::I420(_));
        match &frame.pixels {
            Pixels::Rgba(p) => {
                if p.rgba.len() != rgba_len(p.width, p.height)? {
                    return Err("Longitud RGBA incorrecta".into());
                }
            }
            Pixels::I420(p) => p.validate()?,
        }
        if size.0.max(size.1) > self.device.limits().max_texture_dimension_2d {
            return Err("Resolución no soportada por GPU".into());
        }
        if self
            .screen
            .as_ref()
            .is_none_or(|s| s.size != size || s.i420 != i420)
        {
            let mut textures = Vec::new();
            for plane in 0..if i420 { 3 } else { 1 } {
                let (w, h) = if plane == 0 {
                    size
                } else {
                    (size.0 / 2, size.1 / 2)
                };
                textures.push(self.device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: if i420 {
                        wgpu::TextureFormat::R8Unorm
                    } else {
                        wgpu::TextureFormat::Rgba8UnormSrgb
                    },
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                }));
            }
            let views: Vec<_> = textures
                .iter()
                .map(|t| t.create_view(&Default::default()))
                .collect();
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(
                            &views[if i420 { 1 } else { 0 }],
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(
                            &views[if i420 { 2 } else { 0 }],
                        ),
                    },
                ],
            });
            self.screen = Some(ScreenTexture {
                textures,
                bind_group,
                size,
                i420,
            });
        }
        let screen = self.screen.as_ref().unwrap();
        let mut offset = 0;
        for (plane, texture) in screen.textures.iter().enumerate() {
            let (w, h) = if plane == 0 {
                size
            } else {
                (size.0 / 2, size.1 / 2)
            };
            let row = w * if i420 { 1 } else { 4 };
            let len = row as usize * h as usize;
            let data = match &frame.pixels {
                Pixels::Rgba(p) => &p.rgba,
                Pixels::I420(p) => &p.data,
            };
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &data[offset..offset + len],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            offset += len;
        }
        self.pending_at = Some(frame.captured_at);
        Ok(())
    }
    /// Render the synthetic pattern offscreen with the actual shader and verify RGBA + Y orientation.
    /// This method is only reachable with --test-pattern --verify-render, never with monitor pixels.
    pub fn verify_pattern(&self) -> Result<(), String> {
        let screen = self.screen.as_ref().ok_or("No hay patrón cargado")?;
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Synthetic verification only"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 64 * 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = target.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Verify synthetic colors"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let (x, y, w, h) = viewport((64, 64), screen.size);
            pass.set_viewport(x, y, w, h, 0.0, 1.0);
            pass.set_pipeline(if screen.i420 {
                &self.i420_pipeline
            } else {
                &self.pipeline
            });
            pass.set_bind_group(0, &screen.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(64),
                },
            },
            wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range();
        let bgra = match self.config.format {
            wgpu::TextureFormat::Bgra8UnormSrgb => true,
            wgpu::TextureFormat::Rgba8UnormSrgb => false,
            other => {
                return Err(format!(
                    "Formato no soportado por la comprobación: {other:?}"
                ));
            }
        };
        let (vx, vy, vw, vh) = viewport((64, 64), screen.size);
        for (u, v, mut expected) in [
            (0.25, 0.25, [240u8, 30, 30, 255]),
            (0.75, 0.25, [30, 220, 30, 255]),
            (0.25, 0.75, [30, 30, 240, 255]),
            (0.75, 0.75, [210, 240, 80, 255]),
        ] {
            let x = (vx + vw * u) as usize;
            let y = (vy + vh * v) as usize;
            if bgra {
                expected.swap(0, 2);
            }
            let actual = &data[y * 256 + x * 4..y * 256 + x * 4 + 4];
            if actual
                .iter()
                .zip(expected)
                .any(|(a, e)| a.abs_diff(e) > if screen.i420 { 12 } else { 3 })
            {
                return Err(format!(
                    "Verificación GPU fallida en ({x},{y}): {actual:?}, se esperaba {expected:?}"
                ));
            }
        }
        drop(data);
        buffer.unmap();
        Ok(())
    }
    /// Offscreen check of the top-left synthetic latency probe marker.
    /// Reachable ONLY with --test-pattern --measure-latency; never reads real monitor pixels.
    pub fn verify_probe_marker(&self, probe_id: u16) -> Result<bool, String> {
        let screen = self.screen.as_ref().ok_or("No hay patrón cargado")?;
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Synthetic probe check only"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 64 * 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = target.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Verify synthetic probe marker"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let (x, y, w, h) = viewport((64, 64), screen.size);
            pass.set_viewport(x, y, w, h, 0.0, 1.0);
            pass.set_pipeline(if screen.i420 {
                &self.i420_pipeline
            } else {
                &self.pipeline
            });
            pass.set_bind_group(0, &screen.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(64),
                },
            },
            wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range();
        let bgra = match self.config.format {
            wgpu::TextureFormat::Bgra8UnormSrgb => true,
            wgpu::TextureFormat::Rgba8UnormSrgb => false,
            other => {
                return Err(format!(
                    "Formato no soportado por la comprobación: {other:?}"
                ));
            }
        };
        let (vx, vy, vw, vh) = viewport((64, 64), screen.size);
        let x = (vx + vw * 0.04) as usize;
        let y = (vy + vh * 0.07) as usize;
        let actual = &data[y * 256 + x * 4..y * 256 + x * 4 + 4];
        let matched = crate::metrics::matches_probe_color(actual, probe_id, bgra);
        drop(data);
        buffer.unmap();
        Ok(matched)
    }
    pub fn clear(&mut self) {
        self.screen = None;
        self.pending_at = None;
        self.window.request_redraw();
    }
    /// Callback-to-GPU-submit age only for a newly uploaded frame.
    pub fn draw(&mut self) -> Result<Option<f64>, String> {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(None);
            }
            Err(wgpu::SurfaceError::Timeout) => {
                self.window.request_redraw();
                return Ok(None);
            }
            Err(error) => return Err(format!("Error de superficie GPU: {error}")),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("CodeDesk captured screen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.025,
                            g: 0.06,
                            b: 0.035,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            if let Some(screen) = &self.screen {
                let (x, y, w, h) = viewport((self.config.width, self.config.height), screen.size);
                pass.set_viewport(x, y, w, h, 0.0, 1.0);
                pass.set_pipeline(if screen.i420 {
                    &self.i420_pipeline
                } else {
                    &self.pipeline
                });
                pass.set_bind_group(0, &screen.bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        let age = self
            .pending_at
            .take()
            .map(|at| at.elapsed().as_secs_f64() * 1000.0);
        frame.present();
        Ok(age)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letterboxes_wide_images() {
        assert_eq!(viewport((100, 100), (200, 100)), (0.0, 25.0, 100.0, 50.0));
    }
    #[test]
    fn pillarboxes_portrait_images() {
        assert_eq!(viewport((200, 100), (100, 200)), (75.0, 0.0, 50.0, 100.0));
    }
    #[test]
    fn preserves_exact_aspect_ratio() {
        assert_eq!(
            viewport((1920, 1080), (1280, 720)),
            (0.0, 0.0, 1920.0, 1080.0)
        );
    }
}
