//! Live preview based entirely on Windows Graphics Capture (WGC).
//! Frames are passed to egui as RGB24 through a one-frame bounded channel.

use crate::recorder::CaptureRegion;
use crate::window_capture::WindowTarget;
#[cfg(windows)]
use crate::window_capture::{
    MonitorCaptureService, WindowCaptureFrame, WindowCaptureService,
};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const PREVIEW_WIDTH: usize = 960;
pub const PREVIEW_FPS: u32 = 8;

#[derive(Debug)]
pub struct PreviewFrame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

fn desktop_capture_bounds(
    screen_width: u32,
    screen_height: u32,
    region: Option<CaptureRegion>,
) -> Result<(u32, u32, u32, u32), String> {
    let bounds = match region {
        Some(region) => {
            if region.width < 64 || region.height < 64 {
                return Err("Area preview terlalu kecil. Pilih area minimal 64 × 64 piksel.".into());
            }
            if region.x.saturating_add(region.width) > screen_width
                || region.y.saturating_add(region.height) > screen_height
            {
                return Err("Area preview berada di luar batas monitor. Pilih ulang area.".into());
            }
            (region.x, region.y, region.width, region.height)
        }
        None => (0, 0, screen_width, screen_height),
    };
    if bounds.2 < 64 || bounds.3 < 64 {
        return Err(format!("Ukuran sumber capture tidak valid: {}x{}", bounds.2, bounds.3));
    }
    Ok(bounds)
}

pub struct PreviewService {
    #[cfg(windows)]
    window_capture: Option<WindowCaptureService>,
    #[cfg(windows)]
    monitor_capture: Option<MonitorCaptureService>,
    error_rx: Receiver<String>,
    frame_thread: Option<JoinHandle<()>>,
}

impl PreviewService {
    pub fn start(
        sender: SyncSender<PreviewFrame>,
        screen_width: u32,
        screen_height: u32,
        draw_cursor: bool,
        window: Option<&WindowTarget>,
        capture_region: Option<CaptureRegion>,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        {
            if let Some(window) = window {
                return Self::start_window(sender, window, draw_cursor);
            }
            Self::start_monitor(sender, screen_width, screen_height, draw_cursor, capture_region)
        }
        #[cfg(not(windows))]
        {
            let _ = (sender, screen_width, screen_height, draw_cursor, window, capture_region);
            Err("Preview native Windows hanya tersedia pada Windows 10/11.".into())
        }
    }

    #[cfg(windows)]
    fn start_window(
        sender: SyncSender<PreviewFrame>,
        window: &WindowTarget,
        draw_cursor: bool,
    ) -> Result<Self, String> {
        let mut capture = WindowCaptureService::start(
            window,
            draw_cursor,
            Some(Duration::from_millis(1000 / PREVIEW_FPS as u64)),
        )?;
        let receiver = capture.take_receiver()?;
        let (error_tx, error_rx) = mpsc::channel::<String>();
        let frame_thread = thread::Builder::new()
            .name("kaptur-native-window-preview".into())
            .spawn(move || {
                while let Ok(frame) = receiver.recv() {
                    let preview = match frame_to_preview(frame, None) {
                        Ok(preview) => preview,
                        Err(error) => {
                            let _ = error_tx.send(error);
                            break;
                        }
                    };
                    match sender.try_send(preview) {
                        Ok(()) | Err(TrySendError::Full(_)) => {}
                        Err(TrySendError::Disconnected(_)) => break,
                    }
                }
            })
            .map_err(|error| {
                let _ = capture.stop();
                format!("Tidak dapat membuat thread preview jendela: {error}")
            })?;

        Ok(Self {
            window_capture: Some(capture),
            monitor_capture: None,
            error_rx,
            frame_thread: Some(frame_thread),
        })
    }

    #[cfg(windows)]
    fn start_monitor(
        sender: SyncSender<PreviewFrame>,
        screen_width: u32,
        screen_height: u32,
        draw_cursor: bool,
        region: Option<CaptureRegion>,
    ) -> Result<Self, String> {
        let _ = desktop_capture_bounds(screen_width, screen_height, region)?;
        let mut capture = MonitorCaptureService::start(
            draw_cursor,
            Some(Duration::from_millis(1000 / PREVIEW_FPS as u64)),
        )?;
        let receiver = capture.take_receiver()?;
        let (error_tx, error_rx) = mpsc::channel::<String>();
        let frame_thread = thread::Builder::new()
            .name("kaptur-native-monitor-preview".into())
            .spawn(move || {
                while let Ok(frame) = receiver.recv() {
                    let preview = match frame_to_preview(frame, region) {
                        Ok(preview) => preview,
                        Err(error) => {
                            let _ = error_tx.send(error);
                            break;
                        }
                    };
                    match sender.try_send(preview) {
                        Ok(()) | Err(TrySendError::Full(_)) => {}
                        Err(TrySendError::Disconnected(_)) => break,
                    }
                }
            })
            .map_err(|error| {
                let _ = capture.stop();
                format!("Tidak dapat membuat thread preview monitor: {error}")
            })?;

        Ok(Self {
            window_capture: None,
            monitor_capture: Some(capture),
            error_rx,
            frame_thread: Some(frame_thread),
        })
    }

