// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Zero-copy D3D11 + Media Foundation H.264 pipeline (hardware encode + DXVA decode).
//! All COM/D3D11/MFT objects stay strictly on the creating worker thread (!Send).
//! Only compressed H.264 bitstream packets and raw shared texture handles cross stages.
use super::{CodecConfig, MAX_PACKET_BYTES};
use codedesk_domain::{VideoPacket, yuv420_len};
use std::{
    marker::PhantomData,
    mem::ManuallyDrop,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HMODULE, RECT},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        Media::MediaFoundation::*,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            Variant::VARIANT,
        },
    },
    core::{GUID, Interface},
};

struct Runtime(PhantomData<Rc<()>>);
impl Runtime {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: balanced init/shutdown on the creating worker; !Send pins COM here.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error);
            }
        }
        Ok(Self(PhantomData))
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn enum_mfts(
    category: GUID,
    flags: MFT_ENUM_FLAG,
    input: Option<MFT_REGISTER_TYPE_INFO>,
    output: Option<MFT_REGISTER_TYPE_INFO>,
) -> windows::core::Result<Vec<IMFActivate>> {
    let mut pointer = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: MF owns returned activation refs and CoTaskMem array; take each once.
    unsafe {
        MFTEnumEx(
            category,
            flags,
            input.as_ref().map(|v| v as *const _),
            output.as_ref().map(|v| v as *const _),
            &mut pointer,
            &mut count,
        )?;
        let list = if count == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts_mut(pointer, count as usize)
                .iter_mut()
                .filter_map(Option::take)
                .collect()
        };
        CoTaskMemFree(Some(pointer.cast()));
        Ok(list)
    }
}

fn friendly_name(activation: &IMFActivate) -> String {
    let mut buffer = [0u16; 512];
    unsafe {
        if activation
            .GetString(&MFT_FRIENDLY_NAME_Attribute, &mut buffer, None)
            .is_ok()
        {
            let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
            return String::from_utf16_lossy(&buffer[..end]);
        }
    }
    "Media Foundation MFT".into()
}

pub fn hardware_decoders() -> Result<Vec<String>, String> {
    let _runtime = Runtime::new().map_err(|e| e.to_string())?;
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut names = Vec::new();
    for flags in [
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
    ] {
        for act in enum_mfts(MFT_CATEGORY_VIDEO_DECODER, flags, Some(input), None)
            .map_err(|e| e.to_string())?
        {
            let entry = friendly_name(&act);
            if !names.contains(&entry) {
                names.push(entry);
            }
        }
    }
    Ok(names)
}

/// D3D11 device + VideoProcessor + IMFDXGIDeviceManager + HW encoder + DXVA decoder.
/// Intentionally !Send so COM and MF objects stay pinned to the video worker thread.
pub struct D3d11VideoSession {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    dxgi_manager: IMFDXGIDeviceManager,
    pub adapter_luid: i64,
    pub adapter_name: String,
    converter: Option<ColorConverter>,
    encoder: Option<HwEncoderTransform>,
    decoder: Option<HwDecoderTransform>,
    config: CodecConfig,
    force_keyframe: bool,
    pub encoder_name: String,
    pub decoder_name: String,
    pub conversion_ms: f64,
    pub encode_ms: f64,
    pub decode_ms: f64,
    // Declared last so COM runtime shuts down after all D3D11/MF objects are dropped.
    _runtime: Runtime,
}

