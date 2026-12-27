// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Hardware-only Media Foundation H.264 encoder. All COM objects stay on the creating worker.
use super::{CodecConfig, MAX_PACKET_BYTES};
use codedesk_domain::{Frame, VideoPacket, yuv420_len};
use openh264::formats::{RgbaSliceU8, YUVBuffer, YUVSource};
use std::{
    marker::PhantomData,
    mem::ManuallyDrop,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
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
        // SAFETY: initialized and balanced on this worker; !Send keeps COM objects here.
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

fn activations() -> windows::core::Result<Vec<IMFActivate>> {
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut pointer = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: MF owns the returned activation references and CoTaskMem array; take each once.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&output),
            &mut pointer,
            &mut count,
        )?;
        let result = if count == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts_mut(pointer, count as usize)
                .iter_mut()
                .filter_map(Option::take)
                .collect()
        };
        CoTaskMemFree(Some(pointer.cast()));
        Ok(result)
    }
}
fn name(activation: &IMFActivate) -> String {
    let mut buffer = [0u16; 512];
    unsafe {
        if activation
            .GetString(&MFT_FRIENDLY_NAME_Attribute, &mut buffer, None)
            .is_ok()
        {
            return String::from_utf16_lossy(
                &buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len())],
            );
        }
    }
    "Media Foundation hardware MFT".into()
}
pub fn hardware_encoders() -> Result<Vec<String>, String> {
    let _runtime = Runtime::new().map_err(|e| e.to_string())?;
    let entries = activations().map_err(|e| e.to_string())?;
    Ok(entries.iter().map(name).collect())
}