    pub fn take_error(&mut self) -> Option<String> {
        let mut lines = Vec::new();
        #[cfg(windows)]
        {
            if let Some(capture) = self.window_capture.as_mut() {
                if let Some(error) = capture.take_error() {
                    lines.push(error);
                }
            }
            if let Some(capture) = self.monitor_capture.as_mut() {
                if let Some(error) = capture.take_error() {
                    lines.push(error);
                }
            }
        }
        loop {
            match self.error_rx.try_recv() {
                Ok(line) => lines.push(line),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    pub fn is_running(&mut self) -> bool {
        #[cfg(windows)]
        {
            if let Some(capture) = self.window_capture.as_mut() {
                return capture.is_running();
            }
            if let Some(capture) = self.monitor_capture.as_mut() {
                return capture.is_running();
            }
        }
        false
    }

    /// Joins the frame forwarding thread after the WGC session has ended.
    pub fn join_diagnostics_after_exit(&mut self) {
        if let Some(thread) = self.frame_thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for PreviewService {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            if let Some(capture) = self.window_capture.as_mut() {
                let _ = capture.stop();
            }
            if let Some(capture) = self.monitor_capture.as_mut() {
                let _ = capture.stop();
            }
        }
        if let Some(thread) = self.frame_thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
fn frame_to_preview(
    frame: WindowCaptureFrame,
    region: Option<CaptureRegion>,
) -> Result<PreviewFrame, String> {
    let width = frame.width as usize;
    let height = frame.height as usize;
    let expected_len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "Ukuran buffer preview terlalu besar.".to_owned())?;
    if frame.bgra.len() != expected_len || width == 0 || height == 0 {
        return Err("Buffer frame preview tidak valid.".into());
    }

    let (left, top, crop_width, crop_height) = match region {
        Some(region) => (region.x as usize, region.y as usize, region.width as usize, region.height as usize),
        None => (0, 0, width, height),
    };
    if crop_width < 2 || crop_height < 2
        || left.saturating_add(crop_width) > width
        || top.saturating_add(crop_height) > height
    {
        return Err("Area preview berada di luar frame monitor.".into());
    }

    let output_width = PREVIEW_WIDTH.min(crop_width) & !1;
    let output_height = (((output_width as f64 * crop_height as f64) / crop_width as f64)
        .round().max(2.0) as usize) & !1;
    let mut rgb = Vec::with_capacity(crop_width * crop_height * 3);
    for y in top..top + crop_height {
        let row = y * width * 4;
        for x in left..left + crop_width {
            let offset = row + x * 4;
            rgb.extend_from_slice(&[
                frame.bgra[offset + 2],
                frame.bgra[offset + 1],
                frame.bgra[offset],
            ]);
        }
    }
    let image = image::RgbImage::from_raw(crop_width as u32, crop_height as u32, rgb)
        .ok_or_else(|| "Tidak dapat membaca frame preview native.".to_owned())?;
    let resized = image::imageops::resize(
        &image,
        output_width as u32,
        output_height as u32,
        image::imageops::FilterType::Triangle,
    );
    Ok(PreviewFrame {
        width: output_width,
        height: output_height,
        pixels: resized.into_raw(),
    })
}

/// Returns the primary monitor dimensions in physical pixels.
pub fn primary_screen_size() -> (u32, u32) {
    #[cfg(windows)]
    {
        if let Ok(monitor) = windows_capture::monitor::Monitor::primary() {
            if let (Ok(width), Ok(height)) = (monitor.width(), monitor.height()) {
                if width > 0 && height > 0 {
                    return (width, height);
                }
            }
        }
    }
    (1920, 1080)
}

#[cfg(test)]
mod geometry_tests {
    use super::desktop_capture_bounds;
    use crate::recorder::CaptureRegion;

    #[test]
    fn preview_bounds_follow_the_selected_capture_region() {
        let region = CaptureRegion { x: 120, y: 80, width: 640, height: 360 };
        assert_eq!(desktop_capture_bounds(1920, 1080, Some(region)).unwrap(), (120, 80, 640, 360));
    }

    #[test]
    fn invalid_preview_regions_are_rejected() {
        let outside = CaptureRegion { x: 1900, y: 0, width: 100, height: 100 };
        assert!(desktop_capture_bounds(1920, 1080, Some(outside)).is_err());
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{frame_to_preview, WindowCaptureFrame};

    #[test]
    fn frame_preview_converts_bgra_to_rgb() {
        let frame = WindowCaptureFrame {
            width: 2,
            height: 2,
            bgra: vec![0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255],
        };
        let preview = frame_to_preview(frame, None).unwrap();
        assert_eq!((preview.width, preview.height), (2, 2));
        assert_eq!(preview.pixels, vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
    }
}