impl D3d11VideoSession {
    pub fn new(config: CodecConfig) -> Result<Self, String> {
        config.validate()?;
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        let mut device = None;
        let mut context = None;
        let mut feature_level = D3D_FEATURE_LEVEL::default();
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let (device, context) = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut feature_level),
                Some(&mut context),
            )
            .map_err(|e| format!("No se pudo crear dispositivo D3D11 de video: {e}"))?;
            (
                device.ok_or("D3D11CreateDevice no devolvió ID3D11Device")?,
                context.ok_or("D3D11CreateDevice no devolvió ID3D11DeviceContext")?,
            )
        };
        let (video_device, video_context, dxgi_manager, adapter_luid, adapter_name) = unsafe {
            let multithread: ID3D11Multithread = context
                .cast()
                .map_err(|e| format!("ID3D11Multithread no disponible: {e}"))?;
            let _ = multithread.SetMultithreadProtected(true);
            let dxgi_device: IDXGIDevice = device.cast().map_err(|e| e.to_string())?;
            let adapter = dxgi_device.GetAdapter().map_err(|e| e.to_string())?;
            let desc = adapter.GetDesc().map_err(|e| e.to_string())?;
            let end = desc
                .Description
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(desc.Description.len());
            let adapter_name = String::from_utf16_lossy(&desc.Description[..end]);
            let adapter_luid = ((desc.AdapterLuid.HighPart as i64) << 32)
                | (desc.AdapterLuid.LowPart as u32 as i64);
            let video_device: ID3D11VideoDevice = device
                .cast()
                .map_err(|e| format!("ID3D11VideoDevice no disponible: {e}"))?;
            let video_context: ID3D11VideoContext = context
                .cast()
                .map_err(|e| format!("ID3D11VideoContext no disponible: {e}"))?;
            let mut token = 0u32;
            let mut manager = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)
                .map_err(|e| format!("No se pudo crear IMFDXGIDeviceManager: {e}"))?;
            let manager = manager.ok_or("IMFDXGIDeviceManager nulo")?;
            manager
                .ResetDevice(&device, token)
                .map_err(|e| format!("No se pudo asociar el dispositivo D3D11 a MF: {e}"))?;
            (
                video_device,
                video_context,
                manager,
                adapter_luid,
                adapter_name,
            )
        };
        Ok(Self {
            device,
            context,
            video_device,
            video_context,
            dxgi_manager,
            adapter_luid,
            adapter_name,
            converter: None,
            encoder: None,
            decoder: None,
            config,
            force_keyframe: false,
            encoder_name: "Media Foundation hardware D3D11 (pendiente)".into(),
            decoder_name: "Media Foundation DXVA D3D11 (pendiente)".into(),
            conversion_ms: 0.0,
            encode_ms: 0.0,
            decode_ms: 0.0,
            _runtime: runtime,
        })
    }

    pub fn request_keyframe(&mut self) {
        self.force_keyframe = true;
    }

    pub fn set_bitrate(&mut self, bitrate_kbps: u32) -> Result<(), String> {
        let next = CodecConfig {
            bitrate_kbps,
            ..self.config
        };
        next.validate()?;
        self.config = next;
        if let Some(enc) = self.encoder.as_ref() {
            enc.set_bitrate(bitrate_kbps)?;
        }
        Ok(())
    }

    /// Converts a BGRA8 or RGBA8 GPU texture to a pooled NV12 GPU texture using ID3D11VideoProcessorBlt.
    pub fn convert_to_nv12(
        &mut self,
        source: &ID3D11Texture2D,
        width: u32,
        height: u32,
    ) -> Result<ID3D11Texture2D, String> {
        yuv420_len(width, height)?;
        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&mut src_desc) };
        if width > src_desc.Width || height > src_desc.Height {
            return Err("La textura origen es más pequeña que las dimensiones solicitadas".into());
        }
        let needs_new = self
            .converter
            .as_ref()
            .is_none_or(|c| c.size != (width, height) || c.input_format != src_desc.Format);
        if needs_new {
            self.converter = Some(ColorConverter::new(
                &self.device,
                &self.video_device,
                &self.video_context,
                src_desc.Format,
                (width, height),
                self.config.fps,
            )?);
        }
        let before = Instant::now();
        let out = self.converter.as_mut().unwrap().convert(
            &self.video_device,
            &self.video_context,
            &self.context,
            source,
        )?;
        self.conversion_ms = before.elapsed().as_secs_f64() * 1000.0;
        Ok(out)
    }

    /// Encodes a GPU NV12 ID3D11Texture2D directly via DXGI surface buffer (zero CPU pixel copy).
    /// Returns only the small compressed H.264 bitstream VideoPacket.
    pub fn encode_nv12(
        &mut self,
        nv12: &ID3D11Texture2D,
        width: u32,
        height: u32,
        timestamp_ms: u64,
    ) -> Result<VideoPacket, String> {
        yuv420_len(width, height)?;
        if timestamp_ms > i64::MAX as u64 / 10000 {
            return Err("Timestamp fuera de rango".into());
        }
        let size = (width, height);
        if self.encoder.as_ref().is_none_or(|e| e.size != size) {
            self.encoder = None;
            let mut errors = Vec::new();
            let output_info = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: MFVideoFormat_H264,
            };
            let candidates = enum_mfts(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                None,
                Some(output_info),
            )
            .map_err(|e| e.to_string())?;
            if candidates.is_empty() {
                return Err(
                    "No hay encoder H.264 de hardware registrado en Media Foundation".into(),
                );
            }
            for activation in candidates {
                let name = friendly_name(&activation);
                match HwEncoderTransform::new(activation, &self.dxgi_manager, size, self.config) {
                    Ok(enc) => {
                        self.encoder_name = format!("Media Foundation hardware D3D11: {name}");
                        self.encoder = Some(enc);
                        break;
                    }
                    Err(error) => errors.push(format!("{name}: {error}")),
                }
            }
            if self.encoder.is_none() {
                return Err(format!(
                    "No se pudo configurar encoder H.264 D3D11 de hardware: {}",
                    errors.join("; ")
                ));
            }
        }
        let force_idr = std::mem::take(&mut self.force_keyframe);
        let before = Instant::now();
        let enc = self.encoder.as_mut().unwrap();
        if force_idr {
            enc.force_keyframe();
        }
        let packet = enc
            .encode(nv12, timestamp_ms, self.config.fps)
            .map_err(|e| format!("{}: {e}", self.encoder_name))?;
        self.encode_ms = before.elapsed().as_secs_f64() * 1000.0;
        Ok(packet)
    }

    /// Decodes a compressed H.264 VideoPacket directly to a DXVA D3D11 NV12 GPU surface.
    /// Fails explicitly if the decoder does not return a GPU IMFDXGIBuffer (no CPU fallback).
    pub fn decode_to_nv12(
        &mut self,
        packet: &VideoPacket,
    ) -> Result<Option<DecodedGpuFrame>, String> {
        yuv420_len(packet.width, packet.height)?;
        if packet.bytes.is_empty() || packet.bytes.len() > MAX_PACKET_BYTES {
            return Err("Longitud de paquete H.264 inválida".into());
        }
        let size = (packet.width, packet.height);
        if self.decoder.as_ref().is_none_or(|d| d.size != size) {
            self.decoder = None;
            let mut errors = Vec::new();
            let input_info = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: MFVideoFormat_H264,
            };
            let mut candidates = Vec::new();
            for flags in [
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            ] {
                candidates.extend(
                    enum_mfts(MFT_CATEGORY_VIDEO_DECODER, flags, Some(input_info), None)
                        .map_err(|e| e.to_string())?,
                );
            }
            if candidates.is_empty() {
                return Err(
                    "No hay decoder H.264 compatible con DXVA/D3D11 en Media Foundation".into(),
                );
            }
            for activation in candidates {
                let name = friendly_name(&activation);
                match HwDecoderTransform::new(activation, &self.dxgi_manager, size, self.config) {
                    Ok(dec) => {
                        self.decoder_name = format!("Media Foundation DXVA D3D11: {name}");
                        self.decoder = Some(dec);
                        break;
                    }
                    Err(error) => errors.push(format!("{name}: {error}")),
                }
            }
            if self.decoder.is_none() {
                return Err(format!(
                    "No se pudo configurar decoder H.264 D3D11/DXVA: {}",
                    errors.join("; ")
                ));
            }
        }
        let before = Instant::now();
        let frame = self
            .decoder
            .as_mut()
            .unwrap()
            .decode(packet)
            .map_err(|e| format!("{}: {e}", self.decoder_name))?;
        self.decode_ms = before.elapsed().as_secs_f64() * 1000.0;
        Ok(frame)
    }
}