pub struct MfEncoder {
    state: Option<Transform>,
    config: CodecConfig,
    yuv: Option<YUVBuffer>,
    nv12: Vec<u8>,
    force_keyframe: bool,
    pub conversion_ms: f64,
    pub encode_ms: f64,
    pub backend_name: String,
    // Dropped after transforms. Rc marker prevents moving an initialized COM apartment.
    _runtime: Runtime,
}
struct Transform {
    transform: IMFTransform,
    events: IMFMediaEventGenerator,
    activation: IMFActivate,
    size: (u32, u32),
    input_credit: u32,
}
impl Drop for Transform {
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
impl MfEncoder {
    pub fn new(config: CodecConfig) -> Result<Self, String> {
        config.validate()?;
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        if activations().map_err(|e| e.to_string())?.is_empty() {
            return Err("No hay encoder H.264 de hardware registrado en Media Foundation".into());
        }
        Ok(Self {
            state: None,
            config,
            yuv: None,
            nv12: Vec::new(),
            force_keyframe: false,
            conversion_ms: 0.0,
            encode_ms: 0.0,
            backend_name: "Media Foundation hardware (pendiente de configurar)".into(),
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
        if let Some(state) = self.state.as_ref() {
            let bps = bitrate_kbps.saturating_mul(1000);
            unsafe {
                let api: ICodecAPI = state.transform.cast().map_err(|e| e.to_string())?;
                api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bps))
                    .map_err(|e| format!("SetValue AVEncCommonMeanBitRate: {e}"))?;
            }
        }
        Ok(())
    }
    fn configure(&mut self, size: (u32, u32)) -> Result<(), String> {
        self.state = None;
        let mut errors = Vec::new();
        for activation in activations().map_err(|e| e.to_string())? {
            let friendly = name(&activation);
            match Transform::new(activation, size, self.config) {
                Ok(state) => {
                    self.state = Some(state);
                    self.backend_name = friendly;
                    return Ok(());
                }
                Err(error) => errors.push(format!("{friendly}: {error}")),
            }
        }
        Err(format!(
            "No se pudo configurar hardware H.264: {}",
            errors.join("; ")
        ))
    }
    pub fn encode(
        &mut self,
        frame: &Frame,
        timestamp_ms: u64,
    ) -> Result<Option<VideoPacket>, String> {
        let len = yuv420_len(frame.width, frame.height)?;
        if frame.rgba.len() != frame.width as usize * frame.height as usize * 4
            || timestamp_ms > i64::MAX as u64 / 10000
        {
            return Err("Cuadro o timestamp inválido".into());
        }
        let size = (frame.width, frame.height);
        if self.state.as_ref().is_none_or(|s| s.size != size) {
            self.configure(size)?;
        }
        let before = Instant::now();
        if self
            .yuv
            .as_ref()
            .is_none_or(|y| y.dimensions() != (size.0 as usize, size.1 as usize))
        {
            self.yuv = Some(YUVBuffer::new(size.0 as usize, size.1 as usize));
        }
        let yuv = self.yuv.as_mut().unwrap();
        yuv.read_rgba8(RgbaSliceU8::new(
            &frame.rgba,
            (size.0 as usize, size.1 as usize),
        ));
        self.nv12.resize(len, 0);
        let luma = size.0 as usize * size.1 as usize;
        self.nv12[..luma].copy_from_slice(yuv.y());
        for (uv, (u, v)) in self.nv12[luma..]
            .chunks_exact_mut(2)
            .zip(yuv.u().iter().zip(yuv.v()))
        {
            uv[0] = *u;
            uv[1] = *v;
        }
        self.conversion_ms = before.elapsed().as_secs_f64() * 1000.0;
        let before = Instant::now();
        let force_idr = std::mem::take(&mut self.force_keyframe);
        let state = self.state.as_mut().unwrap();
        if force_idr {
            state.force_keyframe();
        }
        let packet = state
            .process(&self.nv12, timestamp_ms, self.config.fps)
            .map_err(|e| format!("{}: {e}", self.backend_name))?;
        self.encode_ms = before.elapsed().as_secs_f64() * 1000.0;
        Ok(Some(packet))
    }
}
impl Transform {
    fn new(
        activation: IMFActivate,
        size: (u32, u32),
        config: CodecConfig,
    ) -> windows::core::Result<Self> {
        unsafe {
            let transform: IMFTransform = activation.ActivateObject()?;
            let events: IMFMediaEventGenerator = transform.cast()?;
            let state = Self {
                transform,
                events,
                activation,
                size,
                input_credit: 0,
            };
            state
                .transform
                .GetAttributes()?
                .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let api: ICodecAPI = state.transform.cast()?;
            api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true))?;
            api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32))?;
            let _ = api.SetValue(
                &CODECAPI_AVEncCommonRateControlMode,
                &VARIANT::from(eAVEncCommonRateControlMode_LowDelayVBR.0 as u32),
            );
            let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(config.fps * 2));
            let output = media_type(MFVideoFormat_H264, size, config)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate_kbps * 1000)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, 66)?;
            state.transform.SetOutputType(0, &output, 0)?;
            let input = media_type(MFVideoFormat_NV12, size, config)?;
            state.transform.SetInputType(0, &input, 0)?;
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            state
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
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
    fn event(&mut self, deadline: Instant) -> Result<u32, String> {
        // Poll only on the dedicated codec worker. All waits have a deadline so UI close
        // cannot wait forever for a stalled driver. No COM objects cross worker threads.
        loop {
            if Instant::now() >= deadline {
                return Err("Timeout de 2 s esperando eventos del encoder de hardware".into());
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
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(error) => return Err(error.to_string()),
                }
            }
        }
    }
    fn process(&mut self, nv12: &[u8], timestamp_ms: u64, fps: u32) -> Result<VideoPacket, String> {
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.input_credit == 0 {
            if self.event(deadline)? == METransformNeedInput.0 as u32 {
                self.input_credit += 1;
            }
        }
        let sample = unsafe { MFCreateSample().map_err(|e| e.to_string())? };
        let buffer = unsafe { MFCreateMemoryBuffer(nv12.len() as u32).map_err(|e| e.to_string())? };
        write_buffer(&buffer, nv12)?;
        unsafe {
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
                event if event == METransformNeedInput.0 as u32 => self.input_credit += 1,
                event if event == METransformHaveOutput.0 as u32 => {
                    return self.output(timestamp_ms, 0);
                }
                _ => {}
            }
        }
    }
    fn output(&mut self, timestamp_ms: u64, changes: u32) -> Result<VideoPacket, String> {
        if changes >= 3 {
            return Err("Demasiados cambios de formato de salida hardware".into());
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
                    return Err("Buffer de salida hardware demasiado grande".into());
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
                let output = self
                    .transform
                    .GetOutputAvailableType(0, 0)
                    .map_err(|e| e.to_string())?;
                self.transform
                    .SetOutputType(0, &output, 0)
                    .map_err(|e| e.to_string())?;
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    match self.event(deadline)? {
                        event if event == METransformNeedInput.0 as u32 => self.input_credit += 1,
                        event if event == METransformHaveOutput.0 as u32 => break,
                        _ => {}
                    }
                }
                return self.output(timestamp_ms, changes + 1);
            }
            result.map_err(|e| e.to_string())?;
            let sample = sample.ok_or("El encoder no devolvió sample")?;
            let buffer = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| e.to_string())?;
            let bytes = read_buffer(&buffer)?;
            let keyframe = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            let time = sample
                .GetSampleTime()
                .unwrap_or((timestamp_ms * 10000) as i64);
            if time < 0 || (time / 10000) as u64 != timestamp_ms {
                return Err("El encoder hardware devolvió un timestamp inesperado; no se asociará a otro cuadro".into());
            }
            Ok(VideoPacket {
                bytes,
                width: self.size.0,
                height: self.size.1,
                keyframe,
                timestamp_ms: (time.max(0) / 10000) as u64,
            })
        }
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
        ty.SetUINT64(&MF_MT_FRAME_SIZE, (size.0 as u64) << 32 | size.1 as u64)?;
        ty.SetUINT64(&MF_MT_FRAME_RATE, (config.fps as u64) << 32 | 1)?;
        ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1u64 << 32 | 1)?;
        ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        ty.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT601.0 as u32)?;
        ty.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(ty)
    }
}
fn write_buffer(buffer: &IMFMediaBuffer, bytes: &[u8]) -> Result<(), String> {
    unsafe {
        let mut ptr = std::ptr::null_mut();
        let mut capacity = 0;
        buffer
            .Lock(&mut ptr, Some(&mut capacity), None)
            .map_err(|e| e.to_string())?;
        if ptr.is_null() || (capacity as usize) < bytes.len() {
            let _ = buffer.Unlock();
            return Err("Buffer NV12 inválido".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        buffer.Unlock().map_err(|e| e.to_string())?;
        buffer
            .SetCurrentLength(bytes.len() as u32)
            .map_err(|e| e.to_string())
    }
}
fn read_buffer(buffer: &IMFMediaBuffer) -> Result<Vec<u8>, String> {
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
            return Err("Buffer de salida nulo".into());
        }
        let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
        buffer.Unlock().map_err(|e| e.to_string())?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::H264Decoder;
    use codedesk_domain::VideoDecoder;

    #[test]
    #[ignore = "Requires a Windows interactive session with a hardware H.264 MFT"]
    fn hardware_roundtrip_resize_and_restart() {
        for _ in 0..2 {
            let mut encoder = MfEncoder::new(CodecConfig::default()).unwrap();
            let mut decoder = H264Decoder::new().unwrap();
            for (index, (width, height)) in [(640, 360), (640, 360), (1920, 1080), (1920, 1080)]
                .into_iter()
                .enumerate()
            {
                let frame = Frame {
                    width,
                    height,
                    rgba: [240, 30, 30, 255].repeat(width as usize * height as usize),
                };
                let packet = encoder.encode(&frame, index as u64 * 33).unwrap().unwrap();
                assert_eq!(packet.timestamp_ms, index as u64 * 33);
                if index == 0 || index == 2 {
                    assert!(packet.keyframe);
                }
                let decoded = decoder.decode(&packet, vec![]).unwrap().unwrap();
                assert_eq!((decoded.width, decoded.height), (width, height));
                assert!(decoded.data[width as usize * height as usize / 2].abs_diff(96) < 6);
                assert!(encoder.backend_name.contains("Encoder"));
            }
        }
    }
    #[test]
    fn hardware_rejects_bad_config_before_com_startup() {
        assert!(
            MfEncoder::new(CodecConfig {
                bitrate_kbps: 0,
                fps: 30
            })
            .is_err()
        );
    }
}
