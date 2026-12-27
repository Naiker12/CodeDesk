// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

//! Zero-copy Windows Graphics Capture directly into caller's D3D11 textures (no CPU readback).
use super::CaptureStats;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use windows::{
    Foundation::{IClosable, TypedEventHandler},
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Graphics::{
            Direct3D11::{ID3D11Device, ID3D11Texture2D},
            Dxgi::IDXGIDevice,
            Gdi::HMONITOR,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
    core::Interface,
};
use windows_capture::monitor::Monitor;

type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct CapturedGpuFrame {
    frame: Direct3D11CaptureFrame,
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    pub content_size: SizeInt32,
    pub captured_at: Instant,
    pub sequence: u64,
}
impl Drop for CapturedGpuFrame {
    fn drop(&mut self) {
        if let Ok(closable) = self.frame.cast::<IClosable>() {
            let _ = closable.Close();
        }
    }
}

struct PendingGpu {
    frame: Direct3D11CaptureFrame,
    captured_at: Instant,
    sequence: u64,
}
impl Drop for PendingGpu {
    fn drop(&mut self) {
        if let Ok(closable) = self.frame.cast::<IClosable>() {
            let _ = closable.Close();
        }
    }
}

#[derive(Default)]
struct GpuSlot {
    pending: Option<PendingGpu>,
    closed: bool,
    stats: CaptureStats,
    sequence: u64,
}
impl GpuSlot {
    fn publish(&mut self, frame: Direct3D11CaptureFrame, captured_at: Instant) -> bool {
        if self.closed {
            if let Ok(closable) = frame.cast::<IClosable>() {
                let _ = closable.Close();
            }
            return false;
        }
        self.stats.received += 1;
        self.sequence += 1;
        let wake = self.pending.is_none();
        if let Some(_old) = self.pending.replace(PendingGpu {
            frame,
            captured_at,
            sequence: self.sequence,
        }) {
            self.stats.overwritten += 1;
        }
        wake
    }
    fn take(&mut self) -> Option<PendingGpu> {
        self.pending.take()
    }
    fn close(&mut self) {
        self.closed = true;
        self.pending = None;
    }
}

pub struct GpuCaptureStream {
    item: GraphicsCaptureItem,
    winrt_device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    frame_token: i64,
    closed_token: i64,
    pool_size: SizeInt32,
    slot: Arc<Mutex<GpuSlot>>,
    item_closed: Arc<std::sync::atomic::AtomicBool>,
    stopped: bool,
}

pub fn start_monitor_gpu(
    index: usize,
    device: &ID3D11Device,
    notify: impl Fn() + Send + Sync + 'static,
) -> Result<GpuCaptureStream, String> {
    let monitor = Monitor::from_index(index).map_err(|e| e.to_string())?;
    let hmonitor = HMONITOR(monitor.as_raw_hmonitor());
    let dxgi_device: IDXGIDevice = device.cast().map_err(|e| e.to_string())?;
    let winrt_device: IDirect3DDevice = unsafe {
        CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
            .map_err(|e| format!("CreateDirect3D11DeviceFromDXGIDevice: {e}"))?
            .cast()
            .map_err(|e| e.to_string())?
    };
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
        .map_err(|e| format!("IGraphicsCaptureItemInterop: {e}"))?;
    let item: GraphicsCaptureItem = unsafe {
        interop
            .CreateForMonitor(hmonitor)
            .map_err(|e| format!("CreateForMonitor: {e}"))?
    };
    let size = item.Size().map_err(|e| e.to_string())?;
    if size.Width <= 0 || size.Height <= 0 {
        return Err("El monitor seleccionado no tiene dimensiones válidas".into());
    }
    // Two-buffer free-threaded pool in native desktop BGRA format; never touches CPU memory.
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &winrt_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        size,
    )
    .map_err(|e| format!("CreateFreeThreaded frame pool: {e}"))?;
    let session = pool
        .CreateCaptureSession(&item)
        .map_err(|e| format!("CreateCaptureSession: {e}"))?;
    // Keep explicit visible capture border and cursor capture enabled.
    let _ = session.SetIsBorderRequired(true);
    let _ = session.SetIsCursorCaptureEnabled(true);

    let slot = Arc::new(Mutex::new(GpuSlot::default()));
    let item_closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let notify: Notify = Arc::new(notify);

    let slot_cb = slot.clone();
    let notify_cb = notify.clone();
    let frame_token = pool
        .FrameArrived(&TypedEventHandler::<
            Direct3D11CaptureFramePool,
            windows::core::IInspectable,
        >::new(move |sender, _| {
            let captured_at = Instant::now();
            if let Some(pool) = sender.as_ref() {
                // Drain to the latest frame if WGC queued more than one before this callback.
                let mut latest = None;
                while let Ok(frame) = pool.TryGetNextFrame() {
                    if let Some(old) = latest.replace(frame) {
                        if let Ok(closable) = old.cast::<IClosable>() {
                            let _ = closable.Close();
                        }
                        let mut s = slot_cb.lock().unwrap_or_else(|p| p.into_inner());
                        s.stats.received += 1;
                        s.stats.overwritten += 1;
                    }
                }
                if let Some(frame) = latest {
                    let wake = slot_cb
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .publish(frame, captured_at);
                    if wake {
                        notify_cb();
                    }
                }
            }
            Ok(())
        }))
        .map_err(|e| format!("FrameArrived: {e}"))?;

    let closed_flag = item_closed.clone();
    let notify_closed = notify;
    let closed_token = item
        .Closed(&TypedEventHandler::<
            GraphicsCaptureItem,
            windows::core::IInspectable,
        >::new(move |_, _| {
            closed_flag.store(true, std::sync::atomic::Ordering::Release);
            notify_closed();
            Ok(())
        }))
        .map_err(|e| format!("Item Closed: {e}"))?;

    session
        .StartCapture()
        .map_err(|e| format!("StartCapture: {e}"))?;

    Ok(GpuCaptureStream {
        item,
        winrt_device,
        pool,
        session,
        frame_token,
        closed_token,
        pool_size: size,
        slot,
        item_closed,
        stopped: false,
    })
}