/// Holds the MF sample alive while the caller copies out via GPU CopySubresourceRegion.
pub struct DecodedGpuFrame {
    _sample: IMFSample,
    pub texture: ID3D11Texture2D,
    pub subresource: u32,
    pub width: u32,
    pub height: u32,
}

struct ColorConverter {
    input_format: DXGI_FORMAT,
    size: (u32, u32),
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    outputs: [ID3D11Texture2D; 2],
    output_views: [ID3D11VideoProcessorOutputView; 2],
    next: usize,
}
impl ColorConverter {
    fn new(
        device: &ID3D11Device,
        video_device: &ID3D11VideoDevice,
        video_context: &ID3D11VideoContext,
        input_format: DXGI_FORMAT,
        size: (u32, u32),
        fps: u32,
    ) -> Result<Self, String> {
        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: fps,
                Denominator: 1,
            },
            InputWidth: size.0,
            InputHeight: size.1,
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: fps,
                Denominator: 1,
            },
            OutputWidth: size.0,
            OutputHeight: size.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        unsafe {
            let enumerator = video_device
                .CreateVideoProcessorEnumerator(&content_desc)
                .map_err(|e| format!("CreateVideoProcessorEnumerator: {e}"))?;
            let in_support = enumerator
                .CheckVideoProcessorFormat(input_format)
                .map_err(|e| e.to_string())?;
            if in_support & (D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32) == 0 {
                return Err(format!(
                    "VideoProcessor no admite formato de entrada {input_format:?}"
                ));
            }
            let out_support = enumerator
                .CheckVideoProcessorFormat(DXGI_FORMAT_NV12)
                .map_err(|e| e.to_string())?;
            if out_support & (D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32) == 0 {
                return Err("VideoProcessor no admite salida NV12".into());
            }
            let processor = video_device
                .CreateVideoProcessor(&enumerator, 0)
                .map_err(|e| format!("CreateVideoProcessor: {e}"))?;
            let rect = RECT {
                left: 0,
                top: 0,
                right: size.0 as i32,
                bottom: size.1 as i32,
            };
            video_context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            video_context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            video_context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&rect));
            video_context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&rect));
            video_context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&rect));
            // RGB full range (0..255) -> YCbCr BT.601 studio range (16..235).
            // Bit layout: Usage=0, RGB_Range=0, YCbCr_Matrix=0 (BT.601), xvYCC=0, Nominal_Range=1 (bits 4..5).
            video_context.VideoProcessorSetStreamColorSpace(
                &processor,
                0,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 },
            );
            video_context.VideoProcessorSetOutputColorSpace(
                &processor,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0x10 },
            );
            let tex_desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let pov_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            let mut outputs = Vec::with_capacity(2);
            let mut views = Vec::with_capacity(2);
            for _ in 0..2 {
                let mut tex = None;
                device
                    .CreateTexture2D(&tex_desc, None, Some(&mut tex))
                    .map_err(|e| format!("No se pudo crear textura NV12 GPU: {e}"))?;
                let tex = tex.ok_or("CreateTexture2D NV12 nula")?;
                let mut view = None;
                video_device
                    .CreateVideoProcessorOutputView(&tex, &enumerator, &pov_desc, Some(&mut view))
                    .map_err(|e| format!("CreateVideoProcessorOutputView: {e}"))?;
                outputs.push(tex);
                views.push(view.ok_or("OutputView nula")?);
            }
            Ok(Self {
                input_format,
                size,
                enumerator,
                processor,
                outputs: [outputs.remove(0), outputs.remove(0)],
                output_views: [views.remove(0), views.remove(0)],
                next: 0,
            })
        }
    }
    fn convert(
        &mut self,
        video_device: &ID3D11VideoDevice,
        video_context: &ID3D11VideoContext,
        context: &ID3D11DeviceContext,
        source: &ID3D11Texture2D,
    ) -> Result<ID3D11Texture2D, String> {
        let piv_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: 0,
                },
            },
        };
        let slot = self.next;
        self.next = (self.next + 1) % 2;
        unsafe {
            let mut input_view = None;
            video_device
                .CreateVideoProcessorInputView(
                    source,
                    &self.enumerator,
                    &piv_desc,
                    Some(&mut input_view),
                )
                .map_err(|e| format!("CreateVideoProcessorInputView: {e}"))?;
            let input_view = input_view.ok_or("InputView nula")?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(input_view)),
                ..Default::default()
            };
            let result = video_context.VideoProcessorBlt(
                &self.processor,
                &self.output_views[slot],
                0,
                std::slice::from_ref(&stream),
            );
            let _ = ManuallyDrop::take(&mut stream.pInputSurface);
            result.map_err(|e| format!("VideoProcessorBlt: {e}"))?;
            context.Flush();
            Ok(self.outputs[slot].clone())
        }
    }
}

