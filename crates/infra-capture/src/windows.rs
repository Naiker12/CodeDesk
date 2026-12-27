// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

use super::{CaptureStats, CapturedFrame, LatestFrame, copy_rgba_rows, rgba_len};
use codedesk_domain::{Frame as DomainFrame, ScreenCapturer};
use std::{sync::Arc, time::Instant};
use windows_capture::{
    capture::{CaptureControl, Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    monitor::Monitor,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
};

type CaptureError = Box<dyn std::error::Error + Send + Sync>;
type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub width: u32,
    pub height: u32,
}
pub fn list_monitors() -> Result<Vec<MonitorInfo>, String> {
    Monitor::enumerate()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|monitor| {
            Ok(MonitorInfo {
                index: monitor.index().map_err(|e| e.to_string())?,
                name: monitor.name().unwrap_or_else(|_| "Monitor".into()),
                width: monitor.width().map_err(|e| e.to_string())?,
                height: monitor.height().map_err(|e| e.to_string())?,
            })
        })
        .collect()
}

struct Handler {
    slot: Arc<LatestFrame>,
    notify: Notify,
    sequence: u64,
}
impl GraphicsCaptureApiHandler for Handler {
    type Flags = (Arc<LatestFrame>, Notify);
    type Error = CaptureError;
    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            slot: ctx.flags.0,
            notify: ctx.flags.1,
            sequence: 0,
        })
    }
    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let captured_at = Instant::now();
        let (width, height) = (frame.width(), frame.height());
        rgba_len(width, height)?;
        let mut rgba = self.slot.take_buffer();
        let mut buffer = frame.buffer()?;
        let readback_ms = captured_at.elapsed().as_secs_f64() * 1000.0;
        let copying = Instant::now();
        let pitch = buffer.row_pitch() as usize;
        copy_rgba_rows(buffer.as_raw_buffer(), width, height, pitch, &mut rgba)?;
        self.sequence += 1;
        let wake = self.slot.publish(CapturedFrame {
            pixels: DomainFrame {
                width,
                height,
                rgba,
            },
            captured_at,
            sequence: self.sequence,
            readback_ms,
            copy_ms: copying.elapsed().as_secs_f64() * 1000.0,
        });
        if wake {
            (self.notify)();
        }
        Ok(())
    }
    fn on_closed(&mut self) -> Result<(), Self::Error> {
        (self.notify)();
        Ok(())
    }
}

pub struct CaptureStream {
    control: Option<CaptureControl<Handler, CaptureError>>,
    slot: Arc<LatestFrame>,
}
pub fn start_monitor(
    index: usize,
    notify: impl Fn() + Send + Sync + 'static,
) -> Result<CaptureStream, String> {
    let monitor = Monitor::from_index(index).map_err(|e| e.to_string())?;
    rgba_len(
        monitor.width().map_err(|e| e.to_string())?,
        monitor.height().map_err(|e| e.to_string())?,
    )?;
    let slot = Arc::new(LatestFrame::default());
    let settings = Settings::new(
        monitor,
        CursorCaptureSettings::Default,
        DrawBorderSettings::WithBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        (slot.clone(), Arc::new(notify) as Notify),
    );
    let control = Handler::start_free_threaded(settings).map_err(|e| e.to_string())?;
    Ok(CaptureStream {
        control: Some(control),
        slot,
    })
}
impl CaptureStream {
    pub fn take_latest(&self) -> Option<CapturedFrame> {
        self.slot.take()
    }
    pub fn recycle(&self, frame: CapturedFrame) {
        self.slot.recycle(frame);
    }
    pub fn stats(&self) -> CaptureStats {
        self.slot.stats()
    }
    pub fn is_finished(&self) -> bool {
        self.control
            .as_ref()
            .is_none_or(|control| control.is_finished())
    }
    pub fn stop(&mut self) -> Result<(), String> {
        self.slot.close();
        if let Some(control) = self.control.take() {
            control.stop().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
impl ScreenCapturer for CaptureStream {
    fn next_frame(&mut self) -> Result<Option<DomainFrame>, String> {
        if let Some(frame) = self.take_latest() {
            return Ok(Some(frame.pixels));
        }
        if self.is_finished() {
            return Err("La captura ha terminado".into());
        }
        Ok(None)
    }
}
impl Drop for CaptureStream {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            eprintln!("No se pudo cerrar la captura: {error}");
        }
    }
}