impl GpuCaptureStream {
    pub fn take_latest(&mut self) -> Result<Option<CapturedGpuFrame>, String> {
        let Some(pending) = self.slot.lock().unwrap_or_else(|p| p.into_inner()).take() else {
            return Ok(None);
        };
        let content_size = pending.frame.ContentSize().map_err(|e| e.to_string())?;
        if content_size.Width != self.pool_size.Width
            || content_size.Height != self.pool_size.Height
        {
            if content_size.Width > 0 && content_size.Height > 0 {
                self.pool
                    .Recreate(
                        &self.winrt_device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        content_size,
                    )
                    .map_err(|e| format!("Recreate frame pool: {e}"))?;
                self.pool_size = content_size;
            }
        }
        let surface = pending.frame.Surface().map_err(|e| e.to_string())?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(|e| e.to_string())?;
        let texture: ID3D11Texture2D = unsafe {
            access
                .GetInterface()
                .map_err(|e| format!("GetInterface ID3D11Texture2D: {e}"))?
        };
        let mut desc = Default::default();
        unsafe { texture.GetDesc(&mut desc) };
        let width = (content_size.Width.max(0) as u32).min(desc.Width);
        let height = (content_size.Height.max(0) as u32).min(desc.Height);
        let pending = std::mem::ManuallyDrop::new(pending);
        // Move frame out of PendingGpu without triggering PendingGpu::drop early.
        let frame = unsafe { std::ptr::read(&pending.frame) };
        let captured_at = pending.captured_at;
        let sequence = pending.sequence;
        Ok(Some(CapturedGpuFrame {
            frame,
            texture,
            width,
            height,
            content_size,
            captured_at,
            sequence,
        }))
    }
    pub fn stats(&self) -> CaptureStats {
        self.slot.lock().unwrap_or_else(|p| p.into_inner()).stats
    }
    pub fn is_finished(&self) -> bool {
        self.item_closed.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn stop(&mut self) -> Result<(), String> {
        if self.stopped {
            return Ok(());
        }
        self.stopped = true;
        self.slot.lock().unwrap_or_else(|p| p.into_inner()).close();
        let _ = self.pool.RemoveFrameArrived(self.frame_token);
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
        Ok(())
    }
}

impl Drop for GpuCaptureStream {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