struct HwEncoderTransform {
    transform: IMFTransform,
    events: IMFMediaEventGenerator,
    activation: IMFActivate,
    size: (u32, u32),
    input_credit: u32,
}
impl Drop for HwEncoderTransform {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
            let _ = self.activation.ShutdownObject();
        }
    }
}
impl HwEncoderTransform {
    fn new(
        activation: IMFActivate,
        dxgi_manager: &IMFDXGIDeviceManager,
        size: (u32, u32),
        config: CodecConfig,
    ) -> Result<Self, String> {
        unsafe {
            let transform: IMFTransform = activation.ActivateObject().map_err(|e| e.to_string())?;
            let events: IMFMediaEventGenerator = transform.cast().map_err(|e| e.to_string())?;
            let state = Self {
                transform,
                events,
                activation,
                size,
                input_credit: 0,
            };
            let attrs = state.transform.GetAttributes().map_err(|e| e.to_string())?;
            attrs
                .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)
                .map_err(|e| e.to_string())?;
            if attrs.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                return Err("El encoder no declara MF_SA_D3D11_AWARE".into());
            }
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, dxgi_manager.as_raw() as usize)
                .map_err(|e| format!("SET_D3D_MANAGER: {e}"))?;
            let api: ICodecAPI = state.transform.cast().map_err(|e| e.to_string())?;
            api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true))
                .map_err(|e| e.to_string())?;
            api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32))
                .map_err(|e| e.to_string())?;
            let _ = api.SetValue(
                &CODECAPI_AVEncCommonRateControlMode,
                &VARIANT::from(eAVEncCommonRateControlMode_LowDelayVBR.0 as u32),
            );
            let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(config.fps * 2));
            let output = media_type(MFVideoFormat_H264, size, config).map_err(|e| e.to_string())?;
            output
                .SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate_kbps * 1000)
                .map_err(|e| e.to_string())?;
            output
                .SetUINT32(&MF_MT_MPEG2_PROFILE, 66)
                .map_err(|e| e.to_string())?;
            state
                .transform
                .SetOutputType(0, &output, 0)
                .map_err(|e| e.to_string())?;
            let input = media_type(MFVideoFormat_NV12, size, config).map_err(|e| e.to_string())?;
            state
                .transform
                .SetInputType(0, &input, 0)
                .map_err(|e| e.to_string())?;
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(|e| e.to_string())?;
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(|e| e.to_string())?;
            Ok(state)
        }
    }
    fn force_keyframe(&self) {
        unsafe {
            if let Ok(api) = self.transform.cast::<ICodecAPI>() {
                let _ = api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32));
            }
        }
    }
    fn set_bitrate(&self, bitrate_kbps: u32) -> Result<(), String> {
        let bps = bitrate_kbps.saturating_mul(1000);
        unsafe {
            let api: ICodecAPI = self.transform.cast().map_err(|e| e.to_string())?;
            api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bps))
                .map_err(|e| format!("SetValue AVEncCommonMeanBitRate: {e}"))?;
        }
        Ok(())
    }
    fn event(&mut self, deadline: Instant) -> Result<u32, String> {
        loop {
            if Instant::now() >= deadline {
                return Err("Timeout de 2 s esperando eventos del encoder D3D11".into());
            }
            unsafe {
                match self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                    Ok(event) => {
                        event
                            .GetStatus()
                            .map_err(|e| e.to_string())?
                            .ok()
                            .map_err(|e| e.to_string())?;
                        return event.GetType().map_err(|e| e.to_string());
                    }
                    Err(error) if error.code() == MF_E_NO_EVENTS_AVAILABLE => {
                        std::thread::sleep(Duration::from_micros(250));
                    }
                    Err(error) => return Err(error.to_string()),
                }
            }
        }
    }
    fn encode(
        &mut self,
        nv12: &ID3D11Texture2D,
        timestamp_ms: u64,
        fps: u32,
    ) -> Result<VideoPacket, String> {
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.input_credit == 0 {
            if self.event(deadline)? == METransformNeedInput.0 as u32 {
                self.input_credit += 1;
            }
        }
        unsafe {
            let sample = MFCreateSample().map_err(|e| e.to_string())?;
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, nv12, 0, false)
                .map_err(|e| format!("MFCreateDXGISurfaceBuffer: {e}"))?;
            if let Ok(b2d) = buffer.cast::<IMF2DBuffer>() {
                if let Ok(len) = b2d.GetContiguousLength() {
                    if len > 0 {
                        let _ = buffer.SetCurrentLength(len);
                    }
                }
            }
            sample.AddBuffer(&buffer).map_err(|e| e.to_string())?;
            sample
                .SetSampleTime((timestamp_ms * 10000) as i64)
                .map_err(|e| e.to_string())?;
            sample
                .SetSampleDuration(10_000_000 / fps as i64)
                .map_err(|e| e.to_string())?;
            self.transform
                .ProcessInput(0, &sample, 0)
                .map_err(|e| e.to_string())?;
        }
        self.input_credit -= 1;
        loop {
            match self.event(deadline)? {
                ev if ev == METransformNeedInput.0 as u32 => self.input_credit += 1,
                ev if ev == METransformHaveOutput.0 as u32 => {
                    return self.output(timestamp_ms, 0);
                }
                _ => {}
            }
        }
    }
    fn output(&mut self, timestamp_ms: u64, changes: u32) -> Result<VideoPacket, String> {
        if changes >= 3 {
            return Err("Demasiados cambios de formato de salida en encoder D3D11".into());
        }
        unsafe {
            let info = self
                .transform
                .GetOutputStreamInfo(0)
                .map_err(|e| e.to_string())?;
            let supplied = if info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 == 0 {
                let sample = MFCreateSample().map_err(|e| e.to_string())?;
                let len =
                    (info.cbSize as usize).max(self.size.0 as usize * self.size.1 as usize * 2);
                if len > MAX_PACKET_BYTES {
                    return Err("Buffer de salida H.264 demasiado grande".into());
                }
                sample
                    .AddBuffer(&MFCreateMemoryBuffer(len as u32).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                Some(sample)
            } else {
                None
            };
            let mut out = MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(supplied),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            };
            let mut status = 0;
            let result =
                self.transform
                    .ProcessOutput(0, std::slice::from_mut(&mut out), &mut status);
            let sample = ManuallyDrop::take(&mut out.pSample);
            let events = ManuallyDrop::take(&mut out.pEvents);
            drop(events);
            if result
                .as_ref()
                .is_err_and(|e| e.code() == MF_E_TRANSFORM_STREAM_CHANGE)
            {
                drop(sample);
                let new_out = self
                    .transform
                    .GetOutputAvailableType(0, 0)
                    .map_err(|e| e.to_string())?;
                self.transform
                    .SetOutputType(0, &new_out, 0)
                    .map_err(|e| e.to_string())?;
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    match self.event(deadline)? {
                        ev if ev == METransformNeedInput.0 as u32 => self.input_credit += 1,
                        ev if ev == METransformHaveOutput.0 as u32 => break,
                        _ => {}
                    }
                }
                return self.output(timestamp_ms, changes + 1);
            }
            result.map_err(|e| e.to_string())?;
            let sample = sample.ok_or("El encoder D3D11 no devolvió sample")?;
            let buffer = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| e.to_string())?;
            let bytes = read_bitstream(&buffer)?;
            let keyframe = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            let time = sample
                .GetSampleTime()
                .unwrap_or((timestamp_ms * 10000) as i64);
            if time < 0 || (time / 10000) as u64 != timestamp_ms {
                return Err("El encoder D3D11 devolvió un timestamp inesperado".into());
            }
            Ok(VideoPacket {
                bytes,
                width: self.size.0,
                height: self.size.1,
                keyframe,
                timestamp_ms: (time / 10000) as u64,
            })
        }
    }
}

struct HwDecoderTransform {
    transform: IMFTransform,
    activation: IMFActivate,
    size: (u32, u32),
    fps: u32,
}
impl Drop for HwDecoderTransform {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
            let _ = self.activation.ShutdownObject();
        }
    }
}
impl HwDecoderTransform {
    fn new(
        activation: IMFActivate,
        dxgi_manager: &IMFDXGIDeviceManager,
        size: (u32, u32),
        config: CodecConfig,
    ) -> Result<Self, String> {
        unsafe {
            let transform: IMFTransform = activation.ActivateObject().map_err(|e| e.to_string())?;
            let state = Self {
                transform,
                activation,
                size,
                fps: config.fps,
            };
            let attrs = state.transform.GetAttributes().map_err(|e| e.to_string())?;
            if attrs.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                return Err("El decoder no declara MF_SA_D3D11_AWARE".into());
            }
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, dxgi_manager.as_raw() as usize)
                .map_err(|e| format!("SET_D3D_MANAGER: {e}"))?;
            let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
            let _ = attrs.SetUINT32(&CODECAPI_AVDecVideoAcceleration_H264, 1);
            let input = media_type(MFVideoFormat_H264, size, config).map_err(|e| e.to_string())?;
            state
                .transform
                .SetInputType(0, &input, 0)
                .map_err(|e| e.to_string())?;
            state.select_nv12_output()?;
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(|e| e.to_string())?;
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(|e| e.to_string())?;
            Ok(state)
        }
    }
    fn select_nv12_output(&self) -> Result<(), String> {
        unsafe {
            for index in 0..16 {
                let Ok(candidate) = self.transform.GetOutputAvailableType(0, index) else {
                    break;
                };
                if candidate.GetGUID(&MF_MT_SUBTYPE).ok() == Some(MFVideoFormat_NV12) {
                    self.transform
                        .SetOutputType(0, &candidate, 0)
                        .map_err(|e| e.to_string())?;
                    return Ok(());
                }
            }
        }
        Err("El decoder no ofrece salida NV12 DXVA".into())
    }
    fn decode(&mut self, packet: &VideoPacket) -> Result<Option<DecodedGpuFrame>, String> {
        unsafe {
            let sample = MFCreateSample().map_err(|e| e.to_string())?;
            let buffer =
                MFCreateMemoryBuffer(packet.bytes.len() as u32).map_err(|e| e.to_string())?;
            write_bitstream(&buffer, &packet.bytes)?;
            sample.AddBuffer(&buffer).map_err(|e| e.to_string())?;
            sample
                .SetSampleTime((packet.timestamp_ms * 10000) as i64)
                .map_err(|e| e.to_string())?;
            sample
                .SetSampleDuration(10_000_000 / self.fps as i64)
                .map_err(|e| e.to_string())?;
            if packet.keyframe {
                let _ = sample.SetUINT32(&MFSampleExtension_CleanPoint, 1);
            }
            self.transform
                .ProcessInput(0, &sample, 0)
                .map_err(|e| e.to_string())?;
            self.drain_output(0)
        }
    }
    fn drain_output(&mut self, changes: u32) -> Result<Option<DecodedGpuFrame>, String> {
        if changes >= 3 {
            return Err("Demasiados cambios de formato de salida en decoder DXVA".into());
        }
        unsafe {
            let info = self
                .transform
                .GetOutputStreamInfo(0)
                .map_err(|e| e.to_string())?;
            if info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 == 0 {
                return Err(
                    "El decoder DXVA no provee superficies D3D11 propias (sin fallback CPU)".into(),
                );
            }
            let mut out = MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(None),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            };
            let mut status = 0;
            let result =
                self.transform
                    .ProcessOutput(0, std::slice::from_mut(&mut out), &mut status);
            let sample = ManuallyDrop::take(&mut out.pSample);
            let events = ManuallyDrop::take(&mut out.pEvents);
            drop(events);
            match result {
                Ok(()) => {
                    let sample = sample.ok_or("El decoder DXVA no devolvió sample")?;
                    let buffer = sample.GetBufferByIndex(0).map_err(|e| e.to_string())?;
                    let dxgi_buffer: IMFDXGIBuffer = buffer.cast().map_err(|_| {
                        "El decoder devolvió memoria CPU en lugar de superficie D3D11; no se permite fallback silencioso"
                    })?;
                    let mut raw = std::ptr::null_mut();
                    dxgi_buffer
                        .GetResource(&ID3D11Texture2D::IID, &mut raw)
                        .map_err(|e| e.to_string())?;
                    if raw.is_null() {
                        return Err("IMFDXGIBuffer::GetResource devolvió textura nula".into());
                    }
                    let texture = ID3D11Texture2D::from_raw(raw);
                    let subresource = dxgi_buffer
                        .GetSubresourceIndex()
                        .map_err(|e| e.to_string())?;
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    texture.GetDesc(&mut desc);
                    if desc.Format != DXGI_FORMAT_NV12
                        || desc.Width < self.size.0
                        || desc.Height < self.size.1
                    {
                        return Err(format!(
                            "Superficie DXVA inesperada: {:?} {}x{} para {}x{}",
                            desc.Format, desc.Width, desc.Height, self.size.0, self.size.1
                        ));
                    }
                    Ok(Some(DecodedGpuFrame {
                        _sample: sample,
                        texture,
                        subresource,
                        width: self.size.0,
                        height: self.size.1,
                    }))
                }
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    drop(sample);
                    self.select_nv12_output()?;
                    self.drain_output(changes + 1)
                }
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                    drop(sample);
                    Ok(None)
                }
                Err(error) => {
                    drop(sample);
                    Err(error.to_string())
                }
            }
        }
    }
}

/// Three shared NV12 textures for lock-free triple-buffered zero-copy GPU handoff to the viewer.
pub struct SharedNv12Pool {
    pub textures: [ID3D11Texture2D; 3],
    pub mutexes: [IDXGIKeyedMutex; 3],
    pub handles: [usize; 3],
    pub size: (u32, u32),
}
impl SharedNv12Pool {
    pub fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self, String> {
        yuv420_len(width, height)?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32,
        };
        let mut textures = Vec::with_capacity(3);
        let mut mutexes = Vec::with_capacity(3);
        let mut handles = [0usize; 3];
        unsafe {
            for slot in &mut handles {
                let mut tex = None;
                device
                    .CreateTexture2D(&desc, None, Some(&mut tex))
                    .map_err(|e| format!("No se pudo crear textura NV12 compartida: {e}"))?;
                let tex = tex.ok_or("Textura compartida NV12 nula")?;
                let km: IDXGIKeyedMutex = tex.cast().map_err(|e| e.to_string())?;
                let dxgi_res: IDXGIResource = tex.cast().map_err(|e| e.to_string())?;
                let handle = dxgi_res
                    .GetSharedHandle()
                    .map_err(|e| format!("GetSharedHandle NV12: {e}"))?;
                if handle.is_invalid() {
                    return Err("GetSharedHandle devolvió handle inválido".into());
                }
                *slot = handle.0 as usize;
                textures.push(tex);
                mutexes.push(km);
            }
        }
        Ok(Self {
            textures: [textures.remove(0), textures.remove(0), textures.remove(0)],
            mutexes: [mutexes.remove(0), mutexes.remove(0), mutexes.remove(0)],
            handles,
            size: (width, height),
        })
    }

    /// Copies the decoded DXVA NV12 surface (cropping macroblock padding e.g. 1088 -> 1080)
    /// into the selected shared slot purely in VRAM, guarded by IDXGIKeyedMutex.
    pub fn copy_into_slot(
        &self,
        context: &ID3D11DeviceContext,
        slot: usize,
        expected_key: u64,
        decoded: &DecodedGpuFrame,
    ) -> Result<(), String> {
        let km = &self.mutexes[slot];
        unsafe {
            let hr = (Interface::vtable(km).AcquireSync)(Interface::as_raw(km), expected_key, 1000);
            if hr.0 != 0 {
                return Err(format!(
                    "KeyedMutex AcquireSync worker falló o expiró en slot {slot}: 0x{:08x}",
                    hr.0 as u32
                ));
            }
            let crop = D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: self.size.0.min(decoded.width),
                bottom: self.size.1.min(decoded.height),
                back: 1,
            };
            context.CopySubresourceRegion(
                &self.textures[slot],
                0,
                0,
                0,
                0,
                &decoded.texture,
                decoded.subresource,
                Some(&crop),
            );
            context.Flush();
            km.ReleaseSync(1)
                .map_err(|e| format!("KeyedMutex ReleaseSync worker: {e}"))?;
        }
        Ok(())
    }
}

fn media_type(
    format: GUID,
    size: (u32, u32),
    config: CodecConfig,
) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, &format)?;
        ty.SetUINT64(&MF_MT_FRAME_SIZE, ((size.0 as u64) << 32) | size.1 as u64)?;
        ty.SetUINT64(&MF_MT_FRAME_RATE, ((config.fps as u64) << 32) | 1)?;
        ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        ty.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT601.0 as u32)?;
        ty.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(ty)
    }
}

fn write_bitstream(buffer: &IMFMediaBuffer, bytes: &[u8]) -> Result<(), String> {
    unsafe {
        let mut ptr = std::ptr::null_mut();
        let mut capacity = 0;
        buffer
            .Lock(&mut ptr, Some(&mut capacity), None)
            .map_err(|e| e.to_string())?;
        if ptr.is_null() || (capacity as usize) < bytes.len() {
            let _ = buffer.Unlock();
            return Err("Buffer H.264 de entrada inválido".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        buffer.Unlock().map_err(|e| e.to_string())?;
        buffer
            .SetCurrentLength(bytes.len() as u32)
            .map_err(|e| e.to_string())
    }
}

fn read_bitstream(buffer: &IMFMediaBuffer) -> Result<Vec<u8>, String> {
    unsafe {
        let len = buffer.GetCurrentLength().map_err(|e| e.to_string())? as usize;
        if len == 0 || len > MAX_PACKET_BYTES {
            return Err("Longitud H.264 hardware inválida".into());
        }
        let mut ptr = std::ptr::null_mut();
        let mut capacity = 0;
        buffer
            .Lock(&mut ptr, Some(&mut capacity), None)
            .map_err(|e| e.to_string())?;
        if ptr.is_null() || len > capacity as usize {
            let _ = buffer.Unlock();
            return Err("Buffer de salida H.264 nulo".into());
        }
        let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
        buffer.Unlock().map_err(|e| e.to_string())?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires a Windows interactive session with D3D11 hardware H.264 encode/decode"]
    fn d3d11_zero_copy_roundtrip_resize_and_restart() {
        for _ in 0..2 {
            let mut session = D3d11VideoSession::new(CodecConfig::default()).unwrap();
            for (index, (width, height)) in [(640, 360), (640, 360), (1920, 1080), (1920, 1080)]
                .into_iter()
                .enumerate()
            {
                let bgra = [30u8, 30, 240, 255].repeat(width as usize * height as usize);
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let init = D3D11_SUBRESOURCE_DATA {
                    pSysMem: bgra.as_ptr().cast(),
                    SysMemPitch: width * 4,
                    SysMemSlicePitch: 0,
                };
                let src = unsafe {
                    let mut tex = None;
                    session
                        .device
                        .CreateTexture2D(&desc, Some(&init), Some(&mut tex))
                        .unwrap();
                    tex.unwrap()
                };
                let nv12 = session.convert_to_nv12(&src, width, height).unwrap();
                let packet = session
                    .encode_nv12(&nv12, width, height, index as u64 * 33)
                    .unwrap();
                assert_eq!(packet.timestamp_ms, index as u64 * 33);
                if index == 0 || index == 2 {
                    assert!(packet.keyframe);
                    // Exercise dynamic bitrate update live on the hardware MFT.
                    let next_bitrate = if index == 0 { 4000 } else { 2500 };
                    session.set_bitrate(next_bitrate).unwrap();
                    assert!(session.set_bitrate(0).is_err());
                    session.request_keyframe();
                } else {
                    assert!(packet.keyframe);
                }
                let decoded = session
                    .decode_to_nv12(&packet)
                    .unwrap()
                    .expect("low-latency DXVA decoded frame");
                assert_eq!((decoded.width, decoded.height), (width, height));
                assert!(session.encoder_name.contains("hardware D3D11"));
                assert!(session.decoder_name.contains("DXVA D3D11"));

                let pool = SharedNv12Pool::new(&session.device, width, height).unwrap();
                pool.copy_into_slot(&session.context, 0, 0, &decoded)
                    .unwrap();
            }
        }
    }

    #[test]
    fn d3d11_rejects_bad_config_before_com_startup() {
        assert!(
            D3d11VideoSession::new(CodecConfig {
                bitrate_kbps: 0,
                fps: 30,
            })
            .is_err()
        );
    }
}
